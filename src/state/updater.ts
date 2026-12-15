// Autoupdate pelo plugin oficial do Tauri.
//
// A IDE consulta o `latest.json` da última release publicada no GitHub (veja
// `plugins.updater` no tauri.conf.json). Encontrar uma versão nova só acende o
// botão na barra superior: baixar e instalar sempre depende do usuário, e o
// pacote só é aceito se a assinatura bater com a chave pública embutida no app.
import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { createStore } from "../lib/store";
import { ask } from "./dialog";
import { confirmShutdown } from "./lifecycle";
import { settingsStore } from "./settings";
import { toast } from "./ui";

export type UpdatePhase = "idle" | "checking" | "available" | "downloading" | "installing";

interface UpdaterState {
  phase: UpdatePhase;
  /** Versão instalada. */
  current: string | null;
  /** Versão disponível, quando houver. */
  version: string | null;
  notes: string | null;
  /** Progresso do download (0–1), ou null se o servidor não informar o tamanho. */
  progress: number | null;
  lastCheck: number | null;
}

export const updaterStore = createStore<UpdaterState>({
  phase: "idle",
  current: null,
  version: null,
  notes: null,
  progress: null,
  lastCheck: null,
});

const INTERVAL = 6 * 60 * 60 * 1000;
const FIRST_CHECK_DELAY = 8000;

let pending: Update | null = null;

const inTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/**
 * Procura uma versão nova. `manual` vem do botão "Verificar agora": só nesse
 * caso o resultado negativo e os erros viram aviso; na verificação automática
 * uma falha de rede não deve incomodar.
 */
export async function checkForUpdates(manual = false): Promise<void> {
  const s = updaterStore.get();
  if (s.phase === "checking" || s.phase === "downloading" || s.phase === "installing") return;
  if (!inTauri()) {
    if (manual) toast("Atualizações só funcionam no app instalado.", "error");
    return;
  }
  updaterStore.set({ phase: "checking" });
  try {
    const update = await check();
    updaterStore.set({ lastCheck: Date.now() });
    if (update) {
      void pending?.close().catch(() => undefined);
      pending = update;
      updaterStore.set({ phase: "available", version: update.version, notes: update.body?.trim() || null });
      if (manual) void promptInstall();
      return;
    }
    updaterStore.set({ phase: "idle", version: null, notes: null });
    if (manual) toast(`Você já está na versão mais recente (${updaterStore.get().current ?? "?"}).`);
  } catch (e) {
    updaterStore.set({ phase: pending ? "available" : "idle" });
    // A última release publicada não tem latest.json (ex.: a v0.1.0, anterior
    // ao autoupdate): não é falha, só não há atualização automática ainda.
    if (/valid release JSON|404/i.test(String(e))) {
      updaterStore.set({ lastCheck: Date.now() });
      if (manual)
        toast(
          `Nenhuma atualização automática publicada ainda. Você está na versão ${updaterStore.get().current ?? "?"}; a próxima release já vai chegar por aqui.`,
        );
      return;
    }
    if (manual) toast(`Não foi possível verificar atualizações: ${e}`, "error");
    else console.warn("[updater]", e);
  }
}

/** Mostra a versão nova e, se o usuário aceitar, baixa, instala e reinicia. */
export async function promptInstall(): Promise<void> {
  const update = pending;
  const s = updaterStore.get();
  if (!update || s.phase !== "available") return;
  const choice = await ask({
    title: `Graph Visuals ${update.version} disponível`,
    body:
      `Você está na versão ${s.current ?? update.currentVersion}. ` +
      "A atualização é baixada, conferida pela assinatura e instalada; depois a IDE reinicia.",
    items: s.notes ? notesPreview(s.notes) : undefined,
    actions: [{ id: "install", label: "Atualizar e reiniciar", tone: "primary" }],
    cancelLabel: "Depois",
  });
  if (choice !== "install") return;
  if (!(await confirmShutdown({ title: "Instalar a atualização?", verb: "atualizar" }))) return;
  await install(update);
}

async function install(update: Update) {
  let total = 0;
  let received = 0;
  updaterStore.set({ phase: "downloading", progress: null });
  try {
    await update.downloadAndInstall((ev) => {
      if (ev.event === "Started") {
        total = ev.data.contentLength ?? 0;
        updaterStore.set({ progress: total ? 0 : null });
      } else if (ev.event === "Progress") {
        received += ev.data.chunkLength;
        if (total) updaterStore.set({ progress: Math.min(received / total, 1) });
      } else {
        updaterStore.set({ phase: "installing", progress: 1 });
      }
    });
    // No Windows o instalador fecha a IDE antes de chegar aqui; nos demais
    // sistemas o pacote já foi trocado e basta reiniciar.
    await relaunch();
  } catch (e) {
    updaterStore.set({ phase: "available", progress: null });
    toast(`A atualização falhou: ${e}`, "error");
  }
}

/** Até 8 linhas das notas da release, sem marcação Markdown. */
function notesPreview(notes: string): string[] {
  const lines = notes
    .split(/\r?\n/)
    .map((l) => l.replace(/^[#>*\-\s]+/, "").replace(/[*_`]/g, "").trim())
    .filter(Boolean);
  return lines.length > 8 ? [...lines.slice(0, 8), "…"] : lines;
}

/** Lê a versão instalada e agenda as verificações automáticas. */
export function installAutoUpdate(): () => void {
  if (!inTauri()) return () => undefined;
  void getVersion()
    .then((current) => updaterStore.set({ current }))
    .catch(() => undefined);
  const tick = () => {
    if (settingsStore.get().autoUpdate) void checkForUpdates(false);
  };
  const first = window.setTimeout(tick, FIRST_CHECK_DELAY);
  const every = window.setInterval(tick, INTERVAL);
  return () => {
    window.clearTimeout(first);
    window.clearInterval(every);
  };
}
