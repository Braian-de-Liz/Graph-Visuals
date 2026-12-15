// Preferências da aplicação, persistidas no localStorage.
import { createStore, loadJson, saveJson } from "../lib/store";

/**
 * Interface da IDE:
 * - "classic": bancada original; agentes isolados, sem nenhuma interferência.
 * - "central": agente central + Tool Execution System (registro de
 *   ferramentas, execuções, orquestração e gateway MCP para o agente).
 */
export type InterfaceMode = "classic" | "central";

export interface Settings {
  interfaceMode: InterfaceMode;
  /** Diretórios ignorados pelo watcher e pelo índice de pesquisa. */
  excludes: string[];
  showHidden: boolean;
  /** Regenerar o grafo automaticamente quando arquivos mudarem. */
  autoGraph: boolean;
  /** Movimento ambiente do grafo (rotação lenta). Mantém a GPU ativa. */
  ambientMotion: boolean;
  recentProjects: string[];
  /** Onde novas sessões de agente abrem (o usuário escolhe ao iniciar). */
  launchDock: "primary" | "leftTop" | "leftBottom" | "rightTop" | "rightBottom";
  /** Agentes adicionados pelo usuário, informando o caminho do executável. */
  customAgents: CustomAgent[];
  /** Salvar o editor automaticamente após `autoSaveDelay` ms sem digitar. */
  autoSave: boolean;
  autoSaveDelay: number;
  /** Formatar ao salvar com Ctrl+S (nunca no salvamento automático). */
  formatOnSave: boolean;
  /** Procurar novas versões ao abrir a IDE (e a cada 6 h). Instalar sempre pede confirmação. */
  autoUpdate: boolean;
}

export interface CustomAgent {
  /** Id estável: "custom-<n>". */
  id: string;
  name: string;
  /** Caminho completo do executável ou nome no PATH. */
  path: string;
}

const KEY = "gv.settings";

export const DEFAULT_EXCLUDES = [".git", "node_modules", "target", "dist", "build", "out", ".next", "graphify-out"];

export const settingsStore = createStore<Settings>({
  interfaceMode: "classic",
  excludes: DEFAULT_EXCLUDES,
  showHidden: false,
  autoGraph: true,
  ambientMotion: false,
  recentProjects: [],
  launchDock: "primary",
  autoSave: true,
  autoSaveDelay: 1000,
  formatOnSave: false,
  autoUpdate: true,
  customAgents: [],
  ...loadJson<Partial<Settings>>(KEY, {}),
});

settingsStore.subscribe(() => saveJson(KEY, settingsStore.get()));

export function addRecentProject(path: string) {
  const list = settingsStore.get().recentProjects.filter((p) => p.toLowerCase() !== path.toLowerCase());
  settingsStore.set({ recentProjects: [path, ...list].slice(0, 6) });
}
