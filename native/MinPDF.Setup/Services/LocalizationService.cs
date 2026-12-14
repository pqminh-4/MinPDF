using System.Collections.Generic;

namespace MinPDF.Setup.Services;

/// <summary>
/// Full live Vietnamese / English localization dictionary for MinPDF Native 2.0 Setup &amp; Uninstaller.
/// Zero WebView2 technical jargon — crisp, human-centered copy.
/// </summary>
public static class LocalizationService
{
    private static readonly Dictionary<string, (string Vi, string En)> Table = new()
    {
        ["AppTitle"] = ("MinPDF Studio", "MinPDF Studio"),
        ["VersionBadge"] = ("v2.1.1  •  Windows x64 Native", "v2.1.1  •  Windows x64 Native"),
        ["SubtitleExpress"] = ("Trình đọc & chỉnh sửa PDF tốc độ 120fps, bảo mật 100% ngoại tuyến", "120fps Native PDF Reader & Pro Editor, 100% private offline"),
        ["ChipPdfium"] = ("PDFium 120fps", "PDFium 120fps"),
        ["ChipRust"] = ("Rust Core", "Rust Core"),
        ["ChipOffline"] = ("100% Cục bộ", "100% Offline"),

        ["InstallNow"] = ("Cài đặt ngay", "Install Now"),
        ["UpgradeNow"] = ("Cập nhật lên v2.1.1", "Update to v2.1.1"),
        ["UpgradeBanner"] = ("Đã phát hiện MinPDF v{0} — Sẵn sàng nâng cấp mượt, giữ nguyên cài đặt", "Detected MinPDF v{0} — Ready for seamless upgrade, keeping settings"),
        ["CustomizeShow"] = ("Tùy chỉnh cài đặt", "Customize Install"),
        ["CustomizeHide"] = ("Thu gọn tùy chỉnh", "Hide Options"),

        ["ScopeLabel"] = ("PHẠM VI CÀI ĐẶT", "INSTALL SCOPE"),
        ["ScopeUser"] = ("Chỉ tôi (Không cần Admin)", "Just me (No Admin)"),
        ["ScopeMachine"] = ("Mọi người dùng (Admin UAC)", "All users (Admin UAC)"),
        ["FolderLabel"] = ("THƯ MỤC CÀI ĐẶT", "INSTALL FOLDER"),
        ["BrowseBtn"] = ("Chọn...", "Browse..."),
        ["DiskSpaceFmt"] = ("Cần ~{0} MB  •  Còn trống {1}", "Requires ~{0} MB  •  {1} free"),
        ["DiskSpaceLow"] = ("Cần ~{0} MB  •  Ổ đĩa sắp đầy ({1})", "Requires ~{0} MB  •  Low disk space ({1})"),

        ["IntegrationsLabel"] = ("TÍCH HỢP WINDOWS", "WINDOWS INTEGRATION"),
        ["OptDesktop"] = ("Tạo lối tắt trên màn hình nền Desktop", "Create Desktop shortcut"),
        ["OptPdfAssoc"] = ("Đăng ký mở tệp .pdf (Open with MinPDF)", "Register .pdf file association (Open with MinPDF)"),
        ["OptContextMenu"] = ("Thêm \"Mở bằng MinPDF\" vào menu chuột phải Explorer", "Add \"Open with MinPDF\" to Explorer context menu"),

        ["InstallingTitle"] = ("Đang cài đặt MinPDF Studio", "Installing MinPDF Studio"),
        ["UpgradingTitle"] = ("Đang cập nhật MinPDF Studio", "Updating MinPDF Studio"),
        ["StepCheck"] = ("Đang kiểm tra môi trường & đóng tiến trình MinPDF đang chạy...", "Checking environment & closing running MinPDF instances..."),
        ["StepPrepare"] = ("Đang chuẩn bị thư mục cài đặt & kiểm tra quyền ghi...", "Preparing destination directory & verifying permissions..."),
        ["StepCopy"] = ("Đang sao chép động cơ PDFium C++, Skia GPU & Rust Core...", "Installing PDFium C++, Skia GPU & Rust Core engines..."),
        ["StepIntegrate"] = ("Đang đăng ký định dạng .pdf, menu chuột phải & lối tắt Windows...", "Registering .pdf file association, context menu & shortcuts..."),
        ["StepVerify"] = ("Đang xác thực toàn vẹn tệp cài đặt...", "Verifying installed files..."),

        ["DoneTitle"] = ("Cài đặt hoàn tất!", "Installation Complete!"),
        ["DoneSubtitle"] = ("MinPDF Studio 2.1.1 đã sẵn sàng hoạt động trên máy của bạn.", "MinPDF Studio 2.1.1 is ready to use on your PC."),
        ["DoneUpgradeSubtitle"] = ("Đã cập nhật mượt mà lên MinPDF Studio 2.1.1, giữ nguyên toàn bộ cài đặt cũ.", "Successfully updated to MinPDF Studio 2.1.1 while keeping all your preferences."),
        ["SummaryPath"] = ("Vị trí cài đặt", "Installed to"),
        ["SummaryIntegrations"] = ("Đã tích hợp", "Integrated"),
        ["LaunchAfterFinish"] = ("Khởi chạy MinPDF Studio ngay sau khi đóng", "Launch MinPDF Studio when closing"),
        ["OpenDefaultApps"] = ("Đặt làm ứng dụng PDF mặc định (Windows Settings)", "Set as default PDF app (Windows Settings)"),
        ["FinishAndLaunch"] = ("Hoàn tất & Mở MinPDF", "Finish & Launch"),
        ["FinishClose"] = ("Hoàn tất", "Finish"),

        ["UninstallTitle"] = ("Gỡ cài đặt MinPDF Studio", "Uninstall MinPDF Studio"),
        ["UninstallSubtitle"] = ("Thao tác này sẽ gỡ ứng dụng, lối tắt và các mục đăng ký .pdf khỏi Windows.", "This will remove the application, shortcuts, and .pdf registrations from Windows."),
        ["UninstallKeepLocation"] = ("Thư mục sẽ gỡ bỏ", "Directory to remove"),
        ["UninstallRemoveData"] = ("Xóa luôn cài đặt cá nhân & danh sách tài liệu gần đây (%LOCALAPPDATA%\\MinPDF)", "Also delete personal settings & recent files list (%LOCALAPPDATA%\\MinPDF)"),
        ["UninstallAction"] = ("Gỡ cài đặt", "Uninstall"),
        ["CancelAction"] = ("Hủy", "Cancel"),
        ["UninstallingTitle"] = ("Đang gỡ cài đặt MinPDF Studio", "Uninstalling MinPDF Studio"),
        ["StepUninstallClose"] = ("Đang đóng MinPDF đang chạy...", "Closing running MinPDF processes..."),
        ["StepUninstallReg"] = ("Đang gỡ lối tắt & khóa đăng ký Windows...", "Removing shortcuts & Windows registry entries..."),
        ["StepUninstallFiles"] = ("Đang xóa tệp ứng dụng sạch sẽ...", "Cleaning up application files..."),
        ["UninstallDoneTitle"] = ("Đã gỡ cài đặt hoàn tất", "Uninstalled Successfully"),
        ["UninstallDoneSubtitle"] = ("MinPDF Studio đã được gỡ sạch khỏi máy tính của bạn.", "MinPDF Studio has been cleanly removed from your PC."),

        ["ErrorTitle"] = ("Không thể hoàn tất thao tác", "Operation Could Not Complete"),
        ["RetryAction"] = ("Thử lại", "Retry"),
        ["CloseAction"] = ("Đóng", "Close"),
        ["UacCancelled"] = ("Bạn đã hủy yêu cầu cấp quyền quản trị (UAC). Bạn có thể chuyển sang chế độ \"Chỉ tôi\" để cài không cần quyền Admin.", "Administrator permission (UAC) was cancelled. You can switch to \"Just me\" mode to install without Admin privileges."),

        ["TagStartMenu"] = ("Start Menu", "Start Menu"),
        ["TagDesktop"] = ("Desktop", "Desktop"),
        ["TagPdfAssoc"] = (".pdf", ".pdf"),
        ["TagContextMenu"] = ("Chuột phải", "Context Menu"),
        ["TipTheme"] = ("Đổi giao diện Sáng / Tối", "Toggle Light / Dark theme"),
        ["TipLang"] = ("Đổi ngôn ngữ Tiếng Việt / English", "Switch Vietnamese / English"),
        ["TipMinimize"] = ("Thu nhỏ", "Minimize"),
        ["TipClose"] = ("Đóng", "Close"),
    };

    public static IEnumerable<string> AllKeys => Table.Keys;

    public static string Get(string key, bool isVietnamese)
    {
        if (Table.TryGetValue(key, out var pair))
            return isVietnamese ? pair.Vi : pair.En;
        return key;
    }

    public static string Format(string key, bool isVietnamese, params object[] args)
    {
        string template = Get(key, isVietnamese);
        return string.Format(template, args);
    }
}
