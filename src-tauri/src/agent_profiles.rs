//! Agentes personalizados definidos no ambiente (subagentes do Claude Code,
//! agentes do OpenCode, do Copilot CLI e do Kiro CLI).
//!
//! Só lê os arquivos que os próprios CLIs usam para definir agentes, para
//! listar nome e descrição. Nada é criado ou alterado. Iniciar um desses
//! agentes é uma escolha explícita do usuário na interface: o CLI recebe
//! apenas a flag oficial de seleção de agente (ex.: `claude --agent revisor`),
//! mostrada antes de iniciar.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentProfile {
    /// Identificador passado ao CLI.
    pub name: String,
    pub description: Option<String>,
    /// "project" (definido no projeto aberto) ou "user" (na pasta do usuário).
    pub scope: &'static str,
    /// Arquivo de definição.
    pub file: String,
    /// Argumentos exatos que iniciam o CLI com este agente.
    pub args: Vec<String>,
}

/// Limite por diretório, para não varrer pastas enormes por engano.
const MAX_FILES: usize = 200;
const MAX_DESC: usize = 300;

#[derive(Clone, Copy)]
enum Format {
    /// Markdown com frontmatter; o id é o campo `name` (Claude Code).
    MarkdownName,
    /// Markdown; o id é o nome do arquivo sem `suffix` (OpenCode, Copilot).
    MarkdownStem(&'static str),
    /// JSON com `name` e `description` (Kiro CLI).
    Json,
}

struct Source {
    dir: PathBuf,
    scope: &'static str,
    format: Format,
    recursive: bool,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// Diretórios onde cada CLI procura agentes, na ordem de precedência
/// (projeto antes do usuário; um nome repetido mantém o primeiro).
fn sources(agent_id: &str, project: Option<&Path>, home: Option<&Path>) -> (Vec<Source>, fn(&str) -> Vec<String>) {
    let mut out = Vec::new();
    let mut add = |base: Option<PathBuf>, rel: &str, scope, format, recursive| {
        if let Some(b) = base {
            out.push(Source { dir: b.join(rel), scope, format, recursive });
        }
    };
    let p = project.map(Path::to_path_buf);
    let h = home.map(Path::to_path_buf);
    match agent_id {
        "claude" => {
            let user = std::env::var_os("CLAUDE_CONFIG_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| h.clone().map(|h| h.join(".claude")));
            add(p, ".claude/agents", "project", Format::MarkdownName, true);
            add(user, "agents", "user", Format::MarkdownName, true);
            (out, |n| vec!["--agent".into(), n.into()])
        }
        "opencode" => {
            let user = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| h.clone().map(|h| h.join(".config")))
                .map(|c| c.join("opencode"));
            for rel in [".opencode/agent", ".opencode/agents"] {
                add(p.clone(), rel, "project", Format::MarkdownStem(".md"), true);
            }
            for rel in ["agent", "agents"] {
                add(user.clone(), rel, "user", Format::MarkdownStem(".md"), true);
            }
            (out, |n| vec!["--agent".into(), n.into()])
        }
        "copilot" => {
            add(p, ".github/agents", "project", Format::MarkdownStem(".agent.md"), false);
            add(h, ".copilot/agents", "user", Format::MarkdownStem(".agent.md"), false);
            (out, |n| vec![format!("--agent={n}")])
        }
        "kiro" => {
            add(p, ".kiro/agents", "project", Format::Json, false);
            add(h, ".kiro/agents", "user", Format::Json, false);
            (out, |n| vec!["chat".into(), "--agent".into(), n.into()])
        }
        _ => (out, |_| Vec::new()),
    }
}

/// Frontmatter YAML simples: chaves de primeiro nível, valores em uma linha
/// ou em bloco (`|`, `>`) indentado. Suficiente para `name` e `description`.
fn frontmatter(text: &str) -> Vec<(String, String)> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let mut block: Option<usize> = None;
    for line in lines {
        if line.trim_end() == "---" {
            break;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if indented || line.trim().is_empty() {
            if let (Some(i), true) = (block, indented) {
                let v = &mut out[i].1;
                if !v.is_empty() {
                    v.push(' ');
                }
                v.push_str(line.trim());
            }
            continue;
        }
        block = None;
        let Some((k, v)) = line.split_once(':') else { continue };
        let v = v.trim();
        if v.is_empty() || v.starts_with('|') || v.starts_with('>') {
            block = Some(out.len());
            out.push((k.trim().to_string(), String::new()));
        } else {
            out.push((k.trim().to_string(), unquote(v)));
        }
    }
    out
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    for q in ['"', '\''] {
        if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
            return v[1..v.len() - 1].replace("\\n", " ").to_string();
        }
    }
    v.to_string()
}

fn field<'a>(fm: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fm.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
}

fn clip(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= MAX_DESC {
        s
    } else {
        format!("{}…", s.chars().take(MAX_DESC).collect::<String>().trim_end())
    }
}

/// Um id que não pode ser confundido com uma flag nem conter quebras de linha.
fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128 && !n.starts_with('-') && !n.chars().any(char::is_control)
}

fn collect_files(dir: &Path, recursive: bool, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if out.len() >= MAX_FILES {
            return;
        }
        if path.is_dir() {
            if recursive && depth < 3 {
                collect_files(&path, recursive, depth + 1, out);
            }
        } else {
            out.push(path);
        }
    }
}

fn read_profile(path: &Path, format: Format) -> Option<(String, Option<String>)> {
    let file = path.file_name()?.to_string_lossy().into_owned();
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 512 * 1024 {
        return None;
    }
    match format {
        Format::MarkdownName | Format::MarkdownStem(_) => {
            if !file.to_ascii_lowercase().ends_with(".md") {
                return None;
            }
            let text = std::fs::read_to_string(path).ok()?;
            let fm = frontmatter(&text);
            let name = match format {
                Format::MarkdownName => field(&fm, "name")?.to_string(),
                Format::MarkdownStem(suffix) => {
                    let lower = file.to_ascii_lowercase();
                    if !lower.ends_with(suffix) {
                        return None;
                    }
                    file[..file.len() - suffix.len()].to_string()
                }
                Format::Json => unreachable!(),
            };
            Some((name, field(&fm, "description").map(clip)))
        }
        Format::Json => {
            if !file.to_ascii_lowercase().ends_with(".json") {
                return None;
            }
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
            let stem = file[..file.len() - 5].to_string();
            let name = v.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or(stem);
            Some((name, v.get("description").and_then(|d| d.as_str()).filter(|d| !d.is_empty()).map(clip)))
        }
    }
}

fn discover(agent_id: &str, project: Option<&Path>, home: Option<&Path>) -> Vec<AgentProfile> {
    let (srcs, args) = sources(agent_id, project, home);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for src in srcs {
        let mut files = Vec::new();
        collect_files(&src.dir, src.recursive, 0, &mut files);
        for f in files {
            let Some((name, description)) = read_profile(&f, src.format) else { continue };
            if !valid_name(&name) || !seen.insert(name.clone()) {
                continue;
            }
            out.push(AgentProfile {
                args: args(&name),
                name,
                description,
                scope: src.scope,
                file: f.to_string_lossy().into_owned(),
            });
        }
    }
    out
}

/// Agentes personalizados que `agent_id` encontra no projeto `cwd` e na pasta
/// do usuário. Lista vazia para CLIs sem esse recurso.
#[tauri::command]
pub fn agent_profiles(agent_id: String, cwd: Option<String>) -> Vec<AgentProfile> {
    let project = cwd.filter(|c| !c.is_empty()).map(PathBuf::from);
    discover(&agent_id, project.as_deref(), home().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gv-profiles-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn parses_frontmatter() {
        let fm = frontmatter("---\nname: revisor\ndescription: \"Revisa código\"\ntools: Read, Grep\n---\ncorpo");
        assert_eq!(field(&fm, "name"), Some("revisor"));
        assert_eq!(field(&fm, "description"), Some("Revisa código"));
        let fm = frontmatter("---\nname: x\ndescription: |\n  linha um\n  linha dois\nmodel: sonnet\n---\n");
        assert_eq!(field(&fm, "description"), Some("linha um linha dois"));
        assert_eq!(field(&fm, "model"), Some("sonnet"));
        assert!(frontmatter("sem frontmatter\nname: x").is_empty());
    }

    #[test]
    fn claude_project_overrides_user() {
        let root = tmp("claude");
        let (proj, home) = (root.join("proj"), root.join("home"));
        write(proj.join(".claude/agents/revisor.md"), "---\nname: revisor\ndescription: do projeto\n---\n");
        write(proj.join(".claude/agents/sub/testes.md"), "---\nname: testes\n---\n");
        write(proj.join(".claude/agents/sem-nome.md"), "---\ndescription: falta name\n---\n");
        write(proj.join(".claude/agents/flag.md"), "---\nname: --dangerously\n---\n");
        write(home.join(".claude/agents/revisor.md"), "---\nname: revisor\ndescription: do usuário\n---\n");
        write(home.join(".claude/agents/docs.md"), "---\nname: docs\n---\n");
        // Sem CLAUDE_CONFIG_DIR no ambiente de teste, a pasta do usuário é ~/.claude.
        if std::env::var_os("CLAUDE_CONFIG_DIR").is_some() {
            return;
        }
        let list = discover("claude", Some(&proj), Some(&home));
        let names: Vec<_> = list.iter().map(|p| (p.name.as_str(), p.scope)).collect();
        assert_eq!(names, vec![("revisor", "project"), ("testes", "project"), ("docs", "user")]);
        assert_eq!(list[0].description.as_deref(), Some("do projeto"));
        assert_eq!(list[0].args, vec!["--agent", "revisor"]);
    }

    #[test]
    fn other_clis() {
        let root = tmp("others");
        let (proj, home) = (root.join("proj"), root.join("home"));
        write(proj.join(".github/agents/refatorar.agent.md"), "---\ndescription: Refatora\n---\n");
        write(proj.join(".github/agents/README.md"), "não é agente");
        write(proj.join(".kiro/agents/infra.json"), r#"{"name":"infra","description":"AWS"}"#);
        write(proj.join(".kiro/agents/quebrado.json"), "{");
        write(proj.join(".opencode/agent/plano.md"), "---\ndescription: Planeja\nmode: primary\n---\n");

        let c = discover("copilot", Some(&proj), Some(&home));
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].name.as_str(), c[0].args.clone()), ("refatorar", vec!["--agent=refatorar".to_string()]));

        let k = discover("kiro", Some(&proj), Some(&home));
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].args, vec!["chat", "--agent", "infra"]);
        assert_eq!(k[0].description.as_deref(), Some("AWS"));

        if std::env::var_os("XDG_CONFIG_HOME").is_none() {
            let o = discover("opencode", Some(&proj), Some(&home));
            assert_eq!(o.len(), 1);
            assert_eq!(o[0].name, "plano");
        }

        assert!(discover("codex", Some(&proj), Some(&home)).is_empty());
        assert!(discover("claude", None, None).is_empty());
    }
}
