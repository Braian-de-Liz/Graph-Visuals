//! Agent Integration Layer: expõe o catálogo de ferramentas aos agentes.
//!
//! Só existe no modo "Agente central" e só é ligado por ação do usuário.
//! A bancada clássica continua sem nenhuma interferência nos agentes.
//!
//! Como funciona:
//! 1. `gateway_start` abre um socket TCP em 127.0.0.1 (porta aleatória) e grava
//!    `{port, token}` em `<dados da IDE>/gateway.json`.
//! 2. O agente central é iniciado com um servidor MCP apontando para o próprio
//!    executável da IDE: `graph-visuals mcp-bridge --gateway <arquivo> --agent <nome>`.
//! 3. A ponte (`run_bridge`) lê o token do arquivo, conecta ao socket e repassa
//!    as mensagens JSON-RPC (MCP sobre stdio) linha a linha.
//! 4. O gateway responde `tools/list` com as operações disponíveis e encaminha
//!    `tools/call` ao Execution Engine, com o agente como autor; permissões,
//!    eventos e histórico são os mesmos das execuções feitas na interface.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Map, Value};
use tauri::{AppHandle, Manager, State};

use crate::events::{now_ms, Actor, ActorKind, ExecState, ExecutionRecord, ToolEvent};
use crate::execution::{Core, ExecRequest};
use crate::orchestration::{self, PlanSpec};
use crate::tools::registry::RegisteredTool;
use crate::tools::{ParamKind, ToolManifest};

const PROTOCOL: &str = "2025-06-18";
/// Texto devolvido ao agente por chamada (o resultado completo fica no histórico).
const MAX_RESULT_TEXT: usize = 60 * 1024;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    pub id: u64,
    pub agent: String,
    pub session: Option<String>,
    pub connected_at: u64,
    pub calls: u64,
}

struct Client {
    info: ClientInfo,
    writer: Arc<Mutex<TcpStream>>,
}

struct Running {
    port: u16,
    file: PathBuf,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct GatewayState {
    running: Mutex<Option<Running>>,
    clients: Arc<Mutex<HashMap<u64, Client>>>,
    seq: AtomicU64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayStatus {
    running: bool,
    port: Option<u16>,
    /// Executável da IDE usado como ponte MCP.
    exe: String,
    gateway_file: Option<String>,
    clients: Vec<ClientInfo>,
}

impl GatewayState {
    fn status(&self) -> GatewayStatus {
        let r = self.running.lock().unwrap();
        GatewayStatus {
            running: r.is_some(),
            port: r.as_ref().map(|r| r.port),
            exe: current_exe(),
            gateway_file: r.as_ref().map(|r| r.file.to_string_lossy().into_owned()),
            clients: self.clients.lock().unwrap().values().map(|c| c.info.clone()).collect(),
        }
    }

    /// Avisa os agentes conectados de que o catálogo mudou.
    pub fn notify_list_changed(&self) {
        let msg = json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"});
        for c in self.clients.lock().unwrap().values() {
            send(&c.writer, &msg);
        }
    }
}

fn current_exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Token aleatório: chaves do SipHash do `RandomState` vêm da aleatoriedade do SO.
fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..4)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(now_ms() ^ i);
            h.write_u32(std::process::id());
            format!("{:016x}", h.finish())
        })
        .collect()
}

fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn send(writer: &Arc<Mutex<TcpStream>>, msg: &Value) {
    let mut line = msg.to_string();
    line.push('\n');
    let mut w = writer.lock().unwrap();
    let _ = w.write_all(line.as_bytes());
    let _ = w.flush();
}

fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(file)?;
        f.write_all(text.as_bytes())
    }
    #[cfg(not(unix))]
    std::fs::write(file, text)
}

// ---------------------------------------------------------------- servidor

fn start(app: &AppHandle, state: &GatewayState) -> Result<(), String> {
    if state.running.lock().unwrap().is_some() {
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = random_token();
    let file = app.path().app_data_dir().map_err(|e| e.to_string())?.join("gateway.json");
    write_private(&file, &json!({"port": port, "token": token}).to_string()).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    *state.running.lock().unwrap() = Some(Running { port, file, stop: stop.clone() });

    let app = app.clone();
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, addr)) if addr.ip().is_loopback() => {
                    let app = app.clone();
                    let token = token.clone();
                    let stop = stop.clone();
                    std::thread::spawn(move || serve(app, stream, token, stop));
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(120)),
            }
        }
    });
    Ok(())
}

fn stop(app: &AppHandle, state: &GatewayState) {
    if let Some(r) = state.running.lock().unwrap().take() {
        r.stop.store(true, Ordering::SeqCst);
        let _ = std::fs::remove_file(&r.file);
    }
    for (_, c) in state.clients.lock().unwrap().drain() {
        let _ = c.writer.lock().unwrap().shutdown(std::net::Shutdown::Both);
    }
    app.state::<Core>().events.emit(ToolEvent::Gateway);
}

fn serve(app: AppHandle, stream: TcpStream, token: String, stop: Arc<AtomicBool>) {
    let _ = stream.set_nonblocking(false);
    let Ok(read_half) = stream.try_clone() else { return };
    let mut reader = BufReader::new(read_half);
    let writer = Arc::new(Mutex::new(stream));

    // Primeira linha: {"token": "...", "agent": "...", "session": "..."}.
    let _ = reader.get_ref().set_read_timeout(Some(Duration::from_secs(10)));
    let mut hello = String::new();
    if reader.read_line(&mut hello).is_err() {
        return;
    }
    let hello: Value = serde_json::from_str(hello.trim()).unwrap_or(Value::Null);
    if !ct_eq(hello["token"].as_str().unwrap_or(""), &token) {
        send(&writer, &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32001, "message": "token inválido"}}));
        return;
    }
    let _ = reader.get_ref().set_read_timeout(None);
    let agent = hello["agent"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or("Agente").chars().take(80).collect::<String>();
    let session = hello["session"].as_str().map(|s| s.chars().take(40).collect());

    let gw = app.state::<GatewayState>();
    let cid = gw.seq.fetch_add(1, Ordering::Relaxed) + 1;
    let info = ClientInfo { id: cid, agent: agent.clone(), session: session.clone(), connected_at: now_ms(), calls: 0 };
    gw.clients.lock().unwrap().insert(cid, Client { info, writer: writer.clone() });
    let core = app.state::<Core>().inner().clone();
    core.events.emit(ToolEvent::Gateway);

    let actor = Actor { kind: ActorKind::Agent, name: agent, session };
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else {
            send(&writer, &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "JSON inválido"}}));
            continue;
        };
        let id = msg.get("id").cloned();
        let method = msg["method"].as_str().unwrap_or("").to_string();
        let Some(id) = id else { continue }; // notificação: sem resposta
        if method == "tools/call" {
            if let Some(c) = gw.clients.lock().unwrap().get_mut(&cid) {
                c.info.calls += 1;
            }
            core.events.emit(ToolEvent::Gateway);
            // Chamadas em paralelo: cada uma em sua thread.
            let (core, writer, actor) = (core.clone(), writer.clone(), actor.clone());
            std::thread::spawn(move || {
                let reply = match call_tool(&core, &msg["params"], actor) {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                    Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": e}}),
                };
                send(&writer, &reply);
            });
            continue;
        }
        let reply = match method.as_str() {
            "initialize" => {
                let requested = msg["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL);
                json!({"jsonrpc": "2.0", "id": id, "result": {
                    "protocolVersion": requested,
                    "capabilities": {"tools": {"listChanged": true}},
                    "serverInfo": {"name": "graph-visuals", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Ferramentas externas registradas no Graph Visuals. Use gv_catalog para ver todas \
                        (inclusive indisponíveis), as ferramentas <id>__<operação> para executar uma operação e \
                        gv_run_plan para encadear várias com dependências. Caminhos são relativos ao projeto aberto. \
                        Algumas operações pedem autorização ao usuário."
                }})
            }
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"tools": list_tools(&core)}}),
            "resources/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"resources": []}}),
            "prompts/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"prompts": []}}),
            other => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("método não suportado: {other}")}}),
        };
        send(&writer, &reply);
    }
    gw.clients.lock().unwrap().remove(&cid);
    core.events.emit(ToolEvent::Gateway);
}

// ---------------------------------------------------------------- MCP

/// Nome MCP de uma operação: `<ferramenta>__<operação>` (máx. 64 caracteres).
pub fn tool_name(tool: &str, op: &str) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect::<String>();
    let mut n = format!("{}__{}", clean(tool), clean(op));
    n.truncate(64);
    n
}

fn input_schema(m: &ToolManifest, op: &crate::tools::Operation) -> Value {
    let _ = m;
    let mut props = Map::new();
    let mut required = Vec::new();
    for p in &op.params {
        let mut s = match p.kind {
            ParamKind::Number => json!({"type": "number"}),
            ParamKind::Boolean => json!({"type": "boolean"}),
            ParamKind::StringList => json!({"type": "array", "items": {"type": "string"}}),
            ParamKind::Enum => json!({"type": "string", "enum": p.options}),
            ParamKind::Path => json!({"type": "string", "description": "Caminho existente, relativo ao projeto."}),
            ParamKind::OutputPath => json!({"type": "string", "description": "Caminho de saída, relativo ao projeto."}),
            ParamKind::String => json!({"type": "string"}),
        };
        let mut desc = p.description.clone();
        if let Some(extra) = s.get("description").and_then(Value::as_str) {
            desc = if desc.is_empty() { extra.to_string() } else { format!("{desc} {extra}") };
        }
        if !desc.is_empty() {
            s["description"] = Value::String(desc);
        }
        if let Some(d) = &p.default {
            s["default"] = d.clone();
        }
        props.insert(p.name.clone(), s);
        if p.required {
            required.push(Value::String(p.name.clone()));
        }
    }
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

fn list_tools(core: &Core) -> Vec<Value> {
    let mut out = vec![
        json!({
            "name": "gv_catalog",
            "description": "Catálogo de ferramentas externas do Graph Visuals: disponibilidade, versão, operações e parâmetros.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "gv_run_plan",
            "description": "Executa várias operações encadeadas. Passos independentes rodam em paralelo. \
                Use ${steps.ID.stdout}, ${steps.ID.json.campo} ou ${steps.ID.artifacts.0} nos parâmetros para \
                reaproveitar resultados (isso cria a dependência).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "maxParallel": {"type": "number"},
                    "steps": {"type": "array", "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string"},
                            "tool": {"type": "string", "description": "Id da ferramenta (ver gv_catalog)."},
                            "operation": {"type": "string"},
                            "params": {"type": "object"},
                            "dependsOn": {"type": "array", "items": {"type": "string"}},
                            "retries": {"type": "number"},
                            "continueOnError": {"type": "boolean"}
                        },
                        "required": ["id", "tool", "operation"]
                    }}
                },
                "required": ["steps"]
            }
        }),
        json!({
            "name": "gv_execution",
            "description": "Resultado completo de uma execução anterior (pelo id).",
            "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]},
            "annotations": {"readOnlyHint": true}
        }),
    ];
    for t in core.registry.available() {
        for op in &t.manifest.operations {
            let desc = if op.description.is_empty() { t.manifest.description.clone() } else { op.description.clone() };
            out.push(json!({
                "name": tool_name(&t.manifest.id, &op.id),
                "title": format!("{} · {}", t.manifest.name, op.id),
                "description": format!("[{}] {}", t.manifest.name, desc),
                "inputSchema": input_schema(&t.manifest, op),
                "annotations": {"readOnlyHint": !op.sensitive, "openWorldHint": op.sensitive}
            }));
        }
    }
    out
}

fn catalog(tools: &[RegisteredTool]) -> Value {
    Value::Array(
        tools
            .iter()
            .filter(|t| t.error.is_none())
            .map(|t| {
                json!({
                    "id": t.manifest.id,
                    "name": t.manifest.name,
                    "description": t.manifest.description,
                    "source": t.manifest.source,
                    "available": t.available,
                    "version": t.version,
                    "missing": t.missing,
                    "operations": t.manifest.operations.iter().map(|o| json!({
                        "id": o.id,
                        "mcpName": tool_name(&t.manifest.id, &o.id),
                        "description": o.description,
                        "sensitive": o.sensitive,
                        "params": o.params,
                    })).collect::<Vec<_>>()
                })
            })
            .collect(),
    )
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n… [cortado; resultado completo no histórico do Graph Visuals]", &s[..end])
}

fn summarize(rec: &ExecutionRecord) -> Value {
    let ok = rec.state == ExecState::Succeeded;
    let mut text = String::new();
    if !ok {
        text.push_str(&format!(
            "{} · {}: {:?}{}\n",
            rec.tool_name,
            rec.operation,
            rec.state,
            rec.error.as_deref().map(|e| format!(" — {e}")).unwrap_or_default()
        ));
    }
    match &rec.json {
        Some(v) => text.push_str(&serde_json::to_string_pretty(v).unwrap_or_default()),
        None => text.push_str(&rec.stdout),
    }
    if !rec.stderr.trim().is_empty() && (!ok || rec.stdout.trim().is_empty()) {
        text.push_str("\n[stderr]\n");
        text.push_str(&rec.stderr);
    }
    if !rec.artifacts.is_empty() {
        text.push_str("\n[artefatos]\n");
        for a in &rec.artifacts {
            text.push_str(&format!("{} ({} bytes)\n", a.rel, a.size));
        }
    }
    json!({
        "content": [{"type": "text", "text": clip(text.trim_end(), MAX_RESULT_TEXT)}],
        "structuredContent": {
            "executionId": rec.id,
            "state": rec.state,
            "exitCode": rec.exit_code,
            "artifacts": rec.artifacts,
        },
        "isError": !ok
    })
}

fn call_tool(core: &Core, params: &Value, actor: Actor) -> Result<Value, String> {
    let name = params["name"].as_str().ok_or("nome da ferramenta ausente")?;
    let args = params["arguments"].as_object().cloned().unwrap_or_default();
    match name {
        "gv_catalog" => {
            let text = serde_json::to_string_pretty(&catalog(&core.registry.list())).unwrap_or_default();
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": false}))
        }
        "gv_execution" => {
            let id = args.get("id").and_then(Value::as_str).ok_or("informe o id")?;
            let rec = core.events.get(id).ok_or("execução não encontrada")?;
            Ok(summarize(&rec))
        }
        "gv_run_plan" => {
            let spec: PlanSpec = serde_json::from_value(Value::Object(args)).map_err(|e| format!("plano inválido: {e}"))?;
            let plan = orchestration::run_to_end(core, spec, actor)?;
            let steps: Vec<Value> = plan
                .steps
                .iter()
                .map(|s| {
                    let rec = s.execution_ids.last().and_then(|id| core.events.get(id));
                    json!({
                        "id": s.id,
                        "state": s.state,
                        "attempts": s.attempts,
                        "error": s.error,
                        "executionId": rec.as_ref().map(|r| r.id.clone()),
                        "json": rec.as_ref().and_then(|r| r.json.clone()),
                        "stdout": rec.as_ref().filter(|r| r.json.is_none()).map(|r| clip(&r.stdout, 8 * 1024)),
                        "artifacts": rec.as_ref().map(|r| r.artifacts.clone()),
                    })
                })
                .collect();
            let body = json!({"planId": plan.id, "state": plan.state, "steps": steps});
            let text = clip(&serde_json::to_string_pretty(&body).unwrap_or_default(), MAX_RESULT_TEXT);
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": plan.state != orchestration::PlanState::Succeeded}))
        }
        _ => {
            let (tool, op) = core
                .registry
                .available()
                .into_iter()
                .find_map(|t| {
                    t.manifest.operations.iter().find(|o| tool_name(&t.manifest.id, &o.id) == name).map(|o| (t.manifest.id.clone(), o.id.clone()))
                })
                .ok_or_else(|| format!("ferramenta desconhecida ou indisponível: {name}"))?;
            let rec = core.execute(ExecRequest {
                tool_id: tool,
                operation: op,
                params: args,
                actor: Some(actor),
                plan_id: None,
                step_id: None,
                depends_on: vec![],
            });
            Ok(summarize(&rec))
        }
    }
}

// ---------------------------------------------------------------- ponte stdio

/// Ponte MCP: `graph-visuals mcp-bridge --gateway <arquivo> --agent <nome> [--session <id>]`.
/// Repassa stdin → gateway e gateway → stdout, linha a linha.
pub fn run_bridge(args: &[String]) -> i32 {
    let get = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let Some(file) = get("--gateway") else {
        eprintln!("uso: mcp-bridge --gateway <arquivo> --agent <nome>");
        return 2;
    };
    let info: Value = match std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()) {
        Some(v) => v,
        None => {
            eprintln!("gateway do Graph Visuals indisponível ({file}); ligue-o no modo Agente central");
            return 1;
        }
    };
    let port = info["port"].as_u64().unwrap_or(0) as u16;
    let stream = match TcpStream::connect(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("não foi possível conectar ao gateway: {e}");
            return 1;
        }
    };
    let hello = json!({"token": info["token"], "agent": get("--agent"), "session": get("--session")});
    let mut up = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return 1,
    };
    if writeln!(up, "{hello}").is_err() {
        return 1;
    }
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            if writeln!(up, "{line}").is_err() {
                break;
            }
        }
        let _ = up.shutdown(std::net::Shutdown::Write);
        std::process::exit(0);
    });
    let mut out = std::io::stdout();
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
            break;
        }
    }
    0
}

// ---------------------------------------------------------------- comandos

#[tauri::command]
pub fn gateway_status(state: State<'_, GatewayState>) -> GatewayStatus {
    state.status()
}

#[tauri::command]
pub fn gateway_start(app: AppHandle, state: State<'_, GatewayState>) -> Result<GatewayStatus, String> {
    start(&app, &state)?;
    app.state::<Core>().events.emit(ToolEvent::Gateway);
    Ok(state.status())
}

#[tauri::command]
pub fn gateway_stop(app: AppHandle, state: State<'_, GatewayState>) -> GatewayStatus {
    stop(&app, &state);
    state.status()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchSpec {
    /// Argumentos extras para o CLI do agente (vazio se não houver suporte conhecido).
    args: Vec<String>,
    /// Configuração MCP equivalente, para registro manual.
    mcp_config: Value,
    config_file: Option<String>,
    /// O CLI recebe a configuração automaticamente.
    automatic: bool,
}

fn toml_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Monta como o agente central recebe o servidor MCP da IDE. Nada é gravado
/// nas configurações do agente: a configuração vai só na linha de comando
/// desta sessão (Claude Code e Codex) ou é mostrada para registro manual.
#[tauri::command]
pub fn gateway_launch_spec(
    app: AppHandle,
    state: State<'_, GatewayState>,
    agent_id: String,
    label: String,
    session: String,
) -> Result<LaunchSpec, String> {
    let file = state.running.lock().unwrap().as_ref().map(|r| r.file.clone()).ok_or("ligue o gateway primeiro")?;
    let exe = current_exe();
    let bridge = vec![
        "mcp-bridge".to_string(),
        "--gateway".into(),
        file.to_string_lossy().into_owned(),
        "--agent".into(),
        label,
        "--session".into(),
        session.clone(),
    ];
    let mcp_config = json!({"mcpServers": {"graph-visuals": {"command": exe, "args": bridge}}});
    match agent_id.as_str() {
        "claude" => {
            let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("mcp");
            let cfg = dir.join(format!("{}.json", session.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>()));
            write_private(&cfg, &serde_json::to_string_pretty(&mcp_config).unwrap()).map_err(|e| e.to_string())?;
            let path = cfg.to_string_lossy().into_owned();
            Ok(LaunchSpec { args: vec!["--mcp-config".into(), path.clone()], mcp_config, config_file: Some(path), automatic: true })
        }
        "codex" => {
            let list = bridge.iter().map(|a| toml_str(a)).collect::<Vec<_>>().join(", ");
            Ok(LaunchSpec {
                args: vec![
                    "-c".into(),
                    format!("mcp_servers.graph-visuals.command={}", toml_str(&exe)),
                    "-c".into(),
                    format!("mcp_servers.graph-visuals.args=[{list}]"),
                ],
                mcp_config,
                config_file: None,
                automatic: true,
            })
        }
        _ => Ok(LaunchSpec { args: vec![], mcp_config, config_file: None, automatic: false }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_names() {
        assert_eq!(tool_name("git", "status"), "git__status");
        assert_eq!(tool_name("a.b", "c d"), "a_b__c_d");
        assert!(tool_name(&"x".repeat(80), "y").len() <= 64);
    }

    #[test]
    fn token_is_long_and_varies() {
        let a = random_token();
        assert_eq!(a.len(), 64);
        assert_ne!(a, random_token());
        assert!(ct_eq(&a, &a.clone()));
        assert!(!ct_eq(&a, "x"));
    }
}
