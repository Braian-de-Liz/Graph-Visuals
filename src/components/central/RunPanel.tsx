import { useEffect, useMemo, useState } from "react";
import { Icon } from "../Icons";
import type { PlanRecord, ToolParam } from "../../lib/toolsIpc";
import { cancelPlan, runOperation, selectExecution, startPlan, toolsStore } from "../../state/tools";
import { toast } from "../../state/ui";

const PLAN_EXAMPLE = `{
  "name": "Panorama do repositório",
  "maxParallel": 3,
  "steps": [
    {"id": "status", "tool": "git", "operation": "status"},
    {"id": "log", "tool": "git", "operation": "log", "params": {"count": 5}},
    {"id": "todo", "tool": "ripgrep", "operation": "search",
     "params": {"pattern": "TODO|FIXME", "max": 3}, "continueOnError": true},
    {"id": "ultimo", "tool": "git", "operation": "show",
     "params": {"rev": "HEAD"}, "dependsOn": ["status", "log"], "retries": 1}
  ]
}`;

/** Execução manual de uma operação e editor de fluxos (orquestração). */
export function RunPanel() {
  return (
    <div className="cx-run">
      <OperationForm />
      <PlanEditor />
      <PlanList />
    </div>
  );
}

function OperationForm() {
  const tools = toolsStore.use((s) => s.tools);
  const target = toolsStore.use((s) => s.runTarget);
  const available = useMemo(() => tools.filter((t) => t.available), [tools]);
  const [toolId, setToolId] = useState(target?.toolId ?? "");
  const [opId, setOpId] = useState(target?.operation ?? "");
  const [values, setValues] = useState<Record<string, unknown>>({});
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (target) {
      setToolId(target.toolId);
      setOpId(target.operation);
      setValues({});
    }
  }, [target]);

  const tool = available.find((t) => t.manifest.id === toolId) ?? null;
  const op = tool?.manifest.operations.find((o) => o.id === opId) ?? null;

  const submit = async () => {
    if (!tool || !op) return;
    const params: Record<string, unknown> = {};
    for (const p of op.params) {
      const v = values[p.name];
      if (v === undefined || v === "") continue;
      params[p.name] = v;
    }
    setBusy(true);
    await runOperation(tool.manifest.id, op.id, params);
    setBusy(false);
  };

  return (
    <section className="cx-card">
      <h4 className="cx-sub">Executar operação</h4>
      <div className="cx-form">
        <label>
          <span>Ferramenta</span>
          <select
            className="select"
            value={toolId}
            onChange={(e) => {
              setToolId(e.target.value);
              setOpId(available.find((t) => t.manifest.id === e.target.value)?.manifest.operations[0]?.id ?? "");
              setValues({});
            }}
          >
            <option value="">— escolher —</option>
            {available.map((t) => (
              <option key={t.manifest.id} value={t.manifest.id}>
                {t.manifest.name}
              </option>
            ))}
          </select>
        </label>
        {tool && (
          <label>
            <span>Operação</span>
            <select
              className="select"
              value={opId}
              onChange={(e) => {
                setOpId(e.target.value);
                setValues({});
              }}
            >
              {tool.manifest.operations.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.id}
                  {o.sensitive ? " (sensível)" : ""}
                </option>
              ))}
            </select>
          </label>
        )}
        {op?.description && <p className="muted">{op.description}</p>}
        {op?.params.map((p) => (
          <ParamField key={p.name} param={p} value={values[p.name]} onChange={(v) => setValues((s) => ({ ...s, [p.name]: v }))} />
        ))}
        <div className="row">
          <button className="btn btn-sm btn-primary" disabled={!op || busy} onClick={() => void submit()}>
            <Icon name="send" size={13} /> Executar
          </button>
          {op?.sensitive && <span className="muted small">Operação sensível: pedida por você, roda sem nova confirmação.</span>}
        </div>
      </div>
    </section>
  );
}

function ParamField({ param: p, value, onChange }: { param: ToolParam; value: unknown; onChange: (v: unknown) => void }) {
  const placeholder = p.default !== undefined && p.default !== null ? `padrão: ${String(p.default)}` : p.required ? "obrigatório" : "opcional";
  const label = (
    <span title={p.description}>
      {p.name}
      {p.required && <b className="cx-req">*</b>} <i className="muted">{p.type}</i>
    </span>
  );
  if (p.type === "boolean")
    return (
      <label className="cx-check">
        <input type="checkbox" checked={value === true} onChange={(e) => onChange(e.target.checked)} />
        {label}
      </label>
    );
  if (p.type === "enum")
    return (
      <label>
        {label}
        <select className="select" value={String(value ?? "")} onChange={(e) => onChange(e.target.value || undefined)}>
          <option value="">{placeholder}</option>
          {p.options.map((o) => (
            <option key={o}>{o}</option>
          ))}
        </select>
      </label>
    );
  return (
    <label>
      {label}
      <input
        className="cx-input"
        type={p.type === "number" ? "number" : "text"}
        value={String(value ?? "")}
        placeholder={p.type === "stringList" ? `${placeholder} · separado por espaços` : p.type.endsWith("ath") ? `${placeholder} · relativo ao projeto` : placeholder}
        spellCheck={false}
        onChange={(e) => onChange(p.type === "number" ? (e.target.value === "" ? undefined : Number(e.target.value)) : e.target.value)}
      />
      {p.description && <small className="muted">{p.description}</small>}
    </label>
  );
}

function PlanEditor() {
  const [text, setText] = useState(PLAN_EXAMPLE);
  const [open, setOpen] = useState(false);
  return (
    <section className="cx-card">
      <button className="cx-sub cx-toggle" onClick={() => setOpen(!open)} aria-expanded={open}>
        <Icon name="chevronRight" size={12} style={{ transform: open ? "rotate(90deg)" : undefined }} />
        Fluxo de operações
      </button>
      {open && (
        <>
          <p className="muted">
            Passos independentes rodam em paralelo. Use <code>{"${steps.ID.stdout}"}</code>,{" "}
            <code>{"${steps.ID.json.campo}"}</code> ou <code>{"${steps.ID.artifacts.0}"}</code> nos parâmetros para usar o
            resultado de outro passo (cria a dependência). <code>retries</code> e <code>continueOnError</code> controlam a
            recuperação de falhas.
          </p>
          <textarea className="cx-plan-text" value={text} spellCheck={false} onChange={(e) => setText(e.target.value)} />
          <div className="row">
            <button
              className="btn btn-sm btn-primary"
              onClick={() => {
                try {
                  void startPlan(JSON.parse(text));
                } catch (e) {
                  toast(`JSON inválido: ${(e as Error).message}`, "error");
                }
              }}
            >
              Iniciar fluxo
            </button>
            <button className="btn btn-sm" onClick={() => setText(PLAN_EXAMPLE)}>
              Exemplo
            </button>
          </div>
        </>
      )}
    </section>
  );
}

function PlanList() {
  const plans = toolsStore.use((s) => s.plans);
  if (!plans.length) return null;
  return (
    <section className="cx-card">
      <h4 className="cx-sub">Fluxos</h4>
      <ul className="cx-plans">
        {plans.slice(0, 12).map((p) => (
          <PlanRow key={p.id} plan={p} />
        ))}
      </ul>
    </section>
  );
}

function PlanRow({ plan }: { plan: PlanRecord }) {
  return (
    <li>
      <div className="row">
        <span className={`cx-dot ${plan.state === "succeeded" ? "ok" : plan.state === "running" ? "running" : "error"}`} />
        <strong>{plan.name}</strong>
        <span className="muted">{plan.actor.name}</span>
        <span className="spacer" />
        {plan.state === "running" && (
          <button className="btn btn-sm btn-danger" onClick={() => cancelPlan(plan.id)}>
            Cancelar
          </button>
        )}
      </div>
      <ol className="cx-steps">
        {plan.steps.map((s) => (
          <li key={s.id} className={s.state}>
            <button className="cx-link" disabled={!s.executionIds.length} onClick={() => selectExecution(s.executionIds[s.executionIds.length - 1])}>
              {s.id}
            </button>
            <span className="muted">
              {" "}
              {s.tool}·{s.operation} — {s.state}
              {s.attempts > 1 ? ` (${s.attempts} tentativas)` : ""}
              {s.dependsOn.length ? ` · após ${s.dependsOn.join(", ")}` : ""}
            </span>
          </li>
        ))}
      </ol>
    </li>
  );
}
