import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./Icons";
import { agentProfiles, onFsChanged, type AgentInfo, type AgentProfile } from "../lib/ipc";
import { delegateDraft, launchSession, type Dock } from "../state/sessions";
import { toast } from "../state/ui";

/** CLIs que aceitam iniciar com um agente personalizado, e onde ele é definido. */
export const PROFILE_DIRS: Record<string, string> = {
  claude: ".claude/agents",
  opencode: ".opencode/agents",
  copilot: ".github/agents",
  kiro: ".kiro/agents",
  antigravity: ".agents/agents",
  codex: ".codex/agents",
};

/** Pastas de agentes cujo conteúdo, ao mudar no projeto, recarrega a lista. */
const WATCHED =
  /[\\/](\.claude[\\/]agents|\.opencode[\\/]agents?|\.github[\\/]agents|\.kiro[\\/]agents|[._]agents?[\\/]agents|\.codex[\\/]agents)([\\/]|$)|[\\/]opencode\.jsonc?$/;

/** Agentes personalizados de `agent` no projeto `root`, recarregados quando os arquivos mudam. */
export function useAgentProfiles(agent: AgentInfo | null, root: string | null) {
  const supported = !!agent && agent.kind === "agent" && agent.id in PROFILE_DIRS;
  const [profiles, setProfiles] = useState<AgentProfile[]>([]);
  const [loading, setLoading] = useState(false);
  const agentId = agent?.id ?? null;
  // Só a resposta do pedido mais recente vale (trocar de agente rápido não mistura listas).
  const latest = useRef(0);

  const reload = useCallback(async () => {
    const req = ++latest.current;
    if (!supported || !agentId) {
      setProfiles([]);
      return;
    }
    setLoading(true);
    let list: AgentProfile[] = [];
    try {
      list = await agentProfiles(agentId, root);
    } catch (e) {
      console.error("agent_profiles", e);
    }
    if (req !== latest.current) return;
    setProfiles(list);
    setLoading(false);
  }, [supported, agentId, root]);

  useEffect(() => {
    void reload();
    if (!supported) return;
    const un = onFsChanged((e) => {
      if (e.rescan || e.paths.some((p) => WATCHED.test(p))) void reload();
    });
    return () => void un.then((f) => f());
  }, [reload, supported]);

  return { supported, profiles, loading, reload };
}

/** Linha de comando exibida ao usuário antes de iniciar. */
export const commandLine = (agent: AgentInfo, p: AgentProfile) =>
  [agent.command, ...p.args].map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(" ");

export { delegateDraft };

/**
 * Inicia o CLI como o agente escolhido. Se o CLI só aceita esse agente como
 * subagente, abre uma sessão normal (sem argumentos) e deixa o pedido de
 * delegação pronto no campo de entrada e na área de transferência; nada é
 * enviado sem o usuário confirmar.
 */
export function launchProfile(agent: AgentInfo, root: string | null, dock: Dock, p: AgentProfile): string {
  if (p.direct) return launchSession(agent, root, dock, { args: p.args, profile: p.name });
  const draft = delegateDraft(p.name);
  const id = launchSession(agent, root, dock, { profile: p.name, draft });
  void navigator.clipboard.writeText(draft).catch(() => {});
  toast(`${agent.name} usa “${p.name}” só como subagente: o pedido ficou pronto no campo de entrada e foi copiado. Complete e envie.`);
  return id;
}

/**
 * Lista os agentes personalizados do ambiente (Claude Code, OpenCode, Copilot
 * CLI, Kiro CLI, Antigravity e Codex) com um botão para iniciar o CLI
 * diretamente como aquele agente, ou, se ele só existir como subagente, para
 * abrir a sessão com o pedido de delegação pronto.
 */
export function AgentProfileList({
  agent,
  root,
  onLaunch,
}: {
  agent: AgentInfo;
  root: string | null;
  onLaunch: (p: AgentProfile) => void;
}) {
  const { supported, profiles, loading, reload } = useAgentProfiles(agent, root);
  if (!supported) return null;

  return (
    <div className="profile-section">
      <div className="section-label">
        Agentes do ambiente <span className="count">{profiles.length}</span>
        <span className="spacer" />
        <button className="icon-btn small" title="Procurar de novo" disabled={loading} onClick={() => void reload()}>
          <Icon name="refresh" size={13} />
        </button>
      </div>
      {profiles.length === 0 ? (
        <p className="session-empty">
          Nenhum agente personalizado em <code>{PROFILE_DIRS[agent.id]}</code> do projeto ou da sua pasta de usuário.
        </p>
      ) : (
        <ul className="profile-list">
          {profiles.map((p) => (
            <li key={`${p.scope}:${p.name}`}>
              <button
                className="profile-row"
                disabled={!agent.path}
                title={
                  p.direct
                    ? `${commandLine(agent, p)}\n${p.file}`
                    : `${agent.name} só chama este agente como subagente. Abre uma sessão normal com o pedido pronto para você completar.\n${p.file}`
                }
                onClick={() => onLaunch(p)}
              >
                <span className="profile-main">
                  <span className="profile-name">{p.label ?? p.name}</span>
                  <span className={`profile-scope ${p.scope}`}>{p.scope === "project" ? "projeto" : "usuário"}</span>
                  {!p.direct && <span className="profile-scope sub">subagente</span>}
                </span>
                {p.description && <span className="profile-desc">{p.description}</span>}
                <span className="profile-cmd">{p.direct ? commandLine(agent, p) : `${agent.command} · “${delegateDraft(p.name)}…”`}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
