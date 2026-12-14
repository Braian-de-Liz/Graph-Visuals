//! Tool Registry: registro, descoberta e descrição das ferramentas.
//!
//! Fontes, em ordem de precedência (um id repetido mantém a primeira):
//! 1. Manifestos do usuário: `<config da IDE>/tools/*.json`.
//! 2. Manifestos do projeto: `<projeto>/.graph-visuals/tools/*.json`.
//! 3. CLIs do CLI-Anything encontrados no PATH (`cli-anything-*`).
//! 4. Ferramentas incluídas na IDE.
//!
//! A disponibilidade de cada ferramenta (executável e dependências no PATH)
//! e a versão são verificadas a cada atualização do registro.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::RwLock;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Manager};

use super::{ToolManifest, ToolSource};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredTool {
    pub manifest: ToolManifest,
    pub available: bool,
    /// Caminho resolvido do executável.
    pub path: Option<String>,
    pub version: Option<String>,
    /// Dependências declaradas que não estão no PATH.
    pub missing: Vec<String>,
    /// Arquivo do manifesto (fontes `user` e `project`).
    pub manifest_file: Option<String>,
    /// Erro de leitura/validação do manifesto, se houver.
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Registry {
    tools: RwLock<Vec<RegisteredTool>>,
    /// Manifestos inválidos encontrados na última varredura.
    problems: RwLock<Vec<RegisteredTool>>,
}

pub fn user_tools_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("tools"))
}

fn project_tools_dir(root: &Path) -> PathBuf {
    root.join(".graph-visuals").join("tools")
}

impl Registry {
    pub fn list(&self) -> Vec<RegisteredTool> {
        let mut v = self.tools.read().unwrap().clone();
        v.extend(self.problems.read().unwrap().iter().cloned());
        v
    }

    pub fn get(&self, id: &str) -> Option<RegisteredTool> {
        self.tools.read().unwrap().iter().find(|t| t.manifest.id == id).cloned()
    }

    pub fn available(&self) -> Vec<RegisteredTool> {
        self.tools.read().unwrap().iter().filter(|t| t.available).cloned().collect()
    }

    /// Relê todas as fontes e verifica disponibilidade e versões.
    pub fn refresh(&self, app: &AppHandle, root: Option<&Path>) {
        let mut found: Vec<(ToolManifest, Option<PathBuf>)> = Vec::new();
        let mut problems = Vec::new();
        let mut load_dir = |dir: &Path, source: ToolSource, found: &mut Vec<(ToolManifest, Option<PathBuf>)>| {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut files: Vec<PathBuf> =
                rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
            files.sort();
            for file in files {
                match read_manifest(&file) {
                    Ok(mut m) => {
                        m.source = source;
                        found.push((m, Some(file)));
                    }
                    Err(e) => problems.push(broken(&file, source, e)),
                }
            }
        };
        if let Ok(dir) = user_tools_dir(app) {
            load_dir(&dir, ToolSource::User, &mut found);
        }
        if let Some(root) = root {
            load_dir(&project_tools_dir(root), ToolSource::Project, &mut found);
        }
        found.extend(discover_cli_anything().into_iter().map(|m| (m, None)));
        found.extend(builtins().into_iter().map(|m| (m, None)));

        let mut seen = HashSet::new();
        found.retain(|(m, _)| seen.insert(m.id.clone()));

        // Verificação em paralelo: `--version` de CLIs lentos não soma.
        let handles: Vec<_> = found
            .into_iter()
            .map(|(m, file)| std::thread::spawn(move || probe(m, file)))
            .collect();
        let mut tools: Vec<RegisteredTool> = handles.into_iter().filter_map(|h| h.join().ok()).collect();
        tools.sort_by_key(|t| (source_rank(t.manifest.source), t.manifest.name.to_lowercase()));
        *self.tools.write().unwrap() = tools;
        *self.problems.write().unwrap() = problems;
    }
}

fn source_rank(s: ToolSource) -> u8 {
    match s {
        ToolSource::User => 0,
        ToolSource::Project => 1,
        ToolSource::CliAnything => 2,
        ToolSource::Builtin => 3,
    }
}

fn read_manifest(file: &Path) -> Result<ToolManifest, String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let m: ToolManifest = serde_json::from_str(&text).map_err(|e| format!("JSON inválido: {e}"))?;
    m.validate()?;
    Ok(m)
}

fn broken(file: &Path, source: ToolSource, error: String) -> RegisteredTool {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    RegisteredTool {
        manifest: ToolManifest {
            id: format!("invalid:{stem}"),
            name: stem,
            description: String::new(),
            command: String::new(),
            version_args: vec![],
            requires: vec![],
            tags: vec![],
            operations: vec![],
            source,
        },
        available: false,
        path: None,
        version: None,
        missing: vec![],
        manifest_file: Some(file.to_string_lossy().into_owned()),
        error: Some(error),
    }
}

fn probe(m: ToolManifest, file: Option<PathBuf>) -> RegisteredTool {
    let path = which::which(&m.command).ok();
    let missing: Vec<String> = m.requires.iter().filter(|r| which::which(r).is_err()).cloned().collect();
    let version = match (&path, m.version_args.is_empty()) {
        (Some(p), false) => read_version(p, &m.version_args),
        _ => None,
    };
    RegisteredTool {
        available: path.is_some() && missing.is_empty(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        missing,
        manifest_file: file.map(|f| f.to_string_lossy().into_owned()),
        error: None,
        manifest: m,
    }
}

/// Primeira linha não vazia da saída de `<exe> --version`, com tempo limite.
fn read_version(exe: &Path, args: &[String]) -> Option<String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::execution::hide_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    let text = if out.stdout.is_empty() { out.stderr } else { out.stdout };
    String::from_utf8_lossy(&text)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(120).collect())
}

/// CLIs gerados pelo CLI-Anything seguem o padrão `cli-anything-<app>` e
/// aceitam `--json` para saída estruturada.
fn discover_cli_anything() -> Vec<ToolManifest> {
    let Some(path) = std::env::var_os("PATH") else { return vec![] };
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for dir in std::env::split_paths(&path) {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let stem = file
                .strip_suffix(".exe")
                .or_else(|| file.strip_suffix(".cmd"))
                .or_else(|| file.strip_suffix(".bat"))
                .unwrap_or(&file)
                .to_string();
            let Some(app) = stem.strip_prefix("cli-anything-") else { continue };
            if app.is_empty() || !seen.insert(stem.to_lowercase()) {
                continue;
            }
            names.push((stem.clone(), app.to_string()));
        }
    }
    names
        .into_iter()
        .filter_map(|(command, app)| {
            let id = format!("cli-anything-{}", app.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect::<String>());
            let m: ToolManifest = serde_json::from_value(json!({
                "id": id,
                "name": format!("{app} (CLI-Anything)"),
                "description": format!("Interface de linha de comando gerada pelo CLI-Anything para {app}."),
                "command": command,
                "versionArgs": ["--version"],
                "tags": ["cli-anything"],
                "operations": [
                    {
                        "id": "help",
                        "description": "Lista os grupos de comandos e opções do CLI.",
                        "args": ["--help"],
                        "params": []
                    },
                    {
                        "id": "run",
                        "description": format!("Executa um comando do {app} com saída JSON (ex.: \"project info\")."),
                        "args": ["--json", "{command}"],
                        "params": [
                            {"name": "command", "type": "stringList", "required": true, "allowFlags": true,
                             "description": "Subcomando e argumentos, como digitados no terminal."}
                        ],
                        "sensitive": true,
                        "jsonOutput": true,
                        "timeoutMs": 300000
                    }
                ]
            }))
            .ok()?;
            let mut m = m;
            m.source = ToolSource::CliAnything;
            m.validate().ok().map(|_| m)
        })
        .collect()
}

/// Ferramentas incluídas: só operações de leitura, úteis em qualquer projeto.
pub fn builtins() -> Vec<ToolManifest> {
    let v = json!([
        {
            "id": "git",
            "name": "Git",
            "description": "Consulta o estado do repositório do projeto.",
            "command": "git",
            "versionArgs": ["--version"],
            "tags": ["vcs"],
            "operations": [
                {"id": "status", "description": "Arquivos alterados e branch atual.",
                 "args": ["status", "--porcelain=v1", "--branch"], "params": []},
                {"id": "log", "description": "Últimos commits.",
                 "args": ["log", "--oneline", "-n", "{count}"],
                 "params": [{"name": "count", "type": "number", "default": 15, "description": "Quantidade de commits."}]},
                {"id": "diff", "description": "Resumo das alterações (não gravadas ou preparadas).",
                 "args": ["diff", {"when": "staged", "args": ["--staged"]}, "--stat", {"when": "path", "args": ["--", "{path}"]}],
                 "params": [
                    {"name": "staged", "type": "boolean", "description": "Somente o que está preparado."},
                    {"name": "path", "type": "path", "description": "Limitar a um arquivo ou diretório."}
                 ]},
                {"id": "show", "description": "Detalhes de um commit.",
                 "args": ["show", "--stat", "{rev}"],
                 "params": [{"name": "rev", "type": "string", "required": true, "description": "Hash, branch ou tag."}]}
            ]
        },
        {
            "id": "graphify",
            "name": "Graphify",
            "description": "Consulta o grafo de conhecimento do projeto.",
            "command": "graphify",
            "versionArgs": ["--version"],
            "tags": ["graph"],
            "operations": [
                {"id": "query", "description": "Pergunta em linguagem natural sobre a estrutura do código.",
                 "args": ["query", "{question}"],
                 "params": [{"name": "question", "type": "string", "required": true}],
                 "timeoutMs": 120000},
                {"id": "god-nodes", "description": "Nós mais conectados do grafo.",
                 "args": ["god-nodes", "--top", "{top}"],
                 "params": [{"name": "top", "type": "number", "default": 10}]},
                {"id": "explain", "description": "Explica um símbolo ou módulo.",
                 "args": ["explain", "{name}"],
                 "params": [{"name": "name", "type": "string", "required": true}]}
            ]
        },
        {
            "id": "ripgrep",
            "name": "ripgrep",
            "description": "Busca textual rápida nos arquivos do projeto.",
            "command": "rg",
            "versionArgs": ["--version"],
            "tags": ["search"],
            "operations": [
                {"id": "search", "description": "Linhas que casam com um padrão (expressão regular).",
                 "args": ["--line-number", "--max-count", "{max}", {"when": "ignoreCase", "args": ["-i"]}, "-e", "{pattern}", "{path}"],
                 "params": [
                    {"name": "pattern", "type": "string", "required": true, "allowFlags": true},
                    {"name": "path", "type": "path", "default": "."},
                    {"name": "max", "type": "number", "default": 20, "description": "Máximo por arquivo."},
                    {"name": "ignoreCase", "type": "boolean"}
                 ]},
                {"id": "files", "description": "Lista arquivos do projeto que casam com um glob.",
                 "args": ["--files", "-g", "{glob}"],
                 "params": [{"name": "glob", "type": "string", "required": true}]}
            ]
        }
    ]);
    let list: Vec<ToolManifest> = serde_json::from_value(v).expect("manifestos internos válidos");
    debug_assert!(list.iter().all(|m| m.validate().is_ok()));
    list
}

#[cfg(test)]
mod tests {
    #[test]
    fn builtins_are_valid() {
        for m in super::builtins() {
            m.validate().unwrap_or_else(|e| panic!("{}: {e}", m.id));
        }
    }
}
