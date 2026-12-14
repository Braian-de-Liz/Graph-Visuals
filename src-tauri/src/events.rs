//! Event Manager: ciclo de vida das execuções de ferramentas.
//!
//! Mantém o histórico (memória + arquivo no diretório de dados da IDE) e
//! publica para a interface, no evento `tools://event`:
//! - `execution`: registro completo sempre que o estado muda;
//! - `output`: trechos de stdout/stderr durante a execução;
//! - `permission`: pedido de autorização aguardando o usuário;
//! - `plan`: estado de um fluxo orquestrado;
//! - `registry`: o catálogo de ferramentas mudou.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::orchestration::PlanRecord;
use crate::tools::permissions::PermissionRequest;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ActorKind {
    /// Pedido feito na interface.
    User,
    /// Agente conectado ao gateway.
    Agent,
}

/// Quem pediu a execução.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    pub kind: ActorKind,
    pub name: String,
    /// Sessão de agente da IDE associada, quando conhecida.
    #[serde(default)]
    pub session: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ExecState {
    Queued,
    AwaitingPermission,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    Denied,
}

impl ExecState {
    pub fn is_final(self) -> bool {
        !matches!(self, Self::Queued | Self::AwaitingPermission | Self::Running)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub path: String,
    /// Relativo ao projeto, com `/`.
    pub rel: String,
    pub size: u64,
    /// "declared" (parâmetro de saída) ou "reported" (citado na saída JSON).
    pub origin: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionRecord {
    pub id: String,
    pub tool_id: String,
    pub tool_name: String,
    pub operation: String,
    pub params: Map<String, Value>,
    /// Linha de comando efetiva (executável + argumentos).
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub actor: Actor,
    pub plan_id: Option<String>,
    pub step_id: Option<String>,
    /// Execuções das quais esta dependeu (fluxos orquestrados).
    pub depends_on: Vec<String>,
    pub state: ExecState,
    pub created_at: u64,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    /// Saída padrão interpretada como JSON, quando possível.
    pub json: Option<Value>,
    pub artifacts: Vec<Artifact>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToolEvent<'a> {
    Execution { record: &'a ExecutionRecord },
    Output { id: &'a str, stream: &'a str, data: &'a str },
    Permission { request: &'a PermissionRequest },
    PermissionResolved { id: &'a str },
    Plan { plan: &'a PlanRecord },
    Registry,
    Gateway,
}

const MAX_HISTORY: usize = 300;
/// No arquivo de histórico, cada saída é cortada neste tamanho.
const PERSIST_OUTPUT: usize = 16 * 1024;

#[derive(Default)]
pub struct EventManager {
    app: OnceLock<AppHandle>,
    history: Mutex<VecDeque<ExecutionRecord>>,
    file: OnceLock<PathBuf>,
}

impl EventManager {
    pub fn init(&self, app: &AppHandle) {
        let _ = self.app.set(app.clone());
        if let Ok(dir) = app.path().app_data_dir() {
            let file = dir.join("tool-history.json");
            if let Ok(text) = std::fs::read_to_string(&file) {
                if let Ok(mut list) = serde_json::from_str::<Vec<ExecutionRecord>>(&text) {
                    // Execuções interrompidas pelo fechamento da IDE.
                    for r in &mut list {
                        if !r.state.is_final() {
                            r.state = ExecState::Cancelled;
                            r.error.get_or_insert_with(|| "interrompida ao fechar a IDE".into());
                        }
                    }
                    *self.history.lock().unwrap() = list.into();
                }
            }
            let _ = self.file.set(file);
        }
    }

    pub fn emit(&self, event: ToolEvent) {
        if let Some(app) = self.app.get() {
            let _ = app.emit("tools://event", event);
        }
    }

    /// Insere ou substitui o registro e publica o novo estado.
    pub fn upsert(&self, record: &ExecutionRecord) {
        {
            let mut h = self.history.lock().unwrap();
            match h.iter_mut().find(|r| r.id == record.id) {
                Some(slot) => *slot = record.clone(),
                None => {
                    h.push_front(record.clone());
                    h.truncate(MAX_HISTORY);
                }
            }
        }
        self.emit(ToolEvent::Execution { record });
        if record.state.is_final() {
            self.persist();
        }
    }

    pub fn get(&self, id: &str) -> Option<ExecutionRecord> {
        self.history.lock().unwrap().iter().find(|r| r.id == id).cloned()
    }

    pub fn history(&self) -> Vec<ExecutionRecord> {
        self.history.lock().unwrap().iter().cloned().collect()
    }

    pub fn clear(&self) {
        self.history.lock().unwrap().retain(|r| !r.state.is_final());
        self.persist();
    }

    fn persist(&self) {
        let Some(file) = self.file.get() else { return };
        let list: Vec<ExecutionRecord> = self
            .history
            .lock()
            .unwrap()
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if r.stdout.len() > PERSIST_OUTPUT || r.stderr.len() > PERSIST_OUTPUT {
                    r.truncated = true;
                }
                cut(&mut r.stdout, PERSIST_OUTPUT);
                cut(&mut r.stderr, PERSIST_OUTPUT);
                r
            })
            .collect();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(&list) {
            let tmp = file.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, file);
            }
        }
    }
}

/// Corta `s` em no máximo `max` bytes, respeitando UTF-8.
pub fn cut(s: &mut String, max: usize) {
    if s.len() <= max {
        return;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
}
