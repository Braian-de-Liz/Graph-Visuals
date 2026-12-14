//! Execution Orchestration: fluxos de várias operações com dependências.
//!
//! Um plano é uma lista de passos; cada passo chama uma operação de uma
//! ferramenta e pode depender de outros. Passos independentes rodam em
//! paralelo (até `maxParallel`). Um passo pode usar o resultado de outro com
//! referências no texto dos parâmetros:
//!
//! - `${steps.ID.stdout}` / `${steps.ID.stderr}` / `${steps.ID.exitCode}`
//! - `${steps.ID.json}` ou `${steps.ID.json.campo.0.sub}`
//! - `${steps.ID.artifacts.0}` (caminho relativo do artefato)
//!
//! Citar um passo cria a dependência automaticamente. Se um passo falhar, os
//! dependentes são pulados, a menos que ele tenha `continueOnError`; cada
//! passo pode ter novas tentativas (`retries`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::State;

use crate::events::{now_ms, Actor, ActorKind, ExecState, ExecutionRecord, ToolEvent};
use crate::execution::{Core, ExecRequest};

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StepSpec {
    pub id: String,
    pub tool: String,
    pub operation: String,
    #[serde(default)]
    pub params: Map<String, Value>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub retries: u32,
    #[serde(default)]
    pub continue_on_error: bool,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlanSpec {
    #[serde(default)]
    pub name: String,
    pub steps: Vec<StepSpec>,
    #[serde(default)]
    pub max_parallel: Option<usize>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum StepState {
    Pending,
    Running,
    Succeeded,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StepRecord {
    pub id: String,
    pub tool: String,
    pub operation: String,
    pub depends_on: Vec<String>,
    pub state: StepState,
    pub attempts: u32,
    pub execution_ids: Vec<String>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum PlanState {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlanRecord {
    pub id: String,
    pub name: String,
    pub actor: Actor,
    pub state: PlanState,
    pub created_at: u64,
    pub finished_at: Option<u64>,
    pub steps: Vec<StepRecord>,
}

#[derive(Default)]
pub struct Plans {
    list: Mutex<VecDeque<PlanRecord>>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    seq: AtomicU64,
}

impl Plans {
    pub fn list(&self) -> Vec<PlanRecord> {
        self.list.lock().unwrap().iter().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<PlanRecord> {
        self.list.lock().unwrap().iter().find(|p| p.id == id).cloned()
    }

    fn put(&self, core: &Core, plan: &PlanRecord) {
        {
            let mut l = self.list.lock().unwrap();
            match l.iter_mut().find(|p| p.id == plan.id) {
                Some(slot) => *slot = plan.clone(),
                None => {
                    l.push_front(plan.clone());
                    l.truncate(50);
                }
            }
        }
        core.events.emit(ToolEvent::Plan { plan });
    }

    pub fn cancel(&self, core: &Core, id: &str) -> bool {
        let Some(flag) = self.cancels.lock().unwrap().get(id).cloned() else { return false };
        flag.store(true, Ordering::SeqCst);
        if let Some(p) = self.get(id) {
            for s in p.steps.iter().filter(|s| s.state == StepState::Running) {
                if let Some(x) = s.execution_ids.last() {
                    core.cancel(x);
                }
            }
        }
        true
    }
}

/// Valida o plano: ids únicos, dependências existentes, sem ciclos. Inclui as
/// dependências implícitas (referências `${steps.X...}`).
pub fn normalize(spec: &mut PlanSpec) -> Result<(), String> {
    if spec.steps.is_empty() {
        return Err("o plano não tem passos".into());
    }
    if spec.steps.len() > 64 {
        return Err("no máximo 64 passos por plano".into());
    }
    let ids: HashSet<String> = spec.steps.iter().map(|s| s.id.clone()).collect();
    if ids.len() != spec.steps.len() {
        return Err("ids de passo repetidos".into());
    }
    for s in &mut spec.steps {
        if s.id.is_empty() {
            return Err("passo sem id".into());
        }
        let mut refs = HashSet::new();
        for v in s.params.values() {
            collect_refs(v, &mut refs);
        }
        for r in refs {
            if !s.depends_on.contains(&r) {
                s.depends_on.push(r);
            }
        }
        for d in &s.depends_on {
            if !ids.contains(d) {
                return Err(format!("o passo '{}' depende de '{}', que não existe", s.id, d));
            }
            if d == &s.id {
                return Err(format!("o passo '{}' depende de si mesmo", s.id));
            }
        }
        s.retries = s.retries.min(5);
    }
    // Kahn: detecta ciclos.
    let mut indeg: HashMap<&str, usize> = spec.steps.iter().map(|s| (s.id.as_str(), s.depends_on.len())).collect();
    let mut queue: VecDeque<&str> = indeg.iter().filter(|(_, d)| **d == 0).map(|(k, _)| *k).collect();
    let mut seen = 0;
    while let Some(n) = queue.pop_front() {
        seen += 1;
        for s in spec.steps.iter().filter(|s| s.depends_on.iter().any(|d| d == n)) {
            let e = indeg.get_mut(s.id.as_str()).unwrap();
            *e -= 1;
            if *e == 0 {
                queue.push_back(&s.id);
            }
        }
    }
    if seen != spec.steps.len() {
        return Err("o plano tem dependências circulares".into());
    }
    Ok(())
}

fn collect_refs(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::String(s) => {
            let mut rest = s.as_str();
            while let Some(i) = rest.find("${steps.") {
                let after = &rest[i + 8..];
                let end = after.find(['.', '}']).unwrap_or(after.len());
                out.insert(after[..end].to_string());
                rest = &after[end..];
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_refs(x, out)),
        Value::Object(o) => o.values().for_each(|x| collect_refs(x, out)),
        _ => {}
    }
}

fn lookup(rec: &ExecutionRecord, path: &[&str]) -> Value {
    let base = match path.first().copied() {
        Some("stdout") => Value::String(rec.stdout.trim_end().to_string()),
        Some("stderr") => Value::String(rec.stderr.trim_end().to_string()),
        Some("exitCode") => rec.exit_code.map(Value::from).unwrap_or(Value::Null),
        Some("json") => rec.json.clone().unwrap_or(Value::Null),
        Some("artifacts") => Value::Array(rec.artifacts.iter().map(|a| Value::String(a.rel.clone())).collect()),
        _ => Value::Null,
    };
    let mut cur = base;
    for key in path.iter().skip(1) {
        cur = match cur {
            Value::Object(mut o) => o.remove(*key).unwrap_or(Value::Null),
            Value::Array(mut a) => key.parse::<usize>().ok().filter(|i| *i < a.len()).map(|i| a.swap_remove(i)).unwrap_or(Value::Null),
            _ => Value::Null,
        };
    }
    cur
}

/// Substitui as referências pelos resultados dos passos anteriores. Um texto
/// que seja só a referência recebe o valor JSON original (número, lista…).
pub fn resolve(v: &Value, results: &HashMap<String, ExecutionRecord>) -> Value {
    match v {
        Value::String(s) if s.contains("${steps.") => {
            let render = |expr: &str| -> Value {
                let parts: Vec<&str> = expr.split('.').collect();
                match results.get(parts[0]) {
                    Some(rec) => lookup(rec, &parts[1..]),
                    None => Value::Null,
                }
            };
            let t = s.trim();
            if t.starts_with("${steps.") && t.ends_with('}') && t.matches("${").count() == 1 {
                return render(&t[8..t.len() - 1]);
            }
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(i) = rest.find("${steps.") {
                out.push_str(&rest[..i]);
                let after = &rest[i + 8..];
                let Some(end) = after.find('}') else {
                    out.push_str(&rest[i..]);
                    rest = "";
                    break;
                };
                match render(&after[..end]) {
                    Value::String(x) => out.push_str(&x),
                    Value::Null => {}
                    other => out.push_str(&other.to_string()),
                }
                rest = &after[end + 1..];
            }
            out.push_str(rest);
            Value::String(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| resolve(x, results)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), resolve(x, results))).collect()),
        other => other.clone(),
    }
}

/// Inicia o plano em segundo plano e devolve o registro inicial.
pub fn start(core: &Core, mut spec: PlanSpec, actor: Actor) -> Result<PlanRecord, String> {
    normalize(&mut spec)?;
    let plans = &core.plans;
    let id = format!("p{}-{}", now_ms() % 100_000_000, plans.seq.fetch_add(1, Ordering::Relaxed) + 1);
    let plan = PlanRecord {
        id: id.clone(),
        name: if spec.name.trim().is_empty() { format!("Fluxo {id}") } else { spec.name.clone() },
        actor,
        state: PlanState::Running,
        created_at: now_ms(),
        finished_at: None,
        steps: spec
            .steps
            .iter()
            .map(|s| StepRecord {
                id: s.id.clone(),
                tool: s.tool.clone(),
                operation: s.operation.clone(),
                depends_on: s.depends_on.clone(),
                state: StepState::Pending,
                attempts: 0,
                execution_ids: vec![],
                error: None,
            })
            .collect(),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    plans.cancels.lock().unwrap().insert(id.clone(), cancel.clone());
    plans.put(core, &plan);
    let core = core.clone();
    let first = plan.clone();
    std::thread::spawn(move || run(core, spec, first, cancel));
    Ok(plan)
}

/// Executa o plano até o fim (bloqueia). Usado pelo gateway dos agentes.
pub fn run_to_end(core: &Core, spec: PlanSpec, actor: Actor) -> Result<PlanRecord, String> {
    let started = start(core, spec, actor)?;
    // Espera simples: consulta o estado até terminar.
    loop {
        if let Some(p) = core.plans.get(&started.id) {
            if p.state != PlanState::Running {
                return Ok(p);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn run(core: Core, spec: PlanSpec, mut plan: PlanRecord, cancel: Arc<AtomicBool>) {
    let max_parallel = spec.max_parallel.unwrap_or(3).clamp(1, 8);
    let specs: HashMap<String, StepSpec> = spec.steps.iter().map(|s| (s.id.clone(), s.clone())).collect();
    let mut results: HashMap<String, ExecutionRecord> = HashMap::new();
    let (tx, rx) = mpsc::channel::<(String, ExecutionRecord, bool)>();
    let mut running = 0usize;

    loop {
        // Pula passos cujas dependências falharam (sem continueOnError).
        let mut changed = true;
        while changed {
            changed = false;
            let snapshot: HashMap<String, StepState> = plan.steps.iter().map(|s| (s.id.clone(), s.state)).collect();
            for s in plan.steps.iter_mut().filter(|s| s.state == StepState::Pending) {
                let blocked = s.depends_on.iter().any(|d| {
                    let st = snapshot[d];
                    let tolerant = specs[d].continue_on_error;
                    matches!(st, StepState::Skipped | StepState::Cancelled) || (st == StepState::Failed && !tolerant)
                });
                if blocked {
                    s.state = StepState::Skipped;
                    s.error = Some("dependência não concluída".into());
                    changed = true;
                }
            }
        }

        let cancelled = cancel.load(Ordering::SeqCst);
        if cancelled {
            for s in plan.steps.iter_mut().filter(|s| s.state == StepState::Pending) {
                s.state = StepState::Cancelled;
            }
        } else {
            let done: HashSet<String> = plan
                .steps
                .iter()
                .filter(|s| matches!(s.state, StepState::Succeeded | StepState::Failed))
                .map(|s| s.id.clone())
                .collect();
            let ready: Vec<String> = plan
                .steps
                .iter()
                .filter(|s| s.state == StepState::Pending && s.depends_on.iter().all(|d| done.contains(d)))
                .map(|s| s.id.clone())
                .take(max_parallel.saturating_sub(running))
                .collect();
            for sid in ready {
                let step = plan.steps.iter_mut().find(|s| s.id == sid).unwrap();
                step.state = StepState::Running;
                running += 1;
                let st = specs[&sid].clone();
                let params = match resolve(&Value::Object(st.params.clone()), &results) {
                    Value::Object(o) => o,
                    _ => Map::new(),
                };
                let deps: Vec<String> =
                    st.depends_on.iter().filter_map(|d| results.get(d).map(|r| r.id.clone())).collect();
                let req = ExecRequest {
                    tool_id: st.tool.clone(),
                    operation: st.operation.clone(),
                    params,
                    actor: Some(plan.actor.clone()),
                    plan_id: Some(plan.id.clone()),
                    step_id: Some(sid.clone()),
                    depends_on: deps,
                };
                let tx = tx.clone();
                let core = core.clone();
                let cancel = cancel.clone();
                let retries = st.retries;
                std::thread::spawn(move || {
                    let mut attempt = 0;
                    loop {
                        let rec = core.execute(req.clone());
                        let ok = rec.state == ExecState::Succeeded;
                        let retry = !ok
                            && attempt < retries
                            && !cancel.load(Ordering::SeqCst)
                            && matches!(rec.state, ExecState::Failed | ExecState::TimedOut);
                        let _ = tx.send((req.step_id.clone().unwrap(), rec, !retry));
                        if !retry {
                            break;
                        }
                        attempt += 1;
                        std::thread::sleep(std::time::Duration::from_millis(400 * attempt as u64));
                    }
                });
            }
        }
        core.plans.put(&core, &plan);

        if running == 0 {
            break;
        }
        let Ok((sid, rec, last)) = rx.recv() else { break };
        let step = plan.steps.iter_mut().find(|s| s.id == sid).unwrap();
        step.attempts += 1;
        if !step.execution_ids.contains(&rec.id) {
            step.execution_ids.push(rec.id.clone());
        }
        if last {
            running -= 1;
            step.state = match rec.state {
                ExecState::Succeeded => StepState::Succeeded,
                ExecState::Cancelled => StepState::Cancelled,
                _ => StepState::Failed,
            };
            step.error = rec.error.clone();
            results.insert(sid, rec);
        }
    }

    let any = |st: StepState| plan.steps.iter().any(|s| s.state == st);
    plan.state = if cancel.load(Ordering::SeqCst) {
        PlanState::Cancelled
    } else if any(StepState::Skipped) || plan.steps.iter().any(|s| s.state == StepState::Failed && !specs[&s.id].continue_on_error) {
        PlanState::Failed
    } else {
        PlanState::Succeeded
    };
    plan.finished_at = Some(now_ms());
    core.plans.cancels.lock().unwrap().remove(&plan.id);
    core.plans.put(&core, &plan);
}

// ---------------------------------------------------------------- comandos

#[tauri::command]
pub fn plans_start(core: State<'_, Core>, plan: PlanSpec) -> Result<PlanRecord, String> {
    start(core.inner(), plan, Actor { kind: ActorKind::User, name: "Você".into(), session: None })
}

#[tauri::command]
pub fn plans_list(core: State<'_, Core>) -> Vec<PlanRecord> {
    core.plans.list()
}

#[tauri::command]
pub fn plans_cancel(core: State<'_, Core>, id: String) -> bool {
    core.plans.cancel(core.inner(), &id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec(v: Value) -> PlanSpec {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn implicit_dependencies_and_cycles() {
        let mut p = spec(json!({"steps": [
            {"id": "a", "tool": "t", "operation": "o"},
            {"id": "b", "tool": "t", "operation": "o", "params": {"x": "${steps.a.json.path}"}}
        ]}));
        normalize(&mut p).unwrap();
        assert_eq!(p.steps[1].depends_on, vec!["a".to_string()]);

        let mut c = spec(json!({"steps": [
            {"id": "a", "tool": "t", "operation": "o", "dependsOn": ["b"]},
            {"id": "b", "tool": "t", "operation": "o", "dependsOn": ["a"]}
        ]}));
        assert!(normalize(&mut c).is_err());
    }

    #[test]
    fn resolves_references() {
        let rec: ExecutionRecord = serde_json::from_value(json!({
            "id": "x1", "toolId": "t", "toolName": "T", "operation": "o", "params": {}, "argv": [],
            "cwd": null, "actor": {"kind": "user", "name": "u"}, "planId": null, "stepId": null,
            "dependsOn": [], "state": "succeeded", "createdAt": 0, "startedAt": null, "finishedAt": null,
            "exitCode": 0, "stdout": "hello\n", "stderr": "", "truncated": false,
            "json": {"items": [{"name": "n1"}], "count": 3}, "artifacts": [], "error": null
        }))
        .unwrap();
        let mut results = HashMap::new();
        results.insert("a".to_string(), rec);
        assert_eq!(resolve(&json!("${steps.a.json.count}"), &results), json!(3));
        assert_eq!(resolve(&json!("say ${steps.a.stdout}!"), &results), json!("say hello!"));
        assert_eq!(resolve(&json!("${steps.a.json.items.0.name}"), &results), json!("n1"));
    }
}
