//! Leitura, gravação e indexação de arquivos do projeto ativo.
//!
//! Todo caminho recebido do frontend passa por `ProjectState::resolve_inside`.
//!
//! Os comandos usam `command(async)` para não bloquear a thread da janela.

use std::path::Path;
use std::sync::RwLock;
use std::time::UNIX_EPOCH;

use serde::Serialize;
use tauri::State;

use crate::project::{path_to_string, ProjectState};

/// Arquivos maiores que isso não são abertos como texto.
const MAX_TEXT_BYTES: u64 = 5 * 1024 * 1024;
/// Limite de entradas do índice usado pela pesquisa (Ctrl + P).
const MAX_INDEX_ENTRIES: usize = 200_000;

/// Os comandos rodam em paralelo: gravar e renomear são exclusivos, para que
/// ninguém leia um arquivo pela metade e a checagem de conflito por mtime
/// continue valendo entre duas gravações seguidas.
pub static FILE_IO: RwLock<()> = RwLock::new(());

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    name: String,
    path: String,
    is_dir: bool,
}

#[tauri::command(async)]
pub fn fs_list_dir(project: State<'_, ProjectState>, path: String) -> Result<Vec<DirEntry>, String> {
    let dir = project.resolve_inside(&path)?;
    let mut entries: Vec<DirEntry> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| {
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            DirEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: path_to_string(&entry.path()),
                is_dir,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

fn mtime_ms(path: &Path) -> Result<u64, String> {
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map_err(|e| e.to_string())?;
    Ok(modified.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFile {
    content: String,
    /// Última modificação (ms desde a época), usada para detectar conflitos.
    mtime: u64,
    /// O arquivo continha bytes que não são UTF-8 válidos.
    lossy: bool,
}

#[tauri::command(async)]
pub fn fs_read_text(project: State<'_, ProjectState>, path: String) -> Result<TextFile, String> {
    let _io = FILE_IO.read().unwrap();
    let file = project.resolve_inside(&path)?;
    let meta = std::fs::metadata(&file).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        return Err("é um diretório".into());
    }
    if meta.len() > MAX_TEXT_BYTES {
        return Err(format!("arquivo grande demais ({} bytes)", meta.len()));
    }
    let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
    let mtime = mtime_ms(&file)?;
    match String::from_utf8(bytes) {
        Ok(content) => Ok(TextFile { content, mtime, lossy: false }),
        Err(e) => Ok(TextFile {
            content: String::from_utf8_lossy(e.as_bytes()).into_owned(),
            mtime,
            lossy: true,
        }),
    }
}

/// Imagens maiores que isso não são carregadas no preview.
const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
/// PDFs costumam ser maiores que imagens.
const MAX_PDF_BYTES: u64 = 50 * 1024 * 1024;
/// Formatos aceitos por `fs_read_bytes` (apenas arquivos de preview).
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif", "pdf"];

/// Lê uma imagem ou PDF do projeto e devolve o conteúdo em base64.
#[tauri::command(async)]
pub fn fs_read_bytes(project: State<'_, ProjectState>, path: String) -> Result<String, String> {
    let file = project.resolve_inside(&path)?;
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !IMAGE_EXTS.contains(&ext.as_str()) {
        return Err("formato não suportado".into());
    }
    let meta = std::fs::metadata(&file).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        return Err("é um diretório".into());
    }
    let (max, what) = if ext == "pdf" { (MAX_PDF_BYTES, "PDF") } else { (MAX_IMAGE_BYTES, "imagem") };
    if meta.len() > max {
        return Err(format!("{what} grande demais ({} bytes)", meta.len()));
    }
    let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
    Ok(base64_encode(&bytes))
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[tauri::command(async)]
pub fn fs_stat_mtime(project: State<'_, ProjectState>, path: String) -> Result<u64, String> {
    let _io = FILE_IO.read().unwrap();
    let file = project.resolve_inside(&path)?;
    mtime_ms(&file)
}

/// Grava um arquivo existente do projeto.
///
/// Se `expected_mtime` for informado e o arquivo tiver sido alterado no disco
/// desde então, a gravação é recusada com o erro `"conflict"`; o frontend
/// decide (com o usuário) se sobrescreve chamando novamente sem `expected_mtime`.
#[tauri::command(async)]
pub fn fs_write_text(
    project: State<'_, ProjectState>,
    path: String,
    content: String,
    expected_mtime: Option<u64>,
) -> Result<u64, String> {
    let _io = FILE_IO.write().unwrap();
    let file = project.resolve_inside(&path)?;
    if file.is_dir() {
        return Err("é um diretório".into());
    }
    if let Some(expected) = expected_mtime {
        if mtime_ms(&file)? != expected {
            return Err("conflict".into());
        }
    }
    std::fs::write(&file, content.as_bytes()).map_err(|e| e.to_string())?;
    mtime_ms(&file)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    /// Caminho relativo ao projeto, com `/`.
    rel: String,
    is_dir: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileIndex {
    entries: Vec<IndexEntry>,
    truncated: bool,
}

/// Lista recursivamente arquivos e diretórios do projeto (sem seguir links),
/// ignorando diretórios cujo nome esteja em `excludes`. Alimenta a pesquisa.
#[tauri::command]
pub async fn fs_index(project: State<'_, ProjectState>, excludes: Vec<String>) -> Result<FileIndex, String> {
    let root = project.root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut entries = Vec::new();
        let mut stack = vec![root.clone()];
        let mut truncated = false;
        'walk: while let Some(dir) = stack.pop() {
            let Ok(read) = std::fs::read_dir(&dir) else { continue };
            for entry in read.filter_map(Result::ok) {
                let Ok(ft) = entry.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let is_dir = ft.is_dir();
                if is_dir && excludes.iter().any(|ex| *ex == name) {
                    continue;
                }
                let path = entry.path();
                let rel = path
                    .strip_prefix(&root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or(name);
                entries.push(IndexEntry { rel, is_dir });
                if entries.len() >= MAX_INDEX_ENTRIES {
                    truncated = true;
                    break 'walk;
                }
                if is_dir {
                    stack.push(path);
                }
            }
        }
        Ok(FileIndex { entries, truncated })
    })
    .await
    .map_err(|e| e.to_string())?
}
