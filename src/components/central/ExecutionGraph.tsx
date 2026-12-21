import { useMemo, useState } from "react";
import { Icon } from "../Icons";
import type { ExecState, ExecutionRecord, PlanRecord } from "../../lib/toolsIpc";
import { cancelPlan, selectExecution, toolsStore } from "../../state/tools";
import { CentralViewSwitch } from "./AgentMonitor";
import { monitorStore, type ActivityEvent, type ActivityKind, type AgentSessionInfo } from "../../state/monitor";
import { projectStore } from "../../state/project";
import { toRel } from "../../lib/paths";

export const STATE_LABEL: Record<ExecState, string> = {
  queued: "na fila",
  awaitingPermission: "aguardando autorização",
  running: "em execução",
  succeeded: "concluída",
  failed: "falhou",
  cancelled: "cancelada",
  timedOut: "tempo esgotado",
  denied: "negada",
};

const W = 960;
const ROW = 46;
const TOP = 34;
const ACTOR_X = 110;
const TOOL_X = W - 110;
const EXEC_X0 = 330;
const LEVEL_DX = 74;

type Filter = "all" | "agents" | "plans" | "observed";

const FILTER_LABEL: Record<Filter, string> = { all: "Todas", agents: "Agentes", plans: "Fluxos", observed: "Observadas" };

/**
 * Nó de execução do grafo. Vem de uma execução do Tool Execution System (MCP
 * ou interface) ou de uma ação observada no histórico de um CLI de agente
 * (comando, edição, leitura…), lida pelo monitor de agentes.
 */
interface Item {
  id: string;
  createdAt: number;
  dependsOn: string[];
  actorKey: string;
  actorLabel: string;
  toolKey: string;
  toolLabel: string;
  op: string;
  sub: string;
  state: ExecState;
  tip: string;
  observed: boolean;
  fromAgent: boolean;
  inPlan: boolean;
}

/** Ferramenta (coluna da direita) de cada tipo de ação observada. */
const OBSERVED_TOOL: Partial<Record<ActivityKind, string>> = {
  command: "Terminal",
  edit: "Edição de arquivos",
  write: "Edição de arquivos",
  read: "Leitura de arquivos",
  search: "Busca",
  web: "Web",
  task: "Subagentes",
  plan: "Plano",
};

export const AGENT_NAME: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  copilot: "Copilot",
  opencode: "OpenCode",
  kiro: "Kiro",
  antigravity: "Antigravity",
};

const fromExecution = (e: ExecutionRecord): Item => ({
  id: e.id,
  createdAt: e.createdAt,
  dependsOn: e.dependsOn,
  actorKey: `a:${actorKey(e)}`,
  actorLabel: e.actor.name,
  toolKey: `t:${e.toolId}`,
  toolLabel: e.toolName,
  op: e.stepId ? `${e.stepId} · ${e.operation}` : e.operation,
  sub: STATE_LABEL[e.state] + duration(e),
  state: e.state,
  tip: `${e.toolName} · ${e.operation} — ${STATE_LABEL[e.state]}${e.error ? `\n${e.error}` : ""}`,
  observed: false,
  fromAgent: e.actor.kind === "agent",
  inPlan: !!e.planId,
});

/** Ações observadas que viram nós (pedidos, respostas e falhas não). */
export function observedItems(events: ActivityEvent[], sessions: AgentSessionInfo[], inScope: (cwd: string | null) => boolean) {
  const bySession = new Map(sessions.map((s) => [s.key, s]));
  const failed = new Map<string, ActivityEvent>();
  for (const e of events) if (e.kind === "error" && e.call) failed.set(`${e.session}|${e.call}`, e);
  const out: Item[] = [];
  for (const e of events) {
    if (e.kind === "prompt" || e.kind === "message" || e.kind === "error") continue;
    // Chamadas ao próprio gateway já aparecem como execuções reais.
    if (e.kind === "tool" && e.title.includes("graph-visuals")) continue;
    const sess = bySession.get(e.session);
    if (!sess || !inScope(sess.cwd)) continue;
    const fail = e.call ? failed.get(`${e.session}|${e.call}`) : undefined;
    const agent = AGENT_NAME[e.agent] ?? e.agent;
    const time = new Date(e.ts).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
    out.push({
      id: `obs:${e.seq}`,
      createdAt: e.ts,
      dependsOn: [],
      actorKey: `o:${e.session}`,
      actorLabel: sess.title ? `${agent} · ${sess.title}` : agent,
      toolKey: e.kind === "tool" ? `k:tool:${e.title}` : `k:${OBSERVED_TOOL[e.kind] ?? e.kind}`,
      toolLabel: e.kind === "tool" ? e.title : (OBSERVED_TOOL[e.kind] ?? e.kind),
      op: e.title,
      sub: `${fail ? "falhou" : "observada"} · ${time}`,
      state: fail ? "failed" : "succeeded",
      tip: `${agent} — ${e.title}${fail?.detail ? `\n${fail.detail.slice(0, 300)}` : ""}`,
      observed: true,
      fromAgent: true,
      inPlan: false,
    });
  }
  return out;
}

interface Node {
  key: string;
  x: number;
  y: number;
}

/**
 * Execution Graph: agentes (esquerda) → execuções (centro, em ordem de
 * chegada; passos de um fluxo recuam conforme a profundidade) → ferramentas
 * (direita). Linhas tracejadas douradas ligam execuções dependentes.
 */
export function ExecutionGraph() {
  const executions = toolsStore.use((s) => s.executions);
  const plans = toolsStore.use((s) => s.plans);
  const selected = toolsStore.use((s) => s.selectedExecId);
  const [filter, setFilter] = useState<Filter>("all");
  const [limit, setLimit] = useState(40);
  const [hover, setHover] = useState<string | null>(null);
  const root = projectStore.use((s) => s.root);
  const scope = monitorStore.use((s) => s.scope);
  const readSessions = monitorStore.use((s) => s.readSessions);
  const events = monitorStore.use((s) => s.events);
  const sessions = monitorStore.use((s) => s.sessions);

  const items = useMemo(() => {
    const inScope = (cwd: string | null) => scope === "all" || (!!root && !!cwd && toRel(root, cwd) !== null);
    const observed = readSessions ? observedItems(events, sessions, inScope) : [];
    return [...executions.map(fromExecution), ...observed].sort((a, b) => b.createdAt - a.createdAt);
  }, [executions, events, sessions, root, scope, readSessions]);
  const observedCount = useMemo(() => items.filter((i) => i.observed).length, [items]);
  const layout = useMemo(() => buildLayout(items, filter, limit), [items, filter, limit]);
  const running = plans.filter((p) => p.state === "running");
  const height = Math.max(260, TOP + layout.execs.length * ROW + 20);
  const focus = hover ?? selected;
  const linked = useMemo(() => {
    if (!focus) return null;
    const e = layout.byId.get(focus);
    if (!e) return null;
    const set = new Set<string>([`x:${e.id}`, e.actorKey, e.toolKey, ...e.dependsOn.map((d) => `x:${d}`)]);
    for (const other of layout.execs) if (other.dependsOn.includes(e.id)) set.add(`x:${other.id}`);
    return set;
  }, [focus, layout]);
  const dim = (k: string) => (linked && !linked.has(k) ? " dim" : "");

  return (
    <section className="cx-graph">
      <header className="cx-head">
        <CentralViewSwitch view="executions" />
        <span className="count">{items.length}</span>
        <div className="cx-seg" role="tablist">
          {(["all", "agents", "plans", "observed"] as Filter[]).map((f) => (
            <button
              key={f}
              className={filter === f ? "on" : ""}
              onClick={() => setFilter(f)}
              title={f === "observed" ? "Ações lidas dos históricos dos CLIs (comandos, edições, leituras…), de qualquer terminal" : undefined}
            >
              {FILTER_LABEL[f]}
              {f === "observed" && observedCount > 0 && <span className="count">{observedCount}</span>}
            </button>
          ))}
        </div>
        <span className="spacer" />
        {running.map((p) => (
          <PlanChip key={p.id} plan={p} />
        ))}
        <Legend />
      </header>
      <div className="cx-graph-body">
        {layout.execs.length === 0 ? (
          <div className="cx-graph-empty">
            <Icon name="orbit" size={28} />
            <p>Nenhuma execução ainda.</p>
            <p className="muted">
              Execute uma operação no painel de ferramentas ou peça ao agente central: cada chamada aparece aqui como um nó
              ligando o agente à ferramenta. Comandos, edições e leituras dos agentes do Claude Code, Codex, Kiro CLI e Antigravity neste projeto
              também aparecem, como ações observadas{readSessions ? "" : " (ligue “Mostrar ações” em Agentes no PC)"}.
            </p>
          </div>
        ) : (
          <svg viewBox={`0 0 ${W} ${height}`} width="100%" height={height} className="cx-svg" role="img" aria-label="Grafo de execuções">
            <text x={ACTOR_X} y={16} className="cx-col">QUEM PEDIU</text>
            <text x={(EXEC_X0 + TOOL_X) / 2 - 40} y={16} className="cx-col">EXECUÇÕES</text>
            <text x={TOOL_X} y={16} className="cx-col">FERRAMENTAS</text>

            {layout.execs.map((e) => {
              const p = layout.pos.get(`x:${e.id}`)!;
              const a = layout.pos.get(e.actorKey)!;
              const t = layout.pos.get(e.toolKey)!;
              return (
                <g key={`l${e.id}`}>
                  <path d={curve(a.x + 70, a.y, p.x - 10, p.y)} className={`cx-edge${dim(`x:${e.id}`)}`} />
                  <path d={curve(p.x + 150, p.y, t.x - 70, t.y)} className={`cx-edge${dim(`x:${e.id}`)}`} />
                </g>
              );
            })}
            {layout.execs.flatMap((e) =>
              e.dependsOn
                .map((d) => layout.pos.get(`x:${d}`))
                .filter((d): d is Node => !!d)
                .map((d) => {
                  const p = layout.pos.get(`x:${e.id}`)!;
                  return <path key={`d${e.id}${d.key}`} d={depCurve(d.x, d.y, p.x, p.y)} className={`cx-edge dep${dim(`x:${e.id}`)}`} />;
                }),
            )}

            {layout.actors.map((a) => (
              <g key={a.key} className={`cx-node actor${a.key.startsWith("o:") ? " observed" : ""}${dim(a.key)}`} transform={`translate(${a.x},${a.y})`}>
                <rect x={-70} y={-15} width={140} height={30} rx={15} />
                <text textAnchor="middle" dy={4}>
                  {clipText(a.label, 19)}
                </text>
                <title>{a.label}</title>
              </g>
            ))}
            {layout.tools.map((t) => (
              <g key={t.key} className={`cx-node tool${t.key.startsWith("k:") ? " observed" : ""}${dim(t.key)}`} transform={`translate(${t.x},${t.y})`}>
                <rect x={-70} y={-15} width={140} height={30} rx={7} />
                <text textAnchor="middle" dy={4}>
                  {clipText(t.label, 19)}
                </text>
                <title>{t.label}</title>
              </g>
            ))}
            {layout.execs.map((e) => {
              const p = layout.pos.get(`x:${e.id}`)!;
              return (
                <g
                  key={e.id}
                  className={`cx-node exec ${e.state}${e.observed ? " observed" : ""}${selected === e.id ? " selected" : ""}${dim(`x:${e.id}`)}`}
                  transform={`translate(${p.x},${p.y})`}
                  onClick={() => selectExecution(e.id)}
                  onMouseEnter={() => setHover(e.id)}
                  onMouseLeave={() => setHover(null)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(ev) => (ev.key === "Enter" || ev.key === " ") && selectExecution(e.id)}
                >
                  <rect x={-10} y={-16} width={160} height={32} rx={8} />
                  <circle cx={4} cy={0} r={4.5} className="cx-state-dot" />
                  <text x={16} dy={-2} className="cx-exec-op">
                    {clipText(e.op, 18)}
                  </text>
                  <text x={16} dy={11} className="cx-exec-sub">
                    {e.sub}
                  </text>
                  <title>{e.tip}</title>
                </g>
              );
            })}
          </svg>
        )}
        {layout.hidden > 0 && (
          <button className="btn btn-sm cx-more" onClick={() => setLimit(limit + 40)}>
            Mostrar mais {Math.min(40, layout.hidden)} de {layout.hidden} anteriores
          </button>
        )}
      </div>
    </section>
  );
}

function PlanChip({ plan }: { plan: PlanRecord }) {
  const done = plan.steps.filter((s) => s.state !== "pending" && s.state !== "running").length;
  return (
    <span className="cx-plan-chip" title={plan.steps.map((s) => `${s.id}: ${s.state}`).join("\n")}>
      <span className="cx-dot running" />
      {clipText(plan.name, 22)} · {done}/{plan.steps.length}
      <button className="icon-btn" title="Cancelar fluxo" onClick={() => cancelPlan(plan.id)}>
        <Icon name="stop" size={12} />
      </button>
    </span>
  );
}

function Legend() {
  return (
    <span className="cx-legend">
      <span><i className="cx-dot ok" />concluída</span>
      <span title="Lida do histórico do CLI, sem passar pela IDE"><i className="cx-obs-swatch" />observada</span>
      <span><i className="cx-dot running" />ativa</span>
      <span><i className="cx-dot warn" />aguardando</span>
      <span><i className="cx-dot error" />falha</span>
    </span>
  );
}

const actorKey = (e: ExecutionRecord) => `${e.actor.kind}:${e.actor.name}`;

function buildLayout(all: Item[], filter: Filter, limit: number) {
  const filtered = all.filter((e) =>
    filter === "agents" ? e.fromAgent : filter === "plans" ? e.inPlan : filter === "observed" ? e.observed : true,
  );
  const recent = filtered.slice(0, limit);
  const execs = recent.slice().sort((a, b) => a.createdAt - b.createdAt);
  const byId = new Map(execs.map((e) => [e.id, e]));

  // Profundidade dentro do fluxo (recuo horizontal).
  const level = new Map<string, number>();
  const depth = (e: Item, guard = 0): number => {
    if (level.has(e.id)) return level.get(e.id)!;
    const deps = e.dependsOn.map((d) => byId.get(d)).filter((d): d is Item => !!d);
    const v = guard > 20 || !deps.length ? 0 : 1 + Math.max(...deps.map((d) => depth(d, guard + 1)));
    level.set(e.id, v);
    return v;
  };

  const pos = new Map<string, Node>();
  execs.forEach((e, i) => {
    const x = EXEC_X0 + Math.min(depth(e), 4) * LEVEL_DX;
    pos.set(`x:${e.id}`, { key: `x:${e.id}`, x, y: TOP + 16 + i * ROW });
  });

  const group = (keyOf: (e: Item) => string, labelOf: (e: Item) => string, x: number) => {
    const ys = new Map<string, { ys: number[]; label: string }>();
    for (const e of execs) {
      const k = keyOf(e);
      const g = ys.get(k) ?? { ys: [], label: labelOf(e) };
      g.ys.push(pos.get(`x:${e.id}`)!.y);
      ys.set(k, g);
    }
    // Centro do grupo, depois afasta os que se sobrepõem.
    const nodes = [...ys.entries()]
      .map(([k, g]) => ({ key: k, label: g.label, x, y: g.ys.reduce((a, b) => a + b, 0) / g.ys.length }))
      .sort((a, b) => a.y - b.y);
    for (let i = 1; i < nodes.length; i++) nodes[i].y = Math.max(nodes[i].y, nodes[i - 1].y + 38);
    for (const n of nodes) pos.set(n.key, n);
    return nodes;
  };
  const actors = group((e) => e.actorKey, (e) => e.actorLabel, ACTOR_X);
  const tools = group((e) => e.toolKey, (e) => e.toolLabel, TOOL_X);
  return { execs, byId, pos, actors, tools, hidden: filtered.length - recent.length };
}

const curve = (x1: number, y1: number, x2: number, y2: number) => {
  const mx = (x1 + x2) / 2;
  return `M${x1},${y1} C${mx},${y1} ${mx},${y2} ${x2},${y2}`;
};

const depCurve = (x1: number, y1: number, x2: number, y2: number) =>
  `M${x1 - 10},${y1} C${x1 - 46},${y1} ${x2 - 46},${y2} ${x2 - 10},${y2}`;

const clipText = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);

function duration(e: ExecutionRecord) {
  if (!e.startedAt) return "";
  const end = e.finishedAt ?? Date.now();
  const ms = Math.max(0, end - e.startedAt);
  return ms < 1000 ? ` · ${ms} ms` : ` · ${(ms / 1000).toFixed(ms < 10_000 ? 1 : 0)} s`;
}
