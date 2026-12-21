import { useEffect, useMemo, useRef, useState } from "react";
import { Splitter } from "../Splitter";
import { AgentGlyph, Icon } from "../Icons";
import { CentralWorkspace } from "../central/CentralWorkspace";
import { PermissionPrompt } from "../central/PermissionsPanel";
import { FlowGraph, KIND_LABEL, clock } from "./FlowGraph";
import { AdeTerminal } from "./AdeTerminal";
import { AgentCanvas } from "./AgentCanvas";
import { buildLanes, layoutFlow, type Lane, type Step } from "../../lib/flow";
import { monitorStore, setReadSessions, startMonitor } from "../../state/monitor";
import { detectAgents, sessionsStore, startSession } from "../../state/sessions";
import { initTools, toolsStore } from "../../state/tools";
import { projectStore } from "../../state/project";
import { openInEditor } from "../../state/editor";
import { loadJson, saveJson } from "../../lib/store";
import { pathKey, toRel } from "../../lib/paths";
import type { AgentInfo } from "../../lib/ipc";

type View = "canvas" | "flow" | "tools";
const KEY = "gv.ade";

/** Modo ADE: canvas de agentes; o fluxo e as ferramentas ficam em abas. */
export function AdeWorkspace() {
  const [prefs, setPrefs] = useState(() => loadJson(KEY, { view: "canvas" as View, recent: false, side: 420 }));
  useEffect(() => saveJson(KEY, prefs), [prefs]);
  const set = (p: Partial<typeof prefs>) => setPrefs((s) => ({ ...s, ...p }));
  const pending = toolsStore.use((s) => s.pending.length);

  const agentsLoaded = sessionsStore.use((s) => s.agentsLoaded);

  // Pedidos de autorização de agentes (MCP) precisam chegar em qualquer aba.
  useEffect(() => void initTools(), []);
  useEffect(() => {
    if (!agentsLoaded) void detectAgents();
  }, [agentsLoaded]);

  const tabs = (
    <div className="cx-seg" role="tablist" aria-label="Área do ADE">
      <button role="tab" aria-selected={prefs.view === "canvas"} className={prefs.view === "canvas" ? "on" : ""} onClick={() => set({ view: "canvas" })}>
        Canvas
      </button>
      <button role="tab" aria-selected={prefs.view === "flow"} className={prefs.view === "flow" ? "on" : ""} onClick={() => set({ view: "flow" })}>
        Fluxo
      </button>
      <button role="tab" aria-selected={prefs.view === "tools"} className={prefs.view === "tools" ? "on" : ""} onClick={() => set({ view: "tools" })}>
        Ferramentas
        {pending > 0 && <span className="notice-badge">{pending}</span>}
      </button>
    </div>
  );

  return (
    <div className="ade">
      {prefs.view === "tools" ? (
        <>
          <header className="ade-bar">{tabs}</header>
          <CentralWorkspace />
        </>
      ) : prefs.view === "canvas" ? (
        <>
          <header className="ade-bar">{tabs}</header>
          <AgentCanvas />
          <PermissionPrompt />
        </>
      ) : (
        <Flow tabs={tabs} recent={prefs.recent} side={prefs.side} set={set} />
      )}
    </div>
  );
}

function Flow(props: { tabs: React.ReactNode; recent: boolean; side: number; set: (p: { recent?: boolean; side?: number }) => void }) {
  const { tabs, recent, side, set } = props;
  const root = projectStore.use((s) => s.root);
  const scope = monitorStore.use((s) => s.scope);
  const readSessions = monitorStore.use((s) => s.readSessions);
  const processes = monitorStore.use((s) => s.processes);
  const sessions = monitorStore.use((s) => s.sessions);
  const events = monitorStore.use((s) => s.events);
  const loaded = monitorStore.use((s) => s.loaded);
  const error = monitorStore.use((s) => s.error);
  const agents = sessionsStore.use((s) => s.agents);
  const agentsLoaded = sessionsStore.use((s) => s.agentsLoaded);
  const [hiddenLanes, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [step, setStep] = useState<Step | null>(null);
  const [lane, setLane] = useState<string | null>(null);
  const [termId, setTermId] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now);
  const start = useRef(0);

  useEffect(() => {
    const stop = startMonitor();
    const tick = window.setInterval(() => setNow(Date.now()), 5000);
    return () => {
      stop();
      window.clearInterval(tick);
    };
  }, []);
  const lanes = useMemo(() => {
    const inScope = (cwd: string | null) => scope === "all" || (!!root && !!cwd && toRel(root, cwd) !== null);
    return buildLanes(sessions.filter((s) => inScope(s.cwd)), processes.filter((p) => inScope(p.cwd)), now, recent);
  }, [sessions, processes, scope, root, now, recent]);
  const layout = useMemo(
    () => layoutFlow(lanes.filter((l) => !hiddenLanes.has(l.key)), events, root),
    [lanes, hiddenLanes, events, root],
  );
  // O passo escolhido continua se atualizando (falha, contagem).
  const detail = step ? (layout.lanes.flatMap((l) => l.steps).find((s) => s.id === step.id) ?? step) : null;

  /** Terminal da IDE que corresponde à raia (mesmo agente, mesma pasta). */
  const terminalOf = (l: Lane) =>
    l.process && !l.process.fromIde
      ? undefined
      : sessionsStore
          .get()
          .sessions.filter((s) => s.agentId === l.agent && !!s.cwd && !!l.cwd && pathKey(s.cwd) === pathKey(l.cwd) && s.state === "running")
          .pop();

  const pickLane = (l: Lane) => {
    setLane(l.key);
    const t = terminalOf(l);
    if (t) setTermId(t.id);
  };
  const pickStep = (s: Step) => {
    setStep(s);
    const l = lanes.find((l) => l.key === s.lane);
    if (l) pickLane(l);
  };
  const launch = (a: AgentInfo) => setTermId(startSession(a, root));
  const toggle = (key: string) => {
    const next = new Set(hiddenLanes);
    if (!next.delete(key)) next.add(key);
    setHidden(next);
  };

  const external = lanes.find((l) => l.key === lane)?.process?.fromIde === false;
  const launchable = agents.filter((a) => a.path && a.kind === "agent");

  return (
    <>
      <header className="ade-bar">
        {tabs}
        <div className="cx-seg" role="tablist" aria-label="Escopo">
          <button className={scope === "project" ? "on" : ""} title={root ?? "Nenhum projeto aberto"} onClick={() => monitorStore.set({ scope: "project" })}>
            Este projeto
          </button>
          <button className={scope === "all" ? "on" : ""} onClick={() => monitorStore.set({ scope: "all" })}>
            Todos
          </button>
        </div>
        <span className="spacer" />
        <label className="mon-toggle" title="Mostra também as sessões encerradas das últimas 12 h.">
          <input type="checkbox" checked={recent} onChange={(e) => set({ recent: e.target.checked })} />
          Encerradas
        </label>
        <label className="mon-toggle" title="Lê os históricos que o Claude Code e o Codex gravam no disco. Desligado, mostra só os processos.">
          <input type="checkbox" checked={readSessions} onChange={(e) => setReadSessions(e.target.checked)} />
          Mostrar ações
        </label>
      </header>

      <div className="ade-body">
        <aside className="ade-agents">
          <h4>
            Agentes <span className="count">{lanes.length}</span>
          </h4>
          <ul>
            {lanes.map((l) => (
              <li key={l.key} className={lane === l.key ? "on" : ""}>
                <input type="checkbox" checked={!hiddenLanes.has(l.key)} aria-label={`Mostrar ${l.title} no fluxo`} onChange={() => toggle(l.key)} />
                <button onClick={() => pickLane(l)} title={l.title}>
                  <AgentGlyph id={l.agent} size={20} />
                  <span>{l.title}</span>
                  {l.process?.fromIde && <span className="cx-badge">IDE</span>}
                </button>
              </li>
            ))}
          </ul>
          <h4>Iniciar agente</h4>
          {!root ? (
            <p className="muted">Abra um projeto para iniciar um agente.</p>
          ) : launchable.length === 0 ? (
            <p className="muted">{agentsLoaded ? "Nenhum CLI de agente encontrado." : "Procurando CLIs…"}</p>
          ) : (
            launchable.map((a) => (
              <button key={a.id} className="ade-launch" onClick={() => launch(a)}>
                <AgentGlyph id={a.id} size={20} />
                <span>{a.name}</span>
                <Icon name="plus" size={13} />
              </button>
            ))
          )}
          {error && <div className="cx-error">{error}</div>}
        </aside>

        <main className="ade-main">
          {layout.lanes.length ? (
            <FlowGraph layout={layout} now={now} selected={step?.id ?? null} laneSelected={lane} onStep={pickStep} onLane={pickLane} />
          ) : (
            <div className="cx-graph-empty">
              <Icon name="orbit" size={28} />
              <p>{!loaded ? "Procurando agentes…" : lanes.length ? "Todos os agentes estão ocultos." : "Nenhum agente ativo."}</p>
              {loaded && !lanes.length && <p className="muted">Inicie um agente à esquerda ou rode um CLI em qualquer terminal dentro deste projeto.</p>}
            </div>
          )}
          {detail && (
            <section className="ade-detail" aria-label="Detalhes do passo">
              <header>
                <span className="ade-node-kind">
                  {detail.failed ? "falhou" : KIND_LABEL[detail.kind]} · {clock(detail.ts)}
                </span>
                <span className="spacer" />
                <button className="icon-btn" title="Fechar detalhes" onClick={() => setStep(null)}>
                  <Icon name="close" size={13} />
                </button>
              </header>
              <p>{detail.title}</p>
              {detail.files.map((f) => (
                <button key={f} className="cx-link" onClick={() => openInEditor(f)}>
                  {(root && toRel(root, f)) || f}
                </button>
              ))}
              {detail.detail && detail.detail !== detail.title && <pre className="cx-pre small">{detail.detail}</pre>}
              {detail.failed && detail.failed !== detail.detail && <pre className="cx-pre small">{detail.failed}</pre>}
            </section>
          )}
        </main>

        <aside className="ade-side" style={{ width: side }}>
          <Splitter axis="x" className="edge-left" onStart={() => (start.current = side)} onDrag={(d) => set({ side: Math.min(Math.max(start.current - d, 300), 760) })} />
          {external && <p className="ade-note muted">O agente selecionado foi aberto fora da IDE: só dá para acompanhar.</p>}
          <AdeTerminal id={termId} onPick={setTermId} />
        </aside>
      </div>
      <PermissionPrompt />
    </>
  );
}
