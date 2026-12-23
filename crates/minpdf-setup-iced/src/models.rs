use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InstallScope {
    #[default]
    CurrentUser,
    AllUsers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SetupScreen {
    #[default]
    Express,
    Installing,
    Completed,
    UninstallConfirm,
    Uninstalling,
    UninstallCompleted,
    Error,
}

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub payload_dir: PathBuf,
    pub install_dir: PathBuf,
    pub scope: InstallScope,
    pub create_desktop_shortcut: bool,
    pub create_start_menu_shortcut: bool,
    pub register_pdf_association: bool,
    pub register_context_menu: bool,
    pub register_apps_and_features: bool,
    pub vi: bool,
}

#[derive(Debug, Clone)]
pub struct ExistingInstall {
    pub version: String,
    pub location: PathBuf,
    pub scope: InstallScope,
}

#[derive(Debug, Clone, Default)]
pub struct SetupCliArgs {
    pub payload_dir: Option<PathBuf>,
    pub source_exe: Option<PathBuf>,
    pub payload_sha256: Option<String>,
    pub install_dir: Option<PathBuf>,
    pub scope: Option<InstallScope>,
    pub silent: bool,
    pub relaunch: bool,
    pub elevated: bool,
    pub uninstall: bool,
    pub uninstall_from_temp: bool,
    pub remove_data: bool,
    pub no_shortcuts: bool,
    pub no_assoc: bool,
    pub create_desktop: Option<bool>,
    pub register_assoc: Option<bool>,
    pub register_context_menu: Option<bool>,
    pub lang_vi: Option<bool>,
    pub capture_preview_dir: Option<PathBuf>,
}

impl SetupCliArgs {
    pub fn parse(args: &[String]) -> Self {
        let mut out = Self::default();
        let mut i = 0;
        while i < args.len() {
            let low = args[i].trim().to_ascii_lowercase();
            let mut next_val = || -> Option<String> {
                if i + 1 < args.len() {
                    i += 1;
                    Some(args[i].clone())
                } else {
                    None
                }
            };
            match low.as_str() {
                "--payload-dir" => out.payload_dir = next_val().map(PathBuf::from),
                "--source-exe" => out.source_exe = next_val().map(PathBuf::from),
                "--payload-sha256" => out.payload_sha256 = next_val(),
                "--install-dir" | "--dir" | "/d" => out.install_dir = next_val().map(PathBuf::from),
                "--scope" => {
                    if let Some(s) = next_val() {
                        match s.trim().to_ascii_lowercase().as_str() {
                            "machine" | "allusers" | "all" => {
                                out.scope = Some(InstallScope::AllUsers)
                            }
                            _ => out.scope = Some(InstallScope::CurrentUser),
                        }
                    }
                }
                "--silent" | "/silent" | "/s" | "-s" => out.silent = true,
                "--relaunch" => out.relaunch = true,
                "--elevated" => out.elevated = true,
                "--uninstall" | "/uninstall" => out.uninstall = true,
                "--uninstall-from-temp" => {
                    out.uninstall = true;
                    out.uninstall_from_temp = true;
                }
                "--remove-data" => out.remove_data = true,
                "--no-shortcuts" => out.no_shortcuts = true,
                "--no-assoc" => out.no_assoc = true,
                "--desktop" => out.create_desktop = next_val().map(|v| parse_bool(&v, true)),
                "--assoc" => out.register_assoc = next_val().map(|v| parse_bool(&v, true)),
                "--context-menu" => {
                    out.register_context_menu = next_val().map(|v| parse_bool(&v, true))
                }
                "--lang" => {
                    if let Some(v) = next_val() {
                        match v.trim().to_ascii_lowercase().as_str() {
                            "en" | "en-us" => out.lang_vi = Some(false),
                            "vi" | "vi-vn" => out.lang_vi = Some(true),
                            _ => {}
                        }
                    }
                }
                "--capture-preview" => out.capture_preview_dir = next_val().map(PathBuf::from),
                _ => {}
            }
            i += 1;
        }
        out
    }
}

fn parse_bool(s: &str, fallback: bool) -> bool {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => fallback,
    }
}

pub fn tr(key: &str, vi: bool) -> &'static str {
    match (key, vi) {
        ("VersionBadge", _) => concat!("v", env!("CARGO_PKG_VERSION"), " · Sapphire Ink"),
        ("HeroTagline", true) => "Đọc & biên tập PDF 100% Rust Iced + PDFium — Smart Dark Page, trình chiếu F5 & True Redaction.",
        ("HeroTagline", false) => "100% Pure Rust Iced + PDFium PDF Studio — Smart Dark Page, F5 Laser & True Redaction.",
        ("InstallHeading", true) => "Cài đặt MinPDF Studio",
        ("InstallHeading", false) => "Install MinPDF Studio",
        ("UpgradeHeading", true) => "Cập nhật MinPDF Studio",
        ("UpgradeHeading", false) => "Update MinPDF Studio",
        ("SubtitleExpress", true) => "Trình đọc & chỉnh sửa PDF thuần Rust 120fps, bảo mật 100% ngoại tuyến",
        ("SubtitleExpress", false) => "120fps Pure Rust PDF Reader & Pro Editor, 100% private offline",
        ("InstallNow", true) => "Cài đặt ngay",
        ("InstallNow", false) => "Install Now",
        ("UpgradeNow", true) => concat!("Cập nhật lên v", env!("CARGO_PKG_VERSION")),
        ("UpgradeNow", false) => concat!("Update to v", env!("CARGO_PKG_VERSION")),
        ("CustomizeShow", true) => "Tùy chỉnh tích hợp",
        ("CustomizeShow", false) => "Customize Options",
        ("CustomizeHide", true) => "Thu gọn tùy chỉnh",
        ("CustomizeHide", false) => "Hide Options",
        ("ScopeLabel", true) => "PHẠM VI CÀI ĐẶT",
        ("ScopeLabel", false) => "INSTALLATION SCOPE",
        ("ScopeUser", true) => "Chỉ tôi (Không cần UAC)",
        ("ScopeUser", false) => "Per-User (No UAC)",
        ("ScopeMachine", true) => "Mọi người dùng (Program Files)",
        ("ScopeMachine", false) => "All Users (Program Files)",
        ("FolderLabel", true) => "THƯ MỤC CÀI ĐẶT",
        ("FolderLabel", false) => "INSTALL FOLDER",
        ("BrowseBtn", true) => "Chọn...",
        ("BrowseBtn", false) => "Browse...",
        ("IntegrationsLabel", true) => "TÍCH HỢP WINDOWS",
        ("IntegrationsLabel", false) => "WINDOWS INTEGRATION",
        ("OptDesktop", true) => "Tạo lối tắt trên màn hình nền Desktop",
        ("OptDesktop", false) => "Create Desktop shortcut",
        ("OptPdfAssoc", true) => "Đăng ký mở tệp .pdf (Open with MinPDF)",
        ("OptPdfAssoc", false) => "Register .pdf file association (Open with MinPDF)",
        ("OptContextMenu", true) => "Thêm \"Mở bằng MinPDF\" vào menu chuột phải Explorer",
        ("OptContextMenu", false) => "Add \"Open with MinPDF\" to Explorer context menu",
        ("InstallingTitle", true) => concat!("Đang cài đặt MinPDF Studio ", env!("CARGO_PKG_VERSION")),
        ("InstallingTitle", false) => concat!("Installing MinPDF Studio ", env!("CARGO_PKG_VERSION")),
        ("StepInstall", true) => "Đang sao chép động cơ PDFium C++, wgpu & đăng ký tích hợp Windows...",
        ("StepInstall", false) => "Installing PDFium C++, wgpu engines & registering Windows integrations...",
        ("DoneTitle", true) => "Cài đặt hoàn tất!",
        ("DoneTitle", false) => "Installation Complete!",
        ("DoneSubtitle", true) => concat!("MinPDF Studio ", env!("CARGO_PKG_VERSION"), " thuần Rust đã sẵn sàng hoạt động trên máy của bạn."),
        ("DoneSubtitle", false) => concat!("MinPDF Studio ", env!("CARGO_PKG_VERSION"), " Pure Rust is ready to use on your PC."),
        ("SummaryPath", true) => "Vị trí cài đặt",
        ("SummaryPath", false) => "Installed to",
        ("SummaryIntegrations", true) => "Đã tích hợp",
        ("SummaryIntegrations", false) => "Integrated",
        ("LaunchAfterFinish", true) => "Khởi chạy MinPDF Studio ngay sau khi đóng",
        ("LaunchAfterFinish", false) => "Launch MinPDF Studio when closing",
        ("OpenDefaultApps", true) => "Đặt làm ứng dụng PDF mặc định (Windows Settings)",
        ("OpenDefaultApps", false) => "Set as default PDF app (Windows Settings)",
        ("FinishAndLaunch", true) => "Hoàn tất & Mở MinPDF",
        ("FinishAndLaunch", false) => "Finish & Launch",
        ("FinishClose", true) => "Hoàn tất",
        ("FinishClose", false) => "Finish",
        ("UninstallTitle", true) => "Gỡ cài đặt MinPDF Studio",
        ("UninstallTitle", false) => "Uninstall MinPDF Studio",
        ("UninstallSubtitle", true) => "Thao tác này sẽ gỡ ứng dụng, lối tắt và các mục đăng ký .pdf khỏi Windows.",
        ("UninstallSubtitle", false) => "This removes the app, shortcuts, and .pdf registrations from Windows.",
        ("UninstallRemoveData", true) => "Xóa luôn cài đặt cá nhân & tài liệu gần đây (%APPDATA%\\MinPDF)",
        ("UninstallRemoveData", false) => "Also remove personal settings & recent files (%APPDATA%\\MinPDF)",
        ("UninstallAction", true) => "Gỡ cài đặt",
        ("UninstallAction", false) => "Uninstall",
        ("CancelAction", true) => "Hủy",
        ("CancelAction", false) => "Cancel",
        ("UninstallingTitle", true) => "Đang gỡ cài đặt MinPDF Studio...",
        ("UninstallingTitle", false) => "Uninstalling MinPDF Studio...",
        ("UninstallDoneTitle", true) => "Đã gỡ cài đặt hoàn tất",
        ("UninstallDoneTitle", false) => "Uninstalled Successfully",
        ("UninstallDoneSubtitle", true) => "MinPDF Studio đã được gỡ sạch hoàn toàn khỏi máy của bạn.",
        ("UninstallDoneSubtitle", false) => "MinPDF Studio has been cleanly removed from your PC.",
        ("ErrorTitle", true) => "Không thể hoàn tất thao tác",
        ("ErrorTitle", false) => "Operation Failed",
        ("RetryAction", true) => "Thử lại",
        ("RetryAction", false) => "Retry",
        ("CloseAction", true) => "Đóng",
        ("CloseAction", false) => "Close",
        _ => "",
    }
}
