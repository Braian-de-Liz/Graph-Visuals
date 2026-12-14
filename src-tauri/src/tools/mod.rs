//! Tool Execution System — contratos das ferramentas externas.
//!
//! Este módulo e os vizinhos (`execution`, `events`, `orchestration`,
//! `gateway`) formam o núcleo do modo "Agente central". Ele é independente da
//! bancada clássica: as sessões PTY dos agentes (`pty.rs`) não passam por aqui
//! e continuam sem nenhuma interferência.
//!
//! Uma ferramenta é descrita por um manifesto JSON: o executável, as operações
//! que ele oferece e os parâmetros de cada operação. O executável é sempre
//! chamado diretamente (sem shell), com argumentos montados a partir de um
//! modelo declarado no manifesto.

pub mod permissions;
pub mod registry;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Component, Path, PathBuf};

/// De onde veio o registro da ferramenta.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ToolSource {
    /// Incluída na IDE.
    #[default]
    Builtin,
    /// CLI gerado pelo CLI-Anything (`cli-anything-*` no PATH).
    CliAnything,
    /// Manifesto registrado pelo usuário (diretório de configuração da IDE).
    User,
    /// Manifesto versionado no projeto (`.graph-visuals/tools/*.json`).
    Project,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ToolManifest {
    /// Identificador estável: letras, números, `-` e `_`.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Executável (nome no PATH ou caminho completo).
    pub command: String,
    /// Argumentos que imprimem a versão (ex.: `["--version"]`).
    #[serde(default)]
    pub version_args: Vec<String>,
    /// Outros executáveis exigidos pela ferramenta.
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub operations: Vec<Operation>,
    /// Preenchido pelo registro; ignorado no manifesto.
    #[serde(default)]
    pub source: ToolSource,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub id: String,
    #[serde(default)]
    pub description: String,
    /// Modelo dos argumentos. `{param}` é substituído pelo valor; um elemento
    /// que cite um parâmetro opcional ausente é omitido.
    #[serde(default)]
    pub args: Vec<ArgTemplate>,
    #[serde(default)]
    pub params: Vec<Param>,
    /// Operação que altera arquivos, rede ou estado externo: pede autorização.
    #[serde(default)]
    pub sensitive: bool,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// A saída padrão é JSON (resultado estruturado).
    #[serde(default)]
    pub json_output: bool,
}

/// Elemento do modelo de argumentos: texto com `{param}` ou um grupo que só
/// entra quando o parâmetro tem valor verdadeiro/presente.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum ArgTemplate {
    Text(String),
    When { when: String, args: Vec<String> },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ParamKind {
    #[default]
    String,
    Number,
    Boolean,
    /// Caminho existente dentro do projeto.
    Path,
    /// Caminho de saída dentro do projeto; vira artefato se existir ao final.
    OutputPath,
    /// Um dos valores de `options`.
    Enum,
    /// Lista de textos; `{param}` sozinho num elemento expande em vários argumentos.
    StringList,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Param {
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: ParamKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub default: Option<Value>,
    /// Permite valores iniciados por `-` (por padrão rejeitados para impedir
    /// que um valor seja interpretado como opção do CLI).
    #[serde(default)]
    pub allow_flags: bool,
}

impl ToolManifest {
    pub fn operation(&self, id: &str) -> Option<&Operation> {
        self.operations.iter().find(|o| o.id == id)
    }

    /// Verifica a forma do manifesto (não a existência do executável).
    pub fn validate(&self) -> Result<(), String> {
        let ok_id = |s: &str| !s.is_empty() && s.len() <= 48 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !ok_id(&self.id) {
            return Err(format!("id inválido: '{}' (use letras, números, '-' ou '_')", self.id));
        }
        if self.name.trim().is_empty() {
            return Err("nome vazio".into());
        }
        if self.command.trim().is_empty() {
            return Err("comando vazio".into());
        }
        if self.operations.is_empty() {
            return Err("a ferramenta precisa de ao menos uma operação".into());
        }
        let mut seen = std::collections::HashSet::new();
        for op in &self.operations {
            if !ok_id(&op.id) {
                return Err(format!("operação com id inválido: '{}'", op.id));
            }
            if !seen.insert(op.id.as_str()) {
                return Err(format!("operação repetida: '{}'", op.id));
            }
            let names: std::collections::HashSet<&str> = op.params.iter().map(|p| p.name.as_str()).collect();
            for p in &op.params {
                if !ok_id(&p.name) {
                    return Err(format!("{}: parâmetro com nome inválido '{}'", op.id, p.name));
                }
                if p.kind == ParamKind::Enum && p.options.is_empty() {
                    return Err(format!("{}: o parâmetro '{}' é enum sem opções", op.id, p.name));
                }
            }
            for t in &op.args {
                let refs = match t {
                    ArgTemplate::Text(s) => placeholders(s),
                    ArgTemplate::When { when, args } => {
                        let mut v = vec![when.clone()];
                        for a in args {
                            v.extend(placeholders(a));
                        }
                        v
                    }
                };
                for r in refs {
                    if !names.contains(r.as_str()) {
                        return Err(format!("{}: o modelo cita '{{{r}}}', que não é parâmetro", op.id));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Nomes citados como `{nome}` num elemento do modelo.
pub fn placeholders(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        let name = &after[..end];
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            out.push(name.to_string());
        }
        rest = &after[end + 1..];
    }
    out
}

/// Parâmetros validados, prontos para montar a linha de comando.
pub struct PreparedCall {
    pub argv: Vec<String>,
    /// Caminhos de saída declarados (absolutos), candidatos a artefato.
    pub outputs: Vec<PathBuf>,
}

/// Normaliza um caminho relativo ao projeto sem tocar no disco: recusa `..`
/// que escape da raiz e caminhos absolutos fora dela.
pub fn confine(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let candidate = Path::new(raw);
    let joined = if candidate.is_absolute() { candidate.to_path_buf() } else { root.join(candidate) };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                if !out.pop() {
                    return Err(format!("caminho inválido: {raw}"));
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    if !out.starts_with(root) {
        return Err(format!("caminho fora do projeto: {raw}"));
    }
    // Se o caminho (ou o diretório pai, para saídas novas) existir, a forma
    // canônica também precisa ficar no projeto (links simbólicos).
    let probe = if out.exists() { Some(out.clone()) } else { out.parent().filter(|p| p.exists()).map(Path::to_path_buf) };
    if let Some(p) = probe {
        let canon = dunce::canonicalize(&p).map_err(|e| format!("{raw}: {e}"))?;
        if !canon.starts_with(root) {
            return Err(format!("caminho fora do projeto (link): {raw}"));
        }
    }
    Ok(out)
}

fn value_text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        other => Some(other.to_string()),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(_) => true,
    }
}

/// Valida os parâmetros recebidos contra a operação e monta o argv.
pub fn prepare(root: &Path, op: &Operation, input: &Map<String, Value>) -> Result<PreparedCall, String> {
    for key in input.keys() {
        if !op.params.iter().any(|p| &p.name == key) {
            return Err(format!("parâmetro desconhecido: '{key}'"));
        }
    }
    // Valores efetivos: entrada > padrão. Texto já normalizado por tipo.
    let mut values: Map<String, Value> = Map::new();
    let mut outputs = Vec::new();
    for p in &op.params {
        let raw = input.get(&p.name).filter(|v| !v.is_null()).cloned().or_else(|| p.default.clone());
        let Some(v) = raw else {
            if p.required {
                return Err(format!("parâmetro obrigatório ausente: '{}'", p.name));
            }
            continue;
        };
        let check_text = |s: &str| -> Result<(), String> {
            if s.contains('\0') {
                return Err(format!("'{}': caractere nulo", p.name));
            }
            if s.len() > 32 * 1024 {
                return Err(format!("'{}': valor longo demais", p.name));
            }
            if s.starts_with('-') && !p.allow_flags {
                return Err(format!("'{}': valores iniciados por '-' não são aceitos", p.name));
            }
            Ok(())
        };
        let norm = match p.kind {
            ParamKind::String => {
                let s = value_text(&v).unwrap_or_default();
                check_text(&s)?;
                Value::String(s)
            }
            ParamKind::Number => match &v {
                Value::Number(_) => v.clone(),
                Value::String(s) => s
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .and_then(serde_json::Number::from_f64)
                    .map(|n| {
                        // Inteiros continuam inteiros na linha de comando.
                        n.as_f64()
                            .filter(|f| f.fract() == 0.0 && f.abs() < 1e15)
                            .map(|f| Value::from(f as i64))
                            .unwrap_or(Value::Number(n))
                    })
                    .ok_or_else(|| format!("'{}': número inválido", p.name))?,
                _ => return Err(format!("'{}': número inválido", p.name)),
            },
            ParamKind::Boolean => match &v {
                Value::Bool(_) => v.clone(),
                Value::String(s) if s == "true" || s == "false" => Value::Bool(s == "true"),
                _ => return Err(format!("'{}': booleano inválido", p.name)),
            },
            ParamKind::Enum => {
                let s = value_text(&v).unwrap_or_default();
                if !p.options.iter().any(|o| o == &s) {
                    return Err(format!("'{}': use um de {:?}", p.name, p.options));
                }
                Value::String(s)
            }
            ParamKind::Path | ParamKind::OutputPath => {
                let s = value_text(&v).unwrap_or_default();
                if s.trim().is_empty() {
                    return Err(format!("'{}': caminho vazio", p.name));
                }
                if s.starts_with('-') {
                    return Err(format!("'{}': caminho não pode começar com '-'", p.name));
                }
                let abs = confine(root, &s)?;
                if p.kind == ParamKind::Path && !abs.exists() {
                    return Err(format!("'{}': não encontrado: {s}", p.name));
                }
                if p.kind == ParamKind::OutputPath {
                    outputs.push(abs.clone());
                }
                Value::String(abs.to_string_lossy().into_owned())
            }
            ParamKind::StringList => {
                let items: Vec<String> = match &v {
                    Value::Array(a) => a.iter().filter_map(value_text).collect(),
                    Value::String(s) => split_words(s),
                    _ => return Err(format!("'{}': lista inválida", p.name)),
                };
                for s in &items {
                    if s.contains('\0') {
                        return Err(format!("'{}': caractere nulo", p.name));
                    }
                }
                Value::Array(items.into_iter().map(Value::String).collect())
            }
        };
        values.insert(p.name.clone(), norm);
    }

    let mut argv = Vec::new();
    let render = |tpl: &str, argv: &mut Vec<String>| -> Result<(), String> {
        let refs = placeholders(tpl);
        // `{lista}` sozinho expande em vários argumentos.
        if refs.len() == 1 && tpl == format!("{{{}}}", refs[0]) {
            match values.get(&refs[0]) {
                None => {}
                Some(Value::Array(items)) => argv.extend(items.iter().filter_map(value_text)),
                Some(v) => argv.extend(value_text(v)),
            }
            return Ok(());
        }
        if refs.iter().any(|r| !values.contains_key(r)) {
            return Ok(()); // elemento com parâmetro opcional ausente
        }
        let mut s = tpl.to_string();
        for r in refs {
            let text = match &values[&r] {
                Value::Array(items) => items.iter().filter_map(value_text).collect::<Vec<_>>().join(" "),
                v => value_text(v).unwrap_or_default(),
            };
            s = s.replace(&format!("{{{r}}}"), &text);
        }
        argv.push(s);
        Ok(())
    };
    for t in &op.args {
        match t {
            ArgTemplate::Text(s) => render(s, &mut argv)?,
            ArgTemplate::When { when, args } => {
                if truthy(values.get(when)) {
                    for a in args {
                        render(a, &mut argv)?;
                    }
                }
            }
        }
    }
    Ok(PreparedCall { argv, outputs })
}

/// Divide um texto em palavras respeitando aspas simples e duplas.
pub fn split_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                has = true;
            }
            (None, c) if c.is_whitespace() => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn op(v: Value) -> Operation {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn expands_template() {
        let root = std::env::temp_dir();
        let o = op(json!({
            "id": "log",
            "args": ["log", "-n", "{count}", {"when": "stat", "args": ["--stat"]}, "--format={fmt}", "{extra}"],
            "params": [
                {"name": "count", "type": "number", "default": 5},
                {"name": "stat", "type": "boolean"},
                {"name": "fmt", "type": "string"},
                {"name": "extra", "type": "stringList"}
            ]
        }));
        let mut input = Map::new();
        input.insert("stat".into(), json!(true));
        input.insert("extra".into(), json!("a 'b c'"));
        let call = prepare(&root, &o, &input).unwrap();
        assert_eq!(call.argv, vec!["log", "-n", "5", "--stat", "a", "b c"]);
    }

    #[test]
    fn rejects_flags_and_unknown_params() {
        let root = std::env::temp_dir();
        let o = op(json!({"id": "x", "args": ["{q}"], "params": [{"name": "q", "required": true}]}));
        let mut input = Map::new();
        input.insert("q".into(), json!("--exec=rm"));
        assert!(prepare(&root, &o, &input).is_err());
        let mut input = Map::new();
        input.insert("nope".into(), json!(1));
        assert!(prepare(&root, &o, &input).is_err());
        assert!(prepare(&root, &o, &Map::new()).is_err());
    }

    #[test]
    fn confines_paths() {
        let root = dunce::canonicalize(std::env::temp_dir()).unwrap();
        assert!(confine(&root, "a/b.txt").is_ok());
        assert!(confine(&root, "../etc/passwd").is_err());
        assert!(confine(&root, "a/../../x").is_err());
    }

    #[test]
    fn validates_manifest() {
        let m: ToolManifest = serde_json::from_value(json!({
            "id": "t", "name": "T", "command": "t",
            "operations": [{"id": "a", "args": ["{missing}"]}]
        }))
        .unwrap();
        assert!(m.validate().is_err());
    }
}
