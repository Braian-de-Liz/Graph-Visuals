import { useMemo } from "react";
import { Icon } from "../Icons";
import type { Artifact, ExecutionRecord } from "../../lib/toolsIpc";
import { selectExecution, toolsStore } from "../../state/tools";
import { openInEditor } from "../../state/editor";
import { revealInOs } from "../../lib/ipc";
import { size } from "./ExecutionInspector";

interface Entry {
  artifact: Artifact;
  /** Execuções que geraram o arquivo, mais recente primeiro. */
  history: ExecutionRecord[];
}

/** Artifact Management: arquivos gerados, agrupados por caminho, com a origem de cada versão. */
export function ArtifactExplorer() {
  const executions = toolsStore.use((s) => s.executions);
  const entries = useMemo(() => {
    const map = new Map<string, Entry>();
    for (const e of executions) {
      for (const a of e.artifacts) {
        const cur = map.get(a.path);
        if (cur) cur.history.push(e);
        else map.set(a.path, { artifact: a, history: [e] });
      }
    }
    return [...map.values()].sort((a, b) => b.history[0].createdAt - a.history[0].createdAt);
  }, [executions]);

  if (!entries.length)
    return (
      <p className="panel-empty">
        Nenhum arquivo produzido ainda. Parâmetros do tipo <code>outputPath</code> e caminhos citados na saída JSON viram
        artefatos ligados à execução que os gerou.
      </p>
    );

  // Agrupa por diretório para organizar os resultados.
  const groups = new Map<string, Entry[]>();
  for (const en of entries) {
    const dir = en.artifact.rel.includes("/") ? en.artifact.rel.slice(0, en.artifact.rel.lastIndexOf("/")) : ".";
    groups.set(dir, [...(groups.get(dir) ?? []), en]);
  }

  return (
    <div className="cx-artifact-explorer">
      {[...groups.entries()].map(([dir, list]) => (
        <section key={dir}>
          <h4 className="cx-sub">
            <Icon name="folder" size={13} /> {dir}
          </h4>
          <ul className="cx-artifacts">
            {list.map(({ artifact: a, history }) => (
              <li key={a.path} className="cx-artifact">
                <div className="row">
                  <Icon name="file" size={13} />
                  <button className="cx-link" title={a.path} onClick={() => openInEditor(a.path)}>
                    {a.rel.slice(a.rel.lastIndexOf("/") + 1)}
                  </button>
                  <span className="muted">{size(a.size)}</span>
                  <span className="spacer" />
                  <button className="icon-btn" title="Revelar no sistema" onClick={() => void revealInOs(a.path)}>
                    <Icon name="folderOpen" size={13} />
                  </button>
                </div>
                <ol className="cx-gen">
                  {history.slice(0, 5).map((e) => (
                    <li key={e.id}>
                      <button className="cx-link" onClick={() => selectExecution(e.id)}>
                        {e.toolName} · {e.operation}
                      </button>
                      <span className="muted">
                        {" "}
                        por {e.actor.name} · {new Date(e.createdAt).toLocaleTimeString("pt-BR")}
                      </span>
                    </li>
                  ))}
                  {history.length > 5 && <li className="muted">+{history.length - 5} gerações anteriores</li>}
                </ol>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
