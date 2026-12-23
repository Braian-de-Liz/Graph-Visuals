// Wrappers tipados para os comandos Tauri do backend Rust.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { GraphData } from "../graph/types";

export interface DirEntry {
  name: string;
  path: string;
  isDir: boolean;
}

export interface IndexEntry {
  /** Caminho relativo ao projeto, com `/`. */
  rel: string;
  isDir: boolean;
}

export interface FileIndex {
  entries: IndexEntry[];
  truncated: boolean;
}

export interface TextFile {
  content: string;
  mtime: number;
  lossy: boolean;
}

export interface AgentInfo {
  id: string;
  name: string;
  command: string;
  kind: "agent" | "shell";
  path: string | null;
}

export interface GraphRunResult {
  generation: number;
  stale: boolean;
  success: boolean;
  log: string;
}

export type PtyEvent =
  | { type: "output"; data: string }
  | { type: "exit"; code: number | null };

export interface FsChanged {
  paths: string[];
  /** Algo foi criado, removido ou renomeado (não só gravado). */
  structural: boolean;
  rescan: boolean;
}

export const projectOpen = (path: string) => invoke<string>("project_open", { path });

export const fsListDir = (path: string) => invoke<DirEntry[]>("fs_list_dir", { path });
export const fsReadText = (path: string) => invoke<TextFile>("fs_read_text", { path });
export const fsStatMtime = (path: string) => invoke<number>("fs_stat_mtime", { path });
/** Cria arquivo/pasta em `parent` (aceita "a/b/c.ts"); retorna o caminho criado. */
export const fsCreate = (parent: string, name: string, isDir: boolean) => invoke<string>("fs_create", { parent, name, isDir });
export const fsMove = (path: string, destDir: string) => invoke<string>("fs_move", { path, destDir });
export const fsCopy = (path: string, destDir: string) => invoke<string>("fs_copy", { path, destDir });
export const fsRename =(path: string, newName: string) => invoke<string>("fs_rename", { path, newName });
/** Move para a Lixeira. */
export const fsDelete = (path: string) => invoke<void>("fs_delete", { path });
export const revealInOs = (path: string) => invoke<void>("reveal_in_os", { path });
/** Rejeita com `"conflict"` se o arquivo mudou no disco desde `expectedMtime`. */
export const fsWriteText = (path: string, content: string, expectedMtime: number | null) =>
  invoke<number>("fs_write_text", { path, content, expectedMtime });
/** Formata o texto com a ferramenta da linguagem (gofmt, rustfmt, Prettier, PHP). Não grava. */
export const fsFormat = (path: string, content: string) => invoke<string>("fs_format", { path, content });
export const fsIndex = (excludes: string[]) => invoke<FileIndex>("fs_index", { excludes });

export const watchStart = (excludes: string[]) => invoke<void>("watch_start", { excludes });
export const watchStop = () => invoke<void>("watch_stop");
export const onFsChanged = (cb: (e: FsChanged) => void): Promise<UnlistenFn> =>
  listen<FsChanged>("fs://changed", (e) => cb(e.payload));

export const graphifyRun = () => invoke<GraphRunResult>("graphify_run");
export const graphLoad = () => invoke<GraphData | null>("graph_load");

/** M modificado, A adicionado, D excluído, R renomeado, U não rastreado, C conflito. */
export type GitStatusCode = "M" | "A" | "D" | "R" | "U" | "C";

export interface GitChange {
  /** Caminho relativo ao projeto, com `/`. */
  rel: string;
  status: GitStatusCode;
  staged: boolean;
  /** Há alteração fora do índice (pode coexistir com `staged`). */
  unstaged: boolean;
  /** Caminho de origem de uma renomeação. */
  orig: string | null;
}

export interface GitStatus {
  isRepo: boolean;
  branch: string;
  detached: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  changes: GitChange[];
}

export interface GitBranch {
  name: string;
  remote: boolean;
  current: boolean;
  upstream: string | null;
}

export const gitStatus = () => invoke<GitStatus>("git_status");
export const gitBranches = () => invoke<GitBranch[]>("git_branches");
export const gitCheckout = (name: string) => invoke<void>("git_checkout", { name });
export const gitCreateBranch = (name: string) => invoke<void>("git_create_branch", { name });
export const gitStage = (paths: string[]) => invoke<void>("git_stage", { paths });
export const gitUnstage = (paths: string[]) => invoke<void>("git_unstage", { paths });
export const gitCommit = (message: string) => invoke<void>("git_commit", { message });
export const gitPush = () => invoke<void>("git_push");
export const onGitChanged = (cb: () => void): Promise<UnlistenFn> => listen("git://changed", () => cb());

export const agentsDetect = () => invoke<AgentInfo[]>("agents_detect");

/** Agente personalizado definido no ambiente (ex.: subagente em `.claude/agents`). */
export interface AgentProfile {
  /** Identificador passado ao CLI. */
  name: string;
  /** Nome de exibição, quando difere do identificador (Copilot CLI). */
  label: string | null;
  description: string | null;
  scope: "project" | "user";
  /** Arquivo de definição. */
  file: string;
  /** Argumentos exatos que iniciam o CLI com este agente (ex.: ["--agent", "revisor"]). */
  args: string[];
  /**
   * O CLI pode ser iniciado já como este agente. Se falso (Codex, ou
   * `mainAgent: false` no Antigravity), ele só roda como subagente: a sessão
   * abre normal e o usuário pede a delegação na conversa.
   */
  direct: boolean;
}

/** Agentes personalizados que o CLI `agentId` encontra no projeto e na pasta do usuário. */
export const agentProfiles = (agentId: string, cwd: string | null) =>
  invoke<AgentProfile[]>("agent_profiles", { agentId, cwd });
/** Caminho resolvido de um executável escolhido pelo usuário, ou null. */
export const agentResolve = (command: string) => invoke<string | null>("agent_resolve", { command });

export function ptySpawn(opts: {
  program: string;
  args?: string[];
  cwd?: string | null;
  cols: number;
  rows: number;
  onEvent: (e: PtyEvent) => void;
}): Promise<number> {
  const channel = new Channel<PtyEvent>();
  channel.onmessage = opts.onEvent;
  return invoke<number>("pty_spawn", {
    program: opts.program,
    args: opts.args ?? [],
    cwd: opts.cwd ?? null,
    cols: opts.cols,
    rows: opts.rows,
    onEvent: channel,
  });
}

export const ptyWrite = (id: number, data: string) => invoke<void>("pty_write", { id, data });
export const ptyResize = (id: number, cols: number, rows: number) =>
  invoke<void>("pty_resize", { id, cols, rows });
export const ptyKill = (id: number) => invoke<void>("pty_kill", { id });
