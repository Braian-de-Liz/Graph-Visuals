import { useMemo, useState } from "react";
import { Icon } from "../Icons";
import { FINAL_STATES, type ExecutionRecord } from "../../lib/toolsIpc";
import { cancelExecution, clearHistory, runOperation, selectExecution, toolsStore } from "../../state/tools";
import { openInEditor } from "../../state/editor";
import { revealInOs } from "../../lib/ipc";
import { AGENT_NAME, STATE_LABEL } from "./ExecutionGraph";
import { monitorStore } from "../../state/monitor";
import { projectStore } from "../../state/project";
import { baseName, toRel } from "../../lib/paths";

type OutTab = "stdout" | "stderr" | "json";

/** Execution Inspector: origem, argumentos, tempos, estado, saídas e artefatos. */
export function ExecutionInspector() {
  const executions = toolsStore.use((s) => s.executions);
  const selectedId = toolsStore.use((s) => s.selectedExecId);
  const plans = toolsStore.use((s) => s.plans);
  const exec = executions.find((e) => e.id === selectedId) ?? null;

  if (selectedId?.startsWith("obs:")) return <ObservedInspector seq={Number(selectedId.slice(4))} />;
  if (!exec) return <HistoryList executions={executions} />;
  const plan = exec.planId ? plans.find((p) => p.id === exec.planId) : null;
  const active = !FINAL_STATES.includes(exec.state);

  return (
    <div className="cx-inspector">
      <div className="cx-insp-head">
        <button className="icon-btn" title="Voltar ao histórico" onClick={() => selectExecution(null)}>
          <Icon name="chevronRight" style={{ transform: "rotate(180deg)" }} />
        </button>
        <div className="cx-insp-title">
          <strong>
            {exec.toolName} · {exec.operation}
          </strong>
          <span className={`cx-state ${exec.state}`}>{STATE_LABEL[exec.state]}</span>
        </div>
        <span className="spacer" />
        {active ? (
          <button className="btn btn-sm btn-danger" onClick={() => cancelExecution(exec.id)}>
            Cancelar
          </button>
        ) : (
          <button className="btn btn-sm" title="Executar de novo com os mesmos parâmetros (como você)" onClick={() => void runOperation(exec.toolId, exec.operation, exec.params)}>
            Reexecutar
          </button>
        )}
      </div>

      {exec.error && <p className="cx-error">{exec.error}</p>}

      <dl className="cx-meta">
        <dt>Execução</dt>
        <dd>
          <code>{exec.id}</code>
        </dd>
        <dt>Pedido por</dt>
        <dd>
          {exec.actor.name} <span className="muted">({exec.actor.kind === "agent" ? "agente" : "interface"})</span>
        </dd>
        {plan && (
          <>
            <dt>Fluxo</dt>
            <dd>
              {plan.name} · passo <code>{exec.stepId}</code>
            </dd>
          </>
        )}
        {!!exec.dependsOn.length && (
          <>
            <dt>Depende de</dt>
            <dd>
              {exec.dependsOn.map((d) => (
                <button key={d} className="cx-link" onClick={() => selectExecution(d)}>
                  {d}
                </button>
              ))}
            </dd>
          </>
        )}
        <dt>Criada</dt>
        <dd>{new Date(exec.createdAt).toLocaleTimeString("pt-BR")}</dd>
        <dt>Duração</dt>
        <dd>{exec.startedAt ? `${(((exec.finishedAt ?? Date.now()) - exec.startedAt) / 1000).toFixed(2)} s` : "—"}</dd>
        <dt>Código</dt>
        <dd>{exec.exitCode ?? "—"}</dd>
        <dt>Diretório</dt>
        <dd title={exec.cwd ?? ""}>{exec.cwd ?? "—"}</dd>
      </dl>

      <h4 className="cx-sub">Argumentos</h4>
      {Object.keys(exec.params).length > 0 && <pre className="cx-pre small">{JSON.stringify(exec.params, null, 2)}</pre>}
      <pre className="cx-pre small cx-argv">{exec.argv.map(quote).join(" ") || "—"}</pre>

      {!!exec.artifacts.length && (
        <>
          <h4 className="cx-sub">Arquivos produzidos</h4>
          <ArtifactRows exec={exec} />
        </>
      )}

      <Outputs exec={exec} />
    </div>
  );
}

export function ArtifactRows({ exec }: { exec: ExecutionRecord }) {
  return (
    <ul className="cx-artifacts">
      {exec.artifacts.map((a) => (
        <li key={a.path}>
          <Icon name="file" size={13} />
          <button className="cx-link" title={a.path} onClick={() => openInEditor(a.path)}>
            {a.rel}
          </button>
          <span className="muted">{size(a.size)}</span>
          <span className="cx-badge">{a.origin === "declared" ? "declarado" : "informado"}</span>
          <button className="icon-btn" title="Revelar no sistema" onClick={() => void revealInOs(a.path)}>
            <Icon name="folderOpen" size={13} />
          </button>
        </li>
      ))}
    </ul>
  );
}

function Outputs({ exec }: { exec: ExecutionRecord }) {
  const hasJson = exec.json !== null && exec.json !== undefined;
  const [tab, setTab] = useState<OutTab>(hasJson ? "json" : "stdout");
  const text = useMemo(() => {
    if (tab === "json") return hasJson ? JSON.stringify(exec.json, null, 2) : "";
    return tab === "stdout" ? exec.stdout : exec.stderr;
  }, [tab, exec.json, exec.stdout, exec.stderr, hasJson]);
  return (
    <div className="cx-outputs">
      <div className="cx-seg">
        <button className={tab === "stdout" ? "on" : ""} onClick={() => setTab("stdout")}>
          Saída{exec.stdout ? ` · ${lines(exec.stdout)}` : ""}
        </button>
        <button className={tab === "stderr" ? "on" : ""} onClick={() => setTab("stderr")}>
          Erros{exec.stderr ? ` · ${lines(exec.stderr)}` : ""}
        </button>
        <button className={tab === "json" ? "on" : ""} disabled={!hasJson} onClick={() => setTab("json")}>
          JSON
        </button>
        <span className="spacer" />
        <button className="icon-btn" title="Copiar" onClick={() => void navigator.clipboard.writeText(text)}>
          <Icon name="copy" size={13} />
        </button>
      </div>
      <pre className="cx-pre">{text || <span className="muted">(vazio)</span>}</pre>
      {exec.truncated && <p className="muted small">Saída cortada (limite de captura).</p>}
    </div>
  );
}

function HistoryList({ executions }: { executions: ExecutionRecord[] }) {
  if (!executions.length)
    return <p className="panel-empty">Selecione uma execução no grafo para inspecioná-la. O histórico aparece aqui.</p>;
  return (
    <div className="cx-history">
      <div className="row">
        <span className="eyebrow">Histórico</span>
        <span className="spacer" />
        <button className="btn btn-sm" onClick={() => void clearHistory()}>
          Limpar concluídas
        </button>
      </div>
      <ul>
        {executions.map((e) => (
          <li key={e.id}>
            <button onClick={() => selectExecution(e.id)}>
              <span className={`cx-dot ${dotOf(e)}`} />
              <span className="cx-h-op">
                {e.toolName} · {e.operation}
              </span>
              <span className="muted">{e.actor.name}</span>
              <time className="muted">{new Date(e.createdAt).toLocaleTimeString("pt-BR")}</time>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

export const dotOf = (e: ExecutionRecord) =>
  e.state === "succeeded" ? "ok" : e.state === "running" || e.state === "queued" ? "running" : e.state === "awaitingPermission" ? "warn" : "error";

const quote = (a: string) => (/[\s"'$`\\]/.test(a) || a === "" ? `"${a.replace(/(["\\$`])/g, "\\$1")}"` : a);
const lines = (s: string) => s.split("\n").filter(Boolean).length;
export const size = (n: number) => (n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`);

const OBS_KIND: Record<string, string> = {
  command: "Comando",
  edit: "Edição",
  write: "Gravação",
  read: "Leitura",
  search: "Busca",
  web: "Web",
  task: "Subagente",
  plan: "Plano",
  tool: "Ferramenta",
};

/**
 * Ação observada no histórico de um CLI de agente. Só leitura: não há como
 * cancelar nem reexecutar, porque a ação não passou pela IDE.
 */
function ObservedInspector({ seq }: { seq: number }) {
  const events = monitorStore.use((s) => s.events);
  const sessions = monitorStore.use((s) => s.sessions);
  const root = projectStore.use((s) => s.root);
  const ev = events.find((e) => e.seq === seq);
  const back = (
    <button className="icon-btn" title="Voltar ao histórico" onClick={() => selectExecution(null)}>
      <Icon name="chevronRight" style={{ transform: "rotate(180deg)" }} />
    </button>
  );
  if (!ev) {
    return (
      <div className="cx-inspector">
        <div className="cx-insp-head">
          {back}
          <span className="muted">Essa ação saiu da memória do monitor.</span>
        </div>
      </div>
    );
  }
  const sess = sessions.find((s) => s.key === ev.session);
  const fail = ev.call ? events.find((e) => e.kind === "error" && e.session === ev.session && e.call === ev.call) : undefined;
  const state = fail ? "failed" : "succeeded";
  return (
    <div className="cx-inspector">
      <div className="cx-insp-head">
        {back}
        <div className="cx-insp-title">
          <strong>{ev.title}</strong>
          <span className={`cx-state ${state}`}>{fail ? "falhou" : "observada"}</span>
        </div>
      </div>

      <dl className="cx-meta">
        <dt>Agente</dt>
        <dd>{(AGENT_NAME[ev.agent] ?? ev.agent) + (sess?.title ? ` · ${sess.title}` : "")}</dd>
        <dt>Tipo</dt>
        <dd>{OBS_KIND[ev.kind] ?? ev.kind}</dd>
        <dt>Quando</dt>
        <dd>{new Date(ev.ts).toLocaleString("pt-BR")}</dd>
        {sess?.cwd && (
          <>
            <dt>Pasta</dt>
            <dd title={sess.cwd}>{baseName(sess.cwd)}</dd>
          </>
        )}
        <dt>Origem</dt>
        <dd className="muted" title={sess?.file}>
          histórico do CLI (só leitura)
        </dd>
      </dl>

      {ev.files.length > 0 && (
        <>
          <h4 className="cx-sub">Arquivos</h4>
          <ul className="cx-artifacts">
            {ev.files.map((f) => {
              const rel = root ? toRel(root, f) : null;
              return (
                <li key={f}>
                  {rel ? (
                    <button className="cx-link" onClick={() => openInEditor(f)} title="Abrir no editor">
                      {rel}
                    </button>
                  ) : (
                    <span title={f}>{f}</span>
                  )}
                </li>
              );
            })}
          </ul>
        </>
      )}
      {ev.detail && (
        <>
          <h4 className="cx-sub">{ev.kind === "command" ? "Comando" : "Detalhes"}</h4>
          <pre className="cx-pre small">{ev.detail}</pre>
        </>
      )}
      {fail?.detail && (
        <>
          <h4 className="cx-sub">Erro</h4>
          <pre className="cx-error">{fail.detail}</pre>
        </>
      )}
      <p className="muted cx-obs-note">
        Ação feita pelo agente fora da IDE e lida do histórico que o CLI grava. A IDE não pode reexecutá-la nem cancelá-la.
      </p>
    </div>
  );
}
