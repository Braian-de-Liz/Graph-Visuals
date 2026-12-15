// Fechar a janela: confirma quando há arquivos não salvos ou sessões de
// agente em execução (fechar o app encerra os processos).
// Também usado antes de instalar uma atualização.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { baseName } from "../lib/paths";
import { dirtyTabs, saveAllTabs } from "./editor";
import { ask } from "./dialog";
import { sessionsStore } from "./sessions";
import { toast } from "./ui";

/**
 * Confirma o encerramento do app quando há arquivos não salvos ou sessões de
 * agente em execução. Devolve false se o usuário cancelar. Usado ao fechar a
 * janela e antes de instalar uma atualização (o instalador fecha a IDE).
 */
export async function confirmShutdown(opts: { title: string; verb: string }): Promise<boolean> {
  const dirty = dirtyTabs();
  const running = sessionsStore.get().sessions.filter((s) => s.state === "running" || s.state === "starting");
  if (!dirty.length && !running.length) return true;

  const body =
    dirty.length && running.length
      ? `Há arquivos não salvos e sessões de agente em execução. Ao ${opts.verb}, as sessões são encerradas.`
      : dirty.length
        ? "Há arquivos com alterações não salvas."
        : `Ao ${opts.verb}, as sessões de agente em execução são encerradas.`;
  const choice = await ask({
    title: opts.title,
    body,
    items: [
      ...dirty.map((p) => `Não salvo: ${baseName(p)}`),
      ...running.map((s) => `Em execução: ${s.agentName} · ${s.title}`),
    ],
    actions: dirty.length
      ? [
          { id: "save", label: `Salvar e ${opts.verb}`, tone: "primary" },
          { id: "discard", label: `${cap(opts.verb)} sem salvar`, tone: "danger" },
        ]
      : [{ id: "quit", label: `Encerrar e ${opts.verb}`, tone: "danger" }],
  });
  if (!choice) return false;
  if (choice === "save" && !(await saveAllTabs())) {
    toast("Nem todos os arquivos foram salvos. A janela continua aberta.", "error");
    return false;
  }
  return true;
}

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export function installCloseGuard(): () => void {
  const win = getCurrentWindow();
  let allowed = false;
  const unlisten = win.onCloseRequested(async (e) => {
    if (allowed) return;
    e.preventDefault();
    if (!(await confirmShutdown({ title: "Sair do Graph Visuals?", verb: "sair" }))) return;
    allowed = true;
    await win.destroy();
  });
  return () => void unlisten.then((f) => f());
}
