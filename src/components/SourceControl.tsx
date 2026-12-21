// Controle de versão na aba "Alterações": preparar arquivos, commit e push.
import { gitStore, commitChanges, pushBranch, stageChanges, unstageChanges } from "../state/git";
import type { GitChange } from "../lib/ipc";
import { joinRel } from "../lib/paths";
import { openContextMenu } from "./ContextMenu";
import { menuFor } from "../state/explorer";
import { FileIcon } from "./FileIcon";
import { gitLabel } from "./FileTree";
import { Icon } from "./Icons";
import { openFileAndLocate } from "./ProjectExplorer";

const byPath = (a: GitChange, b: GitChange) => a.rel.localeCompare(b.rel);

export function SourceControl({ root }: { root: string }) {
  const status = gitStore.use((s) => s.status);
  const busy = gitStore.use((s) => s.busy);
  const switching = gitStore.use((s) => s.switching);
  const message = gitStore.use((s) => s.message);
  if (!status) return null;

  const changes = status.changes.slice().sort(byPath);
  const staged = changes.filter((c) => c.staged);
  const unstaged = changes.filter((c) => c.unstaged);
  const locked = busy !== null || switching;
  const unpublished = !status.upstream && !!status.branch;

  return (
    <div className="scm">
      <div className="scm-commit">
        <textarea
          className="scm-message"
          rows={2}
          aria-label="Mensagem do commit"
          placeholder={`Mensagem (Ctrl+Enter para commit${status.branch ? ` em ${status.branch}` : ""})`}
          value={message}
          onChange={(e) => gitStore.set({ message: e.target.value })}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return;
            e.preventDefault();
            void commitChanges();
          }}
        />
        <div className="scm-actions">
          <button className="btn btn-sm btn-primary" disabled={locked || !message.trim() || !changes.length} onClick={() => void commitChanges()}>
            <Icon name="check" size={13} /> {busy === "commit" ? "Commitando…" : "Commit"}
          </button>
          <button
            className="btn btn-sm"
            disabled={locked || !status.branch || (!unpublished && !status.ahead)}
            title={unpublished ? "Publicar a branch no remoto" : `Enviar para ${status.upstream}`}
            onClick={() => void pushBranch()}
          >
            <Icon name="upload" size={13} />
            {busy === "push" ? "Enviando…" : unpublished ? "Publicar branch" : `Push${status.ahead ? ` ↑${status.ahead}` : ""}`}
          </button>
        </div>
      </div>

      {!changes.length && <div className="panel-empty">Nenhuma alteração desde o último commit.</div>}
      <Section title="Preparadas" root={root} changes={staged} staged locked={locked} />
      <Section title="Alterações" root={root} changes={unstaged} locked={locked} />
    </div>
  );
}

function Section(props: { title: string; root: string; changes: GitChange[]; staged?: boolean; locked: boolean }) {
  const { title, root, changes, staged, locked } = props;
  if (!changes.length) return null;
  const apply = staged ? unstageChanges : stageChanges;
  const icon = staged ? "minimize" : "plus";
  // Conflitos só são preparados um a um, depois de resolvidos.
  const bulk = staged ? changes : changes.filter((c) => c.status !== "C");
  return (
    <section>
      <header className="scm-head">
        <span>{title}</span>
        <span className="count">{changes.length}</span>
        <span className="spacer" />
        <button
          className="icon-btn"
          title={staged ? "Retirar tudo" : "Preparar tudo (git add)"}
          disabled={locked || !bulk.length}
          onClick={() => void apply(bulk)}
        >
          <Icon name={icon} size={13} />
        </button>
      </header>
      <ul className="flat-list" aria-label={title}>
        {changes.map((c) => {
          const slash = c.rel.lastIndexOf("/");
          const name = c.rel.slice(slash + 1);
          // Arquivo excluído não existe mais no disco: não há o que abrir.
          const gone = c.status === "D";
          const abs = joinRel(root, c.rel);
          return (
            <li
              key={c.rel}
              tabIndex={0}
              className={`git-${c.status} ${gone ? "gone" : ""}`}
              title={`${c.rel} — ${gitLabel(c)}`}
              onClick={() => !gone && openFileAndLocate(abs)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.target !== e.currentTarget || gone) return;
                e.preventDefault();
                openFileAndLocate(abs);
              }}
              onContextMenu={(e) => (gone ? e.preventDefault() : openContextMenu(e, menuFor({ path: abs, isDir: false }, openFileAndLocate)))}
            >
              <FileIcon name={name} size={14} />
              <span className="name">{name}</span>
              <span className="dir">{c.rel.slice(0, Math.max(slash, 0))}</span>
              <button
                className="icon-btn scm-act"
                title={staged ? "Retirar do commit" : "Preparar (git add)"}
                disabled={locked}
                onClick={(e) => {
                  e.stopPropagation();
                  void apply([c]);
                }}
              >
                <Icon name={icon} size={13} />
              </button>
              <span className="git-badge">{c.status}</span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
