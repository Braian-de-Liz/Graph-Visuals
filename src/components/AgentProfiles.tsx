import { useCallback, useEffect, useState } from "react";
import { Icon } from "./Icons";
import { agentProfiles, onFsChanged, type AgentInfo, type AgentProfile } from "../lib/ipc";

/** CLIs que aceitam iniciar com um agente personalizado, e onde ele é definido. */
export const PROFILE_DIRS: Record<string, string> = {
  claude: ".claude/agents",
  opencode: ".opencode/agent",
  copilot: ".github/agents",
  kiro: ".kiro/agents",
};

/** Pastas de agentes cujo conteúdo, ao mudar no projeto, recarrega a lista. */
const WATCHED = /[\\/](\.claude[\\/]agents|\.opencode[\\/]agents?|\.github[\\/]agents|\.kiro[\\/]agents)([\\/]|$)/;

/** Agentes personalizados de `agent` no projeto `root`, recarregados quando os arquivos mudam. */
export function useAgentProfiles(agent: AgentInfo | null, root: string | null) {
  const supported = !!agent && agent.kind === "agent" && agent.id in PROFILE_DIRS;
  const [profiles, setProfiles] = useState<AgentProfile[]>([]);
  const [loading, setLoading] = useState(false);
  const agentId = agent?.id ?? null;

  const reload = useCallback(async () => {
    if (!supported || !agentId) {
      setProfiles([]);
      return;
    }
    setLoading(true);
    try {
      setProfiles(await agentProfiles(agentId, root));
    } catch (e) {
      console.error("agent_profiles", e);
      setProfiles([]);
    } finally {
      setLoading(false);
    }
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

/**
 * Lista os agentes personalizados do ambiente (subagentes do Claude Code,
 * agentes do OpenCode, Copilot CLI e Kiro CLI) com um botão para iniciar o
 * CLI diretamente como aquele agente.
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
                title={`${commandLine(agent, p)}\n${p.file}`}
                onClick={() => onLaunch(p)}
              >
                <span className="profile-main">
                  <span className="profile-name">{p.name}</span>
                  <span className={`profile-scope ${p.scope}`}>{p.scope === "project" ? "projeto" : "usuário"}</span>
                </span>
                {p.description && <span className="profile-desc">{p.description}</span>}
                <span className="profile-cmd">{commandLine(agent, p)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
