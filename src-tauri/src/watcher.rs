//! File Watcher do projeto ativo (notify + debounce).
//!
//! Eventos são agrupados pelo debouncer e enviados ao frontend como
//! `fs://changed`. Caminhos que contenham um componente da lista de exclusão
//! são descartados.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use notify_debouncer_full::notify::event::ModifyKind;
use notify_debouncer_full::notify::{EventKind, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{new_debouncer, DebounceEventResult, Debouncer, RecommendedCache};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::project::{path_to_string, ProjectState};

const DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct WatcherState(Mutex<Option<Debouncer<RecommendedWatcher, RecommendedCache>>>);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FsChanged {
    paths: Vec<String>,
    /// Algo foi criado, removido ou renomeado: a lista de arquivos mudou.
    structural: bool,
    /// O SO perdeu eventos; o frontend deve reconciliar tudo.
    rescan: bool,
}

fn is_excluded(path: &Path, root: &Path, excludes: &[String]) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        excludes.iter().any(|ex| ex == name.as_ref())
    })
}

/// Eventos que podem mudar a lista de arquivos. Na dúvida (`Any`), conta.
fn is_structural(kind: &EventKind) -> bool {
    !matches!(
        kind,
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Any | ModifyKind::Data(_) | ModifyKind::Metadata(_))
    )
}

/// Mudanças em `.git` que alteram o status ou a branch (commit, add, switch).
fn is_git_state(path: &Path, root: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root.join(".git")) else { return false };
    let s = rel.to_string_lossy();
    s == "HEAD" || s == "index" || s.starts_with("refs") || s == "packed-refs"
}

#[tauri::command(async)]
pub fn watch_start(
    app: AppHandle,
    project: State<'_, ProjectState>,
    watcher: State<'_, WatcherState>,
    excludes: Vec<String>,
) -> Result<(), String> {
    // Trava antes de ler a raiz: em trocas rápidas de projeto, a última chamada
    // a terminar observa sempre o projeto atual.
    let mut current = watcher.0.lock().unwrap();
    let root: PathBuf = project.root()?;
    let root_for_handler = root.clone();

    let mut debouncer = new_debouncer(DEBOUNCE, None, move |result: DebounceEventResult| {
        let mut payload = FsChanged { paths: Vec::new(), structural: false, rescan: false };
        let mut git_changed = false;
        match result {
            Ok(events) => {
                for event in events {
                    if event.need_rescan() {
                        payload.rescan = true;
                    }
                    // Leituras (abrir/fechar, no Linux) não alteram nada.
                    if matches!(event.kind, EventKind::Access(_)) {
                        continue;
                    }
                    let structural = is_structural(&event.kind);
                    for p in &event.paths {
                        if !git_changed && is_git_state(p, &root_for_handler) {
                            git_changed = true;
                        }
                        if !is_excluded(p, &root_for_handler, &excludes) {
                            payload.structural |= structural;
                            let s = path_to_string(p);
                            if !payload.paths.contains(&s) {
                                payload.paths.push(s);
                            }
                        }
                    }
                }
            }
            Err(_) => payload.rescan = true,
        }
        if git_changed {
            let _ = app.emit("git://changed", ());
        }
        if payload.rescan || !payload.paths.is_empty() {
            let _ = app.emit("fs://changed", payload);
        }
    })
    .map_err(|e| e.to_string())?;

    debouncer
        .watch(&root, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;

    // Substituir o watcher anterior o encerra (Drop).
    *current = Some(debouncer);
    Ok(())
}

#[tauri::command]
pub fn watch_stop(watcher: State<'_, WatcherState>) {
    *watcher.0.lock().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify_debouncer_full::notify::event::{AccessKind, CreateKind, DataChange, MetadataKind, RemoveKind, RenameMode};

    #[test]
    fn only_listing_changes_are_structural() {
        for kind in [
            EventKind::Create(CreateKind::Any),
            EventKind::Remove(RemoveKind::File),
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            EventKind::Any,
        ] {
            assert!(is_structural(&kind), "{kind:?}");
        }
        for kind in [
            EventKind::Modify(ModifyKind::Any), // gravação no Windows
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
            EventKind::Access(AccessKind::Any),
        ] {
            assert!(!is_structural(&kind), "{kind:?}");
        }
    }
}
