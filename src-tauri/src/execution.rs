//! Tool Execution Engine: inicia, acompanha e finaliza os processos das
//! ferramentas e padroniza o resultado.
//!
//! Garantias de cada execução:
//! - executável resolvido pelo registro, chamado diretamente (sem shell);
//! - argumentos montados e validados por `tools::prepare`;
//! - diretório de trabalho fixo na raiz do projeto aberto;
//! - entrada padrão fechada; saída e erros capturados (com limite);
//! - tempo limite, cancelamento e no máximo `MAX_PARALLEL` processos juntos.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Map, Value};
use tauri::{AppHandle, Manager, State};

use crate::events::{cut, now_ms, Actor, ActorKind, Artifact, EventManager, ExecState, ExecutionRecord, ToolEvent};
use crate::project::ProjectState;
use crate::tools::permissions::{PermissionRequest, Permissions, Verdict};
use crate::tools::registry::Registry;
use crate::tools::{confine, prepare};

const MAX_PARALLEL: usize = 4;
const DEFAULT_TIMEOUT_MS: u64 = 120_000;
/// Limite capturado de cada fluxo (stdout/stderr).
const MAX_CAPTURE: usize = 2 * 1024 * 1024;

/// Impede que CLIs de console abram janelas no Windows.
pub fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExecRequest {
    pub tool_id: String,
    pub operation: String,
    #[serde(default)]
    pub params: Map<String, Value>,
    #[serde(skip)]
    pub actor: Option<Actor>,
    #[serde(skip)]
    pub plan_id: Option<String>,
    #[serde(skip)]
    pub step_id: Option<String>,
    #[serde(skip)]
    pub depends_on: Vec<String>,
}

/// Núcleo compartilhado: registro, permissões, eventos e processos ativos.
#[derive(Default)]
pub struct ToolCore {
    pub registry: Registry,
    pub permissions: Permissions,
    pub events: EventManager,
    pub plans: crate::orchestration::Plans,
    app: OnceLock<AppHandle>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    slots: (Mutex<usize>, Condvar),
    seq: AtomicU64,
}

pub type Core = Arc<ToolCore>;

impl ToolCore {
    pub fn init(&self, app: &AppHandle) {
        let _ = self.app.set(app.clone());
        self.events.init(app);
        self.permissions.load(app);
    }

    pub fn project_root(&self) -> Option<PathBuf> {
        self.app.get()?.state::<ProjectState>().root().ok()
    }

    pub fn refresh_registry(&self) {
        if let Some(app) = self.app.get() {
            self.registry.refresh(app, self.project_root().as_deref());
            self.events.emit(ToolEvent::Registry);
            app.state::<crate::gateway::GatewayState>().notify_list_changed();
        }
    }

    fn next_id(&self) -> String {
        format!("x{}-{}", now_ms() % 100_000_000, self.seq.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// Cria o registro da execução (estado `queued`, ou `failed` se o pedido
    /// for inválido). Não inicia o processo.
    fn create(&self, req: &ExecRequest) -> (ExecutionRecord, Option<Prepared>) {
        let actor = req.actor.clone().unwrap_or(Actor { kind: ActorKind::User, name: "Você".into(), session: None });
        let mut rec = ExecutionRecord {
            id: self.next_id(),
            tool_id: req.tool_id.clone(),
            tool_name: req.tool_id.clone(),
            operation: req.operation.clone(),
            params: req.params.clone(),
            argv: vec![],
            cwd: None,
            actor,
            plan_id: req.plan_id.clone(),
            step_id: req.step_id.clone(),
            depends_on: req.depends_on.clone(),
            state: ExecState::Queued,
            created_at: now_ms(),
            started_at: None,
            finished_at: None,
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            truncated: false,
            json: None,
            artifacts: vec![],
            error: None,
        };
        match self.prepare(req, &mut rec) {
            Ok(p) => (rec, Some(p)),
            Err(e) => {
                rec.state = ExecState::Failed;
                rec.error = Some(e);
                rec.finished_at = Some(now_ms());
                (rec, None)
            }
        }
    }

    fn prepare(&self, req: &ExecRequest, rec: &mut ExecutionRecord) -> Result<Prepared, String> {
        let tool = self.registry.get(&req.tool_id).ok_or_else(|| format!("ferramenta desconhecida: {}", req.tool_id))?;
        rec.tool_name = tool.manifest.name.clone();
        let op = tool
            .manifest
            .operation(&req.operation)
            .ok_or_else(|| format!("{} não tem a operação '{}'", tool.manifest.name, req.operation))?
            .clone();
        if !tool.available {
            let why = if tool.path.is_none() {
                format!("'{}' não encontrado no PATH", tool.manifest.command)
            } else {
                format!("dependências ausentes: {}", tool.missing.join(", "))
            };
            return Err(format!("{} indisponível: {why}", tool.manifest.name));
        }
        let root = self.project_root().ok_or("nenhum projeto aberto")?;
        let call = prepare(&root, &op, &req.params)?;
        let exe = PathBuf::from(tool.path.clone().unwrap_or_default());
        rec.argv = std::iter::once(exe.to_string_lossy().into_owned()).chain(call.argv.iter().cloned()).collect();
        rec.cwd = Some(root.to_string_lossy().into_owned());
        Ok(Prepared { manifest: tool.manifest, op, exe, args: call.argv, outputs: call.outputs, root })
    }

    /// Inicia em segundo plano e devolve o registro inicial.
    pub fn spawn(self: &Arc<Self>, req: ExecRequest) -> ExecutionRecord {
        let (rec, prepared) = self.create(&req);
        self.events.upsert(&rec);
        if let Some(p) = prepared {
            let core = self.clone();
            let first = rec.clone();
            std::thread::spawn(move || core.run(first, p));
        }
        rec
    }

    /// Executa e espera o resultado final.
    pub fn execute(self: &Arc<Self>, req: ExecRequest) -> ExecutionRecord {
        let (rec, prepared) = self.create(&req);
        self.events.upsert(&rec);
        match prepared {
            Some(p) => self.run(rec, p),
            None => rec,
        }
    }

    pub fn cancel(&self, id: &str) -> bool {
        self.permissions.drop_pending(id);
        match self.cancels.lock().unwrap().get(id) {
            Some(flag) => {
                flag.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    fn run(self: &Arc<Self>, mut rec: ExecutionRecord, p: Prepared) -> ExecutionRecord {
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels.lock().unwrap().insert(rec.id.clone(), cancel.clone());
        let result = self.run_inner(&mut rec, &p, &cancel);
        self.cancels.lock().unwrap().remove(&rec.id);
        if let Err((state, msg)) = result {
            rec.state = state;
            rec.error = Some(msg);
        }
        rec.finished_at = Some(now_ms());
        self.events.upsert(&rec);
        rec
    }

    fn run_inner(&self, rec: &mut ExecutionRecord, p: &Prepared, cancel: &AtomicBool) -> Result<(), (ExecState, String)> {
        // 1. Autorização.
        let request = PermissionRequest {
            execution_id: rec.id.clone(),
            tool_id: p.manifest.id.clone(),
            tool_name: p.manifest.name.clone(),
            operation: p.op.id.clone(),
            argv: rec.argv.clone(),
            actor: rec.actor.clone(),
            sensitive: p.op.sensitive,
            reason: String::new(),
            at: now_ms(),
        };
        match self.permissions.evaluate(&p.manifest, &p.op, &rec.actor) {
            Verdict::Allow(by) => self.permissions.record(&request, true, by),
            Verdict::Deny(by, msg) => {
                self.permissions.record(&request, false, by);
                return Err((ExecState::Denied, msg));
            }
            Verdict::Ask(reason) => {
                rec.state = ExecState::AwaitingPermission;
                self.events.upsert(rec);
                let request = PermissionRequest { reason, ..request };
                let (allowed, by) = self.permissions.ask(request.clone(), |r| self.events.emit(ToolEvent::Permission { request: r }));
                self.events.emit(ToolEvent::PermissionResolved { id: &rec.id });
                self.permissions.record(&request, allowed, by);
                if cancel.load(Ordering::SeqCst) {
                    return Err((ExecState::Cancelled, "cancelada antes de iniciar".into()));
                }
                if !allowed {
                    let msg = if by == "timeout" { "sem resposta do usuário" } else { "negada pelo usuário" };
                    return Err((ExecState::Denied, msg.into()));
                }
                rec.state = ExecState::Queued;
                self.events.upsert(rec);
            }
        }

        // 2. Vaga de execução.
        let _slot = self.acquire_slot(cancel).ok_or((ExecState::Cancelled, "cancelada na fila".to_string()))?;

        // 3. Processo. Diretórios das saídas declaradas (já confinadas ao
        // projeto) são criados antes, como faria quem chamasse o CLI à mão.
        for out in &p.outputs {
            if let Some(dir) = out.parent().filter(|d| d.starts_with(&p.root)) {
                std::fs::create_dir_all(dir).map_err(|e| (ExecState::Failed, format!("{}: {e}", dir.display())))?;
            }
        }
        let mut cmd = Command::new(&p.exe);
        cmd.args(&p.args).current_dir(&p.root).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        hide_window(&mut cmd);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0); // permite encerrar os subprocessos juntos
        }
        let mut child = cmd.spawn().map_err(|e| (ExecState::Failed, format!("não foi possível iniciar: {e}")))?;
        rec.state = ExecState::Running;
        rec.started_at = Some(now_ms());
        self.events.upsert(rec);

        let out = Arc::new(Mutex::new(Capture::default()));
        let err = Arc::new(Mutex::new(Capture::default()));
        let readers = [
            self.reader(child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), &rec.id, "stdout", out.clone()),
            self.reader(child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>), &rec.id, "stderr", err.clone()),
        ];

        let timeout = Duration::from_millis(p.op.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS));
        let start = Instant::now();
        let mut outcome: Option<ExecState> = None;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(_) => break None,
            }
            if cancel.load(Ordering::SeqCst) {
                outcome = Some(ExecState::Cancelled);
            } else if start.elapsed() > timeout {
                outcome = Some(ExecState::TimedOut);
            }
            if outcome.is_some() {
                kill_tree(&mut child);
                break child.wait().ok();
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        for r in readers.into_iter().flatten() {
            let _ = r.join();
        }

        // 4. Resultado padronizado.
        let out = std::mem::take(&mut *out.lock().unwrap());
        let err = std::mem::take(&mut *err.lock().unwrap());
        rec.stdout = out.text;
        rec.stderr = err.text;
        rec.truncated = out.truncated || err.truncated;
        rec.exit_code = status.and_then(|s| s.code());
        rec.json = parse_json(&rec.stdout, p.op.json_output);
        rec.artifacts = collect_artifacts(&p.root, &p.outputs, rec.json.as_ref());
        match outcome {
            Some(ExecState::Cancelled) => Err((ExecState::Cancelled, "cancelada".into())),
            Some(ExecState::TimedOut) => Err((ExecState::TimedOut, format!("tempo limite de {} s", timeout.as_secs()))),
            _ if rec.exit_code == Some(0) => {
                rec.state = ExecState::Succeeded;
                Ok(())
            }
            _ => {
                let code = rec.exit_code.map(|c| c.to_string()).unwrap_or_else(|| "sinal".into());
                Err((ExecState::Failed, format!("terminou com código {code}")))
            }
        }
    }

    fn acquire_slot(&self, cancel: &AtomicBool) -> Option<SlotGuard<'_>> {
        let (lock, cvar) = &self.slots;
        let mut n = lock.lock().unwrap();
        while *n >= MAX_PARALLEL {
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            n = cvar.wait_timeout(n, Duration::from_millis(200)).unwrap().0;
        }
        *n += 1;
        Some(SlotGuard(self))
    }

    fn reader(
        &self,
        stream: Option<Box<dyn Read + Send>>,
        id: &str,
        name: &'static str,
        sink: Arc<Mutex<Capture>>,
    ) -> Option<std::thread::JoinHandle<()>> {
        let mut stream = stream?;
        let id = id.to_string();
        let app = self.app.get().cloned();
        Some(std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut pending = Vec::new();
            loop {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        let mut text = String::new();
                        drain_utf8(&mut pending, &mut text);
                        if text.is_empty() {
                            continue;
                        }
                        sink.lock().unwrap().push(&text);
                        if let Some(app) = &app {
                            app.state::<Core>().events.emit(ToolEvent::Output { id: &id, stream: name, data: &text });
                        }
                    }
                }
            }
            if !pending.is_empty() {
                sink.lock().unwrap().push(&String::from_utf8_lossy(&pending));
            }
        }))
    }
}

struct SlotGuard<'a>(&'a ToolCore);

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        let (lock, cvar) = &self.0.slots;
        *lock.lock().unwrap() -= 1;
        cvar.notify_one();
    }
}

struct Prepared {
    manifest: crate::tools::ToolManifest,
    op: crate::tools::Operation,
    exe: PathBuf,
    args: Vec<String>,
    outputs: Vec<PathBuf>,
    root: PathBuf,
}

#[derive(Default)]
struct Capture {
    text: String,
    truncated: bool,
}

impl Capture {
    fn push(&mut self, s: &str) {
        if self.truncated {
            return;
        }
        self.text.push_str(s);
        if self.text.len() > MAX_CAPTURE {
            cut(&mut self.text, MAX_CAPTURE);
            self.truncated = true;
        }
    }
}

fn drain_utf8(pending: &mut Vec<u8>, out: &mut String) {
    match std::str::from_utf8(pending) {
        Ok(s) => {
            out.push_str(s);
            pending.clear();
        }
        Err(e) => {
            let valid = e.valid_up_to();
            out.push_str(std::str::from_utf8(&pending[..valid]).unwrap());
            match e.error_len() {
                None => {
                    pending.drain(..valid);
                }
                Some(len) => {
                    out.push('\u{FFFD}');
                    pending.drain(..valid + len);
                    drain_utf8(pending, out);
                }
            }
        }
    }
}

/// Encerra o processo e seus filhos.
fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/T", "/F", "/PID", &child.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null());
        hide_window(&mut cmd);
        let _ = cmd.status();
    }
    #[cfg(unix)]
    {
        // Grupo criado com `process_group(0)`: o pgid é o pid do filho.
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{}", child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

fn parse_json(stdout: &str, declared: bool) -> Option<Value> {
    let t = stdout.trim();
    if t.is_empty() || !(declared || t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return Some(v);
    }
    // JSON Lines: uma linha por objeto.
    let lines: Vec<Value> = t.lines().filter(|l| !l.trim().is_empty()).map(serde_json::from_str).collect::<Result<_, _>>().ok()?;
    Some(Value::Array(lines))
}

/// Artefatos: saídas declaradas que existem e caminhos citados no JSON.
fn collect_artifacts(root: &Path, declared: &[PathBuf], json: Option<&Value>) -> Vec<Artifact> {
    let mut out: Vec<Artifact> = Vec::new();
    let add = |path: &Path, origin: &str, out: &mut Vec<Artifact>| {
        if out.len() >= 50 || out.iter().any(|a| Path::new(&a.path) == path) {
            return;
        }
        let Ok(meta) = std::fs::metadata(path) else { return };
        if !meta.is_file() {
            return;
        }
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        out.push(Artifact { path: path.to_string_lossy().into_owned(), rel, size: meta.len(), origin: origin.into() });
    };
    for p in declared {
        add(p, "declared", &mut out);
    }
    if let Some(v) = json {
        let mut found = Vec::new();
        walk_paths(v, None, 0, &mut found);
        for s in found {
            if let Ok(p) = confine(root, &s) {
                add(&p, "reported", &mut out);
            }
        }
    }
    out
}

fn walk_paths(v: &Value, key: Option<&str>, depth: usize, found: &mut Vec<String>) {
    if depth > 5 || found.len() > 100 {
        return;
    }
    match v {
        Value::String(s) => {
            let k = key.unwrap_or("").to_lowercase();
            let looks = ["path", "file", "output", "artifact", "export", "saved"].iter().any(|w| k.contains(w));
            if looks && !s.is_empty() && s.len() < 1024 && !s.contains('\n') {
                found.push(s.clone());
            }
        }
        Value::Array(a) => a.iter().for_each(|x| walk_paths(x, key, depth + 1, found)),
        Value::Object(o) => o.iter().for_each(|(k, x)| walk_paths(x, Some(k), depth + 1, found)),
        _ => {}
    }
}

// ---------------------------------------------------------------- comandos

#[tauri::command]
pub fn tools_list(core: State<'_, Core>) -> Vec<crate::tools::registry::RegisteredTool> {
    core.registry.list()
}

#[tauri::command]
pub async fn tools_refresh(core: State<'_, Core>) -> Result<Vec<crate::tools::registry::RegisteredTool>, String> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.refresh_registry();
        core.registry.list()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Grava um manifesto do usuário (cria ou substitui pelo mesmo id).
#[tauri::command]
pub async fn tools_register(app: AppHandle, core: State<'_, Core>, manifest: Value) -> Result<String, String> {
    let mut m: crate::tools::ToolManifest = serde_json::from_value(manifest).map_err(|e| format!("manifesto inválido: {e}"))?;
    m.validate()?;
    m.source = crate::tools::ToolSource::User;
    let dir = crate::tools::registry::user_tools_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}.json", m.id));
    let mut v = serde_json::to_value(&m).map_err(|e| e.to_string())?;
    if let Some(o) = v.as_object_mut() {
        o.remove("source");
    }
    std::fs::write(&file, serde_json::to_string_pretty(&v).unwrap()).map_err(|e| e.to_string())?;
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.refresh_registry()).await.map_err(|e| e.to_string())?;
    Ok(m.id)
}

/// Remove um manifesto do usuário. Ferramentas incluídas ou do projeto não
/// são apagadas: bloqueie-as nas permissões.
#[tauri::command]
pub async fn tools_unregister(app: AppHandle, core: State<'_, Core>, id: String) -> Result<(), String> {
    let dir = crate::tools::registry::user_tools_dir(&app)?;
    let target = core
        .registry
        .list()
        .into_iter()
        .find(|t| t.manifest.id == id && t.manifest.source == crate::tools::ToolSource::User)
        .and_then(|t| t.manifest_file)
        .ok_or("só ferramentas registradas pelo usuário podem ser removidas")?;
    let target = PathBuf::from(target);
    if !target.starts_with(&dir) {
        return Err("manifesto fora do diretório de ferramentas".into());
    }
    std::fs::remove_file(&target).map_err(|e| e.to_string())?;
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.refresh_registry()).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn tools_execute(core: State<'_, Core>, request: ExecRequest) -> ExecutionRecord {
    let mut req = request;
    req.actor = Some(Actor { kind: ActorKind::User, name: "Você".into(), session: None });
    core.inner().spawn(req)
}

#[tauri::command]
pub fn tools_cancel(core: State<'_, Core>, id: String) -> bool {
    core.cancel(&id)
}

#[tauri::command]
pub fn tools_history(core: State<'_, Core>) -> Vec<ExecutionRecord> {
    core.events.history()
}

#[tauri::command]
pub fn tools_clear_history(core: State<'_, Core>) {
    core.events.clear()
}

#[tauri::command]
pub fn tools_permissions(core: State<'_, Core>) -> Value {
    serde_json::json!({
        "policy": core.permissions.policy(),
        "pending": core.permissions.pending(),
        "audit": core.permissions.audit(),
    })
}

#[tauri::command]
pub fn tools_set_rule(core: State<'_, Core>, key: String, rule: Option<crate::tools::permissions::Rule>) {
    core.permissions.set_rule(key, rule)
}

#[tauri::command]
pub fn tools_set_agent_access(core: State<'_, Core>, on: bool) {
    core.permissions.set_agent_access(on)
}

#[tauri::command]
pub fn tools_permission_respond(
    core: State<'_, Core>,
    id: String,
    allow: bool,
    remember: crate::tools::permissions::Remember,
) -> Result<(), String> {
    core.permissions.respond(&id, allow, remember)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_json_and_jsonl() {
        assert_eq!(parse_json("{\"a\":1}", false), Some(json!({"a": 1})));
        assert_eq!(parse_json("{\"a\":1}\n{\"a\":2}\n", false), Some(json!([{"a": 1}, {"a": 2}])));
        assert_eq!(parse_json("texto", false), None);
    }

    #[test]
    fn finds_reported_artifacts() {
        let root = dunce::canonicalize(std::env::temp_dir()).unwrap().join(format!("gv-art-{}", now_ms()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("out.png"), b"x").unwrap();
        let v = json!({"result": {"output_path": "out.png", "note": "out.png"}, "missing_file": "nope.txt"});
        let arts = collect_artifacts(&root, &[], Some(&v));
        assert_eq!(arts.len(), 1);
        assert_eq!(arts[0].rel, "out.png");
        assert_eq!(arts[0].origin, "reported");
        let _ = std::fs::remove_dir_all(&root);
    }
}
