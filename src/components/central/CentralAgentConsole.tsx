import { useState } from "react";
import { AgentGlyph, Icon } from "../Icons";
import { SessionInput, StateChip, StopButton, TerminalHost } from "../AgentSessionView";
import { closeSession, sessionsStore } from "../../state/sessions";
import { projectStore } from "../../state/project";
import { forgetCentralAgent, launchCentralAgent, toggleGateway, toolsStore } from "../../state/tools";
import { commandLine, delegateDraft, useAgentProfiles } from "../AgentProfiles";

/**
 * Agente central: um CLI de agente conectado ao gateway MCP da IDE, que
 * descobre e chama as ferramentas registradas. Diferente da bancada clássica,
 * esta sessão recebe, por escolha do usuário, a configuração MCP na linha de
 * comando (Claude Code e Codex) — e nada além disso.
 */
export function CentralAgentConsole() {
  const central = toolsStore.use((s) => s.central);
  const gateway = toolsStore.use((s) => s.gateway);
  const agents = sessionsStore.use((s) => s.agents);
  const sessions = sessionsStore.use((s) => s.sessions);
  const root = projectStore.use((s) => s.root);
  const candidates = agents.filter((a) => a.kind === "agent" && a.path);
  const [pick, setPick] = useState("");
  const chosen = candidates.find((a) => a.id === pick) ?? candidates[0] ?? null;
  const { supported, profiles } = useAgentProfiles(chosen, root);
  const [profileName, setProfileName] = useState("");
  const profile = profiles.find((p) => p.name === profileName) ?? null;
  const session = central ? sessions.find((s) => s.id === central.sessionId) ?? null : null;
  const connected = central ? gateway.clients.filter((c) => c.session === central.key) : [];

  return (
    <section className="cx-console">
      <header className="cx-head">
        {session ? <AgentGlyph id={session.agentId} size={22} /> : <Icon name="orbit" />}
        <strong>Agente central</strong>
        {session && <StateChip state={session.state} code={session.exitCode} />}
        {central && (
          <span className={`cx-conn ${connected.length ? "on" : ""}`} title="Conexão MCP do agente com o gateway">
            {connected.length ? `MCP conectado · ${connected.reduce((n, c) => n + c.calls, 0)} chamadas` : "MCP aguardando conexão"}
          </span>
        )}
        <span className="spacer" />
        <GatewaySwitch />
        {session && (session.state === "running" || session.state === "starting") && <StopButton id={session.id} />}
        {session && session.state !== "running" && session.state !== "starting" && (
          <button
            className="icon-btn danger"
            title="Fechar sessão"
            onClick={() => {
              closeSession(session.id);
              forgetCentralAgent();
            }}
          >
            <Icon name="trash" />
          </button>
        )}
      </header>

      <div className="cx-console-body">
        {session ? (
          <>
              {central && !central.launch.automatic && <ManualSetup config={central.launch.mcpConfig} />}
              <TerminalHost id={session.id} />
              <SessionInput session={session} />
          </>
        ) : (
          <div className="cx-launch">
            <p>
              Escolha o agente que vai coordenar as ferramentas. Ele inicia no projeto com o servidor MCP{" "}
              <code>graph-visuals</code> e vê o catálogo como ferramentas próprias; cada chamada passa pelas permissões e
              aparece no grafo.
            </p>
            {candidates.length ? (
              <>
              <div className="row">
                <select
                  className="select"
                  value={chosen?.id ?? ""}
                  onChange={(e) => {
                    setPick(e.target.value);
                    setProfileName("");
                  }}
                >
                  {candidates.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                      {a.id === "claude" || a.id === "codex" ? "" : " (configuração manual)"}
                    </option>
                  ))}
                </select>
                {supported && profiles.length > 0 && (
                  <select
                    className="select"
                    value={profile?.name ?? ""}
                    title="Iniciar o CLI como um agente personalizado do ambiente"
                    onChange={(e) => setProfileName(e.target.value)}
                  >
                    <option value="">Agente padrão</option>
                    {profiles.map((p) => (
                      <option key={`${p.scope}:${p.name}`} value={p.name} title={p.description ?? ""}>
                        {p.label ?? p.name} ({p.scope === "project" ? "projeto" : "usuário"}
                        {p.direct ? "" : " · subagente"})
                      </option>
                    ))}
                  </select>
                )}
                <button
                  className="btn btn-sm btn-primary"
                  disabled={!chosen || !root}
                  onClick={() => chosen && void launchCentralAgent(chosen, profile ?? undefined)}
                >
                  Iniciar agente central
                </button>
              </div>
              {chosen && profile && (
                <p className="muted small" title={profile.file}>
                  {profile.description ? `${profile.description} · ` : ""}
                  {profile.direct ? (
                    <>
                      <code>{commandLine(chosen, profile)}</code> + configuração MCP
                    </>
                  ) : (
                    <>
                      Só existe como subagente: o pedido <code>{delegateDraft(profile.name)}…</code> fica pronto no campo de entrada.
                    </>
                  )}
                </p>
              )}
              </>
            ) : (
              <p className="muted">Nenhum CLI de agente encontrado no PATH.</p>
            )}
            {!root && <p className="muted">Abra um projeto primeiro.</p>}
            <p className="muted small">
              A bancada clássica não muda: lá os agentes continuam sem argumentos, variáveis ou contexto extra. Só esta
              sessão recebe a configuração MCP, visível no comando abaixo.
            </p>
            {gateway.running && (
              <details className="cx-details">
                <summary>Conectar outro cliente MCP</summary>
                <pre className="cx-pre small">
                  {JSON.stringify(
                    { mcpServers: { "graph-visuals": { command: gateway.exe, args: ["mcp-bridge", "--gateway", gateway.gatewayFile, "--agent", "Meu agente"] } } },
                    null,
                    2,
                  )}
                </pre>
              </details>
            )}
          </div>
        )}
      </div>
      {central && session && (
        <footer className="cx-console-foot muted" title={central.launch.args.join(" ")}>
          {session.agentName} {central.launch.args.length ? central.launch.args.map((a) => (a.includes(" ") ? `"${a}"` : a)).join(" ") : "(sem argumentos)"}
        </footer>
      )}
    </section>
  );
}

function GatewaySwitch() {
  const gateway = toolsStore.use((s) => s.gateway);
  return (
    <label className="cx-gateway" title={gateway.running ? `127.0.0.1:${gateway.port} · ${gateway.clients.length} cliente(s)` : "Gateway desligado: nenhum agente alcança as ferramentas"}>
      <span>Gateway{gateway.running ? ` · ${gateway.clients.length}` : ""}</span>
      <input type="checkbox" checked={gateway.running} onChange={(e) => void toggleGateway(e.target.checked)} />
      <span className="switch" />
    </label>
  );
}

function ManualSetup({ config }: { config: unknown }) {
  const text = JSON.stringify(config, null, 2);
  return (
    <details className="cx-details open-warn" open>
      <summary>Este CLI não recebe MCP pela linha de comando: registre o servidor abaixo nele.</summary>
      <pre className="cx-pre small">{text}</pre>
      <button className="btn btn-sm" onClick={() => void navigator.clipboard.writeText(text)}>
        <Icon name="copy" size={13} /> Copiar
      </button>
    </details>
  );
}
