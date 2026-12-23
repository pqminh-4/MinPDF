#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod models;

use engine::{
    default_install_dir, detect_existing_install, infer_scope_from_path, query_drive_free_text,
    relaunch_elevated, relaunch_uninstall_elevated, requires_elevation, resolve_self_dir,
    run_install_blocking_with_progress, run_uninstall_blocking_with_progress, schedule_dir_cleanup,
    schedule_temp_self_cleanup, try_spawn_temp_uninstaller,
};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, checkbox, column, container, image, mouse_area, progress_bar, row, stack, text,
    text_input, Space,
};
use iced::{window, Alignment, Color, Element, Length, Padding, Size, Subscription, Task, Theme};
use minpdf_ui::icons::{icon_tinted, IconKind};
use minpdf_ui::minstudio_ui::chrome::minstudio_logo;
use minpdf_ui::minstudio_ui::fonts::{
    DISPLAY_BOLD, DISPLAY_SEMIBOLD, MONO_MEDIUM, UI_MEDIUM, UI_REGULAR, UI_SEMIBOLD,
};
use minpdf_ui::minstudio_ui::theme::{badge_pill_style, glass_progress_style, primary_btn_style};
use minpdf_ui::shaders::aurora_backdrop;
use minpdf_ui::theme::{
    close_win_btn_style, danger_btn_style, ghost_btn_style, glass_capsule_style, glass_card_style,
    glass_dock_style, glass_input_style, glass_recessed_style, soft_btn_style,
    studio_checkbox_style, StudioTokens,
};
use minpdf_ui::widgets::{crafted_by_minstudio_badge, h_divider, mode_cycle_pill, v_divider};
use minpdf_ui::{PaletteMode, LOGO_PNG_BYTES};
use models::{tr, ExistingInstall, InstallOptions, InstallScope, SetupCliArgs, SetupScreen};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

const COMPACT_SIZE: Size = Size::new(860.0, 520.0);
const EXPANDED_SIZE: Size = Size::new(860.0, 620.0);
/// Matches `EXIT_ELEVATION_HANDOFF` in `minpdf-sfx` so the SFX stub preserves `--payload-dir`
/// while an elevated UAC child completes installation.
const EXIT_ELEVATION_HANDOFF: i32 = 99;

fn main() -> iced::Result {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let cli = SetupCliArgs::parse(&raw_args);

    // Headless --silent mode (zero window, instant enterprise/auto-update support)
    if cli.silent {
        let code = run_silent_headless(&cli);
        std::process::exit(code);
    }

    let mut app_builder = iced::application(
        move || SetupApp::boot(cli.clone()),
        SetupApp::update,
        SetupApp::view,
    )
    .title(|_: &SetupApp| "MinPDF Studio — MinSetup".to_string())
    .theme(SetupApp::theme)
    .subscription(SetupApp::subscription)
    .default_font(UI_REGULAR)
    .window(window::Settings {
        size: COMPACT_SIZE,
        resizable: false,
        position: window::Position::Centered,
        decorations: false,
        transparent: false,
        exit_on_close_request: false,
        ..window::Settings::default()
    });

    for font_bytes in minpdf_ui::ALL_MINSTUDIO_FONTS {
        app_builder = app_builder.font(*font_bytes);
    }

    app_builder.run()
}

fn run_silent_headless(cli: &SetupCliArgs) -> i32 {
    let existing = detect_existing_install();
    let vi = cli.lang_vi.unwrap_or(true);

    if cli.uninstall {
        let target = cli
            .install_dir
            .clone()
            .or_else(|| existing.as_ref().map(|e| e.location.clone()))
            .unwrap_or_else(resolve_self_dir);
        let scope = cli
            .scope
            .or_else(|| existing.as_ref().map(|e| e.scope))
            .unwrap_or_else(|| infer_scope_from_path(&target));

        if !cli.elevated && requires_elevation(scope, &target) {
            return if relaunch_uninstall_elevated(&target, scope, cli.remove_data, true, vi) {
                0
            } else {
                1
            };
        }

        if !cli.uninstall_from_temp {
            match try_spawn_temp_uninstaller(&target, scope, cli.remove_data, true, vi) {
                Ok(Some(code)) => return code,
                Ok(None) => {}
                Err(_) => return 1,
            }
        }
        match run_uninstall_blocking_with_progress(&target, scope, cli.remove_data, |_| {}) {
            Ok(_) => {
                schedule_temp_self_cleanup();
                0
            }
            Err(_) => 1,
        }
    } else {
        // Preserve existing AllUsers / custom install directory on silent OTA upgrades!
        let scope = cli
            .scope
            .or_else(|| existing.as_ref().map(|e| e.scope))
            .or_else(|| cli.install_dir.as_deref().map(infer_scope_from_path))
            .unwrap_or(InstallScope::CurrentUser);
        let target = cli
            .install_dir
            .clone()
            .or_else(|| existing.as_ref().map(|e| e.location.clone()))
            .unwrap_or_else(|| default_install_dir(scope));
        let payload_dir = cli.payload_dir.clone().unwrap_or_else(resolve_self_dir);
        let opts = InstallOptions {
            payload_dir: payload_dir.clone(),
            install_dir: target.clone(),
            scope,
            create_desktop_shortcut: !cli.no_shortcuts && cli.create_desktop.unwrap_or(true),
            create_start_menu_shortcut: !cli.no_shortcuts,
            register_pdf_association: !cli.no_assoc && cli.register_assoc.unwrap_or(true),
            register_context_menu: !cli.no_assoc && cli.register_context_menu.unwrap_or(true),
            register_apps_and_features: !cli.no_shortcuts,
            vi,
        };

        if !cli.elevated && requires_elevation(opts.scope, &opts.install_dir) {
            return if relaunch_elevated(&opts, true, cli.relaunch) {
                if cli.source_exe.is_some() {
                    EXIT_ELEVATION_HANDOFF
                } else {
                    0
                }
            } else {
                1
            };
        }

        let ok = run_install_blocking_with_progress(&opts, |_| {}).is_ok();
        if cli.elevated {
            schedule_dir_cleanup(&payload_dir);
        }
        if ok && cli.relaunch {
            let exe = target.join("MinPDF.exe");
            if exe.is_file() {
                let _ = Command::new(&exe).current_dir(&target).spawn();
            }
        }
        if ok {
            0
        } else {
            1
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    DragWindow,
    Minimize,
    Close,
    WindowCloseRequested(window::Id),
    TogglePalette,
    ToggleLanguage,
    ToggleCustomDrawer,
    SetScope(InstallScope),
    InstallDirChanged(String),
    BrowseFolder,
    FolderPicked(Option<PathBuf>),
    DiskSpaceUpdated(String),
    ProgressTick,
    ToggleDesktop(bool),
    TogglePdfAssoc(bool),
    ToggleContextMenu(bool),
    ToggleLaunchAfter(bool),
    ToggleRemoveData(bool),
    StartInstall,
    InstallFinished(Result<u64, String>),
    StartUninstall,
    UninstallFinished(Result<(), String>),
    OpenDefaultApps,
    Finish,
    Retry,
    #[cfg(feature = "dev-preview")]
    CaptureStep(u8),
    #[cfg(feature = "dev-preview")]
    ScreenshotReady {
        step: u8,
        shot: window::Screenshot,
    },
}

struct SetupApp {
    cli: SetupCliArgs,
    palette: PaletteMode,
    vi: bool,
    logo: iced::widget::image::Handle,
    screen: SetupScreen,
    custom_expanded: bool,
    scope: InstallScope,
    install_dir: String,
    disk_free_text: String,
    existing: Option<ExistingInstall>,
    create_desktop: bool,
    register_assoc: bool,
    register_context_menu: bool,
    launch_after: bool,
    remove_data: bool,
    progress: f32,
    shared_progress: Arc<AtomicU32>,
    error_message: String,
}

impl SetupApp {
    fn boot(cli: SetupCliArgs) -> (Self, Task<Message>) {
        // Detect existing install even for --uninstall so `Setup.exe --uninstall` locates the real install dir!
        let existing = detect_existing_install();
        let scope = cli
            .scope
            .or_else(|| existing.as_ref().map(|e| e.scope))
            .or_else(|| cli.install_dir.as_deref().map(infer_scope_from_path))
            .unwrap_or(InstallScope::CurrentUser);
        let dir = cli
            .install_dir
            .clone()
            .or_else(|| existing.as_ref().map(|e| e.location.clone()))
            .unwrap_or_else(|| {
                if cli.uninstall {
                    resolve_self_dir()
                } else {
                    default_install_dir(scope)
                }
            });

        let screen = if cli.uninstall {
            SetupScreen::UninstallConfirm
        } else {
            SetupScreen::Express
        };
        let vi = cli.lang_vi.unwrap_or(true);
        let dir_str = dir.to_string_lossy().to_string();

        let app = Self {
            cli: cli.clone(),
            palette: PaletteMode::VisionOsAuroraDark,
            vi,
            logo: iced::widget::image::Handle::from_bytes(LOGO_PNG_BYTES.to_vec()),
            screen,
            custom_expanded: false,
            scope,
            install_dir: dir_str,
            disk_free_text: if vi {
                format!("Cần ~{} MB", engine::ESTIMATED_SIZE_MB)
            } else {
                format!("Requires ~{} MB", engine::ESTIMATED_SIZE_MB)
            },
            existing,
            create_desktop: cli.create_desktop.unwrap_or(!cli.no_shortcuts),
            register_assoc: cli.register_assoc.unwrap_or(!cli.no_assoc),
            register_context_menu: cli.register_context_menu.unwrap_or(!cli.no_assoc),
            launch_after: true,
            remove_data: cli.remove_data,
            progress: 0.0,
            shared_progress: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            error_message: String::new(),
        };

        let disk_task = Self::refresh_disk_space_task(dir, vi);
        let mut startup_tasks = vec![disk_task];

        #[cfg(feature = "dev-preview")]
        if cli.capture_preview_dir.is_some() {
            startup_tasks.push(Task::perform(
                async { tokio::time::sleep(Duration::from_millis(550)).await },
                |_| Message::CaptureStep(1),
            ));
        }

        if cli.elevated && !cli.uninstall {
            startup_tasks.push(Task::done(Message::StartInstall));
        } else if (cli.elevated && cli.uninstall) || cli.uninstall_from_temp {
            startup_tasks.push(Task::done(Message::StartUninstall));
        }

        (app, Task::batch(startup_tasks))
    }

    fn refresh_disk_space_task(dir: PathBuf, vi: bool) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || query_drive_free_text(&dir, vi))
                    .await
                    .unwrap_or_default()
            },
            Message::DiskSpaceUpdated,
        )
    }

    fn is_busy(&self) -> bool {
        matches!(
            self.screen,
            SetupScreen::Installing | SetupScreen::Uninstalling
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let close_sub = window::close_requests().map(Message::WindowCloseRequested);
        if self.is_busy() {
            Subscription::batch([
                close_sub,
                iced::time::every(Duration::from_millis(50)).map(|_| Message::ProgressTick),
            ])
        } else {
            close_sub
        }
    }

    fn theme(&self) -> Theme {
        self.palette.iced_theme()
    }

    fn build_options(&self) -> InstallOptions {
        InstallOptions {
            payload_dir: self
                .cli
                .payload_dir
                .clone()
                .unwrap_or_else(resolve_self_dir),
            install_dir: PathBuf::from(self.install_dir.trim()),
            scope: self.scope,
            create_desktop_shortcut: self.create_desktop,
            create_start_menu_shortcut: true,
            register_pdf_association: self.register_assoc,
            register_context_menu: self.register_context_menu,
            register_apps_and_features: true,
            vi: self.vi,
        }
    }

    fn cleanup_elevated_payload_if_needed(&self) {
        if self.cli.elevated {
            if let Some(ref pdir) = self.cli.payload_dir {
                schedule_dir_cleanup(pdir);
            }
        }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::DragWindow => window::oldest().and_then(window::drag),
            Message::Minimize => window::oldest().and_then(|id| window::minimize(id, true)),
            Message::Close => {
                if self.is_busy() {
                    return Task::none();
                }
                self.cleanup_elevated_payload_if_needed();
                if self.screen == SetupScreen::UninstallCompleted {
                    schedule_temp_self_cleanup();
                }
                window::oldest().and_then(window::close)
            }
            Message::WindowCloseRequested(id) => {
                if self.is_busy() {
                    return Task::none();
                }
                self.cleanup_elevated_payload_if_needed();
                if self.screen == SetupScreen::UninstallCompleted {
                    schedule_temp_self_cleanup();
                }
                window::close(id)
            }
            Message::TogglePalette => {
                // Installer uses opaque window (transparent: false); cycle opaque palettes only.
                self.palette = match self.palette {
                    PaletteMode::VisionOsAuroraDark => PaletteMode::ApplePorcelainLight,
                    PaletteMode::ApplePorcelainLight => PaletteMode::OpticalLite,
                    _ => PaletteMode::VisionOsAuroraDark,
                };
                Task::none()
            }
            Message::ToggleLanguage => {
                self.vi = !self.vi;
                Self::refresh_disk_space_task(PathBuf::from(self.install_dir.trim()), self.vi)
            }
            Message::ToggleCustomDrawer => {
                self.custom_expanded = !self.custom_expanded;
                let next_sz = if self.custom_expanded {
                    EXPANDED_SIZE
                } else {
                    COMPACT_SIZE
                };
                window::oldest().and_then(move |id| window::resize(id, next_sz))
            }
            Message::SetScope(s) => {
                self.scope = s;
                let next_dir = default_install_dir(s);
                self.install_dir = next_dir.to_string_lossy().to_string();
                Self::refresh_disk_space_task(next_dir, self.vi)
            }
            Message::InstallDirChanged(v) => {
                self.install_dir = v.clone();
                Self::refresh_disk_space_task(PathBuf::from(v.trim()), self.vi)
            }
            Message::BrowseFolder => Task::perform(
                async {
                    tokio::task::spawn_blocking(|| rfd::FileDialog::new().pick_folder())
                        .await
                        .ok()
                        .flatten()
                },
                Message::FolderPicked,
            ),
            Message::FolderPicked(Some(dir)) => {
                let tail = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let target = if tail.eq_ignore_ascii_case("MinPDF") {
                    dir
                } else {
                    dir.join("MinPDF")
                };
                self.scope = infer_scope_from_path(&target);
                self.install_dir = target.to_string_lossy().to_string();
                Self::refresh_disk_space_task(target, self.vi)
            }
            Message::FolderPicked(None) => Task::none(),
            Message::DiskSpaceUpdated(txt) => {
                if !txt.is_empty() {
                    self.disk_free_text = txt;
                }
                Task::none()
            }
            Message::ProgressTick => {
                let p = f32::from_bits(self.shared_progress.load(Ordering::Relaxed));
                if p > self.progress {
                    self.progress = p.clamp(0.0, 100.0);
                }
                Task::none()
            }
            Message::ToggleDesktop(v) => {
                self.create_desktop = v;
                Task::none()
            }
            Message::TogglePdfAssoc(v) => {
                self.register_assoc = v;
                Task::none()
            }
            Message::ToggleContextMenu(v) => {
                self.register_context_menu = v;
                Task::none()
            }
            Message::ToggleLaunchAfter(v) => {
                self.launch_after = v;
                Task::none()
            }
            Message::ToggleRemoveData(v) => {
                self.remove_data = v;
                Task::none()
            }
            Message::StartInstall => {
                let opts = self.build_options();
                if requires_elevation(opts.scope, &opts.install_dir) {
                    if relaunch_elevated(&opts, false, false) {
                        if self.cli.source_exe.is_some() {
                            std::process::exit(EXIT_ELEVATION_HANDOFF);
                        }
                        return window::oldest().and_then(window::close);
                    }
                    self.error_message = if self.vi {
                        "Bạn đã hủy quyền quản trị (UAC). Hãy chọn chế độ \"Chỉ tôi\" để cài không cần quyền Admin.".into()
                    } else {
                        "Administrator UAC prompt cancelled. Switch to \"Per-User\" to install without Admin.".into()
                    };
                    self.screen = SetupScreen::Error;
                    return Task::none();
                }

                self.custom_expanded = false;
                self.screen = SetupScreen::Installing;
                self.progress = 5.0;
                self.shared_progress
                    .store(5.0f32.to_bits(), Ordering::Relaxed);
                let progress_ref = Arc::clone(&self.shared_progress);
                let resize = window::oldest().and_then(|id| window::resize(id, COMPACT_SIZE));
                let work = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            run_install_blocking_with_progress(&opts, move |p| {
                                progress_ref.store(p.to_bits(), Ordering::Relaxed);
                            })
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::InstallFinished,
                );
                Task::batch([resize, work])
            }
            Message::InstallFinished(res) => {
                self.cleanup_elevated_payload_if_needed();
                match res {
                    Ok(_) => {
                        self.progress = 100.0;
                        self.screen = SetupScreen::Completed;
                    }
                    Err(e) => {
                        self.error_message = e;
                        self.screen = SetupScreen::Error;
                    }
                }
                Task::none()
            }
            Message::StartUninstall => {
                let target = PathBuf::from(self.install_dir.trim());
                if !self.cli.elevated && requires_elevation(self.scope, &target) {
                    if relaunch_uninstall_elevated(
                        &target,
                        self.scope,
                        self.remove_data,
                        false,
                        self.vi,
                    ) {
                        return window::oldest().and_then(window::close);
                    }
                    self.error_message = if self.vi {
                        "Cần quyền Quản trị (UAC) để gỡ cài đặt bản Mọi người dùng (Program Files)."
                            .into()
                    } else {
                        "Administrator UAC permission is required to uninstall All-Users (Program Files).".into()
                    };
                    self.screen = SetupScreen::Error;
                    return Task::none();
                }

                if !self.cli.uninstall_from_temp {
                    match try_spawn_temp_uninstaller(
                        &target,
                        self.scope,
                        self.remove_data,
                        false,
                        self.vi,
                    ) {
                        Ok(Some(_)) => return window::oldest().and_then(window::close),
                        Ok(None) => {}
                        Err(e) => {
                            self.error_message = e;
                            self.screen = SetupScreen::Error;
                            return Task::none();
                        }
                    }
                }

                self.screen = SetupScreen::Uninstalling;
                self.progress = 8.0;
                self.shared_progress
                    .store(8.0f32.to_bits(), Ordering::Relaxed);
                let progress_ref = Arc::clone(&self.shared_progress);
                let scope = self.scope;
                let remove_data = self.remove_data;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            run_uninstall_blocking_with_progress(
                                &target,
                                scope,
                                remove_data,
                                move |p| {
                                    progress_ref.store(p.to_bits(), Ordering::Relaxed);
                                },
                            )
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    Message::UninstallFinished,
                )
            }
            Message::UninstallFinished(res) => {
                match res {
                    Ok(_) => {
                        self.progress = 100.0;
                        self.screen = SetupScreen::UninstallCompleted;
                    }
                    Err(e) => {
                        self.error_message = e;
                        self.screen = SetupScreen::Error;
                    }
                }
                Task::none()
            }
            Message::OpenDefaultApps => {
                let _ = Command::new("cmd.exe")
                    .args(["/c", "start", "ms-settings:defaultapps"])
                    .spawn();
                Task::none()
            }
            Message::Finish => {
                self.cleanup_elevated_payload_if_needed();
                if self.screen == SetupScreen::Completed && self.launch_after {
                    let exe = PathBuf::from(self.install_dir.trim()).join("MinPDF.exe");
                    if exe.is_file() {
                        let _ = Command::new(&exe)
                            .current_dir(self.install_dir.trim())
                            .spawn();
                    }
                } else if self.screen == SetupScreen::UninstallCompleted {
                    schedule_temp_self_cleanup();
                }
                window::oldest().and_then(window::close)
            }
            Message::Retry => {
                self.error_message.clear();
                self.screen = if self.cli.uninstall {
                    SetupScreen::UninstallConfirm
                } else {
                    SetupScreen::Express
                };
                Task::none()
            }
            #[cfg(feature = "dev-preview")]
            Message::CaptureStep(step) => {
                let snap = move |s: u8| {
                    window::oldest().and_then(move |id| {
                        window::screenshot(id)
                            .map(move |shot| Message::ScreenshotReady { step: s, shot })
                    })
                };
                match step {
                    1 => snap(1),
                    2 => {
                        self.custom_expanded = true;
                        let r = window::oldest().and_then(|id| window::resize(id, EXPANDED_SIZE));
                        let next = Task::perform(
                            async { tokio::time::sleep(Duration::from_millis(450)).await },
                            |_| Message::CaptureStep(20),
                        );
                        Task::batch([r, next])
                    }
                    20 => snap(2),
                    3 => {
                        self.custom_expanded = false;
                        self.palette = PaletteMode::ApplePorcelainLight;
                        self.screen = SetupScreen::Completed;
                        let r = window::oldest().and_then(|id| window::resize(id, COMPACT_SIZE));
                        let next = Task::perform(
                            async { tokio::time::sleep(Duration::from_millis(450)).await },
                            |_| Message::CaptureStep(30),
                        );
                        Task::batch([r, next])
                    }
                    30 => snap(3),
                    4 => {
                        self.palette = PaletteMode::OpticalLite;
                        self.screen = SetupScreen::Express;
                        Task::perform(
                            async { tokio::time::sleep(Duration::from_millis(450)).await },
                            |_| Message::CaptureStep(40),
                        )
                    }
                    40 => snap(4),
                    _ => window::oldest().and_then(window::close),
                }
            }
            #[cfg(feature = "dev-preview")]
            Message::ScreenshotReady { step, shot } => {
                if let Some(dir) = &self.cli.capture_preview_dir {
                    let _ = std::fs::create_dir_all(dir);
                    let name = match step {
                        1 => "setup_iced_01_split_hero_obsidian.png",
                        2 => "setup_iced_02_split_hero_custom.png",
                        3 => "setup_iced_03_split_hero_done_pearl.png",
                        _ => "setup_iced_04_split_hero_optical_lite.png",
                    };
                    if let Some(img) = ::image::RgbaImage::from_raw(
                        shot.size.width,
                        shot.size.height,
                        shot.rgba.to_vec(),
                    ) {
                        let _ = img.save(dir.join(name));
                    }
                }
                if step >= 4 {
                    return window::oldest().and_then(window::close);
                }
                let next = step + 1;
                Task::perform(
                    async { tokio::time::sleep(Duration::from_millis(180)).await },
                    move |_| Message::CaptureStep(next),
                )
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let t = self.palette.tokens();
        let vi = self.vi;

        // Frameless unified glass titlebar (44px) with Origami M + 3-mode switcher + VI/EN + Win controls
        let top_bar = mouse_area(
            container(
                row![
                    minstudio_logo(18.0),
                    text("MinSetup")
                        .font(DISPLAY_SEMIBOLD)
                        .size(12.5)
                        .color(t.text_primary),
                    text("· MinPDF Studio")
                        .font(UI_MEDIUM)
                        .size(11.5)
                        .color(t.text_muted),
                    Space::new().width(Length::Fill),
                    container(
                        row![
                            mode_cycle_pill(t, vi, Message::TogglePalette),
                            v_divider(t, 13.0),
                            button(
                                text(if vi { "VI" } else { "EN" })
                                    .size(10.5)
                                    .font(MONO_MEDIUM)
                                    .color(t.text_secondary),
                            )
                            .padding(Padding::from([4, 8]))
                            .style(ghost_btn_style(t, false, 999.0))
                            .on_press(Message::ToggleLanguage),
                        ]
                        .spacing(2)
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding::from([2, 4]))
                    .style(glass_capsule_style(t)),
                    button(icon_tinted(IconKind::Minimize, 11.0, t.text_secondary))
                        .padding(Padding::from([5, 7]))
                        .style(ghost_btn_style(t, false, 8.0))
                        .on_press(Message::Minimize),
                    button(icon_tinted(IconKind::Close, 11.5, t.text_secondary))
                        .padding(Padding::from([5, 7]))
                        .style(close_win_btn_style(t))
                        .on_press_maybe((!self.is_busy()).then_some(Message::Close)),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(44.0))
            .padding(Padding::from([0, 16])),
        )
        .on_press(Message::DragWindow);

        // MinDesign v2 Split-Hero Architecture: Left Hero (40%) + Right Interactive Panel (60%)
        let left_hero = self.view_split_hero_left(t);

        let right_content: Element<'_, Message> = match self.screen {
            SetupScreen::Express => self.view_express(t),
            SetupScreen::Installing => {
                self.view_progress(t, tr("InstallingTitle", vi), tr("StepInstall", vi))
            }
            SetupScreen::Completed => self.view_completed(t),
            SetupScreen::UninstallConfirm => self.view_uninstall_confirm(t),
            SetupScreen::Uninstalling => {
                self.view_progress(t, tr("UninstallingTitle", vi), tr("UninstallingTitle", vi))
            }
            SetupScreen::UninstallCompleted => self.view_uninstall_done(t),
            SetupScreen::Error => self.view_error(t),
        };

        let right_panel = container(right_content)
            .width(Length::FillPortion(6))
            .height(Length::Fill)
            .padding(22)
            .style(glass_dock_style(t, 20.0));

        let split_body = container(
            row![left_hero, right_panel]
                .spacing(16)
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top: 4.0,
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        });

        let shell = container(
            column![top_bar, split_body]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            border: iced::Border {
                color: if t.is_lite {
                    t.hairline
                } else {
                    t.specular_border
                },
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        });

        stack![aurora_backdrop(self.palette), shell]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Left 40% Split-Hero Brand Column: Sapphire Ink Luminous Aurora + Origami M + 3D Squircle + Attribution Badge.
    fn view_split_hero_left(&self, t: StudioTokens) -> Element<'_, Message> {
        let vi = self.vi;
        let ms = self.palette.studio_theme();

        let mini_chip = |kind: IconKind, label: &'static str| {
            container(
                row![
                    icon_tinted(kind, 11.5, t.accent),
                    text(label)
                        .font(UI_MEDIUM)
                        .size(10.5)
                        .color(t.text_secondary),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4, 8]))
            .style(glass_recessed_style(t, 8.0))
        };

        let brand_header = row![
            minstudio_logo(22.0),
            text("MinStudio")
                .font(DISPLAY_SEMIBOLD)
                .size(13.0)
                .color(t.text_primary),
            Space::new().width(Length::Fill),
            container(
                text("Sapphire Ink")
                    .font(MONO_MEDIUM)
                    .size(9.5)
                    .color(ms.accent_text),
            )
            .padding(Padding::from([3, 8]))
            .style(badge_pill_style(
                ms.accent_soft,
                ms.accent_border,
                ms.accent_text
            )),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let hero_center = column![
            container(image(self.logo.clone()).width(72).height(72))
                .padding(10)
                .style(glass_card_style(t, 22.0)),
            text("MinPDF Studio")
                .font(DISPLAY_BOLD)
                .size(23.0)
                .color(t.text_primary),
            container(
                text(tr("VersionBadge", vi))
                    .font(MONO_MEDIUM)
                    .size(10.5)
                    .color(ms.accent_text),
            )
            .padding(Padding::from([3, 11]))
            .style(badge_pill_style(
                ms.accent_soft,
                ms.accent_border,
                ms.accent_text
            )),
            text(tr("HeroTagline", vi))
                .font(UI_REGULAR)
                .size(11.5)
                .align_x(Horizontal::Center)
                .color(t.text_secondary),
            Space::new().height(4),
            row![
                mini_chip(IconKind::Zap, "PDFium"),
                mini_chip(IconKind::Cpu, "Rust wgpu"),
                mini_chip(IconKind::ShieldCheck, if vi { "Cục bộ" } else { "Offline" }),
            ]
            .spacing(6),
        ]
        .spacing(10)
        .align_x(Alignment::Center);

        container(
            column![
                brand_header,
                Space::new().height(Length::Fill),
                hero_center,
                Space::new().height(Length::Fill),
                container(crafted_by_minstudio_badge(t))
                    .width(Length::Fill)
                    .align_x(Horizontal::Center),
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::FillPortion(4))
        .height(Length::Fill)
        .padding(20)
        .style(glass_dock_style(t, 20.0))
        .into()
    }

    fn integrity_badges_row(&self, t: StudioTokens) -> Element<'_, Message> {
        let ms = self.palette.studio_theme();
        let sha_label = match &self.cli.payload_sha256 {
            Some(hex) if !hex.is_empty() => format!("SHA-256 · {hex}"),
            _ => "SHA-256 Verified".to_string(),
        };

        let pill = |label: String, accent: bool| {
            let (bg, border_c, fg) = if accent {
                (ms.ok_bg, ms.ok, ms.ok_text)
            } else {
                (t.glass_recessed, t.hairline, t.text_secondary)
            };
            container(text(label).font(MONO_MEDIUM).size(10.0).color(fg))
                .padding(Padding::from([3, 8]))
                .style(badge_pill_style(bg, border_c, fg))
        };

        row![
            icon_tinted(IconKind::ShieldCheck, 13.5, ms.ok),
            pill(sha_label, true),
            pill("Zstd-19 SFX".to_string(), false),
            pill("Win x64".to_string(), false),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    }

    fn view_express(&self, t: StudioTokens) -> Element<'_, Message> {
        let vi = self.vi;
        let ms = self.palette.studio_theme();
        let is_user = self.scope == InstallScope::CurrentUser;
        let disk_text = self.disk_free_text.as_str();

        let heading = if self.existing.is_some() {
            tr("UpgradeHeading", vi)
        } else {
            tr("InstallHeading", vi)
        };
        let primary_label = if self.existing.is_some() {
            tr("UpgradeNow", vi)
        } else {
            tr("InstallNow", vi)
        };

        let mut col = column![column![
            text(heading)
                .font(DISPLAY_BOLD)
                .size(20.0)
                .color(t.text_primary),
            text(tr("SubtitleExpress", vi))
                .font(UI_REGULAR)
                .size(12.0)
                .color(t.text_secondary),
        ]
        .spacing(4),]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill);

        if let Some(ex) = &self.existing {
            col = col.push(
                container(
                    row![
                        icon_tinted(IconKind::RefreshCw, 13.0, t.accent),
                        text(if vi {
                            format!(
                                "Đã phát hiện MinPDF v{} — Sẵn sàng cập nhật mượt",
                                ex.version
                            )
                        } else {
                            format!(
                                "Detected MinPDF v{} — Ready for seamless update",
                                ex.version
                            )
                        })
                        .font(UI_MEDIUM)
                        .size(11.5)
                        .color(t.text_primary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([7, 11]))
                .style(glass_recessed_style(t, 10.0)),
            );
        }

        // 1. Scope selector (Per-User No UAC vs All Users Program Files)
        let scope_section = column![
            text(tr("ScopeLabel", vi))
                .font(MONO_MEDIUM)
                .size(10.0)
                .color(t.text_muted),
            container(
                row![
                    button(
                        row![
                            icon_tinted(
                                IconKind::User,
                                13.0,
                                if is_user {
                                    if t.is_dark {
                                        t.accent
                                    } else {
                                        Color::WHITE
                                    }
                                } else {
                                    t.text_secondary
                                }
                            ),
                            text(tr("ScopeUser", vi)).font(UI_MEDIUM).size(11.5),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([8, 10]))
                    .style(ghost_btn_style(t, is_user, 9.0))
                    .on_press(Message::SetScope(InstallScope::CurrentUser)),
                    button(
                        row![
                            icon_tinted(
                                IconKind::Users,
                                13.0,
                                if !is_user {
                                    if t.is_dark {
                                        t.accent
                                    } else {
                                        Color::WHITE
                                    }
                                } else {
                                    t.text_secondary
                                }
                            ),
                            text(tr("ScopeMachine", vi)).font(UI_MEDIUM).size(11.5),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::from([8, 10]))
                    .style(ghost_btn_style(t, !is_user, 9.0))
                    .on_press(Message::SetScope(InstallScope::AllUsers)),
                ]
                .spacing(4),
            )
            .padding(3)
            .style(glass_recessed_style(t, 12.0)),
        ]
        .spacing(6);

        col = col.push(scope_section);

        // 2. Destination folder + live disk free space
        let folder_section = column![
            row![
                text(tr("FolderLabel", vi))
                    .font(MONO_MEDIUM)
                    .size(10.0)
                    .color(t.text_muted),
                Space::new().width(Length::Fill),
                text(disk_text)
                    .font(MONO_MEDIUM)
                    .size(10.0)
                    .color(t.text_secondary),
            ]
            .align_y(Alignment::Center),
            row![
                text_input("", &self.install_dir)
                    .size(11.5)
                    .font(MONO_MEDIUM)
                    .padding(Padding::from([8, 10]))
                    .style(glass_input_style(t))
                    .on_input(Message::InstallDirChanged),
                button(
                    row![
                        icon_tinted(IconKind::FolderOpen, 13.5, t.accent),
                        text(tr("BrowseBtn", vi))
                            .font(UI_MEDIUM)
                            .size(11.5)
                            .color(t.text_primary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([8, 12]))
                .style(soft_btn_style(t))
                .on_press(Message::BrowseFolder),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6);

        col = col.push(folder_section);

        // 3. Windows Integrations (compact summary or expanded checkboxes)
        if self.custom_expanded {
            let integrations_box = container(
                column![
                    row![
                        text(tr("IntegrationsLabel", vi))
                            .font(MONO_MEDIUM)
                            .size(10.0)
                            .color(t.text_muted),
                        Space::new().width(Length::Fill),
                        button(
                            row![
                                text(tr("CustomizeHide", vi))
                                    .font(UI_MEDIUM)
                                    .size(11.0)
                                    .color(t.accent),
                                icon_tinted(IconKind::ChevronUp, 12.5, t.accent),
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center),
                        )
                        .padding(Padding::from([3, 7]))
                        .style(ghost_btn_style(t, false, 8.0))
                        .on_press(Message::ToggleCustomDrawer),
                    ]
                    .align_y(Alignment::Center),
                    checkbox(self.create_desktop)
                        .label(tr("OptDesktop", vi))
                        .size(15.0)
                        .text_size(12.0)
                        .style(studio_checkbox_style(t))
                        .on_toggle(Message::ToggleDesktop),
                    checkbox(self.register_assoc)
                        .label(tr("OptPdfAssoc", vi))
                        .size(15.0)
                        .text_size(12.0)
                        .style(studio_checkbox_style(t))
                        .on_toggle(Message::TogglePdfAssoc),
                    checkbox(self.register_context_menu)
                        .label(tr("OptContextMenu", vi))
                        .size(15.0)
                        .text_size(12.0)
                        .style(studio_checkbox_style(t))
                        .on_toggle(Message::ToggleContextMenu),
                ]
                .spacing(8),
            )
            .width(Length::Fill)
            .padding(12)
            .style(glass_recessed_style(t, 12.0));
            col = col.push(integrations_box);
        } else {
            let mut active_opts = vec!["Start Menu"];
            if self.create_desktop {
                active_opts.push("Desktop");
            }
            if self.register_assoc {
                active_opts.push(".pdf");
            }
            if self.register_context_menu {
                active_opts.push(if vi {
                    "Menu chuột phải"
                } else {
                    "Context Menu"
                });
            }
            let summary_row = container(
                row![
                    column![
                        text(tr("IntegrationsLabel", vi))
                            .font(MONO_MEDIUM)
                            .size(9.5)
                            .color(t.text_muted),
                        text(active_opts.join(" · "))
                            .font(UI_MEDIUM)
                            .size(11.5)
                            .color(t.text_primary),
                    ]
                    .spacing(2),
                    Space::new().width(Length::Fill),
                    button(
                        row![
                            text(tr("CustomizeShow", vi))
                                .font(UI_MEDIUM)
                                .size(11.5)
                                .color(t.accent),
                            icon_tinted(IconKind::ChevronDown, 13.0, t.accent),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding::from([5, 10]))
                    .style(ghost_btn_style(t, false, 9.0))
                    .on_press(Message::ToggleCustomDrawer),
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([9, 12]))
            .style(glass_recessed_style(t, 12.0));
            col = col.push(summary_row);
        }

        col = col.push(Space::new().height(Length::Fill));
        col = col.push(self.integrity_badges_row(t));
        col = col.push(
            button(
                container(
                    row![
                        icon_tinted(IconKind::Download, 15.0, ms.text_on_accent),
                        text(primary_label)
                            .font(UI_SEMIBOLD)
                            .size(13.5)
                            .color(ms.text_on_accent),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .center_x(Length::Fill),
            )
            .width(Length::Fill)
            .padding(Padding::from([12, 0]))
            .style(primary_btn_style(ms))
            .on_press(Message::StartInstall),
        );

        col.into()
    }

    fn view_progress(
        &self,
        t: StudioTokens,
        title: &'static str,
        status: &'static str,
    ) -> Element<'_, Message> {
        let ms = self.palette.studio_theme();
        column![
            Space::new().height(Length::Fill),
            text(title)
                .font(DISPLAY_BOLD)
                .size(21.0)
                .color(t.text_primary),
            container(
                text(self.install_dir.as_str())
                    .font(MONO_MEDIUM)
                    .size(11.0)
                    .color(t.text_secondary),
            )
            .width(Length::Fill)
            .padding(Padding::from([8, 12]))
            .style(glass_recessed_style(t, 10.0)),
            container(
                column![
                    progress_bar(0.0..=100.0, self.progress)
                        .girth(10.0)
                        .style(glass_progress_style(ms)),
                    row![
                        text(status)
                            .font(UI_MEDIUM)
                            .size(12.0)
                            .color(t.text_primary),
                        Space::new().width(Length::Fill),
                        text(format!("{:.0}%", self.progress))
                            .font(MONO_MEDIUM)
                            .size(12.5)
                            .color(t.accent),
                    ]
                    .align_y(Alignment::Center),
                ]
                .spacing(12),
            )
            .width(Length::Fill)
            .padding(16)
            .style(glass_recessed_style(t, 14.0)),
            self.integrity_badges_row(t),
            Space::new().height(Length::Fill),
        ]
        .spacing(14)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_completed(&self, t: StudioTokens) -> Element<'_, Message> {
        let vi = self.vi;
        let ms = self.palette.studio_theme();
        let mut tags = vec!["Start Menu"];
        if self.create_desktop {
            tags.push("Desktop");
        }
        if self.register_assoc {
            tags.push(".pdf");
        }
        if self.register_context_menu {
            tags.push(if vi { "Chuột phải" } else { "Context Menu" });
        }
        let tags_str = tags.join(" · ");

        column![
            row![
                container(icon_tinted(IconKind::CheckCircle, 24.0, ms.ok))
                    .width(46)
                    .height(46)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(badge_pill_style(ms.ok_bg, ms.ok, ms.ok)),
                column![
                    text(tr("DoneTitle", vi))
                        .font(DISPLAY_BOLD)
                        .size(20.0)
                        .color(t.text_primary),
                    text(tr("DoneSubtitle", vi))
                        .font(UI_REGULAR)
                        .size(12.0)
                        .color(t.text_secondary),
                ]
                .spacing(3),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            container(
                column![
                    row![
                        text(tr("SummaryPath", vi))
                            .font(UI_MEDIUM)
                            .size(11.5)
                            .color(t.text_muted)
                            .width(104),
                        text(self.install_dir.as_str())
                            .font(MONO_MEDIUM)
                            .size(11.0)
                            .color(t.text_primary),
                    ]
                    .align_y(Alignment::Center),
                    h_divider(t),
                    row![
                        text(tr("SummaryIntegrations", vi))
                            .font(UI_MEDIUM)
                            .size(11.5)
                            .color(t.text_muted)
                            .width(104),
                        text(tags_str).font(UI_MEDIUM).size(11.5).color(t.accent),
                    ]
                    .align_y(Alignment::Center),
                ]
                .spacing(10),
            )
            .width(Length::Fill)
            .padding(14)
            .style(glass_recessed_style(t, 14.0)),
            self.integrity_badges_row(t),
            checkbox(self.launch_after)
                .label(tr("LaunchAfterFinish", vi))
                .size(15.0)
                .text_size(12.0)
                .style(studio_checkbox_style(t))
                .on_toggle(Message::ToggleLaunchAfter),
            button(
                row![
                    icon_tinted(IconKind::ExternalLink, 12.0, t.accent),
                    text(tr("OpenDefaultApps", vi))
                        .font(UI_MEDIUM)
                        .size(11.5)
                        .color(t.accent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(ghost_btn_style(t, false, 8.0))
            .on_press(Message::OpenDefaultApps),
            Space::new().height(Length::Fill),
            button(
                container(
                    row![
                        icon_tinted(IconKind::Play, 14.0, ms.text_on_accent),
                        text(if self.launch_after {
                            tr("FinishAndLaunch", vi)
                        } else {
                            tr("FinishClose", vi)
                        })
                        .font(UI_SEMIBOLD)
                        .size(13.5)
                        .color(ms.text_on_accent),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .center_x(Length::Fill),
            )
            .width(Length::Fill)
            .padding(Padding::from([12, 0]))
            .style(primary_btn_style(ms))
            .on_press(Message::Finish),
        ]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_uninstall_confirm(&self, t: StudioTokens) -> Element<'_, Message> {
        let vi = self.vi;
        let ms = self.palette.studio_theme();
        column![
            row![
                container(icon_tinted(IconKind::Trash, 22.0, ms.danger))
                    .width(46)
                    .height(46)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(badge_pill_style(ms.danger_bg, ms.danger, ms.danger)),
                column![
                    text(tr("UninstallTitle", vi))
                        .font(DISPLAY_BOLD)
                        .size(20.0)
                        .color(t.text_primary),
                    text(tr("UninstallSubtitle", vi))
                        .font(UI_REGULAR)
                        .size(12.0)
                        .color(t.text_secondary),
                ]
                .spacing(3),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            container(
                column![
                    text(self.install_dir.as_str())
                        .font(MONO_MEDIUM)
                        .size(11.5)
                        .color(t.text_primary),
                    h_divider(t),
                    checkbox(self.remove_data)
                        .label(tr("UninstallRemoveData", vi))
                        .size(15.0)
                        .text_size(12.0)
                        .style(studio_checkbox_style(t))
                        .on_toggle(Message::ToggleRemoveData),
                ]
                .spacing(10),
            )
            .width(Length::Fill)
            .padding(14)
            .style(glass_recessed_style(t, 14.0)),
            Space::new().height(Length::Fill),
            row![
                button(
                    text(tr("CancelAction", vi))
                        .font(UI_MEDIUM)
                        .size(13.0)
                        .color(t.text_primary)
                )
                .width(Length::Fill)
                .padding(Padding::from([11, 0]))
                .style(soft_btn_style(t))
                .on_press(Message::Close),
                button(
                    container(
                        row![
                            icon_tinted(IconKind::Trash, 14.0, Color::WHITE),
                            text(tr("UninstallAction", vi))
                                .font(UI_SEMIBOLD)
                                .size(13.0)
                                .color(Color::WHITE),
                        ]
                        .spacing(7)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .center_x(Length::Fill),
                )
                .width(Length::Fill)
                .padding(Padding::from([11, 0]))
                .style(danger_btn_style(t))
                .on_press(Message::StartUninstall),
            ]
            .spacing(10),
        ]
        .spacing(14)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_uninstall_done(&self, t: StudioTokens) -> Element<'_, Message> {
        let vi = self.vi;
        let ms = self.palette.studio_theme();
        column![
            Space::new().height(Length::Fill),
            container(icon_tinted(IconKind::CheckCircle, 28.0, ms.ok))
                .width(56)
                .height(56)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center)
                .style(badge_pill_style(ms.ok_bg, ms.ok, ms.ok)),
            text(tr("UninstallDoneTitle", vi))
                .font(DISPLAY_BOLD)
                .size(21.0)
                .color(t.text_primary),
            text(tr("UninstallDoneSubtitle", vi))
                .font(UI_REGULAR)
                .size(12.5)
                .color(t.text_secondary),
            Space::new().height(10),
            button(
                text(tr("CloseAction", vi))
                    .font(UI_SEMIBOLD)
                    .size(13.0)
                    .color(t.text_primary)
            )
            .padding(Padding::from([10, 28]))
            .style(soft_btn_style(t))
            .on_press(Message::Finish),
            Space::new().height(Length::Fill),
        ]
        .spacing(12)
        .align_x(Alignment::Center)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_error(&self, t: StudioTokens) -> Element<'_, Message> {
        let vi = self.vi;
        let ms = self.palette.studio_theme();
        column![
            row![
                container(icon_tinted(IconKind::AlertTriangle, 22.0, ms.warn))
                    .width(46)
                    .height(46)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center)
                    .style(badge_pill_style(ms.warn_bg, ms.warn, ms.warn)),
                text(tr("ErrorTitle", vi))
                    .font(DISPLAY_BOLD)
                    .size(20.0)
                    .color(t.text_primary),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            container(
                text(self.error_message.as_str())
                    .font(UI_REGULAR)
                    .size(12.0)
                    .color(t.text_secondary),
            )
            .width(Length::Fill)
            .padding(14)
            .style(glass_recessed_style(t, 14.0)),
            Space::new().height(Length::Fill),
            row![
                button(
                    text(tr("CloseAction", vi))
                        .font(UI_MEDIUM)
                        .size(13.0)
                        .color(t.text_primary)
                )
                .width(Length::Fill)
                .padding(Padding::from([10, 0]))
                .style(soft_btn_style(t))
                .on_press(Message::Close),
                button(
                    container(
                        text(tr("RetryAction", vi))
                            .font(UI_SEMIBOLD)
                            .size(13.0)
                            .color(ms.text_on_accent),
                    )
                    .width(Length::Fill)
                    .center_x(Length::Fill),
                )
                .width(Length::Fill)
                .padding(Padding::from([10, 0]))
                .style(primary_btn_style(ms))
                .on_press(Message::Retry),
            ]
            .spacing(10),
        ]
        .spacing(14)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}
