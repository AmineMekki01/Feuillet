pub mod engine;

// Temporary walking-skeleton command; replaced by `pdf_info` in Task 3.
#[tauri::command]
async fn page_count(path: String) -> Result<u32, String> {
    tauri::async_runtime::spawn_blocking(move || {
        qpdf::QPdf::read(&path)
            .and_then(|pdf| pdf.get_num_pages())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![page_count])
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
