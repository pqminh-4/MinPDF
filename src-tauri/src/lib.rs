pub mod pdf;

use pdf::{
    font_commands, io_commands, ocr_commands, optimize_commands, redaction_commands,
    security_commands, structure_commands,
};
use tauri::{DragDropEvent, Emitter, Manager, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .manage(io_commands::PendingOpenFiles::default())
        .manage(io_commands::AuthorizedPaths::default());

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
                if let Some(auth) = app.try_state::<io_commands::AuthorizedPaths>() {
                    auth.authorize_many(&pdf_paths);
                }
                if let Some(pending) = app.try_state::<io_commands::PendingOpenFiles>() {
                    pending.push_if_not_ready(&pdf_paths);
                }
                let _ = app.emit(io_commands::OPEN_FILES_EVENT, &pdf_paths);
            }
        }));

    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Ok(app_dir) = app.path().app_data_dir() {
                if let Some(auth) = app.try_state::<io_commands::AuthorizedPaths>() {
                    auth.init_persistence(app_dir.join("authorized_recent_pdfs.json"));
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                let pdf_paths: Vec<String> = paths
                    .iter()
                    .filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("pdf"))
                            .unwrap_or(false)
                    })
                    .map(|p| io_commands::normalize_windows_display_path(p))
                    .collect();
                if !pdf_paths.is_empty() {
                    if let Some(auth) = window.app_handle().try_state::<io_commands::AuthorizedPaths>() {
                        auth.authorize_many(&pdf_paths);
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            io_commands::pick_open_pdf_paths,
            io_commands::pick_save_pdf_path,
            io_commands::pick_save_export_path,
            io_commands::pick_user_font_paths,
            io_commands::read_pdf_bytes,
            io_commands::stat_file_mtime,
            io_commands::save_pdf_atomic,
            io_commands::save_exported_file,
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
            security_commands::apply_interactive_annotations_native,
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
