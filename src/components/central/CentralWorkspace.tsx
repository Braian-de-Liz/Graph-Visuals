import { useEffect, useRef, useState } from "react";
import { Splitter } from "../Splitter";
import { ToolRegistryPanel } from "./ToolRegistryPanel";
import { ExecutionGraph } from "./ExecutionGraph";
import { AgentMonitor } from "./AgentMonitor";
import { monitorStore, startMonitor } from "../../state/monitor";
import { ExecutionInspector } from "./ExecutionInspector";
import { ArtifactExplorer } from "./ArtifactExplorer";
import { RunPanel } from "./RunPanel";
import { PermissionPrompt, PermissionsPanel } from "./PermissionsPanel";
import { CentralAgentConsole } from "./CentralAgentConsole";
import { initTools, toolsStore, type CentralTab } from "../../state/tools";
import { detectAgents, sessionsStore } from "../../state/sessions";
import { loadJson, saveJson } from "../../lib/store";

const TABS: { id: CentralTab; label: string }[] = [
  { id: "inspector", label: "Inspetor" },
  { id: "artifacts", label: "Artefatos" },
  { id: "run", label: "Executar" },
  { id: "permissions", label: "Permissões" },
];

const KEY = "gv.central.layout";
const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));

/**
 * Modo "Agente central": catálogo de ferramentas à esquerda, grafo de
 * execuções e agente central no centro, inspeção à direita.
 */
export function CentralWorkspace() {
  const tab = toolsStore.use((s) => s.tab);
  const pending = toolsStore.use((s) => s.pending.length);
  const agentsLoaded = sessionsStore.use((s) => s.agentsLoaded);
  const view = monitorStore.use((s) => s.view);
  const [size, setSize] = useState(() => loadJson(KEY, { left: 300, right: 380, console: 320 }));
  const start = useRef(0);
  const mainRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void initTools();
    if (!agentsLoaded) void detectAgents();
  }, [agentsLoaded]);
  useEffect(() => saveJson(KEY, size), [size]);
  // Processos e ações dos agentes: alimentam o painel Agentes no PC e o grafo.
  useEffect(() => startMonitor(), []);

  return (
    <div className="central" style={{ gridTemplateColumns: `${size.left}px minmax(0, 1fr) ${size.right}px` }}>
      <aside className="central-left">
        <ToolRegistryPanel />
        <Splitter axis="x" className="edge-right" onStart={() => (start.current = size.left)} onDrag={(d) => setSize((s) => ({ ...s, left: clamp(start.current + d, 240, 520) }))} />
      </aside>

      <main className="central-main" ref={mainRef}>
        {view === "monitor" ? <AgentMonitor /> : <ExecutionGraph />}
        <Splitter
          axis="y"
          onStart={() => (start.current = size.console)}
          onDrag={(d) => setSize((s) => ({ ...s, console: clamp(start.current - d, 160, (mainRef.current?.clientHeight ?? 800) - 180) }))}
        />
        <div className="central-console" style={{ height: size.console }}>
          <CentralAgentConsole />
        </div>
      </main>

      <aside className="central-right">
        <Splitter axis="x" className="edge-left" onStart={() => (start.current = size.right)} onDrag={(d) => setSize((s) => ({ ...s, right: clamp(start.current - d, 300, 640) }))} />
        <nav className="cx-tabs" role="tablist">
          {TABS.map((t) => (
            <button key={t.id} role="tab" aria-selected={tab === t.id} className={tab === t.id ? "on" : ""} onClick={() => toolsStore.set({ tab: t.id })}>
              {t.label}
              {t.id === "permissions" && pending > 0 && <span className="notice-badge">{pending}</span>}
            </button>
          ))}
        </nav>
        <div className="cx-tab-body">
          {tab === "inspector" && <ExecutionInspector />}
          {tab === "artifacts" && <ArtifactExplorer />}
          {tab === "run" && <RunPanel />}
          {tab === "permissions" && <PermissionsPanel />}
        </div>
      </aside>
      <PermissionPrompt />
    </div>
  );
}
