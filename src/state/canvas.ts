// Canvas do modo ADE: terminais de agentes e notas num plano livre, ligados por
// cabos. Os cabos são só visuais (mostram quem trabalha com o quê): nada passa
// por eles, e os agentes iniciam sem argumentos, como na Bancada.
import { createStore, loadJson, saveJson } from "../lib/store";
import { pathKey } from "../lib/paths";
import type { AgentInfo } from "../lib/ipc";
import { projectStore } from "./project";
import { closeSession, sessionsStore, startSession } from "./sessions";
import { ask } from "./dialog";
import { toast } from "./ui";

export interface CanvasNode {
  id: string;
  type: "term" | "note";
  /** Nome único: é como os agentes se referem ao nó. */
  title: string;
  x: number;
  y: number;
  w: number;
  h: number;
  agentId?: string;
  /** Sessão viva (só vale nesta execução da IDE). */
  sessionId?: string;
  text?: string;
}

export interface Cable {
  id: string;
  a: string;
  b: string;
}

export interface View {
  x: number;
  y: number;
  zoom: number;
}

interface Board {
  nodes: CanvasNode[];
  cables: Cable[];
  view: View;
}

const empty = (): Board => ({ nodes: [], cables: [], view: { x: 40, y: 40, zoom: 1 } });

export const canvasStore = createStore<Board>(empty());

// Um quadro por projeto. Em memória guarda as sessões; no disco, não.
const boards = new Map<string, Board>();
let current: string | null = null;
const storageKey = (root: string) => `gv.canvas:${root}`;

function persist() {
  if (!current) return;
  const { nodes, cables, view } = canvasStore.get();
  boards.set(current, { nodes, cables, view });
  saveJson(storageKey(current), { nodes: nodes.map(({ sessionId: _s, ...n }) => n), cables, view });
}

let saveTimer = 0;
canvasStore.subscribe(() => {
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(persist, 300);
});

function openBoard() {
  const root = projectStore.get().root;
  const key = root ? pathKey(root) : null;
  if (key === current) return;
  clearTimeout(saveTimer);
  persist();
  current = key;
  const board = key ? (boards.get(key) ?? { ...empty(), ...loadJson<Partial<Board>>(storageKey(key), {}) }) : empty();
  canvasStore.set(board);
}
projectStore.subscribe(openBoard);
openBoard();

// ---------- edição do quadro ----------

let seq = 0;
const newId = () => `n${Date.now().toString(36)}${(seq++).toString(36)}`;

function uniqueTitle(base: string, except?: string): string {
  const used = new Set(canvasStore.get().nodes.filter((n) => n.id !== except).map((n) => n.title.toLowerCase()));
  let title = base;
  for (let i = 2; used.has(title.toLowerCase()); i++) title = `${base} ${i}`;
  return title;
}

export const patchNode = (id: string, patch: Partial<CanvasNode>) =>
  canvasStore.set((s) => ({ nodes: s.nodes.map((n) => (n.id === id ? { ...n, ...patch } : n)) }));

export function renameNode(id: string, title: string) {
  const t = title.trim();
  if (t) patchNode(id, { title: uniqueTitle(t, id) });
}

/** Traz o nó para a frente. */
export function raiseNode(id: string) {
  const { nodes } = canvasStore.get();
  if (nodes[nodes.length - 1]?.id === id) return;
  const node = nodes.find((n) => n.id === id);
  if (node) canvasStore.set({ nodes: [...nodes.filter((n) => n.id !== id), node] });
}

export function addNote(x: number, y: number) {
  canvasStore.set((s) => ({ nodes: [...s.nodes, { id: newId(), type: "note", title: uniqueTitle("Nota"), x, y, w: 280, h: 220, text: "" }] }));
}

export function connect(a: string, b: string) {
  const { cables } = canvasStore.get();
  if (a === b || cables.some((c) => (c.a === a && c.b === b) || (c.a === b && c.b === a))) return;
  canvasStore.set({ cables: [...cables, { id: newId(), a, b }] });
}

export const disconnect = (id: string) => canvasStore.set((s) => ({ cables: s.cables.filter((c) => c.id !== id) }));

export function addAgentNode(agent: AgentInfo, x: number, y: number) {
  const root = projectStore.get().root;
  if (!root) return toast("Abra um projeto antes de iniciar um agente.", "error");
  const title = uniqueTitle(agent.name);
  const id = newId();
  canvasStore.set((s) => ({ nodes: [...s.nodes, { id, type: "term", title, x, y, w: 560, h: 380, agentId: agent.id }] }));
  patchNode(id, { sessionId: startSession(agent, root, { title }) });
}

export function restartNode(node: CanvasNode) {
  const root = projectStore.get().root;
  const agent = sessionsStore.get().agents.find((a) => a.id === node.agentId);
  if (!root || !agent?.path) return toast("O CLI deste agente não foi encontrado.", "error");
  if (node.sessionId) closeSession(node.sessionId);
  patchNode(node.id, { sessionId: startSession(agent, root, { title: node.title }) });
}

export async function removeNode(node: CanvasNode) {
  const session = sessionsStore.get().sessions.find((s) => s.id === node.sessionId);
  const alive = session?.state === "running" || session?.state === "starting";
  if (alive || node.text?.trim()) {
    const choice = await ask({
      title: `Remover “${node.title}”?`,
      body: alive ? "O processo do agente será encerrado." : "O texto da nota será perdido.",
      actions: [{ id: "remove", label: "Remover", tone: "danger" }],
    });
    if (choice !== "remove") return;
  }
  if (node.sessionId) closeSession(node.sessionId);
  canvasStore.set((s) => ({ nodes: s.nodes.filter((n) => n.id !== node.id), cables: s.cables.filter((c) => c.a !== node.id && c.b !== node.id) }));
}
