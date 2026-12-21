//! Desktop Core da IDE.
//!
//! Responsável apenas por infraestrutura: projeto ativo, arquivos, watcher,
//! execução do Graphify e sessões PTY dos agentes. Não contém análise de código
//! nem renderização.
//!
//! O modo "Agente central" acrescenta o Tool Execution System (`tools`,
//! `execution`, `events`, `orchestration`, `gateway`), independente das
//! sessões PTY da bancada clássica.

mod agent_monitor;
mod agent_profiles;
mod agents;
mod events;
mod execution;
mod gateway;
mod orchestration;
mod tools;
mod formatter;
mod fs_edit;
mod fs_ops;
mod git;
mod graph;
mod project;
mod pty;
mod watcher;

use tauri::Manager;

/// Ponte MCP (`graph-visuals mcp-bridge …`), chamada pelo `main` antes da janela.
pub fn run_bridge(args: &[String]) -> i32 {
    gateway::run_bridge(args)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Autoupdate: a IDE só consulta o `latest.json` da última release
        // publicada; baixar e instalar depende de confirmação do usuário.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(project::ProjectState::default())
        .manage(pty::PtyManager::default())
        .manage(watcher::WatcherState::default())
        .manage(graph::GraphState::default())
        .manage(execution::Core::default())
        .manage(gateway::GatewayState::default())
        .manage(agent_monitor::MonitorState::default())
        .setup(|app| {
            let core = app.state::<execution::Core>().inner().clone();
            core.init(app.handle());
            // Primeira leitura do catálogo fora da thread da janela.
            std::thread::spawn(move || core.refresh_registry());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            project::project_open,
            project::project_current,
            fs_ops::fs_list_dir,
            fs_ops::fs_read_text,
            fs_ops::fs_read_bytes,
            fs_ops::fs_stat_mtime,
            fs_ops::fs_write_text,
            fs_ops::fs_index,
            fs_edit::fs_create,
            fs_edit::fs_rename,
            fs_edit::fs_move,
            fs_edit::fs_copy,
            fs_edit::fs_delete,
            fs_edit::fs_format,
            fs_edit::reveal_in_os,
            git::git_status,
            git::git_branches,
            git::git_checkout,
            git::git_create_branch,
            git::git_stage,
            git::git_unstage,
            git::git_commit,
            git::git_push,
            watcher::watch_start,
            watcher::watch_stop,
            graph::graphify_run,
            graph::graph_load,
            agents::agents_detect,
            agents::agent_resolve,
            agent_profiles::agent_profiles,
            agent_monitor::monitor_poll,
            pty::pty_spawn,
            pty::pty_write,
            pty::pty_resize,
            pty::pty_kill,
            execution::tools_list,
            execution::tools_refresh,
            execution::tools_register,
            execution::tools_unregister,
            execution::tools_execute,
            execution::tools_cancel,
            execution::tools_history,
            execution::tools_clear_history,
            execution::tools_permissions,
            execution::tools_set_rule,
            execution::tools_set_agent_access,
            execution::tools_permission_respond,
            orchestration::plans_start,
            orchestration::plans_list,
            orchestration::plans_cancel,
            gateway::gateway_status,
            gateway::gateway_start,
            gateway::gateway_stop,
            gateway::gateway_launch_spec,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
