//! Tauri commands: thin wrappers that run engine functions off the main thread.
use crate::engine::assemble::PageRef;
use crate::engine::error::{Error, Result};
use crate::engine::output::{free_stem, numbered};
use crate::engine::render::{to_jpeg, PdfInfo, Renderer};
use crate::engine::source::Source;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::ipc::Response;
use tauri::State;

pub type SharedRenderer = Arc<Renderer>;

/// Every command does its work here: a plain (non-async) command would run on the
/// main thread and freeze the window.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| Error::Other(format!("Background task failed: {e}")))?
}

#[tauri::command]
pub async fn pdf_info(renderer: State<'_, SharedRenderer>, source: Source) -> Result<PdfInfo> {
    let renderer = renderer.inner().clone();
    blocking(move || renderer.info(&source)).await
}

/// JPEG bytes, sent raw rather than as JSON.
#[tauri::command]
pub async fn render_thumb(renderer: State<'_, SharedRenderer>, source: Source, page: u32, width: u32) -> Result<Response> {
    let renderer = renderer.inner().clone();
    blocking(move || Ok(Response::new(to_jpeg(renderer.page_image(&source, page, width)?, 80)?))).await
}

#[tauri::command]
pub async fn assemble(sources: Vec<Source>, pages: Vec<PageRef>, out: PathBuf) -> Result<()> {
    blocking(move || crate::engine::assemble::assemble(&sources, &pages, &out)).await
}

/// Splits into `parts` (lists of 0-based pages). If files from an earlier split with the
/// same names exist, writes under `stem (2)`, `stem (3)`, ... instead of overwriting.
#[tauri::command]
pub async fn split(source: Source, parts: Vec<Vec<u32>>, out_dir: PathBuf, stem: String) -> Result<Vec<PathBuf>> {
    blocking(move || {
        let count = parts.len();
        let stem = free_stem(&stem, |s| (0..count).any(|i| numbered(&out_dir, s, i, count, "pdf").exists()));
        crate::engine::assemble::split(&source, &parts, &out_dir, &stem)
    })
    .await
}
