//! Agentes personalizados definidos no ambiente: subagentes do Claude Code e
//! agentes do OpenCode, Copilot CLI, Kiro CLI, Antigravity CLI e Codex.
//!
//! Só lê os arquivos que os próprios CLIs usam para definir agentes, para
//! listar nome e descrição. Nada é criado ou alterado. Iniciar um desses
//! agentes é uma escolha explícita do usuário na interface: o CLI recebe
//! apenas a flag oficial de seleção de agente (ex.: `claude --agent revisor`),
//! mostrada antes de iniciar. Quando o CLI só aceita o agente como subagente
//! (Codex, ou `mainAgent: false` no Antigravity), `direct` é falso e nenhum
//! argumento é passado: o usuário pede a delegação na própria conversa.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentProfile {
    /// Identificador usado pelo CLI.
    pub name: String,
    /// Nome de exibição, quando difere do identificador (Copilot CLI).
    pub label: Option<String>,
    pub description: Option<String>,
    /// "project" (definido no projeto aberto) ou "user" (na pasta do usuário).
    pub scope: &'static str,
    /// Arquivo de definição.
    pub file: String,
    /// Argumentos exatos que iniciam o CLI com este agente (vazio se `direct` for falso).
    pub args: Vec<String>,
    /// O CLI pode ser iniciado já como este agente. Se falso, ele só roda
    /// como subagente, chamado pelo agente principal durante a conversa.
    pub direct: bool,
}

/// Limite por diretório, para não varrer pastas enormes por engano.
const MAX_FILES: usize = 200;
const MAX_DESC: usize = 300;

#[derive(Clone, Copy)]
enum Format {
    /// Markdown com frontmatter; o id é o campo `name` (Claude Code, Antigravity).
    MarkdownName,
    /// OpenCode: Markdown; o id é o caminho relativo sem `.md`
    /// (`team/revisor`) ou o campo `name`.
    OpenCode,
    /// OpenCode: agentes em `opencode.json(c)`, chave `agents` (ou `agent`).
    OpenCodeConfig,
    /// Copilot CLI: `<id>.agent.md`, ou `<id>.md` com `description`; `name`
    /// é só o nome de exibição; `user-invocable: false` não pode ser escolhido.
    Copilot,
    /// Kiro CLI: JSON, ou Markdown com frontmatter; `name` opcional, senão o
    /// nome do arquivo.
    Kiro,
    /// TOML com `name` e `description` (Codex).
    Toml,
}

#[derive(Clone, Copy, PartialEq)]
enum Walk {
    /// Só os arquivos do diretório.
    Flat,
    /// Subpastas até 3 níveis (Claude Code, OpenCode).
    Recursive,
    /// `<nome>.md` e `<nome>/agent.md`, um nível (Antigravity).
    AgentDirs,
    /// `dir` é um arquivo único (configuração do OpenCode).
    File,
}

struct Source {
    dir: PathBuf,
    scope: &'static str,
    format: Format,
    walk: Walk,
}

/// Como o CLI inicia um agente: argumentos, ou `None` se só aceita subagentes.
type Launch = fn(&str) -> Option<Vec<String>>;

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

fn env_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// O próprio diretório e os pais até a raiz do repositório (a pasta com
/// `.git`), do mais próximo ao mais distante. Sem repositório, só o diretório.
fn up_to_repo_root(dir: &Path) -> Vec<PathBuf> {
    let mut chain = Vec::new();
    let mut cur = Some(dir);
    while let Some(d) = cur {
        chain.push(d.to_path_buf());
        if d.join(".git").exists() {
            return chain;
        }
        cur = d.parent();
    }
    vec![dir.to_path_buf()]
}

/// Diretórios onde cada CLI procura agentes, na ordem de precedência
/// (projeto antes do usuário; um nome repetido mantém o primeiro).
fn sources(agent_id: &str, project: Option<&Path>, home: Option<&Path>) -> (Vec<Source>, Launch) {
    let mut out = Vec::new();
    let mut add = |base: Option<PathBuf>, rel: &str, scope, format, walk| {
        if let Some(b) = base {
            out.push(Source { dir: b.join(rel), scope, format, walk });
        }
    };
    let p = project.map(Path::to_path_buf);
    let h = home.map(Path::to_path_buf);
    match agent_id {
        "claude" => {
            let user = env_dir("CLAUDE_CONFIG_DIR").or_else(|| h.clone().map(|h| h.join(".claude")));
            add(p, ".claude/agents", "project", Format::MarkdownName, Walk::Recursive);
            add(user, "agents", "user", Format::MarkdownName, Walk::Recursive);
            (out, |n| Some(vec!["--agent".into(), n.into()]))
        }
        "opencode" => {
            let user = env_dir("XDG_CONFIG_HOME")
                .or_else(|| h.clone().map(|h| h.join(".config")))
                .map(|c| c.join("opencode"));
            // `.opencode/` no projeto e nos pais (até a raiz do repositório).
            // `agents/` é o nome atual; `agent/` vem de versões anteriores.
            for dir in p.as_deref().map(up_to_repo_root).unwrap_or_default() {
                for rel in [".opencode/agents", ".opencode/agent"] {
                    add(Some(dir.clone()), rel, "project", Format::OpenCode, Walk::Recursive);
                }
                for rel in [".opencode/opencode.jsonc", ".opencode/opencode.json", "opencode.jsonc", "opencode.json"] {
                    add(Some(dir.clone()), rel, "project", Format::OpenCodeConfig, Walk::File);
                }
            }
            for rel in ["agents", "agent"] {
                add(user.clone(), rel, "user", Format::OpenCode, Walk::Recursive);
            }
            for rel in ["opencode.jsonc", "opencode.json"] {
                add(user.clone(), rel, "user", Format::OpenCodeConfig, Walk::File);
            }
            (out, |n| Some(vec!["--agent".into(), n.into()]))
        }
        "copilot" => {
            // No Copilot o agente pessoal vence o do repositório com o mesmo id.
            let user = env_dir("COPILOT_HOME").or_else(|| h.clone().map(|h| h.join(".copilot")));
            add(user, "agents", "user", Format::Copilot, Walk::Flat);
            add(p, ".github/agents", "project", Format::Copilot, Walk::Flat);
            (out, |n| Some(vec![format!("--agent={n}")]))
        }
        "kiro" => {
            add(p, ".kiro/agents", "project", Format::Kiro, Walk::Flat);
            add(h, ".kiro/agents", "user", Format::Kiro, Walk::Flat);
            (out, |n| Some(vec!["chat".into(), "--agent".into(), n.into()]))
        }
        "antigravity" => {
            // Workspace e pais até a raiz do repositório. `.agents/` é o nome
            // atual; os outros o CLI ainda aceita por compatibilidade.
            for dir in p.as_deref().map(up_to_repo_root).unwrap_or_default() {
                for rel in [".agents/agents", ".agent/agents", "_agents/agents", "_agent/agents"] {
                    add(Some(dir.clone()), rel, "project", Format::MarkdownName, Walk::AgentDirs);
                }
            }
            add(h, ".gemini/config/agents", "user", Format::MarkdownName, Walk::AgentDirs);
            (out, |n| Some(vec!["--agent".into(), n.into()]))
        }
        "codex" => {
            let user = env_dir("CODEX_HOME").or_else(|| h.clone().map(|h| h.join(".codex")));
            add(p, ".codex/agents", "project", Format::Toml, Walk::Flat);
            add(user, "agents", "user", Format::Toml, Walk::Flat);
            // O Codex não tem flag para iniciar como um agente: só subagentes.
            (out, |_| None)
        }
        _ => (out, |_| None),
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
            return v[1..v.len() - 1].replace("\\n", " ");
        }
    }
    v.to_string()
}

fn field<'a>(fm: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fm.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
}

/// Valor de uma chave de primeiro nível em TOML (string básica, literal ou
/// multilinha). Para na primeira tabela (`[...]`).
fn toml_field(text: &str, key: &str) -> Option<String> {
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if t.starts_with('[') {
            return None;
        }
        let Some((k, v)) = t.split_once('=') else { continue };
        if k.trim().trim_matches('"') != key {
            continue;
        }
        let v = v.trim();
        for q in [r#"""""#, "'''"] {
            if let Some(rest) = v.strip_prefix(q) {
                if let Some(end) = rest.find(q) {
                    return Some(rest[..end].to_string());
                }
                let mut acc = rest.to_string();
                for l in lines.by_ref() {
                    acc.push('\n');
                    if let Some(end) = l.find(q) {
                        acc.push_str(&l[..end]);
                        return Some(acc);
                    }
                    acc.push_str(l);
                }
                return Some(acc);
            }
        }
        for q in ['"', '\''] {
            if let Some(rest) = v.strip_prefix(q) {
                return rest.find(q).map(|end| rest[..end].replace("\\n", " "));
            }
        }
        return None;
    }
    None
}

/// JSONC → JSON: remove comentários `//` e `/* */` fora de strings e
/// vírgulas finais antes de `}` ou `]`.
fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut in_str) = (0, false);
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
            continue;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if !matches!(next, Some('}') | Some(']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// `true` em YAML (`true`, `"true"`).
fn yes(v: Option<&str>) -> bool {
    v.is_some_and(|v| v.trim() == "true")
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

fn collect_files(dir: &Path, walk: Walk, depth: usize, out: &mut Vec<PathBuf>) {
    if walk == Walk::File {
        if dir.is_file() {
            out.push(dir.to_path_buf());
        }
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if out.len() >= MAX_FILES {
            return;
        }
        if path.is_dir() {
            match walk {
                Walk::Recursive if depth < 3 => collect_files(&path, walk, depth + 1, out),
                Walk::AgentDirs if path.join("agent.md").is_file() => out.push(path.join("agent.md")),
                _ => {}
            }
        } else {
            out.push(path);
        }
    }
}

struct Found {
    name: String,
    label: Option<String>,
    description: Option<String>,
    /// Pode ser o agente principal da sessão.
    main: bool,
}

impl Found {
    fn new(name: String, description: Option<String>, main: bool) -> Option<Found> {
        Some(Found { name, label: None, description, main })
    }
}

fn read_profile(path: &Path, base: &Path, format: Format) -> Option<Found> {
    let file = path.file_name()?.to_string_lossy().into_owned();
    let lower = file.to_ascii_lowercase();
    match format {
        Format::MarkdownName => {
            if !lower.ends_with(".md") {
                return None;
            }
            let fm = frontmatter(&std::fs::read_to_string(path).ok()?);
            // Antigravity: `mainAgent: false` só permite uso como subagente.
            let main = field(&fm, "mainAgent").is_none_or(|v| v.trim() != "false");
            Found::new(field(&fm, "name")?.to_string(), field(&fm, "description").map(clip), main)
        }
        Format::OpenCode => {
            if !lower.ends_with(".md") {
                return None;
            }
            let fm = frontmatter(&std::fs::read_to_string(path).ok()?);
            if yes(field(&fm, "hidden")) || yes(field(&fm, "disabled")) || yes(field(&fm, "disable")) {
                return None;
            }
            let rel = path.strip_prefix(base).ok()?.with_extension("");
            let id = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            let name = field(&fm, "name").map(str::to_string).unwrap_or(id);
            // `mode: subagent` só roda numa sessão filha, chamado pelo agente principal.
            let main = field(&fm, "mode").is_none_or(|m| m.trim() != "subagent");
            Found::new(name, field(&fm, "description").map(clip), main)
        }
        Format::Copilot => {
            if !lower.ends_with(".md") {
                return None;
            }
            let fm = frontmatter(&std::fs::read_to_string(path).ok()?);
            let description = field(&fm, "description").map(clip);
            let name = match lower.strip_suffix(".agent.md") {
                Some(_) => file[..file.len() - 9].to_string(),
                // `.md` simples só conta com a `description` obrigatória (evita README.md).
                None if description.is_some() => file[..file.len() - 3].to_string(),
                None => return None,
            };
            let label = field(&fm, "name").map(str::to_string).filter(|l| *l != name);
            let main = field(&fm, "user-invocable").is_none_or(|v| v.trim() != "false");
            Some(Found { name, label, description, main })
        }
        Format::Kiro if lower.ends_with(".md") => {
            let fm = frontmatter(&std::fs::read_to_string(path).ok()?);
            let name = field(&fm, "name").map(str::to_string).unwrap_or_else(|| file[..file.len() - 3].to_string());
            Found::new(name, field(&fm, "description").map(clip), true)
        }
        Format::Kiro => {
            if !lower.ends_with(".json") {
                return None;
            }
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
            let stem = file[..file.len() - 5].to_string();
            let name = v.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or(stem);
            let desc = v.get("description").and_then(|d| d.as_str()).filter(|d| !d.is_empty()).map(clip);
            Found::new(name, desc, true)
        }
        Format::Toml => {
            if !lower.ends_with(".toml") {
                return None;
            }
            let text = std::fs::read_to_string(path).ok()?;
            let name = toml_field(&text, "name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty())?;
            let desc = toml_field(&text, "description").map(|d| clip(&d)).filter(|d| !d.is_empty());
            Found::new(name, desc, true)
        }
        Format::OpenCodeConfig => None,
    }
}

/// Agentes definidos em `opencode.json(c)`, na chave `agents` (ou `agent`,
/// de versões anteriores). Agentes desativados ou ocultos ficam de fora.
fn read_opencode_config(path: &Path) -> Vec<Found> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&strip_jsonc(&text)) else { return Vec::new() };
    let mut out = Vec::new();
    for key in ["agents", "agent"] {
        let Some(map) = v.get(key).and_then(|a| a.as_object()) else { continue };
        for (id, cfg) in map {
            let flag = |k: &str| cfg.get(k).and_then(|x| x.as_bool()) == Some(true);
            if flag("disabled") || flag("disable") || flag("hidden") {
                continue;
            }
            let desc = cfg.get("description").and_then(|d| d.as_str()).filter(|d| !d.is_empty()).map(clip);
            let main = cfg.get("mode").and_then(|m| m.as_str()) != Some("subagent");
            out.push(Found { name: id.clone(), label: None, description: desc, main });
        }
    }
    out
}

fn read_profiles(path: &Path, base: &Path, format: Format) -> Vec<Found> {
    if std::fs::metadata(path).map(|m| m.len() > 512 * 1024).unwrap_or(true) {
        return Vec::new();
    }
    match format {
        Format::OpenCodeConfig => read_opencode_config(path),
        _ => read_profile(path, base, format).into_iter().collect(),
    }
}

fn discover(agent_id: &str, project: Option<&Path>, home: Option<&Path>) -> Vec<AgentProfile> {
    let (srcs, launch) = sources(agent_id, project, home);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for src in srcs {
        let mut files = Vec::new();
        collect_files(&src.dir, src.walk, 0, &mut files);
        for f in files {
            for Found { name, label, description, main } in read_profiles(&f, &src.dir, src.format) {
                if !valid_name(&name) || !seen.insert(name.clone()) {
                    continue;
                }
                let args = if main { launch(&name) } else { None };
                out.push(AgentProfile {
                    direct: args.is_some(),
                    args: args.unwrap_or_default(),
                    name,
                    label,
                    description,
                    scope: src.scope,
                    file: f.to_string_lossy().into_owned(),
                });
            }
        }
    }
    out
}

/// Agentes personalizados que `agent_id` encontra no projeto `cwd` e na pasta
/// do usuário. Lista vazia para CLIs sem esse recurso.
#[tauri::command(async)]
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
    fn parses_toml() {
        let t = "name = \"revisor\"\ndescription = \"\"\"\nRevisa\ncódigo\"\"\"\nmodel = 'gpt'\n[features]\nshell = false\n";
        assert_eq!(toml_field(t, "name").as_deref(), Some("revisor"));
        assert_eq!(toml_field(t, "description").as_deref(), Some("\nRevisa\ncódigo"));
        assert_eq!(toml_field(t, "model").as_deref(), Some("gpt"));
        assert_eq!(toml_field(t, "shell"), None);
    }

    #[test]
    fn claude_project_overrides_user() {
        // Com CLAUDE_CONFIG_DIR definido, a pasta do usuário é outra.
        if std::env::var_os("CLAUDE_CONFIG_DIR").is_some() {
            return;
        }
        let root = tmp("claude");
        let (proj, home) = (root.join("proj"), root.join("home"));
        write(proj.join(".claude/agents/revisor.md"), "---\nname: revisor\ndescription: do projeto\n---\n");
        write(proj.join(".claude/agents/sub/testes.md"), "---\nname: testes\n---\n");
        write(proj.join(".claude/agents/sem-nome.md"), "---\ndescription: falta name\n---\n");
        write(proj.join(".claude/agents/flag.md"), "---\nname: --dangerously\n---\n");
        write(home.join(".claude/agents/revisor.md"), "---\nname: revisor\ndescription: do usuário\n---\n");
        write(home.join(".claude/agents/docs.md"), "---\nname: docs\n---\n");
        let list = discover("claude", Some(&proj), Some(&home));
        let names: Vec<_> = list.iter().map(|p| (p.name.as_str(), p.scope)).collect();
        assert_eq!(names, vec![("revisor", "project"), ("testes", "project"), ("docs", "user")]);
        assert_eq!(list[0].description.as_deref(), Some("do projeto"));
        assert_eq!(list[0].args, vec!["--agent", "revisor"]);
        assert!(list[0].direct);
    }

    #[test]
    fn other_clis() {
        let root = tmp("others");
        let (proj, home) = (root.join("proj"), root.join("home"));
        write(proj.join(".github/agents/refatorar.agent.md"), "---\ndescription: Refatora\n---\n");
        write(proj.join(".github/agents/README.md"), "não é agente");
        write(proj.join(".kiro/agents/infra.json"), r#"{"name":"infra","description":"AWS"}"#);
        write(proj.join(".kiro/agents/quebrado.json"), "{");
        write(proj.join(".kiro/agents/backend.md"), "---\ndescription: APIs\nmodel: x\n---\nVocê é...");
        write(proj.join(".kiro/agents/arquivo.md"), "---\nname: renomeado\n---\n");
        write(proj.join(".kiro/agents/velho.json.bak"), r#"{"name":"velho"}"#);

        write(proj.join(".github/agents/docs.md"), "---\nname: Escritor de docs\ndescription: Docs\n---\n");
        write(proj.join(".github/agents/interno.agent.md"), "---\ndescription: x\nuser-invocable: false\n---\n");
        write(proj.join(".github/agents/pessoal.agent.md"), "---\ndescription: do repositório\n---\n");
        write(home.join(".copilot/agents/pessoal.agent.md"), "---\ndescription: meu\n---\n");
        if std::env::var_os("COPILOT_HOME").is_none() {
            let c = discover("copilot", Some(&proj), Some(&home));
            let names: Vec<_> = c.iter().map(|p| (p.name.as_str(), p.scope, p.direct)).collect();
            // README.md sem frontmatter fica de fora; o pessoal vence o do repositório.
            assert_eq!(
                names,
                vec![
                    ("pessoal", "user", true),
                    ("docs", "project", true),
                    ("interno", "project", false),
                    ("refatorar", "project", true)
                ]
            );
            assert_eq!(c[0].description.as_deref(), Some("meu"));
            assert_eq!(c[1].label.as_deref(), Some("Escritor de docs"));
            assert!(c[2].args.is_empty());
            assert_eq!(c[3].args, vec!["--agent=refatorar".to_string()]);
        }

        let k = discover("kiro", Some(&proj), Some(&home));
        let names: Vec<_> = k.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["renomeado", "backend", "infra"]);
        assert_eq!(k[1].description.as_deref(), Some("APIs"));
        assert_eq!(k[2].args, vec!["chat", "--agent", "infra"]);
        assert_eq!(k[2].description.as_deref(), Some("AWS"));


        assert!(discover("claude", None, None).is_empty());
        assert!(discover("bash", Some(&proj), Some(&home)).is_empty());
    }

    #[test]
    fn strips_jsonc() {
        let t = "{\n  // comentário\n  \"a\": \"http://x\", /* bloco */\n  \"b\": [1, 2,],\n}";
        let v: serde_json::Value = serde_json::from_str(&strip_jsonc(t)).unwrap();
        assert_eq!(v["a"], "http://x");
        assert_eq!(v["b"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn opencode() {
        if std::env::var_os("XDG_CONFIG_HOME").is_some() {
            return;
        }
        let root = tmp("opencode");
        let (proj, home) = (root.join("proj"), root.join("home"));
        std::fs::create_dir_all(proj.join(".git")).unwrap();
        write(proj.join(".opencode/agents/team/revisor.md"), "---\ndescription: Revisa\n---\n");
        write(proj.join(".opencode/agents/ajudante.md"), "---\nmode: subagent\n---\n");
        write(proj.join(".opencode/agents/oculto.md"), "---\nhidden: true\n---\n");
        write(proj.join(".opencode/agent/antigo.md"), "---\nname: renomeado\n---\n");
        write(
            proj.join("opencode.jsonc"),
            "{\n  // agentes\n  \"agents\": {\n    \"docs\": { \"description\": \"Docs\", \"mode\": \"all\" },\n    \"off\": { \"disabled\": true },\n    \"filho\": { \"mode\": \"subagent\" },\n  },\n}",
        );
        write(home.join(".config/opencode/agents/global.md"), "---\ndescription: G\n---\n");
        write(home.join(".config/opencode/opencode.json"), r#"{"agent": {"legado": {"description": "L"}}}"#);
        let list = discover("opencode", Some(&proj), Some(&home));
        let names: Vec<_> = list.iter().map(|p| (p.name.as_str(), p.scope, p.direct)).collect();
        assert_eq!(
            names,
            vec![
                ("ajudante", "project", false),
                ("team/revisor", "project", true),
                ("renomeado", "project", true),
                ("docs", "project", true),
                ("filho", "project", false),
                ("global", "user", true),
                ("legado", "user", true),
            ]
        );
        assert_eq!(list[1].args, vec!["--agent", "team/revisor"]);
        assert!(list[0].args.is_empty());
        assert_eq!(list[3].description.as_deref(), Some("Docs"));
    }

    #[test]
    fn antigravity() {
        let root = tmp("agy");
        let (repo, home) = (root.join("repo"), root.join("home"));
        let proj = repo.join("apps/web");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        write(proj.join(".agents/agents/perto.md"), "---\nname: perto\ndescription: do app\n---\n");
        write(proj.join(".agents/agents/pesquisa/agent.md"), "---\nname: pesquisa\nmainAgent: false\n---\n");
        write(proj.join(".agents/agents/fundo/mais/agent.md"), "---\nname: fundo\n---\n");
        write(repo.join(".agents/agents/perto.md"), "---\nname: perto\ndescription: da raiz\n---\n");
        write(repo.join(".agent/agents/legado.md"), "---\nname: legado\n---\n");
        write(home.join(".gemini/config/agents/global.md"), "---\nname: global\n---\n");
        let list = discover("antigravity", Some(&proj), Some(&home));
        let names: Vec<_> = list.iter().map(|p| (p.name.as_str(), p.scope, p.direct)).collect();
        assert_eq!(
            names,
            vec![("perto", "project", true), ("pesquisa", "project", false), ("legado", "project", true), ("global", "user", true)]
        );
        assert_eq!(list[0].description.as_deref(), Some("do app"));
        assert_eq!(list[0].args, vec!["--agent", "perto"]);
        assert!(list[1].args.is_empty());
        // Fora de um repositório, só o próprio diretório é lido.
        let solto = root.join("solto");
        std::fs::create_dir_all(&solto).unwrap();
        if !std::env::temp_dir().ancestors().any(|a| a.join(".git").exists()) {
            assert_eq!(up_to_repo_root(&solto), vec![solto.clone()]);
        }
    }

    #[test]
    fn codex_subagents_only() {
        if std::env::var_os("CODEX_HOME").is_some() {
            return;
        }
        let root = tmp("codex");
        let (proj, home) = (root.join("proj"), root.join("home"));
        write(
            proj.join(".codex/agents/revisor.toml"),
            "name = \"revisor\"\ndescription = \"\"\"\nRevisa\ncódigo\"\"\"\ndeveloper_instructions = '''x'''\n",
        );
        write(proj.join(".codex/agents/sem-nome.toml"), "description = \"x\"\n[features]\nname = \"tabela\"\n");
        write(home.join(".codex/agents/docs.toml"), "name = \"docs\"\n");
        let list = discover("codex", Some(&proj), Some(&home));
        let names: Vec<_> = list.iter().map(|p| (p.name.as_str(), p.scope)).collect();
        assert_eq!(names, vec![("revisor", "project"), ("docs", "user")]);
        assert_eq!(list[0].description.as_deref(), Some("Revisa código"));
        assert!(list.iter().all(|p| !p.direct && p.args.is_empty()));
    }
}
