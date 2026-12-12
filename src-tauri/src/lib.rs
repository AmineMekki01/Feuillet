mod commands;
pub mod engine;

use engine::render::Renderer;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;

/// A folder of bundled files: next to the app when packaged, in the source tree in dev.
fn resource_dir(app: &tauri::App, name: &str) -> PathBuf {
    let bundled = app.path().resource_dir().map(|d| d.join("resources").join(name)).unwrap_or_default();
    if cfg!(debug_assertions) && !bundled.exists() {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join(name);
    }
    bundled
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let renderer: commands::SharedRenderer = Arc::new(Renderer::new(&resource_dir(app, "pdfium"))?);
            app.manage(renderer);
            let engines: commands::SharedEngines = Arc::new(engine::ocr::Engines::new(resource_dir(app, "ocr")));
            app.manage(engines);
            app.manage(commands::SharedRedactText::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::pdf_info,
            commands::render_thumb,
            commands::assemble,
            commands::split,
            commands::images_to_pdf,
            commands::image_thumb,
            commands::image_size,
            commands::convert_image_to,
            commands::reshape_pdf,
            commands::pdf_to_images,
            commands::convert_images_batch,
            commands::protect_batch,
            commands::unlock_batch,
            commands::clean_batch,
            commands::compress_batch,
            commands::stamp_batch,
            commands::sign_pdf,
            commands::signature_from_image,
            commands::find_signature_spots,
            commands::redact_find,
            commands::redact_find_image,
            commands::redact_pdf,
            commands::redact_image,
            commands::ocr_engines,
            commands::ocr_page,
            commands::ocr_page_image,
            commands::ocr_save,
            commands::ocr_save_text,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use qpdf::QPdfObjectLike;

    #[test]
    fn qpdf_links_and_counts_pages() {
        let pdf = qpdf::QPdf::empty();
        let page = pdf
            .parse_object("<< /Type /Page /MediaBox [0 0 100 100] >>")
            .unwrap();
        pdf.add_page(&page.into_indirect(), false).unwrap();
        assert_eq!(pdf.get_num_pages().unwrap(), 1);
    }
}
