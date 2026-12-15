// Monitor de agentes (modo Agente central): processos de CLIs de agente em
// execução no computador e as ações lidas dos históricos que os próprios CLIs
// gravam no disco. Somente leitura: nada é enviado aos agentes. Veja
// src-tauri/src/agent_monitor.rs.
import { invoke } from "@tauri-apps/api/core";
import { createStore, loadJson, saveJson } from "../lib/store";

export interface AgentProcess {
  pid: number;
  agent: string;
  name: string;
  cwd: string | null;
  args: string[];
  started: number;
  /** % de um núcleo (pode passar de 100). */
  cpu: number;
  memory: number;
  fromIde: boolean;
}

export interface AgentSessionInfo {
  key: string;
  agent: string;
  id: string;
  cwd: string | null;
  title: string | null;
  file: string;
  started: number;
  last: number;
  events: number;
}

export type ActivityKind = "prompt" | "message" | "command" | "edit" | "write" | "read" | "search" | "web" | "task" | "plan" | "tool" | "error";

export interface ActivityEvent {
  seq: number;
  session: string;
  agent: string;
  ts: number;
  kind: ActivityKind;
  title: string;
  detail: string | null;
  files: string[];
  /** Id da chamada no histórico do CLI; numa falha, o da ação que falhou. */
  call: string | null;
}

interface MonitorSnapshot {
  processes: AgentProcess[];
  sessions: AgentSessionInfo[];
  events: ActivityEvent[];
  seq: number;
  cpus: number;
  sources: string[];
}

export type CentralView = "executions" | "monitor";

interface Prefs {
  view: CentralView;
  /** "project": só o que roda dentro do projeto aberto. */
  scope: "project" | "all";
  /** Ler as ações dos históricos dos CLIs (desligado = só processos). */
  readSessions: boolean;
}

interface MonitorState extends Prefs {
  processes: AgentProcess[];
  sessions: AgentSessionInfo[];
  events: ActivityEvent[];
  seq: number;
  cpus: number;
  sources: string[];
  /** Sessão aberta na linha do tempo (null = todas do escopo). */
  selected: string | null;
  loaded: boolean;
  error: string | null;
}

const KEY = "gv.monitor";
const MAX_EVENTS = 2000;
const INTERVAL = 2000;

export const monitorStore = createStore<MonitorState>({
  view: "executions",
  scope: "project",
  readSessions: true,
  ...loadJson<Partial<Prefs>>(KEY, {}),
  processes: [],
  sessions: [],
  events: [],
  seq: 0,
  cpus: 1,
  sources: [],
  selected: null,
  loaded: false,
  error: null,
});

monitorStore.subscribe(() => {
  const { view, scope, readSessions } = monitorStore.get();
  saveJson(KEY, { view, scope, readSessions } satisfies Prefs);
});

let busy = false;

async function poll() {
  if (busy) return;
  busy = true;
  const s = monitorStore.get();
  try {
    const snap = await invoke<MonitorSnapshot>("monitor_poll", { since: s.seq, readSessions: s.readSessions });
    // O backend recomeçou a contagem (leitura desligada e religada).
    const reset = snap.seq < s.seq;
    const base = reset ? [] : monitorStore.get().events;
    const events = snap.events.length ? [...base, ...snap.events].slice(-MAX_EVENTS) : base;
    monitorStore.set({
      processes: snap.processes,
      sessions: snap.sessions,
      events,
      seq: snap.seq,
      cpus: snap.cpus,
      sources: snap.sources,
      loaded: true,
      error: null,
    });
  } catch (e) {
    monitorStore.set({ loaded: true, error: String(e) });
  } finally {
    busy = false;
  }
}

/**
 * Consulta enquanto o modo Agente central está aberto (o painel Agentes no PC
 * e o grafo de execuções usam os mesmos dados); devolve a função que para.
 */
export function startMonitor(): () => void {
  void poll();
  const id = window.setInterval(() => {
    if (!document.hidden) void poll();
  }, INTERVAL);
  return () => window.clearInterval(id);
}

export function setReadSessions(on: boolean) {
  monitorStore.set(on ? { readSessions: true } : { readSessions: false, events: [], selected: null });
  void poll();
}
