// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `graph-visuals mcp-bridge …`: ponte MCP do modo Agente central (sem janela).
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "mcp-bridge") {
        std::process::exit(graph_visuals_lib::run_bridge(&args[2..]));
    }
    graph_visuals_lib::run()
}
