using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Styling;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using MinPDF.Native.Models;
using MinPDF.Native.Services;

namespace MinPDF.Native.ViewModels;

public record ShortcutRowItem(string Category, string ActionLabel, string KeysBadge);

public partial class WorkspaceViewModel : ObservableObject
{
    private static readonly string RecentStoragePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "MinPDF",
        "recent_native_v2.json");

    public ObservableCollection<DocumentTabViewModel> Tabs { get; } = new();
    public ObservableCollection<RecentDocumentEntry> RecentFiles { get; } = new();
    public ObservableCollection<ShortcutRowItem> FilteredShortcuts { get; } = new();

    [ObservableProperty] private DocumentTabViewModel? _activeTab;
    [ObservableProperty] private WorkspaceMode _mode = WorkspaceMode.View;
    [ObservableProperty] private ActiveTool _activeTool = ActiveTool.Select;
    [ObservableProperty] private PaperTheme _paperTheme = PaperTheme.Original;
    [ObservableProperty] private ViewLayoutMode _viewLayout = ViewLayoutMode.Continuous;
    [ObservableProperty] private bool _isDarkTheme = true;
    [ObservableProperty] private bool _isVietnamese = true;

    [ObservableProperty] private bool _leftDockOpen = true;
    [ObservableProperty] private LeftDockTab _leftDockTab = LeftDockTab.Thumbnails;
    [ObservableProperty] private bool _rightDockOpen = true;
    [ObservableProperty] private RightDockTab _rightDockTab = RightDockTab.Properties;

    // Active Tool Style Settings
    [ObservableProperty] private string _strokeColor = "#60A5FA";
    [ObservableProperty] private double _strokeWidth = 2.5;
    [ObservableProperty] private double _toolOpacity = 0.85;
    [ObservableProperty] private bool _toolDashed;
    [ObservableProperty] private string _textFontFamily = "Be Vietnam Pro";
    [ObservableProperty] private double _textFontSize = 14;
    [ObservableProperty] private bool _textBold;
    [ObservableProperty] private bool _textItalic;
    [ObservableProperty] private bool _textUnderline;
    [ObservableProperty] private string _textAlign = "left";
    [ObservableProperty] private string _textColor = "#111827";

    // Search State
    [ObservableProperty] private string _searchQuery = string.Empty;
    [ObservableProperty] private bool _searchCaseSensitive;
    [ObservableProperty] private int _activeSearchMatchIndex;

    // Overlays / Modals
    [ObservableProperty] private bool _commandPaletteOpen;
    [ObservableProperty] private string _commandQuery = string.Empty;
    [ObservableProperty] private bool _shortcutsModalOpen;
    [ObservableProperty] private string _shortcutFilter = string.Empty;
    [ObservableProperty] private bool _toolsModalOpen;
    [ObservableProperty] private string _activeToolModalTab = "compress"; // compress | metadata | merge
    [ObservableProperty] private PdfMetadataDto _editingMetadata = new();

    // Toast notification
    [ObservableProperty] private string _toastMessage = string.Empty;
    [ObservableProperty] private bool _toastVisible;
    private int _toastNonce;

    public bool HasActiveDocument => ActiveTab != null;
    public bool ShowWelcomeHub => ActiveTab == null;
    public string LanguageBadge => IsVietnamese ? "VI" : "EN";
    public string CoreVersionBadge { get; }

    // Strictly Contextual Inspector visibility flags
    public bool ShowReadOverview =>
        ActiveTab != null &&
        RightDockTab == RightDockTab.Properties &&
        string.IsNullOrEmpty(ActiveTab.SelectedItemId) &&
        ActiveTool is ActiveTool.Select or ActiveTool.Hand;

    public bool ShowStrokeInspector =>
        ActiveTab != null &&
        RightDockTab == RightDockTab.Properties &&
        (ActiveTool is ActiveTool.Highlight or ActiveTool.Underline or ActiveTool.Strikethrough
            or ActiveTool.Ink or ActiveTool.Rect or ActiveTool.Ellipse or ActiveTool.Arrow
            or ActiveTool.Line or ActiveTool.Note or ActiveTool.Stamp
            || ActiveTab.Annotations.Any(a => a.Id == ActiveTab.SelectedItemId));

    public bool ShowTypographyInspector =>
        ActiveTab != null &&
        RightDockTab == RightDockTab.Properties &&
        (ActiveTool == ActiveTool.AddText || ActiveTab.TextEdits.Any(t => t.Id == ActiveTab.SelectedItemId));

    public string ActiveToolDisplayName => ActiveTool switch
    {
        ActiveTool.Select => IsVietnamese ? "Chọn chữ" : "Select",
        ActiveTool.Hand => IsVietnamese ? "Kéo trang" : "Hand Pan",
        ActiveTool.Highlight => IsVietnamese ? "Đánh dấu sáng" : "Highlight",
        ActiveTool.Underline => IsVietnamese ? "Gạch chân" : "Underline",
        ActiveTool.Strikethrough => IsVietnamese ? "Gạch ngang" : "Strikethrough",
        ActiveTool.Ink => IsVietnamese ? "Bút vẽ tay" : "Ink Pen",
        ActiveTool.Eraser => IsVietnamese ? "Cục tẩy" : "Eraser",
        ActiveTool.Rect => IsVietnamese ? "Hình chữ nhật" : "Rectangle",
        ActiveTool.Ellipse => IsVietnamese ? "Hình tròn" : "Ellipse",
        ActiveTool.Arrow => IsVietnamese ? "Mũi tên" : "Arrow",
        ActiveTool.Line => IsVietnamese ? "Đường thẳng" : "Line",
        ActiveTool.Note => IsVietnamese ? "Ghi chú dán" : "Sticky Note",
        ActiveTool.Stamp => IsVietnamese ? "Con dấu" : "Stamp",
        ActiveTool.AddText => IsVietnamese ? "Thêm văn bản" : "Add Text",
        ActiveTool.Crop => IsVietnamese ? "Cắt lề trang" : "Crop Page",
        _ => ActiveTool.ToString()
    };

    public string PaperThemeLabel => PaperTheme switch
    {
        PaperTheme.Obsidian => "Obsidian",
        PaperTheme.Sepia => "Sepia",
        PaperTheme.Slate => "Slate",
        _ => IsVietnamese ? "Giấy sáng" : "Original"
    };

    public event Action<int>? JumpToPageRequested;
    public event Action<string>? FitZoomRequested;
    public event Action? PagesRefreshRequested;
    public event Action? PresentationRequested;

    public WorkspaceViewModel()
    {
        string ver = "2.0.0";
        try { ver = RustPdfBridge.GetCoreVersion(); } catch { }
        CoreVersionBadge = $"Native Skia • Rust Core v{ver}";
        LoadRecentFiles();
        RefreshShortcutList();
    }

    partial void OnActiveTabChanged(DocumentTabViewModel? value)
    {
        OnPropertyChanged(nameof(HasActiveDocument));
        OnPropertyChanged(nameof(ShowWelcomeHub));
        NotifyInspectorVisibility();
        if (value != null)
        {
            try { EditingMetadata = RustPdfBridge.ReadMetadata(value.RawBytes); } catch { }
        }
        PagesRefreshRequested?.Invoke();
    }

    partial void OnActiveToolChanged(ActiveTool value)
    {
        OnPropertyChanged(nameof(ActiveToolDisplayName));
        NotifyInspectorVisibility();
    }

    partial void OnRightDockTabChanged(RightDockTab value) => NotifyInspectorVisibility();
    partial void OnPaperThemeChanged(PaperTheme value)
    {
        OnPropertyChanged(nameof(PaperThemeLabel));
        PagesRefreshRequested?.Invoke();
    }

    partial void OnIsVietnameseChanged(bool value)
    {
        OnPropertyChanged(nameof(LanguageBadge));
        OnPropertyChanged(nameof(ActiveToolDisplayName));
        OnPropertyChanged(nameof(PaperThemeLabel));
        RefreshShortcutList();
    }

    partial void OnShortcutFilterChanged(string value) => RefreshShortcutList();

    public void NotifyInspectorVisibility()
    {
        OnPropertyChanged(nameof(ShowReadOverview));
        OnPropertyChanged(nameof(ShowStrokeInspector));
        OnPropertyChanged(nameof(ShowTypographyInspector));
    }

    public async void ShowToast(string message)
    {
        int nonce = ++_toastNonce;
        ToastMessage = message;
        ToastVisible = true;
        await Task.Delay(2600);
        if (nonce == _toastNonce) ToastVisible = false;
    }

    [RelayCommand]
    public void ToggleAppTheme()
    {
        IsDarkTheme = !IsDarkTheme;
        if (Application.Current != null)
        {
            Application.Current.RequestedThemeVariant = IsDarkTheme ? ThemeVariant.Dark : ThemeVariant.Light;
        }
        ShowToast(IsDarkTheme
            ? (IsVietnamese ? "Giao diện: Smoked Liquid Glass (Tối)" : "Theme: Smoked Liquid Glass (Dark)")
            : (IsVietnamese ? "Giao diện: Silver Spatial Glass (Sáng)" : "Theme: Silver Spatial Glass (Light)"));
    }

    [RelayCommand]
    public void ToggleLanguage() => IsVietnamese = !IsVietnamese;

    [RelayCommand]
    public void SetPaperThemeMode(string themeName)
    {
        PaperTheme = themeName switch
        {
            "Obsidian" => PaperTheme.Obsidian,
            "Sepia" => PaperTheme.Sepia,
            "Slate" => PaperTheme.Slate,
            _ => PaperTheme.Original
        };
    }

    [RelayCommand]
    public void ToggleSmartDarkPaper()
    {
        PaperTheme = PaperTheme == PaperTheme.Obsidian ? PaperTheme.Original : PaperTheme.Obsidian;
        ShowToast(PaperTheme == PaperTheme.Obsidian
            ? (IsVietnamese ? "Giấy tối thông minh: Obsidian" : "Smart Dark Paper: Obsidian")
            : (IsVietnamese ? "Giấy gốc (Sáng)" : "Original Light Paper"));
    }

    [RelayCommand]
    public void SelectTool(ActiveTool tool)
    {
        ActiveTool = tool;
        if (tool is ActiveTool.Highlight or ActiveTool.Underline or ActiveTool.Strikethrough
            or ActiveTool.Ink or ActiveTool.Eraser or ActiveTool.Rect or ActiveTool.Ellipse
            or ActiveTool.Arrow or ActiveTool.Line or ActiveTool.Note or ActiveTool.Stamp)
        {
            Mode = WorkspaceMode.Annotate;
        }
        else if (tool is ActiveTool.AddText or ActiveTool.Crop)
        {
            Mode = WorkspaceMode.Edit;
        }
        else if (tool is ActiveTool.Select or ActiveTool.Hand)
        {
            Mode = WorkspaceMode.View;
        }
        NotifyInspectorVisibility();
    }

    [RelayCommand]
    public void OpenSampleDocument()
    {
        var bytes = SkiaPdfOverlayService.GenerateInteractiveSamplePdf();
        OpenFromBytes("HopDong_ThietKe_MinPDF_Native.pdf", null, bytes);
        ShowToast(IsVietnamese ? "Đã tạo tài liệu mẫu 3 trang bằng Skia Native" : "Created 3-page native sample PDF");
    }

    public async Task<bool> OpenFileFromPathAsync(string filePath, string? password = null)
    {
        if (!File.Exists(filePath))
        {
            ShowToast(IsVietnamese ? "Không tìm thấy tệp PDF" : "PDF file not found");
            return false;
        }

        // Focus existing tab if already open
        var existing = Tabs.FirstOrDefault(t => string.Equals(t.FilePath, filePath, StringComparison.OrdinalIgnoreCase));
        if (existing != null)
        {
            ActiveTab = existing;
            return true;
        }

        var bytes = await File.ReadAllBytesAsync(filePath);
        return OpenFromBytes(Path.GetFileName(filePath), filePath, bytes, password);
    }

    public bool OpenFromBytes(string name, string? filePath, byte[] bytes, string? password = null)
    {
        var (handle, needsPwd, error) = PdfiumNative.PdfiumDocumentHandle.Load(bytes, password);
        if (handle == null)
        {
            ShowToast(needsPwd
                ? (IsVietnamese ? "Tệp PDF này được bảo vệ bằng mật khẩu" : "This PDF is password protected")
                : (error ?? "Cannot open PDF"));
            return false;
        }

        var tab = new DocumentTabViewModel(name, filePath, handle);
        Tabs.Add(tab);
        ActiveTab = tab;

        if (!string.IsNullOrWhiteSpace(filePath))
        {
            RecordRecentFile(filePath, name, handle.PageCount, bytes.LongLength);
        }
        return true;
    }

    [RelayCommand]
    public void CloseTab(DocumentTabViewModel? tab)
    {
        if (tab == null) return;
        int idx = Tabs.IndexOf(tab);
        Tabs.Remove(tab);
        tab.Dispose();
        if (ActiveTab == tab)
        {
            ActiveTab = Tabs.Count > 0 ? Tabs[Math.Clamp(idx, 0, Tabs.Count - 1)] : null;
        }
    }

    [RelayCommand]
    public void ZoomIn()
    {
        if (ActiveTab == null) return;
        ActiveTab.Zoom = Math.Clamp(ActiveTab.Zoom + 0.15, 0.35, 3.5);
        PagesRefreshRequested?.Invoke();
    }

    [RelayCommand]
    public void ZoomOut()
    {
        if (ActiveTab == null) return;
        ActiveTab.Zoom = Math.Clamp(ActiveTab.Zoom - 0.15, 0.35, 3.5);
        PagesRefreshRequested?.Invoke();
    }

    [RelayCommand]
    public void ZoomReset()
    {
        if (ActiveTab == null) return;
        ActiveTab.Zoom = 1.0;
        PagesRefreshRequested?.Invoke();
    }

    [RelayCommand]
    public void FitWidth() => FitZoomRequested?.Invoke("width");

    [RelayCommand]
    public void FitPage() => FitZoomRequested?.Invoke("page");

    [RelayCommand]
    public void RotateViewLeft()
    {
        if (ActiveTab == null) return;
        ActiveTab.ViewRotationDelta = (ActiveTab.ViewRotationDelta + 270) % 360;
        PagesRefreshRequested?.Invoke();
    }

    [RelayCommand]
    public void RotateViewRight()
    {
        if (ActiveTab == null) return;
        ActiveTab.ViewRotationDelta = (ActiveTab.ViewRotationDelta + 90) % 360;
        PagesRefreshRequested?.Invoke();
    }

    [RelayCommand]
    public void PrevPage()
    {
        if (ActiveTab == null) return;
        JumpToPage(Math.Max(1, ActiveTab.CurrentPage - 1));
    }

    [RelayCommand]
    public void NextPage()
    {
        if (ActiveTab == null) return;
        JumpToPage(Math.Min(ActiveTab.VisiblePageCount, ActiveTab.CurrentPage + 1));
    }

    public void JumpToPage(int page)
    {
        if (ActiveTab == null) return;
        int clamped = Math.Clamp(page, 1, ActiveTab.VisiblePageCount);
        ActiveTab.UpdateCurrentPageHighlight(clamped);
        JumpToPageRequested?.Invoke(clamped);
    }

    [RelayCommand]
    public void Undo()
    {
        if (ActiveTab?.Undo() == true)
        {
            NotifyInspectorVisibility();
            PagesRefreshRequested?.Invoke();
        }
    }

    [RelayCommand]
    public void Redo()
    {
        if (ActiveTab?.Redo() == true)
        {
            NotifyInspectorVisibility();
            PagesRefreshRequested?.Invoke();
        }
    }

    [RelayCommand]
    public void StartPresentation()
    {
        if (ActiveTab != null) PresentationRequested?.Invoke();
    }

    [RelayCommand]
    public async Task RunSearchAsync()
    {
        if (ActiveTab == null) return;
        ActiveTab.SearchMatches.Clear();
        ActiveSearchMatchIndex = 0;

        if (string.IsNullOrWhiteSpace(SearchQuery))
        {
            PagesRefreshRequested?.Invoke();
            return;
        }

        var tab = ActiveTab;
        var q = SearchQuery;
        var cs = SearchCaseSensitive;
        var visible = tab.GetVisiblePages();

        var matches = await Task.Run(() => tab.PdfHandle.SearchDocument(q, visible, cs));
        foreach (var m in matches) tab.SearchMatches.Add(m);
        if (matches.Count > 0)
        {
            JumpToPage(matches[0].PageNumber);
        }
        else
        {
            ShowToast(IsVietnamese ? "Không tìm thấy kết quả phù hợp" : "No matches found");
        }
        PagesRefreshRequested?.Invoke();
    }

    public void CycleSearchMatch(int delta)
    {
        if (ActiveTab == null || ActiveTab.SearchMatches.Count == 0) return;
        int len = ActiveTab.SearchMatches.Count;
        ActiveSearchMatchIndex = (ActiveSearchMatchIndex + delta + len) % len;
        JumpToPage(ActiveTab.SearchMatches[ActiveSearchMatchIndex].PageNumber);
    }

    public async Task<bool> SaveActiveDocumentAsync(string? saveAsPath = null)
    {
        if (ActiveTab == null) return false;
        string? targetPath = saveAsPath ?? ActiveTab.FilePath;
        if (string.IsNullOrWhiteSpace(targetPath)) return false;

        try
        {
            var tab = ActiveTab;
            byte[] finalBytes = await Task.Run(() =>
            {
                var visible = tab.GetVisiblePages();
                bool needsRewrite = tab.IsDirty || tab.Annotations.Count > 0 || tab.TextEdits.Count > 0;
                return needsRewrite
                    ? RustPdfBridge.ApplyEditsAndOverlays(tab.RawBytes, visible, tab.Annotations.ToList(), tab.TextEdits.ToList())
                    : tab.RawBytes;
            });

            await Task.Run(() => RustPdfBridge.SaveAtomic(targetPath, finalBytes));
            tab.FilePath = targetPath;
            tab.Name = Path.GetFileName(targetPath);
            tab.ReloadFromSerializedBytes(finalBytes, markClean: true);
            PagesRefreshRequested?.Invoke();
            ShowToast(IsVietnamese ? $"Đã lưu nguyên vẹn: {tab.Name}" : $"Saved cleanly: {tab.Name}");
            return true;
        }
        catch (Exception ex)
        {
            ShowToast($"Lỗi lưu PDF: {ex.Message}");
            return false;
        }
    }

    [RelayCommand]
    public async Task CompressActiveAsync(string preset)
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        long before = tab.RawBytes.LongLength;
        try
        {
            byte[] compressed = await Task.Run(() => RustPdfBridge.CompressPdf(tab.RawBytes, preset));
            tab.ReloadFromSerializedBytes(compressed, markClean: false);
            PagesRefreshRequested?.Invoke();
            long saved = Math.Max(0, before - compressed.LongLength);
            double pct = before > 0 ? (saved * 100.0 / before) : 0;
            ShowToast(IsVietnamese
                ? $"Nén xong ({preset}): {DocumentTabViewModel.FormatSize(before)} → {DocumentTabViewModel.FormatSize(compressed.LongLength)} (-{pct:0.#}%)"
                : $"Compressed ({preset}): {DocumentTabViewModel.FormatSize(before)} → {DocumentTabViewModel.FormatSize(compressed.LongLength)} (-{pct:0.#}%)");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    [RelayCommand]
    public async Task SaveMetadataAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        var meta = EditingMetadata;
        try
        {
            byte[] updated = await Task.Run(() => RustPdfBridge.UpdateMetadata(tab.RawBytes, meta));
            tab.ReloadFromSerializedBytes(updated, markClean: false);
            ShowToast(IsVietnamese ? "Đã cập nhật Metadata Unicode (Ctrl+S để ghi ra đĩa)" : "Updated Metadata (Ctrl+S to save)");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    [RelayCommand]
    public async Task ScrubMetadataAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        try
        {
            byte[] scrubbed = await Task.Run(() => RustPdfBridge.ScrubMetadata(tab.RawBytes));
            tab.ReloadFromSerializedBytes(scrubbed, markClean: false);
            EditingMetadata = new PdfMetadataDto();
            ShowToast(IsVietnamese ? "Đã xóa sạch mọi Metadata ẩn!" : "All hidden metadata scrubbed!");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    public async Task MergeExternalFilesAsync(IReadOnlyList<string> paths)
    {
        if (paths.Count < 2)
        {
            ShowToast(IsVietnamese ? "Hãy chọn ít nhất 2 tệp PDF để gộp" : "Select at least 2 PDF files to merge");
            return;
        }
        try
        {
            var buffers = new List<byte[]>();
            foreach (var p in paths) buffers.Add(await File.ReadAllBytesAsync(p));
            byte[] merged = await Task.Run(() => RustPdfBridge.MergePdfs(buffers));
            OpenFromBytes($"Merged_{paths.Count}_Files.pdf", null, merged);
            ToolsModalOpen = false;
            ShowToast(IsVietnamese ? $"Đã gộp thành công {paths.Count} tệp PDF bằng Rust lopdf!" : $"Merged {paths.Count} PDFs via Rust lopdf!");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    public void RotateLogicalPage(int logicalPageNumber, int deltaDeg)
    {
        if (ActiveTab == null) return;
        var vis = ActiveTab.GetVisiblePages();
        if (logicalPageNumber < 1 || logicalPageNumber > vis.Count) return;
        ActiveTab.PushUndoCheckpoint();
        vis[logicalPageNumber - 1].RotationDelta = (vis[logicalPageNumber - 1].RotationDelta + deltaDeg + 360) % 360;
        ActiveTab.IsDirty = true;
        ActiveTab.RebuildThumbnails();
        PagesRefreshRequested?.Invoke();
    }

    public void DeleteLogicalPage(int logicalPageNumber)
    {
        if (ActiveTab == null) return;
        var vis = ActiveTab.GetVisiblePages();
        if (vis.Count <= 1 || logicalPageNumber < 1 || logicalPageNumber > vis.Count) return;
        ActiveTab.PushUndoCheckpoint();
        vis[logicalPageNumber - 1].Deleted = true;
        ActiveTab.IsDirty = true;
        ActiveTab.UpdateCurrentPageHighlight(Math.Min(ActiveTab.CurrentPage, ActiveTab.VisiblePageCount));
        ActiveTab.RebuildThumbnails();
        PagesRefreshRequested?.Invoke();
    }

    public void InsertBlankPageAfterCurrent()
    {
        if (ActiveTab == null) return;
        ActiveTab.PushUndoCheckpoint();
        var vis = ActiveTab.GetVisiblePages();
        int idxInAll = vis.Count > 0 ? ActiveTab.Pages.IndexOf(vis[Math.Clamp(ActiveTab.CurrentPage - 1, 0, vis.Count - 1)]) + 1 : ActiveTab.Pages.Count;
        ActiveTab.Pages.Insert(idxInAll, new PageDescriptorItem { SourcePage = null, WidthPt = 595.28, HeightPt = 841.89 });
        ActiveTab.IsDirty = true;
        ActiveTab.RebuildThumbnails();
        PagesRefreshRequested?.Invoke();
        ShowToast(IsVietnamese ? "Đã chèn thêm 1 trang trắng A4" : "Inserted blank A4 page");
    }

    public void AddQuickBookmark()
    {
        if (ActiveTab == null) return;
        string title = IsVietnamese ? $"Dấu trang — Trang {ActiveTab.CurrentPage}" : $"Bookmark — Page {ActiveTab.CurrentPage}";
        ActiveTab.Bookmarks.Add(new PdfBookmarkNode { Title = title, PageNumber = ActiveTab.CurrentPage });
        ShowToast(IsVietnamese ? $"Đã gắn dấu trang {ActiveTab.CurrentPage}" : $"Bookmarked page {ActiveTab.CurrentPage}");
    }

    public void DeleteSelectedObject()
    {
        if (ActiveTab == null || string.IsNullOrEmpty(ActiveTab.SelectedItemId)) return;
        string id = ActiveTab.SelectedItemId;
        if (ActiveTab.Annotations.Any(a => a.Id == id)) ActiveTab.RemoveAnnotation(id);
        else if (ActiveTab.TextEdits.Any(t => t.Id == id)) ActiveTab.RemoveTextEdit(id);
        NotifyInspectorVisibility();
        PagesRefreshRequested?.Invoke();
    }

    public void ApplyStyleToSelected()
    {
        if (ActiveTab == null || string.IsNullOrEmpty(ActiveTab.SelectedItemId)) return;
        var ann = ActiveTab.Annotations.FirstOrDefault(a => a.Id == ActiveTab.SelectedItemId);
        if (ann != null)
        {
            ann.ColorHex = StrokeColor;
            ann.StrokeWidth = StrokeWidth;
            ann.Opacity = ToolOpacity;
            ann.Dashed = ToolDashed;
            ActiveTab.IsDirty = true;
            ActiveTab.OverlayRevision++;
            PagesRefreshRequested?.Invoke();
            return;
        }
        var txt = ActiveTab.TextEdits.FirstOrDefault(t => t.Id == ActiveTab.SelectedItemId);
        if (txt != null)
        {
            txt.FontFamily = TextFontFamily;
            txt.FontSize = TextFontSize;
            txt.Bold = TextBold;
            txt.Italic = TextItalic;
            txt.Underline = TextUnderline;
            txt.Align = TextAlign;
            txt.ColorHex = TextColor;
            txt.Opacity = ToolOpacity;
            ActiveTab.IsDirty = true;
            ActiveTab.OverlayRevision++;
            PagesRefreshRequested?.Invoke();
        }
    }

    private void RecordRecentFile(string path, string name, int pageCount, long sizeBytes)
    {
        var existing = RecentFiles.FirstOrDefault(r => string.Equals(r.FilePath, path, StringComparison.OrdinalIgnoreCase));
        if (existing != null) RecentFiles.Remove(existing);
        RecentFiles.Insert(0, new RecentDocumentEntry
        {
            FilePath = path,
            FileName = name,
            PageCount = pageCount,
            SizeBytes = sizeBytes,
            OpenedAt = DateTime.Now
        });
        while (RecentFiles.Count > 8) RecentFiles.RemoveAt(RecentFiles.Count - 1);
        SaveRecentFiles();
    }

    private void LoadRecentFiles()
    {
        try
        {
            if (!File.Exists(RecentStoragePath)) return;
            var items = JsonSerializer.Deserialize<List<RecentDocumentEntry>>(File.ReadAllText(RecentStoragePath));
            if (items == null) return;
            RecentFiles.Clear();
            foreach (var it in items.Where(x => File.Exists(x.FilePath)).Take(8)) RecentFiles.Add(it);
        }
        catch { }
    }

    private void SaveRecentFiles()
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(RecentStoragePath)!);
            File.WriteAllText(RecentStoragePath, JsonSerializer.Serialize(RecentFiles.ToList()));
        }
        catch { }
    }

    private void RefreshShortcutList()
    {
        var vi = IsVietnamese;
        var all = new List<ShortcutRowItem>
        {
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Mở tệp PDF" : "Open PDF", "Ctrl+O"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Lưu tài liệu (Rust Core)" : "Save Document", "Ctrl+S"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Lưu thành bản sao mới" : "Save As...", "Ctrl+Shift+S"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Đóng tab hiện tại" : "Close Tab", "Ctrl+W"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Chuyển nhanh tab 1–9" : "Jump to Tab 1–9", "Ctrl+1..9"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Mở Bảng Lệnh Nhanh" : "Command Palette", "Ctrl+K"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Mở Bảng Phím Tắt" : "Keyboard Shortcuts", "Ctrl+/ hoặc ?"),

            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Phóng to / Thu nhỏ / 100%" : "Zoom In / Out / 100%", "Ctrl++ / - / 0"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Vừa chiều rộng / Vừa trang" : "Fit Width / Fit Page", "Ctrl+Shift+1 / 2"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Xoay góc nhìn Trái / Phải 90°" : "Rotate View Left / Right", "Ctrl+Shift+L / R"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Giấy tối thông minh Obsidian" : "Smart Dark Obsidian Paper", "Ctrl+Shift+D"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Tìm kiếm văn bản / Kết quả kế" : "Search / Next Match", "Ctrl+F / F3"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Trang trước / Trang sau" : "Previous / Next Page", "[ / ]  hoặc PgUp/Dn"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Bắt đầu trình chiếu toàn màn hình" : "Fullscreen Presentation", "F5"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Ẩn/Hiện Ngăn Trái / Ngăn Phải" : "Toggle Left / Right Dock", "Ctrl+B / Ctrl+I"),

            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Chọn chữ / Kéo trang" : "Select Text / Hand Pan", "V / H"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Đánh dấu sáng / Gạch chân" : "Highlight / Underline", "M / U"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Bút vẽ tay / Cục tẩy" : "Freehand Ink / Eraser", "P / E"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Thêm hộp văn bản Tiếng Việt" : "Add Unicode Text Box", "T"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Hình chữ nhật / Elip / Mũi tên / Đường" : "Rect / Ellipse / Arrow / Line", "R / O / A / L"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Ghi chú dán / Con dấu / Cắt lề" : "Sticky Note / Stamp / Crop", "N / S / C"),

            new(vi ? "Chỉnh sửa & Studio" : "Editing & Studios", vi ? "Hoàn tác / Làm lại" : "Undo / Redo", "Ctrl+Z / Ctrl+Y"),
            new(vi ? "Chỉnh sửa & Studio" : "Editing & Studios", vi ? "Xóa đối tượng đang chọn" : "Delete Selected", "Del / Backspace"),
            new(vi ? "Chỉnh sửa & Studio" : "Editing & Studios", vi ? "Gắn dấu trang nhanh" : "Quick Bookmark", "Alt+D"),
            new(vi ? "Chỉnh sửa & Studio" : "Editing & Studios", vi ? "Mở Studio Nén / Gộp / Metadata" : "Open Compress / Merge / Meta", "Alt+C / Alt+M"),
        };

        var q = ShortcutFilter.Trim();
        FilteredShortcuts.Clear();
        foreach (var item in all)
        {
            if (string.IsNullOrEmpty(q) ||
                item.ActionLabel.Contains(q, StringComparison.OrdinalIgnoreCase) ||
                item.KeysBadge.Contains(q, StringComparison.OrdinalIgnoreCase) ||
                item.Category.Contains(q, StringComparison.OrdinalIgnoreCase))
            {
                FilteredShortcuts.Add(item);
            }
        }
    }
}
