import { useEffect } from "react";
import { Icon } from "../Icons";
import type { Rule } from "../../lib/toolsIpc";
import { loadPermissions, respondPermission, setAgentAccess, setRule, toolsStore } from "../../state/tools";

const RULE_TEXT: Record<Rule, string> = { allow: "Permitir", ask: "Perguntar", deny: "Bloquear" };

/** Permission Manager: acesso dos agentes, regras e registro das autorizações. */
export function PermissionsPanel() {
  const perms = toolsStore.use((s) => s.permissions);
  useEffect(() => {
    void loadPermissions();
  }, []);
  const rules = Object.entries(perms.policy.rules).sort(([a], [b]) => a.localeCompare(b));

  return (
    <div className="cx-perms">
      <label className="toggle">
        <span className="toggle-text">
          <span>Agentes podem usar ferramentas</span>
          <small>Desligado, todo pedido vindo do gateway é negado. Pedidos feitos por você na interface continuam.</small>
        </span>
        <input type="checkbox" checked={perms.policy.agentAccess} onChange={(e) => void setAgentAccess(e.target.checked)} />
        <span className="switch" />
      </label>

      <section className="cx-card">
        <h4 className="cx-sub">Regras</h4>
        <p className="muted small">
          Sem regra: operações de leitura rodam direto; operações sensíveis e ferramentas definidas pelo projeto pedem
          autorização quando o pedido vem de um agente. Caminhos ficam sempre restritos ao projeto, sem shell e com
          tempo limite.
        </p>
        {rules.length ? (
          <ul className="cx-rules">
            {rules.map(([key, rule]) => (
              <li key={key}>
                <code>{key}</code>
                <span className="spacer" />
                <select className={`select cx-rule ${rule}`} value={rule} onChange={(e) => void setRule(key, e.target.value as Rule)}>
                  {(Object.keys(RULE_TEXT) as Rule[]).map((r) => (
                    <option key={r} value={r}>
                      {RULE_TEXT[r]}
                    </option>
                  ))}
                </select>
                <button className="icon-btn" title="Remover regra" onClick={() => void setRule(key, null)}>
                  <Icon name="x" size={13} />
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="muted small">Nenhuma regra. Defina-as no catálogo de ferramentas ou ao responder um pedido.</p>
        )}
      </section>

      <section className="cx-card">
        <h4 className="cx-sub">Autorizações recentes</h4>
        {perms.audit.length ? (
          <table className="cx-audit">
            <tbody>
              {perms.audit.slice(0, 80).map((a, i) => (
                <tr key={i} className={a.decision}>
                  <td>{new Date(a.at).toLocaleTimeString("pt-BR")}</td>
                  <td>
                    {a.toolId}:{a.operation}
                  </td>
                  <td>{a.actor.name}</td>
                  <td>
                    {a.decision === "allowed" ? "permitida" : "negada"} <span className="muted">({BY[a.by]})</span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          <p className="muted small">Nada ainda.</p>
        )}
      </section>
    </div>
  );
}

const BY = { policy: "regra", user: "você", default: "padrão", timeout: "sem resposta" } as const;

/** Pedido de autorização de um agente: aparece por cima de tudo até ser respondido. */
export function PermissionPrompt() {
  const pending = toolsStore.use((s) => s.pending);
  const req = pending[0];
  if (!req) return null;
  const answer = (allow: boolean, remember: "once" | "operation" | "tool") => void respondPermission(req.executionId, allow, remember);
  return (
    <div className="overlay cx-perm-overlay">
      <div className="cx-perm glass-strong" role="alertdialog" aria-labelledby="cx-perm-title">
        <header>
          <Icon name="bell" />
          <h3 id="cx-perm-title">Autorizar execução?</h3>
          {pending.length > 1 && <span className="count">+{pending.length - 1}</span>}
        </header>
        <p>
          <strong>{req.actor.name}</strong> quer executar <strong>{req.toolName}</strong> · <code>{req.operation}</code>
          {req.reason && <span className="muted"> — {req.reason}</span>}
        </p>
        <pre className="cx-pre small">{req.argv.join(" ")}</pre>
        <div className="cx-perm-actions">
          <button className="btn btn-sm btn-danger" onClick={() => answer(false, "once")}>
            Negar
          </button>
          <button className="btn btn-sm" title="Bloqueia esta operação para pedidos futuros" onClick={() => answer(false, "operation")}>
            Sempre negar
          </button>
          <span className="spacer" />
          <button className="btn btn-sm" title="Permite esta operação nos próximos pedidos" onClick={() => answer(true, "operation")}>
            Sempre permitir
          </button>
          <button className="btn btn-sm btn-primary" autoFocus onClick={() => answer(true, "once")}>
            Permitir uma vez
          </button>
        </div>
        <p className="muted small">Sem resposta em 5 minutos, o pedido é negado.</p>
      </div>
    </div>
  );
}
