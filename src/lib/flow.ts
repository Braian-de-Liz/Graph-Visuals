// Monta o fluxo dos agentes (modo ADE) a partir do monitor: uma raia por agente
// ativo, os passos em ordem e os arquivos que eles tocam. Funções puras.
import type { ActivityEvent, ActivityKind, AgentProcess, AgentSessionInfo } from "../state/monitor";
import { baseName, pathKey, toRel } from "./paths";

export const NODE_W = 172;
export const NODE_H = 48;
export const HEAD_W = 190;
export const FILE_W = 138;
export const FILE_H = 26;
const GAP = 34;
const PAD = 14;
const CHAIN_H = 72;
const FILES_H = 42;
/** Passos mais recentes desenhados por raia. */
export const MAX_STEPS = 30;
/** Sem processo detectado, a sessão ainda conta como ativa por este tempo. */
const QUIET_MS = 5 * 60_000;
/** Ação há menos que isso: o agente está trabalhando. */
export const BUSY_MS = 90_000;

export interface Lane {
  key: string;
  agent: string;
  title: string;
  cwd: string | null;
  session: AgentSessionInfo | null;
  process: AgentProcess | null;
}

export interface Step {
  id: string;
  lane: string;
  kind: ActivityKind;
  title: string;
  ts: number;
  /** Ações iguais ou leituras seguidas viram um passo só. */
  count: number;
  detail: string | null;
  files: string[];
  calls: string[];
  failed: string | null;
}

export interface FileNode {
  id: string;
  path: string;
  label: string;
  edited: boolean;
  /** Tocado por mais de um agente. */
  shared: boolean;
  x: number;
  y: number;
}

export interface Layout {
  lanes: { lane: Lane; y: number; height: number; steps: (Step & { x: number; y: number })[]; hidden: number }[];
  files: FileNode[];
  edges: { id: string; d: string; kind: "next" | "read" | "edit" }[];
  sharedY: number | null;
  width: number;
  height: number;
}

/** Quais agentes aparecem: os com processo aberto ou com ação recente. */
export function buildLanes(sessions: AgentSessionInfo[], processes: AgentProcess[], now: number, recent: boolean): Lane[] {
  const taken = new Map<string, AgentProcess>();
  const orphans: AgentProcess[] = [];
  const newest = sessions.slice().sort((a, b) => b.last - a.last);
  // O processo mais novo escolhe primeiro a sessão mais nova da sua pasta.
  for (const p of processes.slice().sort((a, b) => b.started - a.started)) {
    const s = newest.find(
      (s) => !taken.has(s.key) && s.agent === p.agent && !!s.cwd && !!p.cwd && pathKey(s.cwd) === pathKey(p.cwd) && s.last >= p.started - 5000,
    );
    if (s) taken.set(s.key, p);
    else orphans.push(p);
  }
  const lanes: Lane[] = sessions
    .filter((s) => recent || taken.has(s.key) || now - s.last < QUIET_MS)
    .map((s) => ({
      key: s.key,
      agent: s.agent,
      title: s.title ?? "Sessão sem título",
      cwd: s.cwd,
      session: s,
      process: taken.get(s.key) ?? null,
    }));
  for (const p of orphans) lanes.push({ key: `pid:${p.pid}`, agent: p.agent, title: p.name, cwd: p.cwd, session: null, process: p });
  // Ordem estável: as raias não trocam de lugar a cada ação.
  const born = (l: Lane) => l.process?.started ?? l.session?.started ?? 0;
  return lanes.sort((a, b) => born(a) - born(b) || a.key.localeCompare(b.key));
}

const LOOK: ReadonlySet<ActivityKind> = new Set(["read", "search"]);

export function buildSteps(events: ActivityEvent[], lane: string): Step[] {
  const out: Step[] = [];
  for (const e of events) {
    if (e.session !== lane) continue;
    if (e.kind === "error") {
      const target = e.call ? out.find((s) => s.calls.includes(e.call!)) : undefined;
      if (target) {
        target.failed = e.detail ?? e.title;
        continue;
      }
    }
    const prev = out[out.length - 1];
    const look = !!prev && LOOK.has(e.kind) && LOOK.has(prev.kind);
    if (prev && !prev.failed && (look || (prev.kind === e.kind && prev.title === e.title && e.kind !== "prompt"))) {
      prev.count += 1;
      prev.ts = e.ts;
      if (look && prev.kind !== e.kind) prev.kind = "read";
      prev.title = look ? `${prev.count} leituras e buscas` : prev.title;
      prev.files = [...new Set([...prev.files, ...e.files])];
      if (e.call) prev.calls.push(e.call);
      if (e.detail && !prev.detail?.includes(e.detail)) prev.detail = [prev.detail, e.detail].filter(Boolean).join("\n");
      continue;
    }
    out.push({
      id: `e${e.seq}`,
      lane,
      kind: e.kind,
      title: e.title,
      ts: e.ts,
      count: 1,
      detail: e.detail,
      files: [...e.files],
      calls: e.call ? [e.call] : [],
      failed: e.kind === "error" ? (e.detail ?? e.title) : null,
    });
  }
  return out;
}

const writes = (k: ActivityKind) => k === "edit" || k === "write";

export function layoutFlow(lanes: Lane[], events: ActivityEvent[], root: string | null): Layout {
  const all = lanes.map((lane) => {
    const steps = buildSteps(events, lane.key);
    return { lane, steps: steps.slice(-MAX_STEPS), hidden: Math.max(steps.length - MAX_STEPS, 0) };
  });
  const longest = Math.max(1, ...all.map((l) => l.steps.length));
  // Alinhado à direita: o passo mais novo de cada agente fica na mesma coluna.
  const xOf = (len: number, i: number) => HEAD_W + PAD + (longest - len + i) * (NODE_W + GAP);
  const width = HEAD_W + PAD * 2 + longest * (NODE_W + GAP);

  const touched = new Map<string, { path: string; edited: boolean; lanes: Set<string> }>();
  for (const { steps } of all)
    for (const s of steps)
      for (const path of s.files) {
        const key = pathKey(path);
        const f = touched.get(key) ?? { path, edited: false, lanes: new Set<string>() };
        f.edited ||= writes(s.kind);
        f.lanes.add(s.lane);
        touched.set(key, f);
      }
  // Só leitura de um agente só não vira nó (fica nos detalhes do passo).
  const shown = new Map([...touched].filter(([, f]) => f.edited || f.lanes.size > 1));

  const out: Layout = { lanes: [], files: [], edges: [], sharedY: null, width, height: 0 };
  const pos = new Map<string, FileNode>();

  /** Distribui os arquivos perto dos passos que os tocam, sem sobrepor. */
  const place = (keys: string[], steps: Layout["lanes"][number]["steps"], y: number) => {
    const wanted = keys.map((key) => {
      const xs = steps.filter((s) => s.files.some((f) => pathKey(f) === key)).map((s) => s.x + (NODE_W - FILE_W) / 2);
      return { key, x: xs.reduce((a, b) => a + b, 0) / xs.length };
    });
    wanted.sort((a, b) => a.x - b.x);
    let min = HEAD_W + PAD;
    for (const w of wanted) {
      const f = shown.get(w.key)!;
      const rel = root ? toRel(root, f.path) : null;
      const node: FileNode = {
        id: w.key,
        path: f.path,
        label: baseName(rel || f.path),
        edited: f.edited,
        shared: f.lanes.size > 1,
        x: Math.max(w.x, min),
        y,
      };
      min = node.x + FILE_W + 8;
      out.width = Math.max(out.width, min + PAD);
      pos.set(w.key, node);
      out.files.push(node);
    }
  };

  let y = 0;
  for (const { lane, steps, hidden } of all) {
    const placed = steps.map((s, i) => ({ ...s, x: xOf(steps.length, i), y: y + (CHAIN_H - NODE_H) / 2 }));
    const own = [...shown].filter(([, f]) => f.lanes.size === 1 && f.lanes.has(lane.key)).map(([k]) => k);
    place(own, placed, y + CHAIN_H + 4);
    const height = CHAIN_H + (own.length ? FILES_H : 0);
    out.lanes.push({ lane, y, height, steps: placed, hidden });
    y += height;
  }
  const shared = [...shown].filter(([, f]) => f.lanes.size > 1).map(([k]) => k);
  if (shared.length) {
    out.sharedY = y;
    place(shared, out.lanes.flatMap((l) => l.steps), y + 22);
    y += 62;
  }
  out.height = y;

  for (const { steps } of out.lanes) {
    steps.forEach((s, i) => {
      const next = steps[i + 1];
      if (next) out.edges.push({ id: `${s.id}>`, kind: "next", d: `M${s.x + NODE_W} ${s.y + NODE_H / 2}H${next.x}` });
      for (const path of s.files) {
        const f = pos.get(pathKey(path));
        if (!f) continue;
        const [x1, y1, x2] = [s.x + NODE_W / 2, s.y + NODE_H, f.x + FILE_W / 2];
        const bend = Math.max((f.y - y1) / 2, 10);
        out.edges.push({ id: `${s.id}:${f.id}`, kind: writes(s.kind) ? "edit" : "read", d: `M${x1} ${y1}C${x1} ${y1 + bend} ${x2} ${f.y - bend} ${x2} ${f.y}` });
      }
    });
  }
  return out;
}
