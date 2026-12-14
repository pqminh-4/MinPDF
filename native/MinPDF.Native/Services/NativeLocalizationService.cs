using System.Collections.Generic;

namespace MinPDF.Native.Services;

/// <summary>
/// Full live Vietnamese / English localization dictionary for MinPDF Native 2.0 Desktop App.
/// </summary>
public static class NativeLocalizationService
{
    private static readonly Dictionary<string, (string Vi, string En)> Table = new()
    {
        ["Save"] = ("Lưu", "Save"),
        ["OpenPdf"] = ("Mở tệp PDF", "Open PDF"),
        ["SamplePdf"] = ("Tạo PDF mẫu 3 trang", "3-Page Sample PDF"),
        ["MergePdf"] = ("Gộp nhiều PDF (Rust)", "Merge PDFs (Rust)"),
        ["DropHeadline"] = ("Kéo thả tệp PDF vào đây hoặc nhấp để mở", "Drop PDF files here or click to open"),
        ["DropSub"] = ("Render 120fps PDFium Native • Chú thích ISO 32000 • 100% cục bộ", "120fps Native PDFium • ISO 32000 Annots • 100% Offline"),
        ["StudioTasks"] = ("TÁC VỤ STUDIO NATIVE", "NATIVE STUDIO TASKS"),
        ["RecentFiles"] = ("TÀI LIỆU GẦN ĐÂY", "RECENT DOCUMENTS"),
        ["RecentEmpty"] = ("Tệp PDF bạn mở gần đây sẽ hiển thị tại đây để mở lại chỉ với 1 nhấp.", "Recently opened PDFs will appear here for 1-click access."),
        ["PagesSuffix"] = (" trang", " pages"),
        ["PagePrefix"] = ("Trang ", "Page "),

        ["PropsTab"] = ("Thuộc tính", "Properties"),
        ["SearchTab"] = ("Tìm kiếm", "Search"),
        ["SecurityTab"] = ("Bảo mật", "Security"),
        ["PageCount"] = ("SỐ TRANG", "PAGES"),
        ["FileSize"] = ("DUNG LƯỢNG", "SIZE"),
        ["PaperFilter"] = ("CHẾ ĐỘ MÀU GIẤY (GPU FILTER)", "PAPER THEME (GPU FILTER)"),
        ["PaperOriginal"] = ("Giấy sáng", "Original"),
        ["StartPresent"] = ("Bắt đầu Trình chiếu (F5)", "Start Presentation (F5)"),
        ["OpenStudioTools"] = ("Nén, Gộp, Tách, Xuất & Layout (Rust)", "Compress, Merge, Split, Export & Layout"),
        ["PrintDoc"] = ("In tài liệu (Ctrl+P)", "Print Document (Ctrl+P)"),

        ["StrokeHeader"] = ("MÀU SẮC & NÉT VẼ", "COLOR & STROKE"),
        ["FillColorLabel"] = ("Màu nền hình (Fill)", "Shape Fill Color"),
        ["ThicknessLabel"] = ("Độ dày nét", "Stroke Width"),
        ["OpacityLabel"] = ("Độ mờ (Opacity)", "Opacity"),
        ["DashedLabel"] = ("Nét đứt (Dashed)", "Dashed Stroke"),
        ["SelectedAnnotText"] = ("Nội dung ghi chú / con dấu", "Note / Stamp Text"),
        ["RepliesLabel"] = ("Phản hồi ghi chú (ISO /IRT)", "Note Replies (ISO /IRT)"),
        ["AddReplyBtn"] = ("Gửi phản hồi", "Add Reply"),
        ["DeleteSelected"] = ("Xóa đối tượng đang chọn (Del)", "Delete Selected (Del)"),

        ["TypographyHeader"] = ("KIỂU CHỮ UNICODE", "UNICODE TYPOGRAPHY"),
        ["FontSizeLabel"] = ("Cỡ chữ", "Font Size"),
        ["AlignLabel"] = ("Căn lề", "Alignment"),
        ["TextContentLabel"] = ("Nội dung hộp chữ đang chọn", "Selected Text Content"),

        ["SearchWatermark"] = ("Tìm kiếm trong PDF (Enter)...", "Search in PDF (Enter)..."),
        ["CaseSensitive"] = ("Phân biệt hoa/thường", "Match Case"),
        ["RegexMode"] = ("Biểu thức Regex", "Regex"),
        ["SearchBtn"] = ("Tìm", "Find"),
        ["SearchMatchesSuffix"] = (" kết quả (F3 kế tiếp)", " matches (F3 next)"),

        ["SecurityTitle"] = ("BẢO MẬT, REDACTION & CHỮ KÝ SỐ", "SECURITY, REDACTION & SIGNATURES"),
        ["EncryptHeader"] = ("MÃ HÓA MẬT KHẨU AES-256", "AES-256 PASSWORD PROTECTION"),
        ["EncryptBtn"] = ("Khóa PDF (AES-256)", "Encrypt PDF (AES-256)"),
        ["DecryptBtn"] = ("Gỡ mật khẩu", "Remove Password"),
        ["RedactHeader"] = ("CHE XÓA VĨNH VIỄN (TRUE REDACTION)", "TRUE REDACTION"),
        ["ScanPiiBtn"] = ("Quét tự động Email / SĐT / CCCD", "Auto-Scan Email / Phone / ID"),
        ["ApplyRedactBtn"] = ("Áp dụng che xóa vĩnh viễn", "Burn & Purge Redactions"),
        ["SigHeader"] = ("CHỮ KÝ SỐ (INCREMENTAL UPDATE)", "DIGITAL SIGNATURES (INCREMENTAL)"),
        ["SignQuickBtn"] = ("Ký số PKCS#12 (Tự tạo / .p12)", "Sign PDF (Self-Signed / .p12)"),
        ["VerifySigBtn"] = ("Xác thực chữ ký", "Verify Signatures"),

        ["InsertBlankPage"] = ("Chèn trang trắng A4", "Insert Blank A4 Page"),
        ["AddBookmark"] = ("+ Gắn dấu trang hiện tại (Alt+D)", "+ Bookmark Current Page (Alt+D)"),
        ["Highlight"] = ("Highlight", "Highlight"),
        ["Underline"] = ("Gạch chân", "Underline"),
        ["Strike"] = ("Gạch ngang", "Strike"),
        ["Copy"] = ("Sao chép", "Copy"),
        ["Redact"] = ("Che xóa", "Redact"),

        ["ToolsModalTitle"] = ("Studio Xử Lý PDF Native (Rust minpdf-core)", "Native PDF Studio Tools (Rust minpdf-core)"),
        ["ToolsModalSub"] = ("Nén Rayon, Gộp/Tách, Xuất Ảnh/MD/HTML, Watermark, Header/Footer & Metadata", "Rayon Compress, Merge/Split, Export Image/MD/HTML, Watermark & Metadata"),
        ["ShortcutsTitle"] = ("Bảng Phím Tắt MinPDF Studio Native", "MinPDF Studio Native Shortcuts"),
        ["PasswordTitle"] = ("Mở Khóa Tài Liệu Được Bảo Vệ", "Unlock Password-Protected PDF"),
        ["PasswordPrompt"] = ("Nhập mật khẩu để giải mã và mở tệp PDF này:", "Enter password to decrypt and open this PDF:"),
        ["UnlockBtn"] = ("Mở khóa", "Unlock"),
        ["CancelBtn"] = ("Hủy", "Cancel"),

        ["UnsavedPromptTitle"] = ("Chưa lưu thay đổi", "Unsaved Changes"),
        ["UnsavedTabPrompt"] = ("Tài liệu \"{0}\" có thay đổi chưa lưu. Bạn muốn lưu trước khi đóng?", "\"{0}\" has unsaved changes. Save before closing?"),
        ["UnsavedAppPrompt"] = ("Có {0} tài liệu chưa lưu thay đổi. Bạn có chắc muốn thoát mà không lưu?", "{0} document(s) have unsaved changes. Exit without saving?"),
        ["SaveAndClose"] = ("Lưu & Đóng", "Save & Close"),
        ["DiscardChanges"] = ("Bỏ qua thay đổi", "Discard Changes"),

        ["SettingsTitle"] = ("Cài Đặt & Cập Nhật MinPDF Studio", "MinPDF Studio Settings & Updates"),
        ["SettingsSub"] = ("Cấu hình lưu cục bộ • Kiểm tra cập nhật xác thực SHA-256", "Locally persisted preferences • SHA-256 verified updates"),
        ["SettingsTabGeneral"] = ("Chung & Giao diện", "General"),
        ["SettingsTabSystem"] = ("Hệ thống & Offline", "System & Privacy"),
        ["SettingsTabUpdates"] = ("Cập nhật & Phiên bản", "Updates & About"),
        ["SettingsThemeLabel"] = ("Giao diện ứng dụng", "Application Theme"),
        ["SettingsLangLabel"] = ("Ngôn ngữ hiển thị", "Display Language"),
        ["SettingsDefaultPaper"] = ("Chế độ màu giấy mặc định", "Default Paper Theme"),
        ["SettingsDefaultLayout"] = ("Bố cục trang mặc định", "Default Page Layout"),
        ["SettingsDefaultZoom"] = ("Tỷ lệ thu phóng mặc định", "Default Zoom Level"),
        ["SettingsDefaultAuthor"] = ("Tên tác giả chú thích & ký số", "Default Annotation / Signer Author"),
        ["SettingsClearRecent"] = ("Xóa danh sách tệp mở gần đây", "Clear Recent Files History"),
        ["SettingsResetDefaults"] = ("Khôi phục mặc định", "Reset Defaults"),
        ["SettingsOfflineTitle"] = ("CAM KẾT 100% OFFLINE & QUYỀN RIÊNG TƯ", "100% OFFLINE & PRIVACY CONTROLS"),
        ["SettingsAutoCheckLabel"] = ("Tự động kiểm tra bản cập nhật khi mở ứng dụng", "Automatically check for updates on startup"),
        ["SettingsAutoCheckHint"] = ("Mặc định TẮT để đảm bảo ứng dụng không tạo bất kỳ kết nối mạng nào khi chưa có thao tác từ bạn.", "Disabled by default to guarantee zero background network connections until you opt in."),
        ["SettingsDataDirLabel"] = ("Thư mục lưu cấu hình cục bộ", "Local Settings Directory"),
        ["SettingsOpenFolder"] = ("Mở thư mục", "Open Folder"),
        ["UpdatesCheckNow"] = ("Kiểm tra cập nhật ngay", "Check for Updates Now"),
        ["UpdatesDownloadInstall"] = ("Tải & Cập nhật (SHA-256)", "Download & Update (SHA-256)"),
        ["UpdatesSkipVersion"] = ("Bỏ qua bản này", "Skip Version"),
        ["UpdatesOpenGitHub"] = ("Mở GitHub Releases", "Open GitHub Releases"),
        ["UpdatesCurrentLabel"] = ("PHIÊN BẢN HIỆN TẠI", "CURRENT VERSION"),
        ["UpdatesStatusIdle"] = ("Nhấn 'Kiểm tra cập nhật ngay' để kiểm tra bản phát hành mới nhất từ GitHub Releases.", "Click 'Check for Updates Now' to check GitHub Releases for newer versions.")
    };

    public static string Get(string key, bool isVietnamese) =>
        Table.TryGetValue(key, out var pair) ? (isVietnamese ? pair.Vi : pair.En) : key;

    public static string Format(string key, bool isVietnamese, params object[] args) =>
        string.Format(Get(key, isVietnamese), args);
}
