// Sessões dos agentes (CLIs originais em PTY).
//
// Regras de preservação de contexto (invioláveis):
// - O processo é o executável original, sem argumentos, flags ou variáveis extras.
// - Só a entrada digitada/enviada pelo usuário é repassada ao PTY, sem alteração.
// - A saída é exibida como veio; a IDE não lê, resume ou reaproveita conversas.
//
// Cada sessão mantém um único Terminal xterm.js vivo enquanto existir. O
// elemento DOM do terminal é movido entre a lateral e o painel principal, de
// modo que alternar o agente principal nunca reinicia nem encerra processos.
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { createStore, type Store } from "../lib/store";
import { agentResolve, agentsDetect, ptyKill, ptyResize, ptySpawn, ptyWrite, type AgentInfo } from "../lib/ipc";
import { baseName } from "../lib/paths";
import { toast, uiStore } from "./ui";
import { settingsStore } from "./settings";
import { ask } from "./dialog";

export type SessionState = "starting" | "running" | "exited" | "error";

/** Onde uma sessão fica visível: painel inferior ou um dos andares das laterais. */
export type Dock = "primary" | "leftTop" | "leftBottom" | "rightTop" | "rightBottom";
const DOCK_KEY = {
  primary: "primaryId",
  leftTop: "leftTopId",
  leftBottom: "leftBottomId",
  rightTop: "rightTopId",
  rightBottom: "rightBottomId",
} as const;
const DOCKS = Object.keys(DOCK_KEY) as Dock[];

/** Ordem de exibição no seletor: da esquerda para a direita da tela. */
export const DOCK_LABEL: Record<Dock, string> = {
  leftTop: "Esquerda · em cima",
  leftBottom: "Esquerda · embaixo",
  primary: "Painel inferior",
  rightTop: "Direita · em cima",
  rightBottom: "Direita · embaixo",
};

export interface SessionMeta {
  id: string;
  agentId: string;
  agentName: string;
  /** Rótulo exibido: "AMOTIF — Sessão 1". */
  title: string;
  /** Agente personalizado com que o CLI foi iniciado (ex.: subagente do Claude Code). */
  profile: string | null;
  /** Texto sugerido para o campo de entrada; só é enviado se o usuário confirmar. */
  draft: string | null;
  cwd: string | null;
  state: SessionState;
  exitCode: number | null;
  startedAt: number;
}

interface SessionsState {
  agents: AgentInfo[];
  agentsLoaded: boolean;
  /** Agente aberto na lateral esquerda. */
  selectedAgentId: string | null;
  sessions: SessionMeta[];
  /** Sessão exibida no painel central inferior. */
  primaryId: string | null;
  /** Sessões nos andares superior e inferior das laterais. */
  leftTopId: string | null;
  leftBottomId: string | null;
  rightTopId: string | null;
  rightBottomId: string | null;
  /** Sessão aberta na lateral (quando não é a principal). */
  viewedId: string | null;
  /** Formulário "Adicionar agente" aberto no lugar do painel do agente. */
  addingAgent: boolean;
  /** Sessão com o título em edição. */
  renamingId: string | null;
}

const INITIAL: SessionsState = {
  agents: [],
  agentsLoaded: false,
  selectedAgentId: null,
  sessions: [],
  primaryId: null,
  leftTopId: null,
  leftBottomId: null,
  rightTopId: null,
  rightBottomId: null,
  viewedId: null,
  addingAgent: false,
  renamingId: null,
};

interface Runtime {
  term: Terminal;
  fit: FitAddon;
  el: HTMLDivElement;
  ptyId: number | null;
  alive: boolean;
}

// Estado vivo guardado em globalThis: no desenvolvimento, editar este módulo
// (HMR) o reexecuta, e sem isso as sessões abertas sumiriam da interface com
// os processos ainda rodando. Em produção o módulo roda uma única vez.
const g = globalThis as unknown as {
  __gvSessions?: {
    store: Store<SessionsState>;
    runtimes: Map<string, Runtime>;
    parking: HTMLDivElement;
    seq: { n: number };
  };
};
g.__gvSessions ??= {
  store: createStore<SessionsState>(INITIAL),
  runtimes: new Map(),
  parking: (() => {
    const el = document.createElement("div");
    el.style.cssText = "position:fixed;left:-10000px;top:0;width:900px;height:480px;visibility:hidden;pointer-events:none";
    document.body.appendChild(el);
    return el;
  })(),
  seq: { n: 0 },
};
const live = g.__gvSessions;

export const sessionsStore = live.store;
// Campos novos (versões anteriores do estado, mantido entre recargas).
sessionsStore.set((s) => ({ ...INITIAL, ...s }));

const runtimes = live.runtimes;
const seq = live.seq;

/** Contêiner fora da tela onde terminais sem painel visível ficam guardados. */
const parking = live.parking;

export const TERMINAL_THEME = {
  background: "#050506",
  foreground: "#D9D9DE",
  cursor: "#EDEDEF",
  cursorAccent: "#050506",
  selectionBackground: "rgba(255, 255, 255, 0.18)",
  black: "#1A2130",
  red: "#E0566A",
  green: "#6FCF97",
  yellow: "#D5B66A",
  blue: "#4C8DFF",
  magenta: "#B48EF0",
  cyan: "#39BFFF",
  white: "#C9CED6",
  brightBlack: "#5A6270",
  brightRed: "#FF7085",
  brightGreen: "#8FE3AE",
  brightYellow: "#E9CD8A",
  brightBlue: "#79AAFF",
  brightMagenta: "#CDB0F7",
  brightCyan: "#7FD6FF",
  brightWhite: "#FFFFFF",
};

export async function detectAgents() {
  try {
    const detected = await agentsDetect();
    const custom = await Promise.all(
      settingsStore.get().customAgents.map(async (c): Promise<AgentInfo> => ({
        id: c.id,
        name: c.name,
        command: c.path,
        kind: "agent",
        path: await agentResolve(c.path).catch(() => null),
      })),
    );
    sessionsStore.set({ agents: [...detected, ...custom], agentsLoaded: true });
  } catch (e) {
    console.error("agents_detect", e);
    sessionsStore.set({ agentsLoaded: true });
  }
}

/** Valida o caminho e registra um agente personalizado. Retorna false se o caminho não for executável. */
export async function addCustomAgent(name: string, path: string): Promise<boolean> {
  const resolved = await agentResolve(path).catch(() => null);
  if (!resolved) return false;
  const { customAgents } = settingsStore.get();
  const id = `custom-${Date.now().toString(36)}`;
  settingsStore.set({ customAgents: [...customAgents, { id, name: name.trim() || baseName(resolved), path: path.trim() }] });
  await detectAgents();
  sessionsStore.set({ selectedAgentId: id, addingAgent: false });
  uiStore.set({ left: "expanded" });
  return true;
}

/** Remove um agente personalizado. Sessões já abertas continuam com o processo que tinham. */
export async function removeCustomAgent(id: string) {
  settingsStore.set({ customAgents: settingsStore.get().customAgents.filter((c) => c.id !== id) });
  sessionsStore.set((s) => ({ selectedAgentId: s.selectedAgentId === id ? null : s.selectedAgentId }));
  await detectAgents();
}

function patchSession(id: string, patch: Partial<SessionMeta>) {
  sessionsStore.set((s) => ({ sessions: s.sessions.map((x) => (x.id === id ? { ...x, ...patch } : x)) }));
}

/**
 * Argumentos só existem por escolha explícita do usuário: no modo Agente
 * central, a configuração MCP; em qualquer modo, a flag oficial do CLI para
 * iniciar um agente personalizado do ambiente (`profile`). "Nova sessão"
 * continua iniciando o CLI sem nenhum argumento.
 */
export interface StartOptions {
  args?: string[];
  title?: string;
  /** Nome do agente personalizado, só para exibição (os argumentos já vêm em `args`). */
  profile?: string;
  /** Pedido pré-preenchido no campo de entrada, nunca enviado sozinho. */
  draft?: string;
}

export function startSession(agent: AgentInfo, cwd: string | null, opts: StartOptions = {}): string {
  const id = `s${++seq.n}`;
  const project = cwd ? baseName(cwd) : "Sem projeto";
  const profile = opts.profile ?? null;
  const ordinal =
    sessionsStore.get().sessions.filter((s) => s.agentId === agent.id && s.cwd === cwd && (s.profile ?? null) === profile).length + 1;
  const meta: SessionMeta = {
    id,
    agentId: agent.id,
    agentName: agent.name,
    title: opts.title ?? (profile ? `${project} — ${profile} · Sessão ${ordinal}` : `${project} — Sessão ${ordinal}`),
    profile,
    draft: opts.draft ?? null,
    cwd,
    state: "starting",
    exitCode: null,
    startedAt: Date.now(),
  };

  const el = document.createElement("div");
  el.className = "xterm-mount";
  parking.appendChild(el);
  const term = new Terminal({
    fontFamily: '"Cascadia Mono", "Cascadia Code", Consolas, monospace',
    fontSize: 13,
    lineHeight: 1.15,
    cursorBlink: true,
    scrollback: 10000,
    allowProposedApi: false,
    theme: TERMINAL_THEME,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(el);
  try {
    fit.fit();
  } catch {
    /* sem dimensões ainda */
  }
  const rt: Runtime = { term, fit, el, ptyId: null, alive: true };
  runtimes.set(id, rt);

  // Entrada: exatamente o que o usuário digita no terminal. Respostas do
  // próprio terminal (ex.: ao pedido de posição do cursor que o ConPTY envia
  // ao iniciar) podem chegar antes de o PTY ter id; ficam em espera e são
  // enviadas na ordem assim que ele existir.
  let early: string[] = [];
  term.onData((d) => {
    if (!rt.alive) return;
    if (rt.ptyId === null) early.push(d);
    else void ptyWrite(rt.ptyId, d);
  });
  term.onResize(({ cols, rows }) => {
    if (rt.ptyId !== null && rt.alive) void ptyResize(rt.ptyId, cols, rows);
  });

  // Copiar/colar como no terminal do VS Code (Windows):
  // Ctrl+C copia se houver seleção (senão envia ^C ao processo);
  // Ctrl+V e Ctrl+Shift+V colam (o texto colado é entrada explícita do usuário);
  // Ctrl+Shift+C sempre copia.
  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== "keydown" || !(e.ctrlKey || e.metaKey) || e.altKey) return true;
    const k = e.key.toLowerCase();
    if (k === "c" && (e.shiftKey || term.hasSelection())) {
      if (term.hasSelection()) void navigator.clipboard.writeText(term.getSelection());
      term.clearSelection();
      e.preventDefault();
      return false;
    }
    if (k === "v") return false; // deixa o navegador disparar o "paste" que o xterm já trata
    return true;
  });

  sessionsStore.set((s) => ({ sessions: [...s.sessions, meta] }));

  ptySpawn({
    program: agent.command,
    args: opts.args,
    cwd,
    cols: term.cols,
    rows: term.rows,
    onEvent: (e) => {
      if (!runtimes.has(id)) return;
      if (e.type === "output") term.write(e.data);
      else {
        rt.alive = false;
        term.write(`\r\n\x1b[90m[processo encerrado${e.code !== null ? ` · código ${e.code}` : ""}]\x1b[0m\r\n`);
        patchSession(id, { state: "exited", exitCode: e.code });
      }
    },
  })
    .then((ptyId) => {
      if (!runtimes.has(id)) {
        void ptyKill(ptyId);
        return;
      }
      rt.ptyId = ptyId;
      if (early.length) void ptyWrite(ptyId, early.join(""));
      early = [];
      if (rt.alive) patchSession(id, { state: "running" });
    })
    .catch((err) => {
      rt.alive = false;
      term.write(`\x1b[31m${String(err)}\x1b[0m\r\n`);
      patchSession(id, { state: "error" });
    });

  return id;
}

/** Pedido sugerido para um agente que o CLI só aceita como subagente. */
export const delegateDraft = (name: string) => `Use o subagente ${name} para: `;

/** Entrega o rascunho sugerido uma única vez ao campo de entrada. */
export function takeDraft(id: string): string {
  const draft = sessionsStore.get().sessions.find((s) => s.id === id)?.draft ?? "";
  if (draft) patchSession(id, { draft: null });
  return draft;
}

/** Envia texto digitado pelo usuário no campo de entrada, seguido de Enter. */
export function sendLine(id: string, text: string) {
  const rt = runtimes.get(id);
  if (!rt || rt.ptyId === null || !rt.alive) return;
  void ptyWrite(rt.ptyId, text + "\r");
}

export function closeSession(id: string) {
  const rt = runtimes.get(id);
  if (rt) {
    if (rt.ptyId !== null && rt.alive) void ptyKill(rt.ptyId);
    rt.term.dispose();
    rt.el.remove();
    runtimes.delete(id);
  }
  sessionsStore.set((s) => {
    const next: Partial<SessionsState> = { sessions: s.sessions.filter((x) => x.id !== id) };
    for (const d of DOCKS) if (s[DOCK_KEY[d]] === id) next[DOCK_KEY[d]] = null;
    if (s.viewedId === id) next.viewedId = null;
    return next;
  });
}

/** Encerra o processo, mantendo o terminal com a saída visível. */
export function stopSession(id: string) {
  const rt = runtimes.get(id);
  if (rt && rt.ptyId !== null && rt.alive) void ptyKill(rt.ptyId);
}

/** Botão "Encerrar processo": confirma antes; Shift+clique encerra direto. */
export async function requestStop(id: string, skipConfirm = false) {
  const s = sessionsStore.get().sessions.find((x) => x.id === id);
  if (!s) return;
  if (!skipConfirm) {
    const c = await ask({
      title: `Encerrar ${s.agentName}?`,
      body: `O processo de “${s.title}” será finalizado. A saída continua visível no terminal. Dica: Shift+clique encerra sem perguntar.`,
      actions: [{ id: "stop", label: "Encerrar processo", tone: "danger" }],
    });
    if (c !== "stop") return;
  }
  stopSession(id);
}

export const startRenameSession = (id: string) => sessionsStore.set({ renamingId: id });

export function renameSession(id: string, title: string) {
  const t = title.trim();
  sessionsStore.set({ renamingId: null });
  if (t) patchSession(id, { title: t });
}

export function setPrimary(id: string | null) {
  placeSession(id, "primary");
}

/** Posição atual da sessão, ou null se ela não estiver em nenhum painel. */
export function dockOf(id: string, s = sessionsStore.get()): Dock | null {
  return DOCKS.find((d) => s[DOCK_KEY[d]] === id) ?? null;
}

/** Id da sessão numa posição. */
export const sessionAt = (dock: Dock, s = sessionsStore.get()) => s[DOCK_KEY[dock]];

/**
 * Coloca a sessão em `dock` (null esvazia a posição). Uma sessão ocupa uma
 * posição por vez; se o destino estiver ocupado e a sessão vier de outra
 * posição, as duas trocam de lugar; se vier de fora dos painéis, a ocupante
 * sai da tela (com aviso) e continua ativa. Nenhum processo é reiniciado.
 */
export function placeSession(id: string | null, dock: Dock) {
  const before = sessionsStore.get();
  const moved = id !== null && dockOf(id, before) !== dock;
  const occupantId = before[DOCK_KEY[dock]];
  const evicted = moved && occupantId && occupantId !== id && !dockOf(id, before) ? before.sessions.find((x) => x.id === occupantId) : null;
  sessionsStore.set((s) => {
    const next: Partial<SessionsState> = {};
    const occupant = s[DOCK_KEY[dock]];
    if (id === null) {
      next[DOCK_KEY[dock]] = null;
      return next;
    }
    const from = dockOf(id, s);
    if (from === dock) return {};
    if (from) next[DOCK_KEY[from]] = occupant && occupant !== id ? occupant : null;
    next[DOCK_KEY[dock]] = id;
    if (s.viewedId === id) next.viewedId = null;
    return next;
  });
  if (!id) return;
  if (dock === "primary") uiStore.set({ bottomCollapsed: false });
  // Os andares da esquerda só existem com a lateral visível.
  else if ((dock === "leftTop" || dock === "leftBottom") && uiStore.get().left === "hidden") uiStore.set({ left: "rail" });
  else if ((dock === "rightTop" || dock === "rightBottom") && uiStore.get().rightHidden) uiStore.set({ rightHidden: false });
  if (evicted) toast(`“${evicted.title}” saiu do painel e continua ativa na lista de agentes.`);
  // Mover o elemento do terminal no DOM tira o foco dele.
  if (moved) setTimeout(() => focusTerminal(id), 60);
}

/**
 * Inicia uma sessão e a coloca na posição escolhida (padrão: a última usada).
 * `opts` só é usado quando o usuário escolhe um agente personalizado.
 * Se a posição estiver ocupada, usa a primeira livre em vez de tirar a outra
 * sessão da tela.
 */
export function launchSession(
  agent: AgentInfo,
  cwd: string | null,
  dock: Dock = settingsStore.get().launchDock,
  opts: StartOptions = {},
): string {
  const s = sessionsStore.get();
  const target = s[DOCK_KEY[dock]] ? (DOCKS.find((d) => !s[DOCK_KEY[d]]) ?? dock) : dock;
  const id = startSession(agent, cwd, opts);
  placeSession(id, target);
  if (target !== dock) toast(`${DOCK_LABEL[dock]} está em uso: sessão aberta em ${DOCK_LABEL[target]}.`);
  setTimeout(() => focusTerminal(id), 150);
  return id;
}

/**
 * Ctrl+L: oculta ou mostra a lateral direita inteira (explorador e agentes).
 * Ao mostrar uma lateral sem agentes, abre o explorador.
 */
export function toggleRightSide() {
  const { rightTopId, rightBottomId } = sessionsStore.get();
  const hasAgents = !!(rightTopId || rightBottomId);
  uiStore.set((s) => {
    const visible = !s.rightHidden && (s.rightOpen || hasAgents);
    if (visible) return hasAgents ? { rightHidden: true } : { rightOpen: false };
    return { rightHidden: false, rightOpen: s.rightOpen || !hasAgents };
  });
}

// ---------- montagem do DOM do terminal ----------

/** Move o terminal da sessão para `host`. Retorna a função que o devolve. */
export function attachTerminal(id: string, host: HTMLElement): () => void {
  const rt = runtimes.get(id);
  if (!rt) return () => {};
  host.appendChild(rt.el);
  const refit = () => {
    if (host.offsetWidth > 0 && host.offsetHeight > 0) {
      try {
        rt.fit.fit();
      } catch {
        /* ignorado */
      }
    }
  };
  const ro = new ResizeObserver(() => requestAnimationFrame(refit));
  ro.observe(host);
  requestAnimationFrame(refit);
  return () => {
    ro.disconnect();
    if (rt.el.parentElement === host) parking.appendChild(rt.el);
  };
}

export function focusTerminal(id: string) {
  runtimes.get(id)?.term.focus();
}

export function isInsideTerminal(el: Element | null): boolean {
  return !!el?.closest(".xterm");
}
