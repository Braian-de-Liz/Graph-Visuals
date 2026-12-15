import { useEffect, useMemo, useState } from "react";
import { AgentGlyph, Icon } from "../Icons";
import { projectStore } from "../../state/project";
import { openInEditor } from "../../state/editor";
import {
  monitorStore,
  setReadSessions,
  startMonitor,
  type ActivityEvent,
  type ActivityKind,
  type AgentProcess,
  type AgentSessionInfo,
  type CentralView,
} from "../../state/monitor";
import { baseName, toRel } from "../../lib/paths";
import { ago } from "../../lib/useDismiss";

const KIND_LABEL: Record<ActivityKind, string> = {
  prompt: "pedido",
  message: "resposta",
  command: "comando",
  edit: "edição",
  write: "gravação",
  read: "leitura",
  search: "busca",
  web: "web",
  task: "subagente",
  plan: "plano",
  tool: "ferramenta",
  error: "falha",
};

/** Sessão com ação nos últimos 90 s conta como ativa. */
const ACTIVE_MS = 90_000;

/** Alterna a área central entre o grafo de execuções e o monitor. */
export function CentralViewSwitch({ view }: { view: CentralView }) {
  const running = monitorStore.use((s) => s.processes.length);
  return (
    <div className="cx-seg cx-view" role="tablist" aria-label="Área central">
      <button role="tab" aria-selected={view === "executions"} className={view === "executions" ? "on" : ""} onClick={() => monitorStore.set({ view: "executions" })}>
        Execuções
      </button>
      <button role="tab" aria-selected={view === "monitor"} className={view === "monitor" ? "on" : ""} onClick={() => monitorStore.set({ view: "monitor" })}>
        Agentes no PC{running > 0 && <span className="count">{running}</span>}
      </button>
    </div>
  );
}

/**
 * Agentes no PC: processos de CLIs de agente em execução (de qualquer
 * terminal) e a linha do tempo do que cada sessão está fazendo, lida dos
 * históricos que os CLIs gravam. Nada é enviado aos agentes.
 */
export function AgentMonitor() {
  const root = projectStore.use((s) => s.root);
  const scope = monitorStore.use((s) => s.scope);
  const readSessions = monitorStore.use((s) => s.readSessions);
  const processes = monitorStore.use((s) => s.processes);
  const sessions = monitorStore.use((s) => s.sessions);
  const events = monitorStore.use((s) => s.events);
  const selected = monitorStore.use((s) => s.selected);
  const loaded = monitorStore.use((s) => s.loaded);
  const error = monitorStore.use((s) => s.error);
  const [, tick] = useState(0);

  useEffect(() => startMonitor(), []);
  // Atualiza os "há N min" mesmo sem eventos novos.
  useEffect(() => {
    const id = window.setInterval(() => tick((n) => n + 1), 15_000);
    return () => window.clearInterval(id);
  }, []);

  const inScope = (cwd: string | null) => scope === "all" || (!!root && !!cwd && toRel(root, cwd) !== null);
  const procs = processes.filter((p) => inScope(p.cwd));
  const sess = sessions.filter((s) => inScope(s.cwd));
  const keys = new Set(sess.map((s) => s.key));
  const current = selected && keys.has(selected) ? selected : null;
  const timeline = useMemo(
    () => events.filter((e) => (current ? e.session === current : keys.has(e.session))).slice(-400).reverse(),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [events, current, sess.map((s) => s.key).join("|")],
  );
  const byKey = new Map(sessions.map((s) => [s.key, s]));
  const hiddenOut = processes.length - procs.length;

  /** Processo → sessão mais recente do mesmo agente na mesma pasta. */
  const sessionOf = (p: AgentProcess) =>
    sess.find((s) => s.agent === p.agent && !!s.cwd && !!p.cwd && s.cwd.replace(/[/\\]$/, "").toLowerCase() === p.cwd.replace(/[/\\]$/, "").toLowerCase());

  return (
    <section className="cx-graph mon">
      <header className="cx-head">
        <CentralViewSwitch view="monitor" />
        <div className="cx-seg" role="tablist" aria-label="Escopo">
          <button className={scope === "project" ? "on" : ""} onClick={() => monitorStore.set({ scope: "project" })} title={root ?? "Nenhum projeto aberto"}>
            Este projeto
          </button>
          <button className={scope === "all" ? "on" : ""} onClick={() => monitorStore.set({ scope: "all" })}>
            Todos
          </button>
        </div>
        <span className="spacer" />
        <label className="mon-toggle" title="Lê os históricos que o Claude Code e o Codex gravam no disco. Desligado, mostra só os processos.">
          <input type="checkbox" checked={readSessions} onChange={(e) => setReadSessions(e.target.checked)} />
          Mostrar ações
        </label>
      </header>

      <div className="mon-body">
        <div className="mon-side">
          <h4>
            Em execução <span className="count">{procs.length}</span>
          </h4>
          {!loaded ? (
            <p className="muted mon-empty">Lendo processos…</p>
          ) : procs.length === 0 ? (
            <p className="muted mon-empty">
              Nenhum CLI de agente rodando {scope === "project" ? "neste projeto" : "no computador"}.
              {hiddenOut > 0 && (
                <>
                  {" "}
                  <button className="cx-link" onClick={() => monitorStore.set({ scope: "all" })}>
                    {hiddenOut} em outras pastas
                  </button>
                </>
              )}
            </p>
          ) : (
            <ul className="mon-list">
              {procs.map((p) => (
                <ProcessRow key={p.pid} p={p} session={sessionOf(p)} />
              ))}
            </ul>
          )}

          {readSessions && (
            <>
              <h4>
                Sessões recentes <span className="count">{sess.length}</span>
              </h4>
              {sess.length === 0 ? (
                <p className="muted mon-empty">Nenhuma sessão do Claude Code ou do Codex nas últimas 12 h{scope === "project" ? " neste projeto" : ""}.</p>
              ) : (
                <ul className="mon-list">
                  <li>
                    <button className={`mon-sess${current === null ? " on" : ""}`} onClick={() => monitorStore.set({ selected: null })}>
                      <span className="mon-sess-title">Todas as sessões</span>
                    </button>
                  </li>
                  {sess.map((s) => (
                    <SessionRow key={s.key} s={s} on={current === s.key} />
                  ))}
                </ul>
              )}
            </>
          )}
          {error && <div className="cx-error">{error}</div>}
        </div>

        <div className="mon-main">
          {!readSessions ? (
            <Empty>
              <p>Leitura das ações desligada.</p>
              <p className="muted">Só os processos são mostrados. Ligue “Mostrar ações” para ver o que cada sessão está fazendo.</p>
            </Empty>
          ) : timeline.length === 0 ? (
            <Empty>
              <p>Nenhuma ação ainda.</p>
              <p className="muted">
                Quando um agente do Claude Code ou do Codex rodar um comando, editar ou ler um arquivo, aparece aqui, de qualquer terminal. Os
                demais CLIs aparecem só como processos.
              </p>
            </Empty>
          ) : (
            <ol className="mon-timeline">
              {timeline.map((e) => (
                <EventRow key={e.seq} e={e} root={root} session={current ? null : byKey.get(e.session) ?? null} />
              ))}
            </ol>
          )}
          <p className="mon-note muted">
            Só leitura: a IDE consulta a lista de processos do sistema e os históricos que os próprios CLIs gravam. Nada é enviado aos agentes.
          </p>
        </div>
      </div>
    </section>
  );
}

function Empty({ children }: { children: React.ReactNode }) {
  return (
    <div className="cx-graph-empty">
      <Icon name="orbit" size={28} />
      {children}
    </div>
  );
}

function AgentIcon({ agent, size = 22 }: { agent: string; size?: number }) {
  return <AgentGlyph id={agent} size={size} />;
}

function ProcessRow({ p, session }: { p: AgentProcess; session: AgentSessionInfo | undefined }) {
  const cpus = monitorStore.use((s) => s.cpus);
  const cpu = Math.round(p.cpu / Math.max(cpus, 1));
  const args = p.args.join(" ");
  return (
    <li>
      <button
        className="mon-proc"
        disabled={!session}
        title={`${p.cwd ?? "pasta desconhecida"}\nPID ${p.pid}${args ? `\n${args}` : ""}${session ? "\nClique para ver a sessão" : ""}`}
        onClick={() => session && monitorStore.set({ selected: session.key })}
      >
        <span className={`cx-dot ${p.cpu > 2 ? "running" : "ok"}`} />
        <AgentIcon agent={p.agent} />
        <span className="mon-proc-main">
          <span className="mon-proc-name">
            {p.name}
            {p.fromIde && <span className="cx-badge">IDE</span>}
          </span>
          <span className="mon-proc-sub">
            {p.cwd ? baseName(p.cwd) : "?"} · aberto {ago(p.started)}
          </span>
        </span>
        <span className="mon-proc-stats">
          <span>{cpu}% CPU</span>
          <span>{fmtMem(p.memory)}</span>
        </span>
      </button>
    </li>
  );
}

function SessionRow({ s, on }: { s: AgentSessionInfo; on: boolean }) {
  const active = Date.now() - s.last < ACTIVE_MS;
  return (
    <li>
      <button className={`mon-sess${on ? " on" : ""}`} title={`${s.cwd ?? ""}\n${s.file}`} onClick={() => monitorStore.set({ selected: s.key })}>
        <span className={`cx-dot ${active ? "running" : "off"}`} />
        <AgentIcon agent={s.agent} />
        <span className="mon-proc-main">
          <span className="mon-sess-title">{s.title ?? "Sessão sem título"}</span>
          <span className="mon-proc-sub">
            {s.cwd ? baseName(s.cwd) : "?"} · {ago(s.last)} · {s.events} {s.events === 1 ? "ação" : "ações"}
          </span>
        </span>
      </button>
    </li>
  );
}

function EventRow({ e, root, session }: { e: ActivityEvent; root: string | null; session: AgentSessionInfo | null }) {
  const [open, setOpen] = useState(false);
  const time = new Date(e.ts).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const long = e.kind === "message" || e.kind === "prompt";
  return (
    <li className={`mon-ev k-${e.kind}`}>
      <span className="mon-ev-time">{time}</span>
      <span className="mon-ev-kind">{KIND_LABEL[e.kind] ?? e.kind}</span>
      <div className="mon-ev-body">
        <div className={`mon-ev-title${long ? " long" : ""}`}>
          {session && (
            <span className="mon-ev-agent" title={session.title ?? ""}>
              <AgentIcon agent={session.agent} size={18} />
            </span>
          )}
          {e.title}
        </div>
        {e.files.length > 0 && (
          <div className="mon-ev-files">
            {e.files.map((f) => {
              const rel = root ? toRel(root, f) : null;
              return rel !== null && rel !== "" ? (
                <button key={f} className="cx-link" title="Abrir no editor" onClick={() => openInEditor(f)}>
                  {rel}
                </button>
              ) : (
                <span key={f} title={f}>
                  {f}
                </span>
              );
            })}
          </div>
        )}
        {e.detail && e.detail !== e.title && (
          <>
            <button className="mon-ev-more" onClick={() => setOpen(!open)}>
              {open ? "ocultar" : e.kind === "command" ? "comando" : "detalhes"}
            </button>
            {open && <pre className="mon-ev-detail">{e.detail}</pre>}
          </>
        )}
      </div>
    </li>
  );
}

function fmtMem(bytes: number): string {
  const mb = bytes / (1024 * 1024);
  return mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`;
}
