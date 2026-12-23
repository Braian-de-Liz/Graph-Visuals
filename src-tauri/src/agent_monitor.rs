//! Monitor de agentes: quais CLIs de agente estão rodando no computador e o que
//! eles estão fazendo.
//!
//! Tudo é somente leitura e nada chega aos agentes:
//! - processos: lista do sistema operacional (nome, linha de comando, pasta,
//!   CPU, memória), a mesma informação do Gerenciador de Tarefas;
//! - ações: os arquivos de sessão que os próprios CLIs gravam no disco
//!   (Claude Code em `~/.claude/projects`, Codex em `~/.codex/sessions`), lidos
//!   depois de gravados, sem trava (o Windows abre com compartilhamento total).
//!
//! A IDE não injeta, não altera e não responde nada. O grafo 3D continua
//! alimentado só pelo diretório (spec.md).
//!
//! O trabalho só acontece quando a interface chama `monitor_poll`, ou seja,
//! enquanto o painel está aberto.

use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Arquivos de sessão modificados há mais que isso não são acompanhados.
const RECENT: Duration = Duration::from_secs(12 * 3600);
/// Ao encontrar um arquivo, lê só o final dele (o histórico antigo não interessa).
const BOOTSTRAP_BYTES: u64 = 4 * 1024 * 1024;
/// Máximo lido de um arquivo por consulta.
const MAX_READ: u64 = 2 * 1024 * 1024;
/// Intervalo entre buscas por arquivos de sessão novos.
const SCAN_EVERY: Duration = Duration::from_secs(8);
/// Eventos mantidos em memória (todos os agentes).
const MAX_EVENTS: usize = 3000;
const MAX_TRACKED: usize = 60;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AgentProcess {
    pub pid: u32,
    /// Id do agente (claude, codex, …), igual ao da detecção no PATH.
    pub agent: String,
    pub name: String,
    pub cwd: Option<String>,
    /// Argumentos, sem o executável.
    pub args: Vec<String>,
    pub started: i64,
    pub cpu: f32,
    pub memory: u64,
    /// Iniciado por esta IDE (descendente do processo dela).
    pub from_ide: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionInfo {
    pub key: String,
    pub agent: String,
    pub id: String,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub file: String,
    pub started: i64,
    pub last: i64,
    pub events: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    pub seq: u64,
    pub session: String,
    pub agent: String,
    pub ts: i64,
    /// prompt | message | command | edit | write | read | search | web | task | plan | tool | error
    pub kind: String,
    pub title: String,
    pub detail: Option<String>,
    pub files: Vec<String>,
    /// Id da chamada no histórico do CLI. Numa falha (`kind = error`), é o id
    /// da ação que falhou: assim a interface marca aquela ação como falha.
    pub call: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorSnapshot {
    pub processes: Vec<AgentProcess>,
    pub sessions: Vec<AgentSessionInfo>,
    pub events: Vec<ActivityEvent>,
    pub seq: u64,
    pub cpus: usize,
    /// Onde cada CLI grava as sessões (para a interface explicar o que é lido).
    pub sources: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Claude,
    Codex,
    Kiro,
    Antigravity,
}

struct Tail {
    kind: Kind,
    offset: u64,
    partial: Vec<u8>,
    key: String,
    /// id da chamada de ferramenta -> título (para mostrar falhas).
    calls: HashMap<String, String>,
    mtime: SystemTime,
}

#[derive(Default)]
struct Monitor {
    sys: Option<System>,
    tails: HashMap<PathBuf, Tail>,
    last_scan: Option<Instant>,
    seq: u64,
    events: VecDeque<ActivityEvent>,
    sessions: HashMap<String, AgentSessionInfo>,
}

#[derive(Default)]
pub struct MonitorState(Mutex<Monitor>);

#[tauri::command(async)]
pub fn monitor_poll(state: tauri::State<'_, MonitorState>, since: u64, read_sessions: bool) -> MonitorSnapshot {
    let mut m = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let processes = m.processes();
    if read_sessions {
        m.scan_if_due();
        m.read_tails();
    } else if !m.tails.is_empty() {
        // Leitura desligada: descarta o que já foi lido.
        let seq = m.seq;
        *m = Monitor { sys: m.sys.take(), seq, ..Default::default() };
    }
    let mut sessions: Vec<_> = m.sessions.values().cloned().collect();
    sessions.sort_by(|a, b| b.last.cmp(&a.last));
    MonitorSnapshot {
        processes,
        sessions,
        events: m.events.iter().filter(|e| e.seq > since).cloned().collect(),
        seq: m.seq,
        cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        sources: roots().into_iter().map(|(_, p)| p.to_string_lossy().into_owned()).collect(),
    }
}

// ---------------------------------------------------------------- processos

/// Reconhece um CLI de agente pela linha de comando. Só olha o executável e,
/// quando ele é um runtime de JavaScript, o script: `vim claude.md` não conta.
fn classify(name: &str, cmd: &[String]) -> Option<(&'static str, &'static str)> {
    fn stem(s: &str) -> String {
        let base = s.rsplit(['/', '\\']).next().unwrap_or(s).to_ascii_lowercase();
        base.strip_suffix(".exe").or_else(|| base.strip_suffix(".cmd")).unwrap_or(&base).to_string()
    }
    fn by_stem(s: &str) -> Option<(&'static str, &'static str)> {
        Some(match s {
            "claude" => ("claude", "Claude Code"),
            "codex" => ("codex", "Codex"),
            "copilot" => ("copilot", "GitHub Copilot"),
            "opencode" => ("opencode", "OpenCode"),
            "kiro-cli" | "kiro-cli-chat" => ("kiro", "Kiro CLI"),
            "agy" | "antigravity" => ("antigravity", "Antigravity"),
            _ => return None,
        })
    }
    fn by_package(s: &str) -> Option<(&'static str, &'static str)> {
        let s = s.replace('\\', "/").to_ascii_lowercase();
        let pairs: [(&str, (&'static str, &'static str)); 4] = [
            ("@anthropic-ai/claude-code/", ("claude", "Claude Code")),
            ("@openai/codex/", ("codex", "Codex")),
            ("@github/copilot/", ("copilot", "GitHub Copilot")),
            ("/opencode-ai/", ("opencode", "OpenCode")),
        ];
        pairs.into_iter().find(|(p, _)| s.contains(p)).map(|(_, v)| v)
    }
    let first = cmd.first().map(|s| s.as_str()).unwrap_or(name);
    let exe = stem(first);
    if let Some(hit) = by_stem(&exe).or_else(|| by_stem(&stem(name))) {
        return Some(hit);
    }
    if matches!(exe.as_str(), "node" | "bun" | "deno") || matches!(stem(name).as_str(), "node" | "bun" | "deno") {
        let script = cmd.iter().skip(1).find(|a| !a.starts_with('-'))?;
        return by_package(script).or_else(|| by_stem(&stem(script)));
    }
    None
}

impl Monitor {
    fn processes(&mut self) -> Vec<AgentProcess> {
        let sys = match &mut self.sys {
            Some(s) => s,
            None => match System::new() {
                Ok(s) => self.sys.insert(s),
                Err(_) => return Vec::new(),
            },
        };
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::OnlyIfNotSet)
                .without_tasks(),
        );
        let procs = sys.processes();
        let me = Pid::from_u32(std::process::id());
        let mut found: HashMap<Pid, (&'static str, &'static str)> = HashMap::new();
        for (pid, p) in procs {
            if *pid == me {
                continue;
            }
            let cmd: Vec<String> = p.cmd().iter().map(|s| s.to_string_lossy().into_owned()).collect();
            // A ponte MCP da própria IDE não é um agente.
            if cmd.iter().any(|a| a == "mcp-bridge") {
                continue;
            }
            if let Some(hit) = classify(&p.name().to_string_lossy(), &cmd) {
                found.insert(*pid, hit);
            }
        }
        let ancestors = |pid: Pid| {
            let mut out = Vec::new();
            let mut cur = procs.get(&pid).and_then(|p| p.parent());
            let mut guard = 0;
            while let Some(p) = cur {
                if guard > 64 {
                    break;
                }
                guard += 1;
                out.push(p);
                cur = procs.get(&p).and_then(|x| x.parent());
            }
            out
        };
        let mut list = Vec::new();
        for (pid, (agent, name)) in &found {
            let up = ancestors(*pid);
            // Wrappers (npm → binário nativo): mostra só o processo de cima.
            if up.iter().any(|a| found.get(a).is_some_and(|(x, _)| x == agent)) {
                continue;
            }
            let p = &procs[pid];
            // CPU e memória somam os processos filhos do mesmo agente.
            let (mut cpu, mut memory) = (p.cpu_usage(), p.memory());
            for (cpid, (cagent, _)) in &found {
                if cpid != pid && cagent == agent && ancestors(*cpid).contains(pid) {
                    cpu += procs[cpid].cpu_usage();
                    memory += procs[cpid].memory();
                }
            }
            let cmd: Vec<String> = p.cmd().iter().map(|s| s.to_string_lossy().into_owned()).collect();
            let skip = if cmd.first().is_some_and(|c| {
                let c = c.to_ascii_lowercase();
                c.ends_with("node") || c.ends_with("node.exe") || c.ends_with("bun") || c.ends_with("bun.exe")
            }) {
                2
            } else {
                1
            };
            list.push(AgentProcess {
                pid: pid.as_u32(),
                agent: agent.to_string(),
                name: name.to_string(),
                cwd: p.cwd().map(|c| c.to_string_lossy().into_owned()).filter(|c| !c.is_empty()),
                args: cmd.into_iter().skip(skip).take(24).map(|a| clip(&a, 200)).collect(),
                started: p.start_time() as i64 * 1000,
                cpu,
                memory,
                from_ide: up.contains(&me),
            });
        }
        list.sort_by(|a, b| b.started.cmp(&a.started));
        list
    }
}

// ---------------------------------------------------------------- sessões

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

fn roots() -> Vec<(Kind, PathBuf)> {
    let mut out = Vec::new();
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| home().map(|h| h.join(".claude")));
    if let Some(c) = claude {
        out.push((Kind::Claude, c.join("projects")));
    }
    let codex = std::env::var_os("CODEX_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".codex")));
    if let Some(c) = codex {
        out.push((Kind::Codex, c.join("sessions")));
    }
    let kiro = std::env::var_os("KIRO_CLI_SESSIONS_DIR").map(PathBuf::from).or_else(|| {
        std::env::var_os("KIRO_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".kiro"))).map(|k| k.join("sessions").join("cli"))
    });
    if let Some(k) = kiro {
        out.push((Kind::Kiro, k));
    }
    let agy = std::env::var_os("ANTIGRAVITY_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".gemini").join("antigravity-cli")));
    if let Some(a) = agy {
        out.push((Kind::Antigravity, a.join("brain")));
    }
    out
}

fn recent_file(path: &Path) -> Option<SystemTime> {
    let md = fs::metadata(path).ok()?;
    let mtime = md.modified().ok()?;
    (md.is_file() && SystemTime::now().duration_since(mtime).unwrap_or_default() < RECENT).then_some(mtime)
}

fn is_jsonl(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "jsonl")
}

/// Arquivos de sessão modificados recentemente, do mais novo para o mais antigo.
fn discover(kind: Kind, root: &Path) -> Vec<(PathBuf, SystemTime)> {
    let mut out = Vec::new();
    match kind {
        // projects/<pasta codificada>/<sessão>.jsonl
        Kind::Claude => {
            for dir in fs::read_dir(root).into_iter().flatten().flatten() {
                let dir = dir.path();
                // Pastas de projeto sem sessão nova há 30 dias nem são listadas.
                let Ok(md) = fs::metadata(&dir) else { continue };
                if !md.is_dir() || md.modified().is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() > RECENT * 60) {
                    continue;
                }
                for f in fs::read_dir(&dir).into_iter().flatten().flatten() {
                    let f = f.path();
                    if is_jsonl(&f) {
                        if let Some(t) = recent_file(&f) {
                            out.push((f, t));
                        }
                    }
                }
            }
        }
        // sessions/AAAA/MM/DD/rollout-….jsonl: só os três dias mais recentes.
        Kind::Codex => {
            let sorted = |p: &Path| {
                let mut v: Vec<PathBuf> = fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
                v.sort();
                v.reverse();
                v
            };
            let mut days = Vec::new();
            'outer: for y in sorted(root) {
                for mo in sorted(&y) {
                    for d in sorted(&mo) {
                        days.push(d);
                        if days.len() >= 3 {
                            break 'outer;
                        }
                    }
                }
            }
            for d in days {
                for f in fs::read_dir(&d).into_iter().flatten().flatten() {
                    let f = f.path();
                    if is_jsonl(&f) {
                        if let Some(t) = recent_file(&f) {
                            out.push((f, t));
                        }
                    }
                }
            }
        }
        // sessions/cli/<id>.jsonl, com pasta e título em <id>.json.
        Kind::Kiro => {
            for f in fs::read_dir(root).into_iter().flatten().flatten() {
                let f = f.path();
                if is_jsonl(&f) {
                    if let Some(t) = recent_file(&f) {
                        out.push((f, t));
                    }
                }
            }
        }
        // brain/<conversa>/.system_generated/logs/transcript_full.jsonl
        Kind::Antigravity => {
            for dir in fs::read_dir(root).into_iter().flatten().flatten() {
                let logs = dir.path().join(".system_generated").join("logs");
                // O compacto corta saídas longas: só na falta do completo.
                let file = ["transcript_full.jsonl", "transcript.jsonl"].iter().map(|n| logs.join(n)).find(|p| p.is_file());
                if let Some(f) = file {
                    if let Some(t) = recent_file(&f) {
                        out.push((f, t));
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

impl Monitor {
    fn scan_if_due(&mut self) {
        if self.last_scan.is_some_and(|t| t.elapsed() < SCAN_EVERY) {
            return;
        }
        self.last_scan = Some(Instant::now());
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for (kind, root) in roots() {
            for (path, mtime) in discover(kind, &root) {
                seen.insert(path.clone());
                found.push((kind, path, mtime));
            }
        }
        found.sort_by(|a, b| b.2.cmp(&a.2));
        // Para de acompanhar o que ficou antigo ou sumiu.
        let stale: Vec<PathBuf> = self.tails.keys().filter(|p| !seen.contains(*p)).cloned().collect();
        for p in stale {
            if let Some(t) = self.tails.remove(&p) {
                self.sessions.remove(&t.key);
            }
        }
        for (kind, path, mtime) in found.into_iter().take(MAX_TRACKED) {
            if self.tails.contains_key(&path) {
                continue;
            }
            let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let id = session_id(kind, &path);
            let key = format!("{}:{}", agent_id(kind), id);
            self.sessions.insert(
                key.clone(),
                AgentSessionInfo {
                    key: key.clone(),
                    agent: agent_id(kind).into(),
                    id,
                    cwd: None,
                    title: None,
                    file: path.to_string_lossy().into_owned(),
                    started: to_ms(mtime),
                    last: to_ms(mtime),
                    events: 0,
                },
            );
            let offset = len.saturating_sub(BOOTSTRAP_BYTES);
            let mut tail = Tail { kind, offset, partial: Vec::new(), key, calls: HashMap::new(), mtime: UNIX_EPOCH };
            // Começou no meio do arquivo: a primeira linha está cortada.
            tail.partial = if offset > 0 { b"\0skip".to_vec() } else { Vec::new() };
            // O Codex grava a pasta e o início na primeira linha.
            if kind == Kind::Codex && offset > 0 {
                if let Some(first) = first_line(&path) {
                    let mut ctx = Ctx::new(&mut self.sessions, &mut tail.calls, &tail.key);
                    parse_codex(&first, &mut ctx);
                }
            }
            self.tails.insert(path, tail);
        }
        self.fill_metadata();
    }

    /// Kiro e Antigravity guardam pasta e título fora do histórico.
    fn fill_metadata(&mut self) {
        for (path, tail) in &self.tails {
            let Some(sess) = self.sessions.get_mut(&tail.key) else { continue };
            match tail.kind {
                Kind::Kiro => kiro_metadata(path, sess),
                Kind::Antigravity if sess.cwd.is_none() => {
                    // …/antigravity-cli/brain/<id>/.system_generated/logs/<arquivo>
                    if let Some(home) = path.ancestors().nth(5) {
                        sess.cwd = antigravity_workspace(&home.join("history.jsonl"), &sess.id, sess.title.as_deref());
                    }
                }
                _ => {}
            }
        }
    }

    fn read_tails(&mut self) {
        let paths: Vec<PathBuf> = self.tails.keys().cloned().collect();
        for path in paths {
            let Ok(md) = fs::metadata(&path) else { continue };
            let mtime = md.modified().unwrap_or(UNIX_EPOCH);
            let tail = self.tails.get_mut(&path).unwrap();
            if md.len() == tail.offset && mtime == tail.mtime {
                continue;
            }
            tail.mtime = mtime;
            if md.len() < tail.offset {
                tail.offset = 0;
                tail.partial.clear();
            }
            let Ok(mut f) = File::open(&path) else { continue };
            if f.seek(SeekFrom::Start(tail.offset)).is_err() {
                continue;
            }
            let mut buf = Vec::new();
            let n = f.take(MAX_READ).read_to_end(&mut buf).unwrap_or(0);
            tail.offset += n as u64;
            let mut data = std::mem::take(&mut tail.partial);
            let skip_first = data == b"\0skip";
            if skip_first {
                data.clear();
            }
            data.extend_from_slice(&buf);
            let mut lines: Vec<&[u8]> = data.split(|b| *b == b'\n').collect();
            let rest = lines.pop().unwrap_or_default().to_vec();
            if skip_first && !lines.is_empty() {
                lines.remove(0);
            }
            let (kind, key) = (tail.kind, tail.key.clone());
            let mut calls = std::mem::take(&mut tail.calls);
            let mut out = Vec::new();
            {
                let mut ctx = Ctx::new(&mut self.sessions, &mut calls, &key);
                for line in lines {
                    let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
                    match kind {
                        Kind::Claude => parse_claude(&v, &mut ctx),
                        Kind::Codex => parse_codex(&v, &mut ctx),
                        Kind::Kiro => parse_kiro(&v, &mut ctx),
                        Kind::Antigravity => parse_antigravity(&v, &mut ctx),
                    }
                }
                out.append(&mut ctx.out);
            }
            let tail = self.tails.get_mut(&path).unwrap();
            tail.partial = if skip_first && rest.is_empty() && n == 0 { b"\0skip".to_vec() } else { rest };
            if tail.partial.len() > 4 * 1024 * 1024 {
                tail.partial.clear();
            }
            if calls.len() > 500 {
                calls.clear();
            }
            tail.calls = calls;
            for mut e in out {
                self.seq += 1;
                e.seq = self.seq;
                if let Some(s) = self.sessions.get_mut(&e.session) {
                    s.events += 1;
                    s.last = s.last.max(e.ts);
                    if s.title.is_none() && e.kind == "prompt" {
                        s.title = Some(clip(&e.title, 90));
                    }
                }
                self.events.push_back(e);
                if self.events.len() > MAX_EVENTS {
                    self.events.pop_front();
                }
            }
        }
    }
}

fn first_line(path: &Path) -> Option<Value> {
    let mut f = File::open(path).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let n = f.read(&mut buf).ok()?;
    let line = buf[..n].split(|b| *b == b'\n').next()?;
    serde_json::from_slice(line).ok()
}

fn agent_id(k: Kind) -> &'static str {
    match k {
        Kind::Claude => "claude",
        Kind::Codex => "codex",
        Kind::Kiro => "kiro",
        Kind::Antigravity => "antigravity",
    }
}

fn session_id(kind: Kind, path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match kind {
        Kind::Claude | Kind::Kiro => stem,
        // O arquivo sempre se chama transcript*: o id é o nome da pasta.
        Kind::Antigravity => path.ancestors().nth(3).and_then(Path::file_name).map(|s| s.to_string_lossy().into_owned()).unwrap_or(stem),
        // rollout-2025-01-01T10-00-00-<uuid>: o uuid são os últimos 36 caracteres.
        Kind::Codex => stem.get(stem.len().saturating_sub(36)..).unwrap_or(&stem).to_string(),
    }
}

struct Ctx<'a> {
    sessions: &'a mut HashMap<String, AgentSessionInfo>,
    calls: &'a mut HashMap<String, String>,
    key: &'a str,
    out: Vec<ActivityEvent>,
}

impl<'a> Ctx<'a> {
    fn new(sessions: &'a mut HashMap<String, AgentSessionInfo>, calls: &'a mut HashMap<String, String>, key: &'a str) -> Self {
        Ctx { sessions, calls, key, out: Vec::new() }
    }
    fn session(&mut self) -> Option<&mut AgentSessionInfo> {
        self.sessions.get_mut(self.key)
    }
    fn cwd(&self) -> Option<String> {
        self.sessions.get(self.key).and_then(|s| s.cwd.clone())
    }
    fn push(&mut self, ts: i64, kind: &str, title: String, detail: Option<String>, files: Vec<String>) {
        let agent = self.sessions.get(self.key).map(|s| s.agent.clone()).unwrap_or_default();
        self.out.push(ActivityEvent {
            seq: 0,
            session: self.key.to_string(),
            agent,
            ts,
            kind: kind.into(),
            title: clip(&title, 240),
            detail: detail.map(|d| clip(&d, 1200)).filter(|d| !d.is_empty()),
            files,
            call: None,
        });
    }
    /// Liga o último evento à chamada `id` do histórico.
    fn tag_call(&mut self, id: Option<&str>) {
        if let (Some(e), Some(id)) = (self.out.last_mut(), id) {
            e.call = Some(id.to_string());
        }
    }
    /// Caminho absoluto (relativos são resolvidos na pasta da sessão).
    fn abs(&self, p: &str) -> String {
        if Path::new(p).is_absolute() || p.starts_with('/') {
            return p.to_string();
        }
        match self.cwd() {
            Some(c) => Path::new(&c).join(p).to_string_lossy().into_owned(),
            None => p.to_string(),
        }
    }
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(|x| x.as_str())
}

/// Texto do usuário que é dele mesmo (e não uma marcação interna do CLI).
fn human_text(t: &str) -> Option<String> {
    let t = t.trim();
    if t.is_empty() || t.starts_with('<') || t.starts_with("Caveat:") || t.starts_with("[Request interrupted") {
        return None;
    }
    Some(t.to_string())
}

// Claude Code: uma linha por mensagem; ações são blocos `tool_use`.
fn parse_claude(v: &Value, ctx: &mut Ctx) {
    let ts = v.get("timestamp").and_then(|t| t.as_str()).and_then(parse_ts).unwrap_or_else(now_ms);
    if let Some(cwd) = s(v, "cwd") {
        if let Some(sess) = ctx.session() {
            if sess.cwd.is_none() {
                sess.cwd = Some(cwd.to_string());
            }
        }
    }
    match s(v, "type") {
        Some("ai-title") | Some("summary") => {
            let t = s(v, "aiTitle").or_else(|| s(v, "summary"));
            if let (Some(t), Some(sess)) = (t, ctx.session()) {
                sess.title = Some(clip(t, 90));
            }
            return;
        }
        Some("user") | Some("assistant") => {}
        _ => return,
    }
    // Subagentes e linhas internas.
    if v.get("isSidechain").and_then(|x| x.as_bool()) == Some(true) || v.get("isMeta").and_then(|x| x.as_bool()) == Some(true) {
        return;
    }
    let Some(msg) = v.get("message") else { return };
    let role = s(v, "type").unwrap_or("");
    let content = msg.get("content");
    if let Some(text) = content.and_then(|c| c.as_str()) {
        if role == "user" {
            if let Some(t) = human_text(text) {
                ctx.push(ts, "prompt", t, None, vec![]);
            }
        }
        return;
    }
    for item in content.and_then(|c| c.as_array()).into_iter().flatten() {
        match s(item, "type") {
            Some("text") => {
                let Some(text) = s(item, "text") else { continue };
                if role == "user" {
                    if let Some(t) = human_text(text) {
                        ctx.push(ts, "prompt", t, None, vec![]);
                    }
                } else if !text.trim().is_empty() {
                    ctx.push(ts, "message", text.trim().to_string(), None, vec![]);
                }
            }
            Some("tool_use") => {
                let name = s(item, "name").unwrap_or("ferramenta");
                let input = item.get("input").cloned().unwrap_or(Value::Null);
                let (kind, title, detail, files) = claude_tool(name, &input, ctx);
                if let Some(id) = s(item, "id") {
                    ctx.calls.insert(id.to_string(), title.clone());
                }
                ctx.push(ts, kind, title, detail, files);
                ctx.tag_call(s(item, "id"));
            }
            Some("tool_result") if item.get("is_error").and_then(|x| x.as_bool()) == Some(true) => {
                let what = s(item, "tool_use_id").and_then(|id| ctx.calls.get(id).cloned()).unwrap_or_else(|| "ação".into());
                let detail = match item.get("content") {
                    Some(Value::String(t)) => Some(t.clone()),
                    Some(Value::Array(a)) => Some(a.iter().filter_map(|x| s(x, "text")).collect::<Vec<_>>().join("\n")),
                    _ => None,
                };
                ctx.push(ts, "error", format!("Falhou: {what}"), detail, vec![]);
                ctx.tag_call(s(item, "tool_use_id"));
            }
            _ => {}
        }
    }
}

fn claude_tool(name: &str, input: &Value, ctx: &Ctx) -> (&'static str, String, Option<String>, Vec<String>) {
    let file = s(input, "file_path").or_else(|| s(input, "notebook_path")).map(|p| ctx.abs(p));
    let files = file.clone().into_iter().collect::<Vec<_>>();
    let short = |p: &Option<String>| p.as_deref().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()).unwrap_or_default();
    match name {
        "Bash" | "PowerShell" => {
            let cmd = s(input, "command").unwrap_or("").to_string();
            (
                "command",
                s(input, "description").map(String::from).unwrap_or_else(|| first_line_of(&cmd)),
                Some(cmd),
                vec![],
            )
        }
        "Edit" | "MultiEdit" | "NotebookEdit" => ("edit", format!("Editou {}", short(&file)), None, files),
        "Write" => ("write", format!("Gravou {}", short(&file)), None, files),
        "Read" => ("read", format!("Leu {}", short(&file)), None, files),
        "Glob" | "Grep" | "LS" | "ToolSearch" => {
            let q = s(input, "pattern").or_else(|| s(input, "query")).or_else(|| s(input, "path")).unwrap_or("");
            ("search", format!("{name}: {q}"), s(input, "path").map(String::from), vec![])
        }
        "WebFetch" | "WebSearch" => {
            let q = s(input, "url").or_else(|| s(input, "query")).unwrap_or("");
            ("web", format!("{}: {q}", if name == "WebFetch" { "Abriu" } else { "Pesquisou" }), None, vec![])
        }
        "Task" | "Agent" => {
            let who = s(input, "subagent_type").unwrap_or("subagente");
            ("task", format!("Delegou a {who}: {}", s(input, "description").unwrap_or("")), s(input, "prompt").map(String::from), vec![])
        }
        "TodoWrite" => {
            let todos = input.get("todos").and_then(|t| t.as_array()).cloned().unwrap_or_default();
            let lines: Vec<String> = todos
                .iter()
                .map(|t| {
                    let mark = match s(t, "status") {
                        Some("completed") => "✓",
                        Some("in_progress") => "▸",
                        _ => "·",
                    };
                    format!("{mark} {}", s(t, "content").unwrap_or(""))
                })
                .collect();
            ("plan", format!("Atualizou o plano ({} itens)", lines.len()), Some(lines.join("\n")), vec![])
        }
        // Lista de tarefas das versões novas (substitui o TodoWrite).
        "TaskCreate" => ("plan", format!("Nova tarefa: {}", s(input, "subject").unwrap_or("")), s(input, "description").map(String::from), vec![]),
        "TaskUpdate" => {
            let id = s(input, "taskId").unwrap_or("?");
            let what = match s(input, "status") {
                Some("completed") => "concluída",
                Some("in_progress") => "em andamento",
                Some("deleted") => "removida",
                _ => "atualizada",
            };
            let subject = s(input, "subject").map(|t| format!(": {t}")).unwrap_or_default();
            ("plan", format!("Tarefa #{id} {what}{subject}"), None, vec![])
        }
        other => {
            let label = other.strip_prefix("mcp__").map(|m| m.replace("__", " · ")).unwrap_or_else(|| other.to_string());
            ("tool", label, None, vec![])
        }
    }
}

// Codex: `{"type": "session_meta" | "response_item" | "event_msg" | "turn_context", "payload": …}`.
// Arquivos antigos não têm o envelope: a própria linha é o item.
fn parse_codex(v: &Value, ctx: &mut Ctx) {
    let ts = s(v, "timestamp").and_then(parse_ts).unwrap_or_else(now_ms);
    let (ty, p) = match v.get("payload") {
        Some(p) => (s(v, "type").unwrap_or(""), p),
        None => ("response_item", v),
    };
    match ty {
        "session_meta" | "turn_context" => {
            if let (Some(cwd), Some(sess)) = (s(p, "cwd").map(String::from), ctx.session()) {
                sess.cwd = Some(cwd);
            }
            if let (Some(t), Some(sess)) = (s(p, "timestamp").and_then(parse_ts), ctx.session()) {
                sess.started = t;
            }
        }
        "event_msg" => match s(p, "type") {
            Some("user_message") => {
                if let Some(t) = s(p, "message").and_then(human_text) {
                    ctx.push(ts, "prompt", t, None, vec![]);
                }
            }
            Some("agent_message") => {
                if let Some(t) = s(p, "message").filter(|t| !t.trim().is_empty()) {
                    ctx.push(ts, "message", t.trim().to_string(), None, vec![]);
                }
            }
            _ => {}
        },
        "response_item" => match s(p, "type") {
            Some("function_call") => {
                let name = s(p, "name").unwrap_or("ferramenta");
                let args: Value = s(p, "arguments").and_then(|a| serde_json::from_str(a).ok()).unwrap_or(Value::Null);
                let (kind, title, detail, files) = codex_call(name, &args, ctx);
                if let Some(id) = s(p, "call_id") {
                    ctx.calls.insert(id.to_string(), title.clone());
                }
                ctx.push(ts, kind, title, detail, files);
                ctx.tag_call(s(p, "call_id"));
            }
            Some("local_shell_call") => {
                let cmd = p.get("action").and_then(|a| a.get("command")).map(command_text).unwrap_or_default();
                ctx.push(ts, "command", first_line_of(&cmd), Some(cmd), vec![]);
                ctx.tag_call(s(p, "call_id"));
            }
            Some("custom_tool_call") => {
                let name = s(p, "name").unwrap_or("ferramenta");
                let input = s(p, "input").unwrap_or("");
                let (kind, title, detail, files) = if name == "apply_patch" {
                    patch_event(input, ctx)
                } else {
                    ("tool", name.to_string(), Some(input.to_string()), vec![])
                };
                if let Some(id) = s(p, "call_id") {
                    ctx.calls.insert(id.to_string(), title.clone());
                }
                ctx.push(ts, kind, title, detail, files);
                ctx.tag_call(s(p, "call_id"));
            }
            Some("function_call_output") | Some("custom_tool_call_output") => {
                // A saída vem como texto ou como JSON com metadata.exit_code.
                let out = p.get("output").map(|o| o.as_str().map(String::from).unwrap_or_else(|| o.to_string())).unwrap_or_default();
                let parsed: Option<Value> = serde_json::from_str(&out).ok();
                let code = parsed
                    .as_ref()
                    .and_then(|j| j.get("metadata").and_then(|m| m.get("exit_code")).and_then(|c| c.as_i64()))
                    .or_else(|| out.lines().find_map(|l| l.strip_prefix("Exit code: ").and_then(|c| c.trim().parse().ok())));
                if code.is_some_and(|c| c != 0) {
                    let what = s(p, "call_id").and_then(|id| ctx.calls.get(id).cloned()).unwrap_or_else(|| "comando".into());
                    let text = parsed.as_ref().and_then(|j| s(j, "output").map(String::from)).unwrap_or(out);
                    ctx.push(ts, "error", format!("Falhou ({}): {what}", code.unwrap_or(1)), Some(text), vec![]);
                    ctx.tag_call(s(p, "call_id"));
                }
            }
            _ => {}
        },
        _ => {}
    }
}

fn command_text(c: &Value) -> String {
    match c {
        Value::String(s) => s.clone(),
        Value::Array(a) => {
            let parts: Vec<String> = a.iter().filter_map(|x| x.as_str().map(String::from)).collect();
            // ["bash", "-lc", "npm test"] → "npm test"
            if parts.len() == 3 && (parts[1] == "-lc" || parts[1] == "-c" || parts[1].eq_ignore_ascii_case("-Command")) {
                parts[2].clone()
            } else {
                parts.join(" ")
            }
        }
        _ => String::new(),
    }
}

fn codex_call(name: &str, args: &Value, ctx: &Ctx) -> (&'static str, String, Option<String>, Vec<String>) {
    match name {
        "shell" | "shell_command" | "exec_command" | "container.exec" | "local_shell" => {
            let cmd = args.get("command").or_else(|| args.get("cmd")).map(command_text).unwrap_or_default();
            if let Some(patch) = cmd.strip_prefix("apply_patch").map(str::trim_start) {
                return patch_event(patch.trim_matches(|c| c == '\'' || c == '"'), ctx);
            }
            ("command", first_line_of(&cmd), Some(cmd), vec![])
        }
        "apply_patch" => patch_event(s(args, "input").unwrap_or(""), ctx),
        "update_plan" => {
            let steps = args.get("plan").and_then(|p| p.as_array()).cloned().unwrap_or_default();
            let lines: Vec<String> = steps
                .iter()
                .map(|t| {
                    let mark = match s(t, "status") {
                        Some("completed") => "✓",
                        Some("in_progress") => "▸",
                        _ => "·",
                    };
                    format!("{mark} {}", s(t, "step").unwrap_or(""))
                })
                .collect();
            ("plan", format!("Atualizou o plano ({} itens)", lines.len()), Some(lines.join("\n")), vec![])
        }
        "web_search" => ("web", format!("Pesquisou: {}", s(args, "query").unwrap_or("")), None, vec![]),
        other => {
            let label = other.replace("__", " · ");
            ("tool", label, None, vec![])
        }
    }
}

/// `*** Update File: x` / `*** Add File: x` / `*** Delete File: x`.
fn patch_event(patch: &str, ctx: &Ctx) -> (&'static str, String, Option<String>, Vec<String>) {
    let mut files = Vec::new();
    let mut added = false;
    for line in patch.lines() {
        let line = line.trim();
        for (prefix, add) in [("*** Update File: ", false), ("*** Add File: ", true), ("*** Delete File: ", false), ("*** Move to: ", false)] {
            if let Some(p) = line.strip_prefix(prefix) {
                files.push(ctx.abs(p.trim()));
                added |= add;
            }
        }
    }
    files.dedup();
    let names: Vec<&str> = files.iter().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p)).collect();
    let title = match names.len() {
        0 => "Aplicou um patch".to_string(),
        1 => format!("{} {}", if added { "Criou" } else { "Editou" }, names[0]),
        n => format!("Editou {n} arquivos: {}", names.join(", ")),
    };
    ("edit", title, None, files)
}

// ---------------------------------------------------------------- Kiro CLI
//
// Formato sem documentação oficial, deduzido de leitores de terceiros; os
// campos com mais de uma variação conhecida são aceitos nas duas.

fn kiro_metadata(transcript: &Path, sess: &mut AgentSessionInfo) {
    let file = transcript.with_extension("json");
    if sess.cwd.is_some() && sess.title.is_some() || fs::metadata(&file).map_or(true, |m| m.len() > MAX_READ) {
        return;
    }
    let Some(v) = fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
    if sess.cwd.is_none() {
        sess.cwd = s(&v, "cwd").map(String::from);
    }
    if let Some(t) = s(&v, "title").filter(|t| !t.trim().is_empty()) {
        sess.title = Some(clip(t, 90));
    }
}

/// Primeiro campo de texto presente entre `keys`.
fn any<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| s(v, k))
}

fn parse_kiro(v: &Value, ctx: &mut Ctx) {
    let Some(data) = v.get("data") else { return };
    // O horário é opcional (segundos); sem ele, vale o último conhecido.
    let ts = match data.get("meta").and_then(|m| m.get("timestamp")).and_then(Value::as_i64) {
        Some(secs) => {
            if let Some(sess) = ctx.session() {
                sess.last = sess.last.max(secs * 1000);
            }
            secs * 1000
        }
        None => ctx.session().map_or_else(now_ms, |x| x.last),
    };
    let blocks = data.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
    let text = || blocks.iter().filter(|b| self::s(b, "kind") == Some("text")).filter_map(|b| self::s(b, "data")).collect::<Vec<_>>().join("\n");
    match s(v, "kind") {
        Some("Prompt") => {
            if let Some(t) = human_text(&text()) {
                ctx.push(ts, "prompt", t, None, vec![]);
            }
        }
        Some("AssistantMessage") => {
            let said = text();
            if !said.trim().is_empty() {
                ctx.push(ts, "message", said.trim().to_string(), None, vec![]);
            }
            for block in blocks.iter().filter(|b| s(b, "kind") == Some("toolUse")) {
                let Some(call) = block.get("data") else { continue };
                let input = call.get("input").cloned().unwrap_or(Value::Null);
                let (kind, title, detail, files) = kiro_tool(s(call, "name").unwrap_or("ferramenta"), &input, ctx);
                let id = s(call, "toolUseId");
                if let Some(id) = id {
                    ctx.calls.insert(id.to_string(), title.clone());
                }
                ctx.push(ts, kind, title, detail, files);
                ctx.tag_call(id);
            }
        }
        Some("ToolResults") => {
            // Variação 1: blocos `toolResult` com `status`. Variação 2: mapa `results`.
            let mut failed: Vec<(String, Option<String>)> = blocks
                .iter()
                .filter_map(|b| b.get("data"))
                .filter(|d| s(d, "status") == Some("error"))
                .filter_map(|d| {
                    let detail = d.get("content").and_then(Value::as_array).map(|c| c.iter().filter_map(|x| s(x, "data")).collect::<Vec<_>>().join("\n"));
                    Some((s(d, "toolUseId")?.to_string(), detail))
                })
                .collect();
            for (id, r) in data.get("results").and_then(Value::as_object).into_iter().flatten() {
                if let Some(e) = r.get("result").and_then(|x| x.get("Error")) {
                    failed.push((id.clone(), Some(e.to_string())));
                }
            }
            for (id, detail) in failed {
                let what = ctx.calls.get(&id).cloned().unwrap_or_else(|| "ação".into());
                ctx.push(ts, "error", format!("Falhou: {what}"), detail, vec![]);
                ctx.tag_call(Some(&id));
            }
        }
        _ => {}
    }
}

fn kiro_tool(name: &str, input: &Value, ctx: &Ctx) -> (&'static str, String, Option<String>, Vec<String>) {
    // `read` traz os caminhos em `operations` ou direto em `path`.
    let mut paths: Vec<String> = input
        .get("operations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|o| s(o, "path"))
        .map(|p| ctx.abs(p))
        .collect();
    paths.extend(any(input, &["path", "file_path"]).map(|p| ctx.abs(p)));
    let names = paths.iter().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p)).collect::<Vec<_>>().join(", ");
    let purpose = s(input, "__tool_use_purpose");
    match name {
        "shell" | "execute_bash" | "execute_cmd" => {
            let cmd = s(input, "command").unwrap_or("").to_string();
            ("command", purpose.map(String::from).unwrap_or_else(|| first_line_of(&cmd)), Some(cmd), vec![])
        }
        "read" | "fs_read" => ("read", format!("Leu {names}"), None, paths),
        "write" | "fs_write" if s(input, "command") == Some("create") => ("write", format!("Gravou {names}"), None, paths),
        "write" | "fs_write" | "str_replace" | "fs_append" => ("edit", format!("Editou {names}"), None, paths),
        "delete_file" => ("edit", format!("Excluiu {names}"), None, paths),
        "grep" | "glob" | "code" => ("search", format!("{name}: {}", any(input, &["pattern", "query", "operation"]).unwrap_or("")), None, vec![]),
        "web_search" | "web_fetch" => ("web", format!("{}: {}", name, any(input, &["query", "url"]).unwrap_or("")), None, vec![]),
        "subagent" | "use_subagent" => ("task", format!("Delegou: {}", any(input, &["task", "prompt", "agent"]).or(purpose).unwrap_or("subagente")), None, vec![]),
        "todo_list" => ("plan", format!("Lista de tarefas: {}", purpose.or_else(|| s(input, "command")).unwrap_or("atualizada")), Some(input.to_string()), vec![]),
        other => ("tool", other.to_string(), None, vec![]),
    }
}

// ---------------------------------------------------------------- Antigravity CLI
//
// Também deduzido de terceiros. Uma linha por passo; as chamadas não têm id e
// os resultados (`GENERIC`) vêm na mesma ordem delas.

/// Os valores dos argumentos costumam vir como JSON dentro de texto.
fn agy_arg(args: &Value, keys: &[&str]) -> Option<String> {
    let raw = any(args, keys)?;
    Some(serde_json::from_str::<String>(raw).unwrap_or_else(|_| raw.to_string()))
}

/// Pasta da conversa, registrada em `history.jsonl` (por id ou, na primeira
/// mensagem, ainda sem id, pelo próprio texto).
fn antigravity_workspace(history: &Path, id: &str, first_prompt: Option<&str>) -> Option<String> {
    let mut f = File::open(history).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(MAX_READ))).ok()?;
    let mut buf = Vec::new();
    f.take(MAX_READ).read_to_end(&mut buf).ok()?;
    let entries: Vec<Value> = buf.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).collect();
    let by_id = entries.iter().rev().find(|e| s(e, "conversationId") == Some(id));
    let by_text = || {
        let first = first_prompt?;
        entries.iter().rev().find(|e| s(e, "conversationId").is_none() && s(e, "display").is_some_and(|d| clip(d.trim(), 90) == first))
    };
    by_id.or_else(by_text).and_then(|e| s(e, "workspace")).map(String::from)
}

fn parse_antigravity(v: &Value, ctx: &mut Ctx) {
    let ts = s(v, "created_at").and_then(parse_ts).unwrap_or_else(now_ms);
    let content = s(v, "content").unwrap_or("");
    let error = s(v, "status") == Some("ERROR");
    match s(v, "type") {
        Some("USER_INPUT") => {
            // Interrupção: as chamadas sem resultado ficam para trás.
            ctx.calls.clear();
            let inner = content.split_once("<USER_REQUEST>").and_then(|(_, r)| r.split_once("</USER_REQUEST>")).map_or(content, |(t, _)| t);
            if let Some(t) = human_text(inner) {
                ctx.push(ts, "prompt", t, None, vec![]);
            }
        }
        Some("PLANNER_RESPONSE") => {
            ctx.calls.clear();
            if !content.trim().is_empty() {
                ctx.push(ts, "message", content.trim().to_string(), None, vec![]);
            }
            let step = v.get("step_index").and_then(Value::as_u64).unwrap_or(0);
            for (i, call) in v.get("tool_calls").and_then(Value::as_array).into_iter().flatten().enumerate() {
                let args = call.get("args").cloned().unwrap_or(Value::Null);
                let (kind, title, detail, files) = agy_tool(s(call, "name").unwrap_or("ferramenta"), &args, ctx);
                // Id inventado, de largura fixa: a ordem do texto é a das chamadas.
                let id = format!("{step:010}-{i:03}");
                ctx.calls.insert(id.clone(), title.clone());
                ctx.push(ts, kind, title, detail, files);
                ctx.tag_call(Some(&id));
            }
        }
        Some("GENERIC") if s(v, "status") != Some("RUNNING") => {
            let Some(id) = ctx.calls.keys().min().cloned() else { return };
            let what = ctx.calls.remove(&id).unwrap_or_default();
            if error {
                let detail = any(v, &["error", "content"]).map(String::from);
                ctx.push(ts, "error", format!("Falhou: {what}"), detail, vec![]);
                ctx.tag_call(Some(&id));
            }
        }
        Some("ERROR_MESSAGE") => {
            ctx.calls.clear();
            let detail = any(v, &["error", "content"]).unwrap_or("erro");
            ctx.push(ts, "error", first_line_of(detail), Some(detail.to_string()), vec![]);
        }
        _ => {}
    }
}

fn agy_tool(name: &str, args: &Value, ctx: &Ctx) -> (&'static str, String, Option<String>, Vec<String>) {
    let files: Vec<String> = agy_arg(args, &["Path", "AbsolutePath", "TargetFile"]).map(|p| ctx.abs(&p)).into_iter().collect();
    let file = files.first().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()).unwrap_or_default();
    match name {
        "run_command" => {
            let cmd = agy_arg(args, &["CommandLine"]).unwrap_or_default();
            ("command", agy_arg(args, &["toolSummary"]).unwrap_or_else(|| first_line_of(&cmd)), Some(cmd), vec![])
        }
        "read_file" | "view_file" => ("read", format!("Leu {file}"), None, files),
        "write_file" | "write_to_file" => ("write", format!("Gravou {file}"), None, files),
        "edit_file" | "replace_file_content" | "multi_replace_file_content" => ("edit", format!("Editou {file}"), None, files),
        "grep_search" | "find_by_name" => ("search", format!("{name}: {}", agy_arg(args, &["Query", "Pattern"]).unwrap_or_default()), None, vec![]),
        "search_web" => ("web", format!("Pesquisou: {}", agy_arg(args, &["query", "Query"]).unwrap_or_default()), None, vec![]),
        "invoke_subagent" => ("task", format!("Delegou a {}", agy_arg(args, &["Role", "TypeName"]).unwrap_or_else(|| "subagente".into())), None, vec![]),
        other => ("tool", other.to_string(), None, vec![]),
    }
}

// ---------------------------------------------------------------- utilidades

fn first_line_of(s: &str) -> String {
    let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if s.trim().lines().count() > 1 { format!("{line} …") } else { line.to_string() }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n).collect();
    out.push('…');
    out
}

fn now_ms() -> i64 {
    to_ms(SystemTime::now())
}

fn to_ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// RFC 3339 (`2025-01-02T03:04:05.678Z` ou com fuso `+01:00`) em milissegundos.
fn parse_ts(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    let mut i = 19;
    let mut ms = 0i64;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let frac = &s[start..i];
        let digits: String = frac.chars().chain("000".chars()).take(3).collect();
        ms = digits.parse().ok()?;
    }
    let offset = match b.get(i) {
        None | Some(b'Z') | Some(b'z') => 0,
        Some(b'+') | Some(b'-') => {
            let sign = if b[i] == b'-' { -1 } else { 1 };
            let oh = num(i + 1..i + 3)?;
            let om = s.get(i + 4..i + 6).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            sign * (oh * 3600 + om * 60)
        }
        _ => return None,
    };
    // Dias desde 1970-01-01 (algoritmo de Howard Hinnant).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 86400 + h * 3600 + mi * 60 + se) - offset) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gv-monitor-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn timestamps() {
        assert_eq!(parse_ts("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_ts("2024-02-29T12:00:00.5Z"), Some(1709208000500));
        assert_eq!(parse_ts("2024-02-29T13:00:00+01:00"), Some(1709208000000));
        assert_eq!(parse_ts("ontem"), None);
    }

    #[test]
    fn classifies_processes() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(classify("claude", &v(&["claude", "--agent", "x"])).unwrap().0, "claude");
        assert_eq!(classify("node.exe", &v(&[r"C:\nodejs\node.exe", r"C:\npm\node_modules\@anthropic-ai\claude-code\cli.js"])).unwrap().0, "claude");
        assert_eq!(classify("node", &v(&["node", "/usr/lib/node_modules/@openai/codex/bin/codex.js"])).unwrap().0, "codex");
        assert_eq!(classify("codex", &v(&["/home/u/.local/bin/codex"])).unwrap().0, "codex");
        assert_eq!(classify("kiro-cli-chat", &v(&["kiro-cli-chat", "chat"])).unwrap().0, "kiro");
        assert_eq!(classify("agy.exe", &v(&[r"C:\bin\agy.exe"])).unwrap().0, "antigravity");
        assert!(classify("vim", &v(&["vim", "claude.md"])).is_none());
        assert!(classify("node", &v(&["node", "server.js", "claude"])).is_none());
        assert!(classify("grep", &v(&["grep", "codex"])).is_none());
    }

    fn monitor_with(kind: Kind, path: &Path) -> Monitor {
        let mut m = Monitor::default();
        let key = format!("{}:{}", agent_id(kind), session_id(kind, path));
        m.sessions.insert(
            key.clone(),
            AgentSessionInfo { key: key.clone(), agent: agent_id(kind).into(), id: session_id(kind, path), cwd: None, title: None, file: String::new(), started: 0, last: 0, events: 0 },
        );
        m.tails.insert(path.to_path_buf(), Tail { kind, offset: 0, partial: Vec::new(), key, calls: HashMap::new(), mtime: UNIX_EPOCH });
        m
    }

    #[test]
    fn reads_claude_transcript_incrementally() {
        let d = tmp("claude");
        let f = d.join("abc.jsonl");
        let mut w = File::create(&f).unwrap();
        writeln!(w, r#"{{"type":"user","cwd":"/p","timestamp":"2025-01-01T00:00:00Z","message":{{"role":"user","content":"Corrija o teste"}}}}"#).unwrap();
        writeln!(w, r#"{{"type":"user","isMeta":true,"cwd":"/p","message":{{"role":"user","content":"interno"}}}}"#).unwrap();
        writeln!(w, r#"{{"type":"user","cwd":"/p","message":{{"role":"user","content":"<command-name>/clear</command-name>"}}}}"#).unwrap();
        writeln!(w, r#"{{"type":"assistant","cwd":"/p","timestamp":"2025-01-01T00:00:01Z","message":{{"role":"assistant","content":[{{"type":"thinking","thinking":"x"}},{{"type":"text","text":"Vou rodar"}},{{"type":"tool_use","id":"t1","name":"Bash","input":{{"command":"npm test","description":"Roda os testes"}}}},{{"type":"tool_use","id":"t2","name":"Edit","input":{{"file_path":"src/a.ts","old_string":"a","new_string":"b"}}}}]}}}}"#).unwrap();
        // Linha ainda incompleta: só deve ser lida quando terminar.
        write!(w, r#"{{"type":"user","cwd":"/p","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"1 failed"}}]}}"#).unwrap();
        w.flush().unwrap();

        let mut m = monitor_with(Kind::Claude, &f);
        m.read_tails();
        let kinds: Vec<_> = m.events.iter().map(|e| (e.kind.as_str(), e.title.as_str())).collect();
        assert_eq!(kinds, vec![("prompt", "Corrija o teste"), ("message", "Vou rodar"), ("command", "Roda os testes"), ("edit", "Editou a.ts")]);
        assert_eq!(m.events[3].files, vec!["/p/src/a.ts".to_string()]);
        let sess = m.sessions.values().next().unwrap();
        assert_eq!(sess.cwd.as_deref(), Some("/p"));
        assert_eq!(sess.title.as_deref(), Some("Corrija o teste"));

        writeln!(w, "}}").unwrap();
        writeln!(w, r#"{{"type":"ai-title","aiTitle":"Testes quebrados","sessionId":"abc"}}"#).unwrap();
        w.flush().unwrap();
        m.read_tails();
        let last = m.events.back().unwrap();
        assert_eq!((last.kind.as_str(), last.title.as_str()), ("error", "Falhou: Roda os testes"));
        assert_eq!(last.call.as_deref(), Some("t1"));
        assert_eq!(m.events[2].call.as_deref(), Some("t1"));
        assert_eq!(m.sessions.values().next().unwrap().title.as_deref(), Some("Testes quebrados"));
        assert_eq!(m.seq, 5);
    }

    #[test]
    fn reads_kiro_session() {
        let d = tmp("kiro");
        let f = d.join("abc.jsonl");
        fs::write(d.join("abc.json"), r#"{"session_id":"abc","cwd":"/shop","title":"Arredondamento"}"#).unwrap();
        let lines = [
            r#"{"version":"v1","kind":"Prompt","data":{"content":[{"kind":"text","data":"Corrija o cupom"}],"meta":{"timestamp":1791018001}}}"#,
            r#"{"version":"v1","kind":"AssistantMessage","data":{"content":[{"kind":"toolUse","data":{"toolUseId":"t1","name":"read","input":{"operations":[{"mode":"Line","path":"a.go"}]}}},{"kind":"toolUse","data":{"toolUseId":"t2","name":"write","input":{"command":"strReplace","path":"a.go"}}},{"kind":"toolUse","data":{"toolUseId":"t3","name":"shell","input":{"command":"go test"}}}]}}"#,
            r#"{"version":"v1","kind":"ToolResults","data":{"content":[{"kind":"toolResult","data":{"toolUseId":"t3","status":"error","content":[{"kind":"text","data":"denied"}]}}]}}"#,
            r#"{"version":"v1","kind":"ToolResults","data":{"results":{"t2":{"result":{"Error":"x"}}}}}"#,
        ];
        fs::write(&f, lines.join("\n") + "\n").unwrap();
        let mut m = monitor_with(Kind::Kiro, &f);
        m.fill_metadata();
        m.read_tails();
        let got: Vec<_> = m.events.iter().map(|e| (e.kind.as_str(), e.title.as_str())).collect();
        assert_eq!(got, vec![("prompt", "Corrija o cupom"), ("read", "Leu a.go"), ("edit", "Editou a.go"), ("command", "go test"), ("error", "Falhou: go test"), ("error", "Falhou: Editou a.go")]);
        let sess = m.sessions.values().next().unwrap();
        assert_eq!((sess.cwd.as_deref(), sess.title.as_deref()), (Some("/shop"), Some("Arredondamento")));
        assert!(m.events[1].files[0].ends_with("a.go") && m.events[1].files[0].starts_with("/shop"));
        assert_eq!(m.events[4].call.as_deref(), Some("t3"));
    }

    #[test]
    fn reads_antigravity_transcript() {
        let home = tmp("agy");
        let logs = home.join("brain").join("conv-1").join(".system_generated").join("logs");
        fs::create_dir_all(&logs).unwrap();
        fs::write(home.join("history.jsonl"), "{\"display\":\"Liste o projeto\",\"workspace\":\"/w\"}\n").unwrap();
        let f = logs.join("transcript_full.jsonl");
        let lines = [
            r#"{"step_index":0,"type":"USER_INPUT","status":"DONE","created_at":"2026-01-01T10:00:00Z","content":"<USER_REQUEST>\nListe o projeto\n</USER_REQUEST>\n<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA>"}"#,
            r#"{"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"read_file","args":{"Path":"\"/w/README.md\""}},{"name":"run_command","args":{"CommandLine":"ls"}}]}"#,
            r#"{"step_index":2,"type":"GENERIC","status":"DONE","content":"ok"}"#,
            r#"{"step_index":3,"type":"GENERIC","status":"ERROR","error":"falhou"}"#,
        ];
        fs::write(&f, lines.join("\n") + "\n").unwrap();
        assert_eq!(session_id(Kind::Antigravity, &f), "conv-1");
        let mut m = monitor_with(Kind::Antigravity, &f);
        m.read_tails();
        m.fill_metadata();
        let got: Vec<_> = m.events.iter().map(|e| (e.kind.as_str(), e.title.as_str())).collect();
        assert_eq!(got, vec![("prompt", "Liste o projeto"), ("read", "Leu README.md"), ("command", "ls"), ("error", "Falhou: ls")]);
        assert_eq!(m.events[3].call, m.events[2].call);
        assert_eq!(m.sessions.values().next().unwrap().cwd.as_deref(), Some("/w"));
    }

    #[test]
    fn reads_codex_rollout() {
        let d = tmp("codex");
        let f = d.join("rollout-2025-01-01T10-00-00-01234567-89ab-cdef-0123-456789abcdef.jsonl");
        let mut w = File::create(&f).unwrap();
        for l in [
            r#"{"timestamp":"2025-01-01T10:00:00Z","type":"session_meta","payload":{"id":"x","timestamp":"2025-01-01T10:00:00Z","cwd":"/repo"}}"#,
            r#"{"timestamp":"2025-01-01T10:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>...</environment_context>"}]}}"#,
            r#"{"timestamp":"2025-01-01T10:00:01Z","type":"event_msg","payload":{"type":"user_message","message":"Adicione logs","kind":"plain"}}"#,
            r#"{"timestamp":"2025-01-01T10:00:02Z","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"cargo test\"],\"workdir\":\"/repo\"}","call_id":"c1"}}"#,
            r#"{"timestamp":"2025-01-01T10:00:03Z","type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"{\"output\":\"erro\",\"metadata\":{\"exit_code\":101}}"}}"#,
            r#"{"timestamp":"2025-01-01T10:00:04Z","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"c2","input":"*** Begin Patch\n*** Update File: src/lib.rs\n@@\n-a\n+b\n*** End Patch"}}"#,
            r#"{"timestamp":"2025-01-01T10:00:05Z","type":"event_msg","payload":{"type":"agent_message","message":"Pronto."}}"#,
        ] {
            writeln!(w, "{l}").unwrap();
        }
        w.flush().unwrap();
        let mut m = monitor_with(Kind::Codex, &f);
        m.read_tails();
        let kinds: Vec<_> = m.events.iter().map(|e| (e.kind.as_str(), e.title.as_str())).collect();
        assert_eq!(
            kinds,
            vec![
                ("prompt", "Adicione logs"),
                ("command", "cargo test"),
                ("error", "Falhou (101): cargo test"),
                ("edit", "Editou lib.rs"),
                ("message", "Pronto."),
            ]
        );
        assert_eq!(m.events[3].files, vec!["/repo/src/lib.rs".to_string()]);
        assert_eq!((m.events[1].call.as_deref(), m.events[2].call.as_deref()), (Some("c1"), Some("c1")));
        let sess = m.sessions.values().next().unwrap();
        assert_eq!(sess.id, "01234567-89ab-cdef-0123-456789abcdef");
        assert_eq!(sess.cwd.as_deref(), Some("/repo"));
    }

    #[test]
    fn bootstrap_skips_cut_line() {
        let d = tmp("cut");
        let f = d.join("s.jsonl");
        let mut w = File::create(&f).unwrap();
        writeln!(w, r#"{{"type":"user","message":{{"role":"user","content":"primeira"}}}}"#).unwrap();
        writeln!(w, r#"{{"type":"user","message":{{"role":"user","content":"segunda"}}}}"#).unwrap();
        w.flush().unwrap();
        let mut m = monitor_with(Kind::Claude, &f);
        let t = m.tails.get_mut(&f).unwrap();
        t.offset = 10;
        t.partial = b"\0skip".to_vec();
        m.read_tails();
        let titles: Vec<_> = m.events.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, vec!["segunda"]);
    }
}
