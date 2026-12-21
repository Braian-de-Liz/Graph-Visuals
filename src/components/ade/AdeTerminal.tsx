import { SessionInput, StateChip, StopButton, TerminalHost } from "../AgentSessionView";
import { AgentGlyph, Icon } from "../Icons";
import { closeSession, sessionsStore } from "../../state/sessions";

/** Terminais dos agentes abertos pela IDE, ao lado do fluxo. */
export function AdeTerminal({ id, onPick }: { id: string | null; onPick: (id: string) => void }) {
  const sessions = sessionsStore.use((s) => s.sessions);
  const current = sessions.find((s) => s.id === id) ?? sessions[sessions.length - 1];
  if (!current)
    return (
      <div className="ade-term-empty muted">
        <Icon name="terminal" size={24} />
        <p>Nenhum agente aberto pela IDE.</p>
        <p>Inicie um na lista à esquerda. Agentes abertos em outros terminais aparecem no fluxo, só para acompanhar.</p>
      </div>
    );
  const alive = current.state === "running" || current.state === "starting";
  return (
    <div className="ade-term">
      <div className="ade-term-tabs" role="tablist">
        {sessions.map((s) => (
          <button key={s.id} role="tab" aria-selected={s.id === current.id} className={s.id === current.id ? "on" : ""} title={`${s.agentName} — ${s.title}`} onClick={() => onPick(s.id)}>
            <AgentGlyph id={s.agentId} size={18} />
            {s.title}
          </button>
        ))}
      </div>
      <div className="ade-term-bar">
        <StateChip state={current.state} code={current.exitCode} />
        <span className="spacer" />
        {alive ? (
          <StopButton id={current.id} />
        ) : (
          <button className="icon-btn" title="Fechar sessão" onClick={() => closeSession(current.id)}>
            <Icon name="close" />
          </button>
        )}
      </div>
      <TerminalHost key={current.id} id={current.id} />
      <SessionInput key={`i${current.id}`} session={current} />
    </div>
  );
}
