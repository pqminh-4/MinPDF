pub mod pdf;

use pdf::{
    font_commands, io_commands, ocr_commands, optimize_commands, redaction_commands,
    security_commands, structure_commands,
};
use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().manage(io_commands::PendingOpenFiles::default());

    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }

        let pdf_paths = io_commands::extract_pdf_paths_from_args(&argv, Some(&cwd));
        if !pdf_paths.is_empty() {
            if let Some(pending) = app.try_state::<io_commands::PendingOpenFiles>() {
                pending.push_if_not_ready(&pdf_paths);
            }
            let _ = app.emit(io_commands::OPEN_FILES_EVENT, &pdf_paths);
        }
    }));

    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            io_commands::read_pdf_bytes,
            io_commands::save_pdf_atomic,
            io_commands::get_cli_startup_files,
            font_commands::list_system_fonts,
            font_commands::read_system_font_bytes,
            font_commands::read_user_font_bytes,
            structure_commands::merge_pdfs_native,
            structure_commands::split_pdf_native,
            structure_commands::remove_text_operators_in_rect,
            optimize_commands::compress_pdf_native,
            security_commands::read_pdf_metadata_native,
            security_commands::update_pdf_metadata_native,
            security_commands::scrub_pdf_metadata_native,
            security_commands::encrypt_pdf_native,
            security_commands::decrypt_pdf_native,
            security_commands::inspect_encryption_native,
            security_commands::read_annotations_native,
            security_commands::parse_pkcs12_native,
            security_commands::generate_pkcs12_native,
            security_commands::sign_pdf_pkcs12_native,
            security_commands::prepare_signature_native,
            security_commands::finalize_signature_native,
            security_commands::inspect_signatures_native,
            ocr_commands::inspect_winrt_ocr_env,
            ocr_commands::recognize_page_winrt_ocr,
            redaction_commands::sanitize_redacted_pdf_native,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MinPDF Tauri application");
}
