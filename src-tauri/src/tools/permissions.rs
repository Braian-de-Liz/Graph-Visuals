//! Permission Manager: autorização das execuções.
//!
//! Regras por ferramenta (`git`) ou operação (`git:status`): `allow`, `ask`
//! ou `deny`. Sem regra, operações de leitura de fontes confiáveis são
//! permitidas; operações sensíveis e ferramentas versionadas no projeto pedem
//! confirmação. Pedidos feitos pelo próprio usuário na interface contam como
//! confirmação; pedidos de agentes, não.
//!
//! O isolamento de diretórios fica em `tools::prepare`/`confine` (caminhos só
//! dentro do projeto) e no Execution Engine (diretório de trabalho fixo na
//! raiz do projeto, sem shell, sem entrada padrão).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::{Operation, ToolManifest, ToolSource};
use crate::events::{now_ms, Actor, ActorKind};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Rule {
    Allow,
    Ask,
    Deny,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    /// `tool` ou `tool:operation` → regra.
    pub rules: HashMap<String, Rule>,
    /// Agentes conectados ao gateway podem pedir execuções.
    #[serde(default = "yes")]
    pub agent_access: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    pub execution_id: String,
    pub tool_id: String,
    pub tool_name: String,
    pub operation: String,
    pub argv: Vec<String>,
    pub actor: Actor,
    pub sensitive: bool,
    pub reason: String,
    pub at: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub at: u64,
    pub execution_id: String,
    pub tool_id: String,
    pub operation: String,
    pub actor: Actor,
    /// "allowed" | "denied".
    pub decision: &'static str,
    /// "policy" | "user" | "default" | "timeout".
    pub by: &'static str,
}

/// Até onde uma resposta do usuário deve valer.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Remember {
    Once,
    Operation,
    Tool,
}

struct Pending {
    request: PermissionRequest,
    reply: Sender<bool>,
}

#[derive(Default)]
pub struct Permissions {
    policy: Mutex<Policy>,
    file: Mutex<Option<PathBuf>>,
    pending: Mutex<HashMap<String, Pending>>,
    audit: Mutex<VecDeque<AuditEntry>>,
}

/// Tempo máximo esperando a resposta do usuário; depois disso, nega.
const ASK_TIMEOUT: Duration = Duration::from_secs(300);

pub enum Verdict {
    Allow(&'static str),
    Deny(&'static str, String),
    Ask(String),
}

impl Permissions {
    pub fn load(&self, app: &AppHandle) {
        let Ok(dir) = app.path().app_config_dir() else { return };
        let file = dir.join("tool-permissions.json");
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Ok(p) = serde_json::from_str::<Policy>(&text) {
                *self.policy.lock().unwrap() = p;
            }
        } else {
            self.policy.lock().unwrap().agent_access = true;
        }
        *self.file.lock().unwrap() = Some(file);
    }

    fn save(&self) {
        let Some(file) = self.file.lock().unwrap().clone() else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = serde_json::to_string_pretty(&*self.policy.lock().unwrap()).unwrap_or_default();
        let _ = std::fs::write(file, text);
    }

    pub fn policy(&self) -> Policy {
        self.policy.lock().unwrap().clone()
    }

    pub fn set_rule(&self, key: String, rule: Option<Rule>) {
        {
            let mut p = self.policy.lock().unwrap();
            match rule {
                Some(r) => p.rules.insert(key, r),
                None => p.rules.remove(&key),
            };
        }
        self.save();
    }

    pub fn set_agent_access(&self, on: bool) {
        self.policy.lock().unwrap().agent_access = on;
        self.save();
    }

    /// Decide sem interação. `Ask` significa que é preciso consultar o usuário.
    pub fn evaluate(&self, tool: &ToolManifest, op: &Operation, actor: &Actor) -> Verdict {
        let policy = self.policy.lock().unwrap();
        if actor.kind == ActorKind::Agent && !policy.agent_access {
            return Verdict::Deny("policy", "o acesso de agentes às ferramentas está desligado".into());
        }
        let rule = policy
            .rules
            .get(&format!("{}:{}", tool.id, op.id))
            .or_else(|| policy.rules.get(&tool.id))
            .copied();
        match rule {
            Some(Rule::Deny) => Verdict::Deny("policy", "bloqueado pelas permissões".into()),
            Some(Rule::Allow) => Verdict::Allow("policy"),
            Some(Rule::Ask) if actor.kind == ActorKind::User => Verdict::Allow("user"),
            Some(Rule::Ask) => Verdict::Ask("a regra pede confirmação".into()),
            None => {
                let reason = if op.sensitive {
                    Some("operação sensível")
                } else if tool.source == ToolSource::Project {
                    Some("ferramenta definida pelo projeto")
                } else {
                    None
                };
                match (reason, actor.kind) {
                    (None, _) => Verdict::Allow("default"),
                    // O usuário pediu explicitamente na interface.
                    (Some(_), ActorKind::User) => Verdict::Allow("user"),
                    (Some(r), _) => Verdict::Ask(r.into()),
                }
            }
        }
    }

    /// Registra o pedido e bloqueia até a resposta (ou o tempo limite).
    /// `notify` publica o pedido para a interface.
    pub fn ask(&self, request: PermissionRequest, notify: impl FnOnce(&PermissionRequest)) -> (bool, &'static str) {
        let (tx, rx) = mpsc::channel();
        let id = request.execution_id.clone();
        self.pending.lock().unwrap().insert(id.clone(), Pending { request: request.clone(), reply: tx });
        notify(&request);
        let res = rx.recv_timeout(ASK_TIMEOUT);
        self.pending.lock().unwrap().remove(&id);
        match res {
            Ok(v) => (v, "user"),
            Err(_) => (false, "timeout"),
        }
    }

    /// Resposta do usuário a um pedido pendente.
    pub fn respond(&self, execution_id: &str, allow: bool, remember: Remember) -> Result<(), String> {
        let pending = self.pending.lock().unwrap().remove(execution_id).ok_or("pedido inexistente ou expirado")?;
        let key = match remember {
            Remember::Once => None,
            Remember::Operation => Some(format!("{}:{}", pending.request.tool_id, pending.request.operation)),
            Remember::Tool => Some(pending.request.tool_id.clone()),
        };
        if let Some(k) = key {
            self.set_rule(k, Some(if allow { Rule::Allow } else { Rule::Deny }));
        }
        let _ = pending.reply.send(allow);
        Ok(())
    }

    /// Cancela um pedido pendente (execução cancelada enquanto aguardava).
    pub fn drop_pending(&self, execution_id: &str) {
        if let Some(p) = self.pending.lock().unwrap().remove(execution_id) {
            let _ = p.reply.send(false);
        }
    }

    pub fn pending(&self) -> Vec<PermissionRequest> {
        self.pending.lock().unwrap().values().map(|p| p.request.clone()).collect()
    }

    pub fn record(&self, req: &PermissionRequest, allowed: bool, by: &'static str) {
        let mut audit = self.audit.lock().unwrap();
        audit.push_front(AuditEntry {
            at: now_ms(),
            execution_id: req.execution_id.clone(),
            tool_id: req.tool_id.clone(),
            operation: req.operation.clone(),
            actor: req.actor.clone(),
            decision: if allowed { "allowed" } else { "denied" },
            by,
        });
        audit.truncate(500);
    }

    pub fn audit(&self) -> Vec<AuditEntry> {
        self.audit.lock().unwrap().iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(sensitive: bool) -> ToolManifest {
        serde_json::from_value(json!({
            "id": "t", "name": "T", "command": "t",
            "operations": [{"id": "op", "sensitive": sensitive}]
        }))
        .unwrap()
    }

    fn actor(kind: ActorKind) -> Actor {
        Actor { kind, name: "x".into(), session: None }
    }

    #[test]
    fn defaults() {
        let p = Permissions::default();
        p.policy.lock().unwrap().agent_access = true;
        let t = tool(false);
        assert!(matches!(p.evaluate(&t, &t.operations[0], &actor(ActorKind::Agent)), Verdict::Allow(_)));
        let t = tool(true);
        assert!(matches!(p.evaluate(&t, &t.operations[0], &actor(ActorKind::Agent)), Verdict::Ask(_)));
        assert!(matches!(p.evaluate(&t, &t.operations[0], &actor(ActorKind::User)), Verdict::Allow(_)));
    }

    #[test]
    fn rules_and_agent_switch() {
        let p = Permissions::default();
        p.policy.lock().unwrap().agent_access = true;
        let t = tool(true);
        p.policy.lock().unwrap().rules.insert("t".into(), Rule::Deny);
        assert!(matches!(p.evaluate(&t, &t.operations[0], &actor(ActorKind::User)), Verdict::Deny(..)));
        p.policy.lock().unwrap().rules.insert("t:op".into(), Rule::Allow);
        assert!(matches!(p.evaluate(&t, &t.operations[0], &actor(ActorKind::Agent)), Verdict::Allow(_)));
        p.policy.lock().unwrap().agent_access = false;
        assert!(matches!(p.evaluate(&t, &t.operations[0], &actor(ActorKind::Agent)), Verdict::Deny(..)));
    }
}
