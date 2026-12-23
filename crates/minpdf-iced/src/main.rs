#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_group_c;
mod canvas_surface;
mod models;
mod ocr;
mod pdfium;
mod presentation;
mod print;
mod updater;
mod vault;
mod views;
mod views_group_c;

use app::{MinPdfApp, StartupConfig};
use iced::{window, Size};
use std::path::PathBuf;

fn parse_startup_config() -> StartupConfig {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut files = Vec::new();
    let mut capture_preview_dir = None;
    let mut i = 0;
    while i < args.len() {
        if args[i].eq_ignore_ascii_case("--capture-preview") && i + 1 < args.len() {
            capture_preview_dir = Some(PathBuf::from(&args[i + 1]));
            i += 2;
            continue;
        }
        if args[i].to_ascii_lowercase().ends_with(".pdf") {
            files.push(PathBuf::from(&args[i]));
        }
        i += 1;
    }
    StartupConfig {
        files,
        capture_preview_dir,
    }
}

fn main() -> iced::Result {
    let cfg = parse_startup_config();

    let mut app_builder = iced::application(
        move || {
            MinPdfApp::boot(StartupConfig {
                files: cfg.files.clone(),
                capture_preview_dir: cfg.capture_preview_dir.clone(),
            })
        },
        MinPdfApp::update,
        MinPdfApp::view,
    )
    .title(MinPdfApp::title)
    .theme(MinPdfApp::theme)
    .style(MinPdfApp::style)
    .subscription(MinPdfApp::subscription)
    .default_font(minpdf_ui::minstudio_ui::fonts::UI_REGULAR)
    .window(window::Settings {
        size: Size::new(1420.0, 890.0),
        min_size: Some(Size::new(980.0, 640.0)),
        position: window::Position::Centered,
        decorations: false,
        transparent: true,
        exit_on_close_request: false,
        ..window::Settings::default()
    });

    for font_bytes in minpdf_ui::ALL_MINSTUDIO_FONTS {
        app_builder = app_builder.font(*font_bytes);
    }

    app_builder.run()
}
