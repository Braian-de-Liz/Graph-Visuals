import { useMemo, useState } from "react";
import { Icon } from "../Icons";
import { mcpName, type RegisteredTool, type Rule, type ToolSource } from "../../lib/toolsIpc";
import { openRunForm, refreshTools, registerTool, setRule, toolsStore, unregisterTool } from "../../state/tools";
import { ask } from "../../state/dialog";

export const SOURCE_LABEL: Record<ToolSource, string> = {
  builtin: "incluída",
  cliAnything: "CLI-Anything",
  user: "usuário",
  project: "projeto",
};

const RULE_LABEL: Record<Rule | "", string> = { "": "Padrão", allow: "Permitir", ask: "Perguntar", deny: "Bloquear" };

const TEMPLATE = `{
  "id": "minha-ferramenta",
  "name": "Minha ferramenta",
  "description": "O que ela faz.",
  "command": "meu-cli",
  "versionArgs": ["--version"],
  "operations": [
    {
      "id": "exportar",
      "description": "Exporta o arquivo indicado.",
      "args": ["export", "{entrada}", "--out", "{saida}", {"when": "rapido", "args": ["--fast"]}],
      "params": [
        {"name": "entrada", "type": "path", "required": true},
        {"name": "saida", "type": "outputPath", "required": true},
        {"name": "rapido", "type": "boolean"}
      ],
      "sensitive": true,
      "jsonOutput": false,
      "timeoutMs": 60000
    }
  ]
}`;

/** Tool Registry Interface: catálogo, disponibilidade, capacidades e permissões. */
export function ToolRegistryPanel() {
  const tools = toolsStore.use((s) => s.tools);
  const refreshing = toolsStore.use((s) => s.refreshing);
  const selected = toolsStore.use((s) => s.selectedToolId);
  const [filter, setFilter] = useState("");
  const [adding, setAdding] = useState(false);

  const shown = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return tools;
    return tools.filter((t) =>
      [t.manifest.id, t.manifest.name, t.manifest.description, ...t.manifest.tags].some((x) => x.toLowerCase().includes(q)),
    );
  }, [tools, filter]);
  const available = tools.filter((t) => t.available).length;

  return (
    <section className="cx-panel cx-registry">
      <header className="cx-head">
        <strong>Ferramentas</strong>
        <span className="count" title="Disponíveis / registradas">
          {available}/{tools.filter((t) => !t.error).length}
        </span>
        <span className="spacer" />
        <button className={`icon-btn ${adding ? "on" : ""}`} title="Registrar ferramenta" onClick={() => setAdding(!adding)}>
          <Icon name="plus" />
        </button>
        <button className={`icon-btn ${refreshing ? "spin" : ""}`} title="Redescobrir ferramentas e verificar versões" disabled={refreshing} onClick={() => void refreshTools()}>
          <Icon name="refresh" />
        </button>
      </header>

      {adding ? (
        <AddToolForm onDone={() => setAdding(false)} />
      ) : (
        <>
          <div className="cx-filter">
            <Icon name="search" size={13} />
            <input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filtrar ferramentas" spellCheck={false} />
          </div>
          <ul className="cx-tool-list">
            {shown.map((t) => (
              <ToolItem key={t.manifest.id} tool={t} open={selected === t.manifest.id} />
            ))}
            {!shown.length && <li className="panel-empty">{tools.length ? "Nada encontrado." : "Carregando o catálogo…"}</li>}
          </ul>
          <p className="cx-foot muted">
            CLIs <code>cli-anything-*</code> no PATH são descobertos automaticamente. Manifestos em{" "}
            <code>.graph-visuals/tools/</code> do projeto sempre pedem autorização.
          </p>
        </>
      )}
    </section>
  );
}

function ToolItem({ tool, open }: { tool: RegisteredTool; open: boolean }) {
  const rules = toolsStore.use((s) => s.permissions.policy.rules);
  const m = tool.manifest;
  const status = tool.error ? "error" : tool.available ? "ok" : "off";
  const toggle = () => toolsStore.set({ selectedToolId: open ? null : m.id });

  return (
    <li className={`cx-tool ${open ? "open" : ""}`}>
      <button className="cx-tool-row" onClick={toggle} aria-expanded={open}>
        <span className={`cx-dot ${status}`} />
        <span className="cx-tool-name">{m.name}</span>
        <span className="cx-badge">{SOURCE_LABEL[m.source]}</span>
        <Icon name="chevronRight" size={12} className="cx-caret" />
      </button>
      {open && (
        <div className="cx-tool-body">
          {tool.error ? (
            <p className="cx-error">{tool.error}</p>
          ) : (
            <>
              {m.description && <p className="muted">{m.description}</p>}
              <dl className="cx-meta">
                <dt>Comando</dt>
                <dd title={tool.path ?? ""}>{tool.path ?? `${m.command} (não encontrado)`}</dd>
                <dt>Versão</dt>
                <dd>{tool.version ?? "—"}</dd>
                {!!m.requires.length && (
                  <>
                    <dt>Requer</dt>
                    <dd>
                      {m.requires.map((r) => (
                        <span key={r} className={tool.missing.includes(r) ? "cx-missing" : ""}>
                          {r}{" "}
                        </span>
                      ))}
                    </dd>
                  </>
                )}
                <dt>Permissão</dt>
                <dd>
                  <RuleSelect value={rules[m.id] ?? ""} onChange={(r) => void setRule(m.id, r)} />
                </dd>
              </dl>
              <ul className="cx-ops">
                {m.operations.map((op) => (
                  <li key={op.id}>
                    <div className="cx-op-head">
                      <code>{op.id}</code>
                      {op.sensitive && <span className="cx-badge warn">sensível</span>}
                      {op.jsonOutput && <span className="cx-badge">JSON</span>}
                      <span className="spacer" />
                      <RuleSelect compact value={rules[`${m.id}:${op.id}`] ?? ""} onChange={(r) => void setRule(`${m.id}:${op.id}`, r)} />
                      <button className="btn btn-sm" disabled={!tool.available} onClick={() => openRunForm(m.id, op.id)}>
                        Executar
                      </button>
                    </div>
                    {op.description && <p className="muted">{op.description}</p>}
                    {!!op.params.length && (
                      <p className="cx-params">
                        {op.params.map((p) => (
                          <span key={p.name} title={p.description}>
                            {p.name}
                            {p.required ? "" : "?"}: <i>{p.type}</i>
                          </span>
                        ))}
                      </p>
                    )}
                    <p className="cx-mcp" title="Nome visto pelo agente central (MCP)">
                      MCP · {mcpName(m.id, op.id)}
                    </p>
                  </li>
                ))}
              </ul>
            </>
          )}
          {(m.source === "user" || tool.manifestFile) && (
            <div className="row">
              {tool.manifestFile && <span className="muted cx-file" title={tool.manifestFile}>{tool.manifestFile}</span>}
              <span className="spacer" />
              {m.source === "user" && !tool.error && (
                <button
                  className="btn btn-sm btn-danger"
                  onClick={async () => {
                    const c = await ask({
                      title: `Remover ${m.name}?`,
                      body: "O manifesto será apagado do diretório de configuração da IDE. O executável não é alterado.",
                      actions: [{ id: "rm", label: "Remover", tone: "danger" }],
                    });
                    if (c === "rm") void unregisterTool(m.id);
                  }}
                >
                  Remover
                </button>
              )}
            </div>
          )}
        </div>
      )}
    </li>
  );
}

function RuleSelect({ value, onChange, compact }: { value: Rule | ""; onChange: (r: Rule | null) => void; compact?: boolean }) {
  return (
    <select
      className={`select cx-rule ${value} ${compact ? "compact" : ""}`}
      value={value}
      title="Permissão (Padrão: leitura liberada; operações sensíveis e do projeto pedem confirmação quando vêm de agentes)"
      onChange={(e) => onChange((e.target.value || null) as Rule | null)}
    >
      {(Object.keys(RULE_LABEL) as (Rule | "")[]).map((r) => (
        <option key={r} value={r}>
          {RULE_LABEL[r]}
        </option>
      ))}
    </select>
  );
}

function AddToolForm({ onDone }: { onDone: () => void }) {
  const [text, setText] = useState(TEMPLATE);
  const [busy, setBusy] = useState(false);
  return (
    <div className="cx-add">
      <p className="muted">
        Descreva o executável e suas operações. Cada <code>{"{param}"}</code> do modelo vira um argumento; nada passa por
        shell. Tipos: string, number, boolean, path, outputPath, enum, stringList.
      </p>
      <textarea value={text} spellCheck={false} onChange={(e) => setText(e.target.value)} />
      <div className="row">
        <button
          className="btn btn-sm btn-primary"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            const ok = await registerTool(text);
            setBusy(false);
            if (ok) onDone();
          }}
        >
          Registrar
        </button>
        <button className="btn btn-sm" onClick={onDone}>
          Cancelar
        </button>
        <span className="spacer" />
        <button className="btn btn-sm" onClick={() => setText(TEMPLATE)}>
          Modelo
        </button>
      </div>
    </div>
  );
}
