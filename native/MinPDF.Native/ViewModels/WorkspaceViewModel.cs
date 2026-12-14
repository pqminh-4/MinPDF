using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.RegularExpressions;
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
    public ObservableCollection<CommandPaletteItem> FilteredCommands { get; } = new();

    [ObservableProperty] private DocumentTabViewModel? _activeTab;
    [ObservableProperty] private DocumentTabViewModel? _secondaryTab;
    [ObservableProperty] private bool _splitViewEnabled;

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
    [ObservableProperty] private string _fillColor = "transparent";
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
    [ObservableProperty] private string _textBackgroundColor = "transparent";
    [ObservableProperty] private string _newNoteReplyText = string.Empty;

    // Search State (now supports Regex!)
    [ObservableProperty] private string _searchQuery = string.Empty;
    [ObservableProperty] private bool _searchCaseSensitive;
    [ObservableProperty] private bool _searchUseRegex;
    [ObservableProperty] private int _activeSearchMatchIndex;

    // Security / Encryption / Redaction / Digital Signature State
    [ObservableProperty] private string _encryptUserPassword = string.Empty;
    [ObservableProperty] private string _encryptOwnerPassword = string.Empty;
    [ObservableProperty] private bool _permPrint = true;
    [ObservableProperty] private bool _permCopy = true;
    [ObservableProperty] private bool _permModify = true;
    [ObservableProperty] private bool _permAnnotate = true;

    [ObservableProperty] private string _signSignerName = Environment.UserName;
    [ObservableProperty] private string _signReason = "Phê duyệt tài liệu / Document Approved";
    [ObservableProperty] private string _signLocation = "Việt Nam";
    [ObservableProperty] private string _signP12Password = string.Empty;
    [ObservableProperty] private string _signP12Label = string.Empty;
    public byte[]? LoadedP12Bytes { get; set; }

    // Password Unlock Modal State
    [ObservableProperty] private bool _passwordModalOpen;
    [ObservableProperty] private string _unlockPasswordInput = string.Empty;
    [ObservableProperty] private string _unlockErrorMessage = string.Empty;
    public PendingEncryptedPdfRequest? PendingEncryptedPdf { get; private set; }

    // Unsaved-Changes Confirmation Modal State
    [ObservableProperty] private bool _unsavedConfirmOpen;
    [ObservableProperty] private string _unsavedConfirmMessage = string.Empty;

    // Overlays / Modals & Studio Tools
    [ObservableProperty] private bool _commandPaletteOpen;
    [ObservableProperty] private string _commandQuery = string.Empty;
    [ObservableProperty] private bool _shortcutsModalOpen;
    [ObservableProperty] private string _shortcutFilter = string.Empty;
    [ObservableProperty] private bool _toolsModalOpen;
    [ObservableProperty] private bool _settingsModalOpen;
    [ObservableProperty] private SettingsTab _activeSettingsTab = SettingsTab.General;
    [ObservableProperty] private string _splitPagesInput = "1";
    [ObservableProperty] private PdfMetadataDto _editingMetadata = new();

    // Persistent Preferences & GitHub Update Center State
    [ObservableProperty] private double _defaultZoom = 0.92;
    [ObservableProperty] private string _defaultAuthor = Environment.UserName;
    [ObservableProperty] private bool _autoCheckUpdates; // Default FALSE (100% Offline!)
    [ObservableProperty] private bool _isCheckingUpdates;
    [ObservableProperty] private bool _isDownloadingUpdate;
    [ObservableProperty] private bool _hasUpdateBadge;
    [ObservableProperty] private bool _canDownloadUpdate;
    [ObservableProperty] private string _updateStatusText = string.Empty;
    [ObservableProperty] private string _updateLatestVersion = string.Empty;
    [ObservableProperty] private string _updateReleaseNotes = string.Empty;
    [ObservableProperty] private double _updateDownloadPercent;
    [ObservableProperty] private string _updateDownloadDetail = string.Empty;
    private string? _skippedUpdateVersion;
    private DateTime? _lastUpdateCheckUtc;
    private UpdateCheckResult? _latestUpdateResult;
    private bool _loadingSettings;

    // Watermark & Header/Footer Editing
    [ObservableProperty] private bool _watermarkEnabled;
    [ObservableProperty] private string _watermarkText = "BẢN NHÁP / CONFIDENTIAL";
    [ObservableProperty] private double _watermarkOpacity = 0.22;
    [ObservableProperty] private bool _headerFooterEnabled;
    [ObservableProperty] private string _footerCenterTemplate = "Trang {page} / {total}";
    [ObservableProperty] private string _batesPrefix = "DOC-";

    // Toast notification
    [ObservableProperty] private string _toastMessage = string.Empty;
    [ObservableProperty] private bool _toastVisible;
    private int _toastNonce;

    /// <summary>Guard preventing inspector selection sync from mutating model / marking IsDirty / rebuilding pages.</summary>
    public bool IsSyncingInspector { get; set; }

    public bool HasActiveDocument => ActiveTab != null;
    public bool ShowWelcomeHub => ActiveTab == null;
    public bool HasOpenModal => CommandPaletteOpen || ShortcutsModalOpen || ToolsModalOpen || SettingsModalOpen || PasswordModalOpen || UnsavedConfirmOpen;
    public string LanguageBadge => IsVietnamese ? "VI" : "EN";
    public string CurrentAppVersion { get; } = UpdateService.GetCurrentVersion();
    public string SettingsDataPath => AppSettingsService.DataDirectory;
    public string DefaultZoomLabel => $"{Math.Round(DefaultZoom * 100)}%";
    public string CoreVersionBadge { get; }
    public string LayoutModeLabel => ViewLayout switch
    {
        ViewLayoutMode.Single => IsVietnamese ? "1 Trang" : "Single",
        ViewLayoutMode.Spread => IsVietnamese ? "2 Trang" : "Spread",
        _ => IsVietnamese ? "Cuộn dọc" : "Scroll"
    };

    // Localized live bindings (100% reactive VI/EN!)
    public string LSave => L("Save");
    public string LOpenPdf => L("OpenPdf");
    public string LSamplePdf => L("SamplePdf");
    public string LMergePdf => L("MergePdf");
    public string LDropHeadline => L("DropHeadline");
    public string LDropSub => L("DropSub");
    public string LStudioTasks => L("StudioTasks");
    public string LRecentFiles => L("RecentFiles");
    public string LRecentEmpty => L("RecentEmpty");
    public string LPropsTab => L("PropsTab");
    public string LSearchTab => L("SearchTab");
    public string LSecurityTab => L("SecurityTab");
    public string LPageCount => L("PageCount");
    public string LFileSize => L("FileSize");
    public string LPaperFilter => L("PaperFilter");
    public string LPaperOriginal => L("PaperOriginal");
    public string LStartPresent => L("StartPresent");
    public string LOpenStudioTools => L("OpenStudioTools");
    public string LPrintDoc => L("PrintDoc");
    public string LStrokeHeader => L("StrokeHeader");
    public string LFillColorLabel => L("FillColorLabel");
    public string LThicknessLabel => L("ThicknessLabel");
    public string LOpacityLabel => L("OpacityLabel");
    public string LDashedLabel => L("DashedLabel");
    public string LSelectedAnnotText => L("SelectedAnnotText");
    public string LRepliesLabel => L("RepliesLabel");
    public string LAddReplyBtn => L("AddReplyBtn");
    public string LDeleteSelected => L("DeleteSelected");
    public string LTypographyHeader => L("TypographyHeader");
    public string LFontSizeLabel => L("FontSizeLabel");
    public string LAlignLabel => L("AlignLabel");
    public string LTextContentLabel => L("TextContentLabel");
    public string LSearchWatermark => L("SearchWatermark");
    public string LCaseSensitive => L("CaseSensitive");
    public string LRegexMode => L("RegexMode");
    public string LSearchBtn => L("SearchBtn");
    public string LSearchMatchesSuffix => L("SearchMatchesSuffix");
    public string LSecurityTitle => L("SecurityTitle");
    public string LEncryptHeader => L("EncryptHeader");
    public string LEncryptBtn => L("EncryptBtn");
    public string LDecryptBtn => L("DecryptBtn");
    public string LRedactHeader => L("RedactHeader");
    public string LScanPiiBtn => L("ScanPiiBtn");
    public string LApplyRedactBtn => L("ApplyRedactBtn");
    public string LSigHeader => L("SigHeader");
    public string LSignQuickBtn => L("SignQuickBtn");
    public string LVerifySigBtn => L("VerifySigBtn");
    public string LInsertBlankPage => L("InsertBlankPage");
    public string LAddBookmark => L("AddBookmark");
    public string LHighlight => L("Highlight");
    public string LUnderline => L("Underline");
    public string LStrike => L("Strike");
    public string LCopy => L("Copy");
    public string LRedact => L("Redact");
    public string LToolsModalTitle => L("ToolsModalTitle");
    public string LToolsModalSub => L("ToolsModalSub");
    public string LShortcutsTitle => L("ShortcutsTitle");
    public string LPasswordTitle => L("PasswordTitle");
    public string LPasswordPrompt => L("PasswordPrompt");
    public string LUnlockBtn => L("UnlockBtn");
    public string LCancelBtn => L("CancelBtn");
    public string LUnsavedPromptTitle => L("UnsavedPromptTitle");
    public string LSaveAndClose => L("SaveAndClose");
    public string LDiscardChanges => L("DiscardChanges");
    public string LSettingsTitle => L("SettingsTitle");
    public string LSettingsSub => L("SettingsSub");
    public string LSettingsTabGeneral => L("SettingsTabGeneral");
    public string LSettingsTabSystem => L("SettingsTabSystem");
    public string LSettingsTabUpdates => L("SettingsTabUpdates");
    public string LSettingsThemeLabel => L("SettingsThemeLabel");
    public string LSettingsLangLabel => L("SettingsLangLabel");
    public string LSettingsDefaultPaper => L("SettingsDefaultPaper");
    public string LSettingsDefaultLayout => L("SettingsDefaultLayout");
    public string LSettingsDefaultZoom => L("SettingsDefaultZoom");
    public string LSettingsDefaultAuthor => L("SettingsDefaultAuthor");
    public string LSettingsClearRecent => L("SettingsClearRecent");
    public string LSettingsResetDefaults => L("SettingsResetDefaults");
    public string LSettingsOfflineTitle => L("SettingsOfflineTitle");
    public string LSettingsAutoCheckLabel => L("SettingsAutoCheckLabel");
    public string LSettingsAutoCheckHint => L("SettingsAutoCheckHint");
    public string LSettingsDataDirLabel => L("SettingsDataDirLabel");
    public string LSettingsOpenFolder => L("SettingsOpenFolder");
    public string LUpdatesCheckNow => L("UpdatesCheckNow");
    public string LUpdatesDownloadInstall => L("UpdatesDownloadInstall");
    public string LUpdatesSkipVersion => L("UpdatesSkipVersion");
    public string LUpdatesOpenGitHub => L("UpdatesOpenGitHub");
    public string LUpdatesCurrentLabel => L("UpdatesCurrentLabel");

    private string L(string key) => NativeLocalizationService.Get(key, IsVietnamese);

    // Strictly Contextual Inspector visibility flags
    public bool ShowReadOverview =>
        ActiveTab != null &&
        RightDockTab == RightDockTab.Properties &&
        string.IsNullOrEmpty(ActiveTab.SelectedItemId) &&
        ActiveTool is ActiveTool.Select or ActiveTool.Hand;

    public bool ShowStrokeInspector =>
        ActiveTab != null &&
        RightDockTab == RightDockTab.Properties &&
        (ActiveTool is ActiveTool.Highlight or ActiveTool.Underline or ActiveTool.Strikethrough or ActiveTool.Squiggly
            or ActiveTool.Ink or ActiveTool.Rect or ActiveTool.Ellipse or ActiveTool.Arrow
            or ActiveTool.Line or ActiveTool.Note or ActiveTool.Stamp or ActiveTool.Redact
            or ActiveTool.MeasureDistance or ActiveTool.MeasureArea
            || ActiveTab.Annotations.Any(a => a.Id == ActiveTab.SelectedItemId));

    public bool ShowSelectedAnnotationTextEditor =>
        ActiveTab != null &&
        ActiveTab.Annotations.FirstOrDefault(a => a.Id == ActiveTab.SelectedItemId) is { Kind: AnnotationKind.Note or AnnotationKind.Stamp or AnnotationKind.Redact };

    public bool ShowSelectedNoteReplies =>
        ActiveTab != null &&
        ActiveTab.Annotations.FirstOrDefault(a => a.Id == ActiveTab.SelectedItemId) is { Kind: AnnotationKind.Note };

    public ObservableCollection<AnnotationReplyItem> SelectedNoteReplies { get; } = new();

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
        ActiveTool.Squiggly => IsVietnamese ? "Gạch sóng" : "Squiggly",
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
        ActiveTool.Redact => IsVietnamese ? "Che xóa mật" : "Redact",
        ActiveTool.MeasureDistance => IsVietnamese ? "Đo khoảng cách" : "Measure Distance",
        ActiveTool.MeasureArea => IsVietnamese ? "Đo diện tích" : "Measure Area",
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
    /// <summary>Rebuilds page layout/viewport (only on tab switch, zoom, layout, theme, page add/delete/rotate).</summary>
    public event Action? PagesRefreshRequested;
    /// <summary>Fast 0ms overlay-only repaint (never re-renders PDFium bitmaps!).</summary>
    public event Action? OverlayRefreshRequested;
    public event Action? PresentationRequested;
    public event Action? PrintRequested;
    public event Action<string>? UpdateInstallerReadyToLaunch;

    public WorkspaceViewModel()
    {
        string ver = "2.1.1";
        try { ver = RustPdfBridge.GetCoreVersion(); } catch { }
        CoreVersionBadge = $"Native Skia • Rust Core v{ver}";
        LoadPersistedSettings();
        UpdateStatusText = L("UpdatesStatusIdle");
        LoadRecentFiles();
        RefreshShortcutList();
        RefreshCommandPaletteList();
    }

    private void LoadPersistedSettings()
    {
        _loadingSettings = true;
        try
        {
            var s = AppSettingsService.Load();
            IsDarkTheme = s.IsDarkTheme;
            IsVietnamese = s.IsVietnamese;
            PaperTheme = s.DefaultPaperTheme;
            ViewLayout = s.DefaultViewLayout;
            DefaultZoom = s.DefaultZoom;
            DefaultAuthor = string.IsNullOrWhiteSpace(s.DefaultAuthor) ? Environment.UserName : s.DefaultAuthor;
            SignSignerName = DefaultAuthor;
            AutoCheckUpdates = s.AutoCheckUpdates;
            _skippedUpdateVersion = s.SkippedUpdateVersion;
            _lastUpdateCheckUtc = s.LastUpdateCheckUtc;
            if (Application.Current != null)
            {
                Application.Current.RequestedThemeVariant = IsDarkTheme ? ThemeVariant.Dark : ThemeVariant.Light;
            }
        }
        finally
        {
            _loadingSettings = false;
        }
    }

    public void SavePersistedSettings()
    {
        if (_loadingSettings) return;
        AppSettingsService.Save(new AppSettingsDto
        {
            IsDarkTheme = IsDarkTheme,
            IsVietnamese = IsVietnamese,
            DefaultPaperTheme = PaperTheme,
            DefaultViewLayout = ViewLayout,
            DefaultZoom = DefaultZoom,
            DefaultAuthor = DefaultAuthor,
            AutoCheckUpdates = AutoCheckUpdates,
            SkippedUpdateVersion = _skippedUpdateVersion,
            LastUpdateCheckUtc = _lastUpdateCheckUtc
        });
    }

    partial void OnActiveTabChanged(DocumentTabViewModel? value)
    {
        foreach (var t in Tabs)
            t.IsActive = ReferenceEquals(t, value);

        OnPropertyChanged(nameof(HasActiveDocument));
        OnPropertyChanged(nameof(ShowWelcomeHub));
        NotifyInspectorVisibility();

        if (value != null)
        {
            try { EditingMetadata = RustPdfBridge.ReadMetadata(value.RawBytes, value.Password); }
            catch { EditingMetadata = new PdfMetadataDto(); }
            WatermarkEnabled = value.Watermark.Enabled;
            WatermarkText = value.Watermark.Text;
            WatermarkOpacity = value.Watermark.Opacity;
            HeaderFooterEnabled = value.HeaderFooter.Enabled;
            FooterCenterTemplate = value.HeaderFooter.FooterCenter;
            BatesPrefix = value.HeaderFooter.BatesPrefix;
            SplitPagesInput = value.VisiblePageCount > 1 ? $"1-{Math.Min(2, value.VisiblePageCount)}" : "1";
        }
        else
        {
            SplitViewEnabled = false;
            SecondaryTab = null;
        }
        PagesRefreshRequested?.Invoke();
    }

    partial void OnActiveToolChanged(ActiveTool value)
    {
        OnPropertyChanged(nameof(ActiveToolDisplayName));
        NotifyInspectorVisibility();
    }

    partial void OnRightDockTabChanged(RightDockTab value) => NotifyInspectorVisibility();
    partial void OnViewLayoutChanged(ViewLayoutMode value)
    {
        OnPropertyChanged(nameof(LayoutModeLabel));
        SavePersistedSettings();
        PagesRefreshRequested?.Invoke();
    }

    partial void OnPaperThemeChanged(PaperTheme value)
    {
        OnPropertyChanged(nameof(PaperThemeLabel));
        SavePersistedSettings();
        PagesRefreshRequested?.Invoke();
    }

    partial void OnDefaultZoomChanged(double value)
    {
        OnPropertyChanged(nameof(DefaultZoomLabel));
        SavePersistedSettings();
    }

    partial void OnDefaultAuthorChanged(string value)
    {
        if (!string.IsNullOrWhiteSpace(value)) SignSignerName = value;
        SavePersistedSettings();
    }

    partial void OnAutoCheckUpdatesChanged(bool value) => SavePersistedSettings();

    partial void OnIsVietnameseChanged(bool value)
    {
        OnPropertyChanged(nameof(LanguageBadge));
        OnPropertyChanged(nameof(ActiveToolDisplayName));
        OnPropertyChanged(nameof(PaperThemeLabel));
        OnPropertyChanged(nameof(LayoutModeLabel));
        if (_latestUpdateResult == null) UpdateStatusText = L("UpdatesStatusIdle");
        SavePersistedSettings();
        NotifyAllLocalizedProperties();
        RefreshShortcutList();
        RefreshCommandPaletteList();
    }

    partial void OnShortcutFilterChanged(string value) => RefreshShortcutList();
    partial void OnCommandQueryChanged(string value) => RefreshCommandPaletteList();

    private void NotifyAllLocalizedProperties()
    {
        foreach (var prop in new[]
        {
            nameof(LSave), nameof(LOpenPdf), nameof(LSamplePdf), nameof(LMergePdf), nameof(LDropHeadline),
            nameof(LDropSub), nameof(LStudioTasks), nameof(LRecentFiles), nameof(LRecentEmpty), nameof(LPropsTab),
            nameof(LSearchTab), nameof(LSecurityTab), nameof(LPageCount), nameof(LFileSize), nameof(LPaperFilter),
            nameof(LPaperOriginal), nameof(LStartPresent), nameof(LOpenStudioTools), nameof(LPrintDoc),
            nameof(LStrokeHeader), nameof(LFillColorLabel), nameof(LThicknessLabel), nameof(LOpacityLabel),
            nameof(LDashedLabel), nameof(LSelectedAnnotText), nameof(LRepliesLabel), nameof(LAddReplyBtn),
            nameof(LDeleteSelected), nameof(LTypographyHeader), nameof(LFontSizeLabel), nameof(LAlignLabel),
            nameof(LTextContentLabel), nameof(LSearchWatermark), nameof(LCaseSensitive), nameof(LRegexMode),
            nameof(LSearchBtn), nameof(LSearchMatchesSuffix), nameof(LSecurityTitle), nameof(LEncryptHeader),
            nameof(LEncryptBtn), nameof(LDecryptBtn), nameof(LRedactHeader), nameof(LScanPiiBtn),
            nameof(LApplyRedactBtn), nameof(LSigHeader), nameof(LSignQuickBtn), nameof(LVerifySigBtn),
            nameof(LInsertBlankPage), nameof(LAddBookmark), nameof(LHighlight), nameof(LUnderline), nameof(LStrike),
            nameof(LCopy), nameof(LRedact), nameof(LToolsModalTitle), nameof(LToolsModalSub), nameof(LShortcutsTitle),
            nameof(LPasswordTitle), nameof(LPasswordPrompt), nameof(LUnlockBtn), nameof(LCancelBtn),
            nameof(LUnsavedPromptTitle), nameof(LSaveAndClose), nameof(LDiscardChanges),
            nameof(LSettingsTitle), nameof(LSettingsSub), nameof(LSettingsTabGeneral), nameof(LSettingsTabSystem),
            nameof(LSettingsTabUpdates), nameof(LSettingsThemeLabel), nameof(LSettingsLangLabel),
            nameof(LSettingsDefaultPaper), nameof(LSettingsDefaultLayout), nameof(LSettingsDefaultZoom),
            nameof(LSettingsDefaultAuthor), nameof(LSettingsClearRecent), nameof(LSettingsResetDefaults),
            nameof(LSettingsOfflineTitle), nameof(LSettingsAutoCheckLabel), nameof(LSettingsAutoCheckHint),
            nameof(LSettingsDataDirLabel), nameof(LSettingsOpenFolder), nameof(LUpdatesCheckNow),
            nameof(LUpdatesDownloadInstall), nameof(LUpdatesSkipVersion), nameof(LUpdatesOpenGitHub),
            nameof(LUpdatesCurrentLabel)
        })
        {
            OnPropertyChanged(prop);
        }
    }

    public void NotifyInspectorVisibility()
    {
        OnPropertyChanged(nameof(ShowReadOverview));
        OnPropertyChanged(nameof(ShowStrokeInspector));
        OnPropertyChanged(nameof(ShowTypographyInspector));
        OnPropertyChanged(nameof(ShowSelectedAnnotationTextEditor));
        OnPropertyChanged(nameof(ShowSelectedNoteReplies));

        SelectedNoteReplies.Clear();
        var ann = ActiveTab?.Annotations.FirstOrDefault(a => a.Id == ActiveTab.SelectedItemId);
        if (ann != null)
        {
            foreach (var r in ann.Replies)
                SelectedNoteReplies.Add(r);
        }
    }

    public async void ShowToast(string message)
    {
        int nonce = ++_toastNonce;
        ToastMessage = message;
        ToastVisible = true;
        await Task.Delay(3000);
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
        SavePersistedSettings();
        ShowToast(IsDarkTheme
            ? (IsVietnamese ? "Giao diện: Smoked Liquid Glass (Tối)" : "Theme: Smoked Liquid Glass (Dark)")
            : (IsVietnamese ? "Giao diện: Silver Spatial Glass (Sáng)" : "Theme: Silver Spatial Glass (Light)"));
    }

    [RelayCommand]
    public void ToggleLanguage() => IsVietnamese = !IsVietnamese;

    [RelayCommand]
    public void CycleViewLayout()
    {
        ViewLayout = ViewLayout switch
        {
            ViewLayoutMode.Continuous => ViewLayoutMode.Single,
            ViewLayoutMode.Single => ViewLayoutMode.Spread,
            _ => ViewLayoutMode.Continuous
        };
        ShowToast(IsVietnamese ? $"Bố cục trang: {LayoutModeLabel}" : $"Page Layout: {LayoutModeLabel}");
    }

    [RelayCommand]
    public void ToggleSplitView()
    {
        if (Tabs.Count < 2)
        {
            SplitViewEnabled = false;
            SecondaryTab = null;
            ShowToast(IsVietnamese ? "Mở ít nhất 2 tab PDF để bật Split-View so sánh" : "Open at least 2 PDF tabs to enable Split-View");
            return;
        }
        SplitViewEnabled = !SplitViewEnabled;
        if (SplitViewEnabled)
        {
            SecondaryTab = Tabs.FirstOrDefault(t => !ReferenceEquals(t, ActiveTab));
            ShowToast(IsVietnamese ? "Đã bật chế độ so sánh 2 tài liệu (Split-View)" : "Split-View Comparison enabled");
        }
        else
        {
            SecondaryTab = null;
        }
        PagesRefreshRequested?.Invoke();
    }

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
        if (tool is ActiveTool.Highlight or ActiveTool.Underline or ActiveTool.Strikethrough or ActiveTool.Squiggly
            or ActiveTool.Ink or ActiveTool.Eraser or ActiveTool.Rect or ActiveTool.Ellipse
            or ActiveTool.Arrow or ActiveTool.Line or ActiveTool.Note or ActiveTool.Stamp
            or ActiveTool.MeasureDistance or ActiveTool.MeasureArea)
        {
            Mode = WorkspaceMode.Annotate;
        }
        else if (tool is ActiveTool.AddText or ActiveTool.Crop)
        {
            Mode = WorkspaceMode.Edit;
        }
        else if (tool == ActiveTool.Redact)
        {
            Mode = WorkspaceMode.Security;
        }
        else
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
        try
        {
            if (!File.Exists(filePath))
            {
                ShowToast(IsVietnamese ? "Không tìm thấy tệp PDF" : "PDF file not found");
                return false;
            }

            var existing = Tabs.FirstOrDefault(t => string.Equals(t.FilePath, filePath, StringComparison.OrdinalIgnoreCase));
            if (existing != null)
            {
                ActiveTab = existing;
                return true;
            }

            var bytes = await File.ReadAllBytesAsync(filePath);
            return OpenFromBytes(Path.GetFileName(filePath), filePath, bytes, password);
        }
        catch (Exception ex)
        {
            ShowToast(IsVietnamese ? $"Không thể đọc tệp PDF: {ex.Message}" : $"Failed to read PDF: {ex.Message}");
            return false;
        }
    }

    public bool OpenFromBytes(string name, string? filePath, byte[] bytes, string? password = null)
    {
        var (handle, needsPwd, error) = PdfiumNative.PdfiumDocumentHandle.Load(bytes, password);
        if (handle == null)
        {
            if (needsPwd)
            {
                PendingEncryptedPdf = new PendingEncryptedPdfRequest
                {
                    Name = name,
                    FilePath = filePath,
                    Bytes = bytes
                };
                UnlockErrorMessage = password != null
                    ? (IsVietnamese ? "Mật khẩu không chính xác. Vui lòng thử lại." : "Incorrect password. Please try again.")
                    : string.Empty;
                UnlockPasswordInput = string.Empty;
                PasswordModalOpen = true;
                return false;
            }

            ShowToast(error ?? "Cannot open PDF");
            return false;
        }

        var tab = new DocumentTabViewModel(name, filePath, handle, password)
        {
            Zoom = DefaultZoom
        };
        Tabs.Add(tab);
        ActiveTab = tab;

        if (!string.IsNullOrWhiteSpace(filePath))
        {
            RecordRecentFile(filePath, name, handle.PageCount, bytes.LongLength);
        }
        return true;
    }

    [RelayCommand]
    public void SubmitPasswordUnlock()
    {
        if (PendingEncryptedPdf == null) return;
        var req = PendingEncryptedPdf;
        string pwd = UnlockPasswordInput;
        if (OpenFromBytes(req.Name, req.FilePath, req.Bytes, pwd))
        {
            PendingEncryptedPdf = null;
            UnlockPasswordInput = string.Empty;
            UnlockErrorMessage = string.Empty;
            PasswordModalOpen = false;
            ShowToast(IsVietnamese ? $"Đã mở khóa: {req.Name}" : $"Unlocked: {req.Name}");
        }
    }

    [RelayCommand]
    public void CancelPasswordUnlock()
    {
        PendingEncryptedPdf = null;
        UnlockPasswordInput = string.Empty;
        UnlockErrorMessage = string.Empty;
        PasswordModalOpen = false;
    }

    [RelayCommand]
    public void CloseTab(DocumentTabViewModel? tab)
    {
        if (tab == null) return;
        int idx = Tabs.IndexOf(tab);
        Tabs.Remove(tab);
        if (ReferenceEquals(SecondaryTab, tab))
        {
            SecondaryTab = Tabs.FirstOrDefault(t => !ReferenceEquals(t, ActiveTab));
            if (SecondaryTab == null) SplitViewEnabled = false;
        }
        tab.Dispose();
        if (ReferenceEquals(ActiveTab, tab))
        {
            ActiveTab = Tabs.Count > 0 ? Tabs[Math.Clamp(idx, 0, Tabs.Count - 1)] : null;
        }
        if (SplitViewEnabled && (Tabs.Count < 2 || ReferenceEquals(ActiveTab, SecondaryTab)))
        {
            SecondaryTab = Tabs.FirstOrDefault(t => !ReferenceEquals(t, ActiveTab));
            if (SecondaryTab == null) SplitViewEnabled = false;
        }
    }

    public void DisposeAllTabs()
    {
        foreach (var t in Tabs.ToList())
            t.Dispose();
        Tabs.Clear();
        ActiveTab = null;
        SecondaryTab = null;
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
        if (ViewLayout != ViewLayoutMode.Continuous)
            PagesRefreshRequested?.Invoke();
        else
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
    public void RequestPrint()
    {
        if (ActiveTab != null) PrintRequested?.Invoke();
    }

    [RelayCommand]
    public async Task RunSearchAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        tab.SearchMatches.Clear();
        ActiveSearchMatchIndex = 0;

        if (string.IsNullOrWhiteSpace(SearchQuery))
        {
            OverlayRefreshRequested?.Invoke();
            return;
        }

        var q = SearchQuery;
        var cs = SearchCaseSensitive;
        var rx = SearchUseRegex;
        var visible = tab.GetVisiblePages();
        int viewRot = tab.ViewRotationDelta;

        var matches = await Task.Run(() => tab.PdfHandle.SearchDocument(q, visible, cs, rx, viewRot));
        if (!ReferenceEquals(ActiveTab, tab)) return; // Guard against tab switch race

        foreach (var m in matches) tab.SearchMatches.Add(m);
        if (matches.Count > 0)
            JumpToPage(matches[0].PageNumber);
        else
            ShowToast(IsVietnamese ? "Không tìm thấy kết quả phù hợp" : "No matches found");
        OverlayRefreshRequested?.Invoke();
    }

    public void CycleSearchMatch(int delta)
    {
        if (ActiveTab == null || ActiveTab.SearchMatches.Count == 0) return;
        int len = ActiveTab.SearchMatches.Count;
        ActiveSearchMatchIndex = (ActiveSearchMatchIndex + delta + len) % len;
        JumpToPage(ActiveTab.SearchMatches[ActiveSearchMatchIndex].PageNumber);
        OverlayRefreshRequested?.Invoke();
    }

    public async Task<bool> SaveActiveDocumentAsync(string? saveAsPath = null)
    {
        if (ActiveTab == null) return false;
        string? targetPath = saveAsPath ?? ActiveTab.FilePath;
        if (string.IsNullOrWhiteSpace(targetPath)) return false;

        try
        {
            var tab = ActiveTab;
            byte[] finalBytes = await Task.Run(() => tab.SerializeCurrentBytes());
            await Task.Run(() => RustPdfBridge.SaveAtomic(targetPath, finalBytes));
            tab.FilePath = targetPath;
            tab.Name = Path.GetFileName(targetPath);
            tab.ReloadFromSerializedBytes(finalBytes, markClean: true);
            PagesRefreshRequested?.Invoke();
            ShowToast(IsVietnamese ? $"Đã lưu chuẩn ISO 32000: {tab.Name}" : $"Saved (ISO 32000): {tab.Name}");
            return true;
        }
        catch (Exception ex)
        {
            ShowToast(IsVietnamese ? $"Lỗi lưu PDF: {ex.Message}" : $"Save failed: {ex.Message}");
            return false;
        }
    }

    [RelayCommand]
    public async Task CompressActiveAsync(string preset)
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        try
        {
            // ALWAYS bake unsaved edits/annotations first so Compress NEVER destroys user work!
            byte[] prepared = await Task.Run(() => tab.SerializeCurrentBytes());
            long before = prepared.LongLength;
            byte[] compressed = await Task.Run(() => RustPdfBridge.CompressPdf(prepared, preset, tab.Password));
            tab.ReloadFromSerializedBytes(compressed, markClean: false);
            PagesRefreshRequested?.Invoke();
            long delta = before - compressed.LongLength;
            double pct = before > 0 ? (delta * 100.0 / before) : 0;
            string sign = delta >= 0 ? $"-{pct:0.#}%" : $"+{Math.Abs(pct):0.#}%";
            ShowToast(IsVietnamese
                ? $"Nén xong ({preset}): {DocumentTabViewModel.FormatSize(before)} → {DocumentTabViewModel.FormatSize(compressed.LongLength)} ({sign})"
                : $"Compressed ({preset}): {DocumentTabViewModel.FormatSize(before)} → {DocumentTabViewModel.FormatSize(compressed.LongLength)} ({sign})");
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
            byte[] prepared = await Task.Run(() => tab.SerializeCurrentBytes());
            byte[] updated = await Task.Run(() => RustPdfBridge.UpdateMetadata(prepared, meta, tab.Password));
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
            byte[] prepared = await Task.Run(() => tab.SerializeCurrentBytes());
            byte[] scrubbed = await Task.Run(() => RustPdfBridge.ScrubMetadata(prepared, tab.Password));
            tab.ReloadFromSerializedBytes(scrubbed, markClean: false);
            EditingMetadata = new PdfMetadataDto();
            ShowToast(IsVietnamese ? "Đã xóa sạch mọi Metadata & dấu vết ẩn!" : "All hidden metadata & fingerprints scrubbed!");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    [RelayCommand]
    public async Task ExtractPagesFromInputAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        var pages = ParsePageRanges(SplitPagesInput, tab.VisiblePageCount);
        if (pages.Count == 0)
        {
            ShowToast(IsVietnamese ? "Dải trang không hợp lệ (VD: 1-3, 5)" : "Invalid page range (e.g. 1-3, 5)");
            return;
        }
        try
        {
            byte[] prepared = await Task.Run(() => tab.SerializeCurrentBytes());
            byte[] extracted = await Task.Run(() => RustPdfBridge.ExtractPages(prepared, pages, tab.Password));
            string stem = Path.GetFileNameWithoutExtension(tab.Name);
            OpenFromBytes($"{stem}_Pages_{SplitPagesInput.Replace(' ', '_')}.pdf", null, extracted, tab.Password);
            ToolsModalOpen = false;
            ShowToast(IsVietnamese ? $"Đã tách {pages.Count} trang sang tab mới" : $"Extracted {pages.Count} page(s) into new tab");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    [RelayCommand]
    public void ApplyLayoutSettingsToTab()
    {
        if (ActiveTab == null) return;
        ActiveTab.Watermark = new WatermarkConfig
        {
            Enabled = WatermarkEnabled,
            Text = WatermarkText,
            Opacity = WatermarkOpacity
        };
        ActiveTab.HeaderFooter = new HeaderFooterConfig
        {
            Enabled = HeaderFooterEnabled,
            FooterCenter = FooterCenterTemplate,
            FooterRight = string.IsNullOrWhiteSpace(BatesPrefix) ? string.Empty : "{bates}",
            BatesPrefix = BatesPrefix
        };
        ActiveTab.IsDirty = true;
        ActiveTab.OverlayRevision++;
        OverlayRefreshRequested?.Invoke();
        ShowToast(IsVietnamese ? "Đã áp dụng Watermark / Header-Footer (Ctrl+S để lưu)" : "Applied Watermark / Header-Footer (Ctrl+S to save)");
    }

    // ==================== AES-256 ENCRYPTION / DECRYPTION ====================

    [RelayCommand]
    public async Task EncryptActiveAsync()
    {
        if (ActiveTab == null) return;
        if (string.IsNullOrWhiteSpace(EncryptUserPassword) && string.IsNullOrWhiteSpace(EncryptOwnerPassword))
        {
            ShowToast(IsVietnamese ? "Hãy nhập mật khẩu mở tệp hoặc mật khẩu chủ sở hữu" : "Enter a user or owner password");
            return;
        }
        var tab = ActiveTab;
        var opts = new PdfEncryptOptionsDto
        {
            UserPassword = EncryptUserPassword,
            OwnerPassword = string.IsNullOrEmpty(EncryptOwnerPassword) ? EncryptUserPassword : EncryptOwnerPassword,
            CurrentPassword = tab.Password,
            Permissions = new PdfPermissionsDto
            {
                Print = PermPrint,
                HighResPrint = PermPrint,
                Copy = PermCopy,
                Modify = PermModify,
                Annotate = PermAnnotate
            }
        };
        try
        {
            byte[] prepared = await Task.Run(() => tab.SerializeCurrentBytes());
            byte[] encrypted = await Task.Run(() => RustPdfBridge.EncryptPdf(prepared, opts));
            string activePwd = !string.IsNullOrEmpty(opts.UserPassword) ? opts.UserPassword : opts.OwnerPassword;
            tab.ReloadFromSerializedBytes(encrypted, markClean: false, passwordOverride: activePwd);
            EncryptUserPassword = string.Empty;
            EncryptOwnerPassword = string.Empty;
            PagesRefreshRequested?.Invoke();
            ShowToast(IsVietnamese ? "Đã mã hóa AES-256 (ISO 32000-2) — Nhấn Ctrl+S để ghi ra đĩa" : "Encrypted with AES-256 (Ctrl+S to save)");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    [RelayCommand]
    public async Task DecryptActiveAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        try
        {
            byte[] prepared = await Task.Run(() => tab.SerializeCurrentBytes());
            byte[] plain = await Task.Run(() => RustPdfBridge.DecryptPdf(prepared, tab.Password));
            tab.ReloadFromSerializedBytes(plain, markClean: false, passwordOverride: string.Empty);
            PagesRefreshRequested?.Invoke();
            ShowToast(IsVietnamese ? "Đã gỡ bỏ mật khẩu bảo vệ (Ctrl+S để lưu)" : "Password protection removed (Ctrl+S to save)");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    // ==================== TRUE REDACTION + PII AUTO-SCAN ====================

    [RelayCommand]
    public async Task ScanPiiForRedactionAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        var visible = tab.GetVisiblePages();
        int viewRot = tab.ViewRotationDelta;

        // Scans Email, Vietnamese Phone numbers, 12-digit CCCD, and 16-digit Payment Cards
        const string piiPattern = @"([A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,})|(\b(?:\+84|0)(?:3|5|7|8|9)\d[\s.\-]?\d{3}[\s.\-]?\d{3,4}\b)|(\b\d{12}\b)|(\b(?:\d{4}[\s\-]?){3}\d{4}\b)";
        var matches = await Task.Run(() => tab.PdfHandle.SearchDocument(piiPattern, visible, caseSensitive: false, useRegex: true, viewRotationDelta: viewRot));
        if (matches.Count == 0)
        {
            ShowToast(IsVietnamese ? "Không phát hiện Email / SĐT / CCCD / Thẻ trong tài liệu" : "No PII (Email/Phone/ID/Card) detected");
            return;
        }

        tab.PushUndoCheckpoint();
        int added = 0;
        foreach (var m in matches)
        {
            string uid = tab.ResolvePageUid(m.PageNumber);
            foreach (var r in m.Rects)
            {
                tab.Annotations.Add(new PdfAnnotationItem
                {
                    PageUid = uid,
                    PageNumber = m.PageNumber,
                    Kind = AnnotationKind.Redact,
                    ColorHex = "#000000",
                    Opacity = 1.0,
                    Rect = r,
                    Text = "[REDACTED]"
                });
                added++;
            }
        }
        tab.IsDirty = true;
        tab.OverlayRevision++;
        OnPropertyChanged(nameof(ActiveTab));
        OverlayRefreshRequested?.Invoke();
        ShowToast(IsVietnamese ? $"Đã đánh dấu {added} vùng dữ liệu mật (Email/SĐT/CCCD)" : $"Marked {added} sensitive PII region(s) for redaction");
    }

    [RelayCommand]
    public async Task ApplyRedactionsPermanentlyAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        tab.SyncPageNumbersFromUids();
        var redactMarks = tab.Annotations.Where(a => a.Kind == AnnotationKind.Redact && a.Rect != null).ToList();
        if (redactMarks.Count == 0)
        {
            ShowToast(IsVietnamese ? "Chưa có vùng che xóa nào — hãy dùng công cụ Redact hoặc Quét PII" : "No redaction regions marked");
            return;
        }

        try
        {
            byte[] prepared = await Task.Run(() => tab.SerializeCurrentBytes());
            var req = new PdfRedactionRequestDto
            {
                ScrubMetadata = true,
                DrawRedactionBoxes = true,
                Password = tab.Password,
                Regions = redactMarks.Select(m => new PdfRedactionRegionDto
                {
                    PageNumber = (uint)m.PageNumber,
                    X = m.Rect!.X,
                    Y = m.Rect.Y,
                    Width = m.Rect.Width,
                    Height = m.Rect.Height,
                    IsNormalized = true,
                    FillColorHex = "#000000",
                    OverlayText = string.IsNullOrWhiteSpace(m.Text) ? "[REDACTED]" : m.Text
                }).ToList()
            };
            byte[] redacted = await Task.Run(() => RustPdfBridge.RedactPdf(prepared, req));
            tab.ReloadFromSerializedBytes(redacted, markClean: false);
            PagesRefreshRequested?.Invoke();
            ShowToast(IsVietnamese
                ? $"Đã che xóa vĩnh viễn {redactMarks.Count} vùng dữ liệu mật (Ctrl+S để lưu)"
                : $"Permanently purged {redactMarks.Count} redacted region(s) (Ctrl+S to save)");
        }
        catch (Exception ex)
        {
            ShowToast(ex.Message);
        }
    }

    // ==================== DIGITAL SIGNATURES (INCREMENTAL UPDATE) ====================

    [RelayCommand]
    public async Task SignActiveIncrementalAsync()
    {
        if (ActiveTab == null) return;
        var tab = ActiveTab;
        try
        {
            byte[] p12Bytes;
            string p12Pwd;
            if (LoadedP12Bytes != null && LoadedP12Bytes.Length > 0)
            {
                p12Bytes = LoadedP12Bytes;
                p12Pwd = SignP12Password;
            }
            else
            {
                p12Pwd = string.IsNullOrEmpty(SignP12Password) ? "minpdf-auto-key" : SignP12Password;
                p12Bytes = await Task.Run(() => DigitalSignatureService.GenerateSelfSignedPkcs12(
                    string.IsNullOrWhiteSpace(SignSignerName) ? Environment.UserName : SignSignerName,
                    "MinPDF Studio",
                    string.Empty,
                    p12Pwd));
            }

            // If user made edits prior to signing, bake them first; if clean, sign existing bytes incrementally to preserve prior signatures!
            byte[] baseBytes = tab.IsDirty ? await Task.Run(() => tab.SerializeCurrentBytes()) : tab.RawBytes;
            if (tab.IsEncrypted)
            {
                ShowToast(IsVietnamese ? "Hãy gỡ mã hóa trước khi ký Incremental Update (sau đó có thể khóa lại)" : "Decrypt PDF before incremental signing");
                return;
            }

            // Offset subsequent signature seals slightly upward so multiple signatures don't overlap
            int existingCount = tab.Signatures.Count;
            double sealY = Math.Max(0.06, 0.84 - existingCount * 0.11);
            var req = new PdfSignatureRequestDto
            {
                SignerName = string.IsNullOrWhiteSpace(SignSignerName) ? Environment.UserName : SignSignerName,
                Reason = SignReason,
                Location = SignLocation,
                PageNumber = (uint)tab.CurrentPage,
                VisibleRect = new[] { 0.58, sealY, 0.36, 0.095 }
            };

            byte[] signed = await Task.Run(() => DigitalSignatureService.SignPdfIncremental(baseBytes, p12Bytes, p12Pwd, req));
            tab.ReloadFromSerializedBytes(signed, markClean: false);
            PagesRefreshRequested?.Invoke();
            ShowToast(IsVietnamese
                ? $"Đã ký số Incremental Update (#{tab.Signatures.Count}) — Bảo toàn các chữ ký cũ!"
                : $"Signed via Incremental Update (#{tab.Signatures.Count}) — Prior signatures preserved!");
        }
        catch (Exception ex)
        {
            ShowToast(IsVietnamese ? $"Lỗi ký số: {ex.Message}" : $"Signing failed: {ex.Message}");
        }
    }

    [RelayCommand]
    public void VerifyActiveSignatures()
    {
        if (ActiveTab == null) return;
        ActiveTab.RefreshSignaturesSync();
        int count = ActiveTab.Signatures.Count;
        int intact = ActiveTab.Signatures.Count(s => s.DocumentIntact);
        ShowToast(count == 0
            ? (IsVietnamese ? "Tài liệu chưa có chữ ký số" : "Document contains no digital signatures")
            : (IsVietnamese ? $"Đã xác thực {intact}/{count} chữ ký số nguyên vẹn" : $"Verified {intact}/{count} intact signature(s)"));
    }

    // ==================== MERGE & PAGE ORGANIZATION ====================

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
            ShowToast(IsVietnamese ? $"Đã gộp thành công {paths.Count} tệp PDF bằng Rust!" : $"Merged {paths.Count} PDFs via Rust!");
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

    public void MoveLogicalPage(int logicalPageNumber, int delta)
    {
        if (ActiveTab == null) return;
        var vis = ActiveTab.GetVisiblePages();
        int curVisIdx = logicalPageNumber - 1;
        int targetVisIdx = curVisIdx + delta;
        if (curVisIdx < 0 || curVisIdx >= vis.Count || targetVisIdx < 0 || targetVisIdx >= vis.Count) return;

        ActiveTab.PushUndoCheckpoint();
        int idxA = ActiveTab.Pages.IndexOf(vis[curVisIdx]);
        int idxB = ActiveTab.Pages.IndexOf(vis[targetVisIdx]);
        (ActiveTab.Pages[idxA], ActiveTab.Pages[idxB]) = (ActiveTab.Pages[idxB], ActiveTab.Pages[idxA]);
        ActiveTab.SyncPageNumbersFromUids();
        ActiveTab.IsDirty = true;
        ActiveTab.UpdateCurrentPageHighlight(targetVisIdx + 1);
        ActiveTab.RebuildThumbnails();
        PagesRefreshRequested?.Invoke();
    }

    public void DuplicateLogicalPage(int logicalPageNumber)
    {
        if (ActiveTab == null) return;
        var vis = ActiveTab.GetVisiblePages();
        if (logicalPageNumber < 1 || logicalPageNumber > vis.Count) return;

        ActiveTab.PushUndoCheckpoint();
        var src = vis[logicalPageNumber - 1];
        int insertAt = ActiveTab.Pages.IndexOf(src) + 1;
        ActiveTab.Pages.Insert(insertAt, new PageDescriptorItem
        {
            SourcePage = src.SourcePage,
            RotationDelta = src.RotationDelta,
            WidthPt = src.WidthPt,
            HeightPt = src.HeightPt,
            CropMargins = src.CropMargins?.ToArray()
        });
        ActiveTab.SyncPageNumbersFromUids();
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
        ActiveTab.SyncPageNumbersFromUids();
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
        ActiveTab.SyncPageNumbersFromUids();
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

    [RelayCommand]
    public void AddReplyToSelectedNote()
    {
        if (ActiveTab == null || string.IsNullOrWhiteSpace(NewNoteReplyText)) return;
        var ann = ActiveTab.Annotations.FirstOrDefault(a => a.Id == ActiveTab.SelectedItemId && a.Kind == AnnotationKind.Note);
        if (ann == null) return;

        ActiveTab.PushUndoCheckpoint();
        var reply = new AnnotationReplyItem
        {
            Author = string.IsNullOrWhiteSpace(SignSignerName) ? Environment.UserName : SignSignerName,
            Text = NewNoteReplyText.Trim(),
            CreatedAt = DateTime.Now
        };
        ann.Replies.Add(reply);
        ann.IsModified = true;
        SelectedNoteReplies.Add(reply);
        NewNoteReplyText = string.Empty;
        ActiveTab.IsDirty = true;
        ActiveTab.OverlayRevision++;
        OverlayRefreshRequested?.Invoke();
    }

    public void DeleteSelectedObject()
    {
        if (ActiveTab == null || string.IsNullOrEmpty(ActiveTab.SelectedItemId)) return;
        string id = ActiveTab.SelectedItemId;
        if (ActiveTab.Annotations.Any(a => a.Id == id)) ActiveTab.RemoveAnnotation(id);
        else if (ActiveTab.TextEdits.Any(t => t.Id == id)) ActiveTab.RemoveTextEdit(id);
        NotifyInspectorVisibility();
        OverlayRefreshRequested?.Invoke();
    }

    /// <summary>
    /// Updates the currently selected annotation/text edit and triggers an instant 0ms overlay repaint
    /// (NEVER destroys or re-renders PDFium bitmaps, and strictly ignored during Inspector sync!).
    /// </summary>
    public void ApplyStyleToSelected(bool pushUndo = false)
    {
        if (IsSyncingInspector || ActiveTab == null || string.IsNullOrEmpty(ActiveTab.SelectedItemId)) return;
        var ann = ActiveTab.Annotations.FirstOrDefault(a => a.Id == ActiveTab.SelectedItemId);
        if (ann != null)
        {
            bool changed = ann.ColorHex != StrokeColor ||
                           ann.FillColorHex != (FillColor == "transparent" ? null : FillColor) ||
                           Math.Abs(ann.StrokeWidth - StrokeWidth) > 0.01 ||
                           Math.Abs(ann.Opacity - ToolOpacity) > 0.01 ||
                           ann.Dashed != ToolDashed;
            if (!changed) return;

            if (pushUndo) ActiveTab.PushUndoCheckpoint();
            ann.ColorHex = StrokeColor;
            ann.FillColorHex = FillColor == "transparent" ? null : FillColor;
            ann.StrokeWidth = StrokeWidth;
            ann.Opacity = ToolOpacity;
            ann.Dashed = ToolDashed;
            ann.IsModified = true;
            ActiveTab.IsDirty = true;
            ActiveTab.OverlayRevision++;
            OverlayRefreshRequested?.Invoke();
            return;
        }
        var txt = ActiveTab.TextEdits.FirstOrDefault(t => t.Id == ActiveTab.SelectedItemId);
        if (txt != null)
        {
            bool changed = txt.FontFamily != TextFontFamily ||
                           Math.Abs(txt.FontSize - TextFontSize) > 0.01 ||
                           txt.Bold != TextBold ||
                           txt.Italic != TextItalic ||
                           txt.Underline != TextUnderline ||
                           txt.Align != TextAlign ||
                           txt.ColorHex != TextColor ||
                           txt.BackgroundHex != TextBackgroundColor ||
                           Math.Abs(txt.Opacity - ToolOpacity) > 0.01;
            if (!changed) return;

            if (pushUndo) ActiveTab.PushUndoCheckpoint();
            txt.FontFamily = TextFontFamily;
            txt.FontSize = TextFontSize;
            txt.Bold = TextBold;
            txt.Italic = TextItalic;
            txt.Underline = TextUnderline;
            txt.Align = TextAlign;
            txt.ColorHex = TextColor;
            txt.BackgroundHex = TextBackgroundColor;
            txt.Opacity = ToolOpacity;
            ActiveTab.IsDirty = true;
            ActiveTab.OverlayRevision++;
            OverlayRefreshRequested?.Invoke();
        }
    }

    public static List<uint> ParsePageRanges(string input, int maxPages)
    {
        var list = new List<uint>();
        if (string.IsNullOrWhiteSpace(input) || maxPages <= 0) return list;
        foreach (var part in input.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            int dash = part.IndexOf('-');
            if (dash > 0)
            {
                if (int.TryParse(part[..dash], out int start) && int.TryParse(part[(dash + 1)..], out int end))
                {
                    if (start < 1 || end < 1 || start > maxPages || end > maxPages) return new List<uint>();
                    int step = start <= end ? 1 : -1;
                    for (int p = start; step > 0 ? p <= end : p >= end; p += step)
                        list.Add((uint)p);
                }
                else return new List<uint>();
            }
            else if (int.TryParse(part, out int single))
            {
                if (single < 1 || single > maxPages) return new List<uint>();
                list.Add((uint)single);
            }
            else return new List<uint>();
        }
        return list;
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

    [RelayCommand]
    public void ClearRecentFiles()
    {
        RecentFiles.Clear();
        SaveRecentFiles();
        ShowToast(IsVietnamese ? "Đã xóa lịch sử tài liệu gần đây" : "Cleared recent documents history");
    }

    [RelayCommand]
    public void ResetDefaultSettings()
    {
        _loadingSettings = true;
        try
        {
            IsDarkTheme = true;
            IsVietnamese = true;
            PaperTheme = PaperTheme.Original;
            ViewLayout = ViewLayoutMode.Continuous;
            DefaultZoom = 0.92;
            DefaultAuthor = Environment.UserName;
            AutoCheckUpdates = false;
            _skippedUpdateVersion = null;
            if (Application.Current != null) Application.Current.RequestedThemeVariant = ThemeVariant.Dark;
        }
        finally { _loadingSettings = false; }
        SavePersistedSettings();
        NotifyAllLocalizedProperties();
        ShowToast(IsVietnamese ? "Đã khôi phục cài đặt mặc định (100% Offline)" : "Restored default settings (100% Offline)");
    }

    [RelayCommand]
    public void OpenSettingsFolder()
    {
        try
        {
            Directory.CreateDirectory(AppSettingsService.DataDirectory);
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo
            {
                FileName = AppSettingsService.DataDirectory,
                UseShellExecute = true
            });
        }
        catch (Exception ex) { ShowToast(ex.Message); }
    }

    [RelayCommand]
    public void OpenGitHubReleases()
    {
        string url = _latestUpdateResult?.ReleaseUrl ?? UpdateService.ReleasesPageUrl;
        UpdateService.OpenUrlInBrowser(url);
    }

    public async Task RunStartupUpdateCheckIfEnabledAsync()
    {
        // Strictly honors 100% Offline default: makes ZERO network calls unless user opted in!
        if (!AutoCheckUpdates) return;
        await CheckForUpdatesCoreAsync(silent: true);
    }

    [RelayCommand]
    public async Task CheckForUpdatesAsync() => await CheckForUpdatesCoreAsync(silent: false);

    private async Task CheckForUpdatesCoreAsync(bool silent)
    {
        if (IsCheckingUpdates || IsDownloadingUpdate) return;
        IsCheckingUpdates = true;
        CanDownloadUpdate = false;
        UpdateDownloadPercent = 0;
        UpdateDownloadDetail = string.Empty;
        UpdateStatusText = IsVietnamese ? "Đang kết nối GitHub Releases để kiểm tra bản mới..." : "Checking GitHub Releases for updates...";

        try
        {
            var res = await UpdateService.CheckForUpdateAsync();
            _latestUpdateResult = res;
            _lastUpdateCheckUtc = DateTime.UtcNow;
            SavePersistedSettings();

            if (res.IsUpdateAvailable)
            {
                UpdateLatestVersion = $"v{res.LatestVersion}";
                UpdateReleaseNotes = string.IsNullOrWhiteSpace(res.ReleaseNotes) ? res.ReleaseTitle : res.ReleaseNotes;
                CanDownloadUpdate = !string.IsNullOrWhiteSpace(res.InstallerDownloadUrl) && !string.IsNullOrWhiteSpace(res.ChecksumsDownloadUrl);

                bool skipped = silent && string.Equals(_skippedUpdateVersion, res.LatestVersion, StringComparison.OrdinalIgnoreCase);
                HasUpdateBadge = !skipped;
                UpdateStatusText = IsVietnamese
                    ? $"Có bản cập nhật mới: v{res.LatestVersion} (hiện tại: v{res.CurrentVersion})"
                    : $"Update available: v{res.LatestVersion} (current: v{res.CurrentVersion})";
                if (!silent || !skipped)
                {
                    ShowToast(IsVietnamese
                        ? $"MinPDF Studio v{res.LatestVersion} đã sẵn sàng — mở Cài đặt để cập nhật!"
                        : $"MinPDF Studio v{res.LatestVersion} is available in Settings!");
                }
            }
            else
            {
                HasUpdateBadge = false;
                UpdateLatestVersion = $"v{res.LatestVersion}";
                UpdateReleaseNotes = string.Empty;
                UpdateStatusText = IsVietnamese
                    ? $"Bạn đang dùng phiên bản mới nhất (v{res.CurrentVersion})."
                    : $"You are up to date (v{res.CurrentVersion}).";
                if (!silent) ShowToast(UpdateStatusText);
            }
        }
        catch (Exception ex)
        {
            UpdateStatusText = IsVietnamese
                ? $"Không thể kiểm tra cập nhật (kiểm tra mạng/tường lửa): {ex.Message}"
                : $"Update check failed: {ex.Message}";
            if (!silent) ShowToast(UpdateStatusText);
        }
        finally
        {
            IsCheckingUpdates = false;
        }
    }

    [RelayCommand]
    public void SkipUpdateVersion()
    {
        if (_latestUpdateResult == null) return;
        _skippedUpdateVersion = _latestUpdateResult.LatestVersion;
        HasUpdateBadge = false;
        SavePersistedSettings();
        ShowToast(IsVietnamese ? $"Đã bỏ qua nhắc cập nhật v{_skippedUpdateVersion}" : $"Skipped reminder for v{_skippedUpdateVersion}");
    }

    [RelayCommand]
    public async Task DownloadAndInstallUpdateAsync()
    {
        if (_latestUpdateResult == null || IsDownloadingUpdate) return;
        IsDownloadingUpdate = true;
        UpdateDownloadPercent = 0;
        UpdateStatusText = IsVietnamese ? "Đang tải bộ cài và xác thực SHA-256..." : "Downloading installer & verifying SHA-256...";
        try
        {
            var prog = new Progress<UpdateDownloadProgress>(p =>
            {
                UpdateDownloadPercent = p.Percent;
                UpdateDownloadDetail = $"{DocumentTabViewModel.FormatSize(p.BytesReceived)} / {DocumentTabViewModel.FormatSize(p.TotalBytes)} ({p.Percent:0.#}%)";
            });
            string verifiedPath = await UpdateService.DownloadAndVerifyInstallerAsync(_latestUpdateResult, prog);
            UpdateStatusText = IsVietnamese ? "Xác thực SHA-256 thành công! Đang khởi chạy trình nâng cấp..." : "SHA-256 verified! Launching upgrade installer...";
            UpdateInstallerReadyToLaunch?.Invoke(verifiedPath);
        }
        catch (Exception ex)
        {
            UpdateStatusText = IsVietnamese ? $"Lỗi tải/xác thực bản cập nhật: {ex.Message}" : $"Update download/verification failed: {ex.Message}";
            ShowToast(UpdateStatusText);
        }
        finally
        {
            IsDownloadingUpdate = false;
        }
    }

    private void RefreshCommandPaletteList()
    {
        var vi = IsVietnamese;
        var all = new List<CommandPaletteItem>
        {
            new("open", vi ? "Mở tệp PDF" : "Open PDF File", "Ctrl+O", "open file pdf mo tep"),
            new("sample", vi ? "Tạo tài liệu mẫu 3 trang" : "Create 3-Page Sample PDF", "", "sample demo mau"),
            new("save", vi ? "Lưu tài liệu hiện tại (ISO 32000)" : "Save Active Document", "Ctrl+S", "save luu"),
            new("saveAs", vi ? "Lưu thành bản sao mới..." : "Save As...", "Ctrl+Shift+S", "save as luu ban sao"),
            new("print", vi ? "In tài liệu" : "Print Document", "Ctrl+P", "print in"),
            new("darkPaper", vi ? "Bật/Tắt giấy tối Smart Obsidian" : "Toggle Smart Obsidian Dark Paper", "Ctrl+Shift+D", "dark obsidian paper giay toi"),
            new("splitView", vi ? "Bật/Tắt Split-View so sánh 2 tài liệu" : "Toggle Split-View Comparison", "Ctrl+\\", "split view so sanh"),
            new("layout", vi ? "Chuyển bố cục trang (Cuộn / 1 Trang / 2 Trang)" : "Cycle Page Layout (Scroll / Single / Spread)", "", "layout spread single bo cuc"),
            new("present", vi ? "Trình chiếu toàn màn hình" : "Start Fullscreen Presentation", "F5", "present slideshow trinh chieu"),
            new("security", vi ? "Mở Bảo mật: AES-256, Redaction & Chữ ký số" : "Open Security: AES-256, Redaction & Signatures", "Alt+P", "security encrypt redact sign bao mat ky so"),
            new("tools", vi ? "Nén PDF, Gộp/Tách, Xuất tệp, Watermark & Metadata" : "Compress, Merge/Split, Export, Watermark & Metadata", "Alt+C", "compress merge split export watermark metadata nen gop tach"),
            new("settings", vi ? "Mở Cài Đặt MinPDF Studio" : "Open MinPDF Studio Settings", "Ctrl+,", "settings preferences cai dat cau hinh"),
            new("updates", vi ? "Kiểm tra cập nhật (GitHub Releases)" : "Check for Updates (GitHub Releases)", "", "update upgrade version cap nhat phien ban"),
            new("shortcuts", vi ? "Bảng Tra Cứu Phím Tắt" : "Keyboard Shortcuts Reference", "Ctrl+/ or ?", "shortcuts phim tat help")
        };

        string q = (CommandQuery ?? string.Empty).Trim();
        FilteredCommands.Clear();
        if (q.StartsWith(':')) return;
        foreach (var cmd in all)
        {
            if (string.IsNullOrEmpty(q) ||
                cmd.Label.Contains(q, StringComparison.OrdinalIgnoreCase) ||
                cmd.Keywords.Contains(q, StringComparison.OrdinalIgnoreCase) ||
                cmd.Shortcut.Contains(q, StringComparison.OrdinalIgnoreCase))
            {
                FilteredCommands.Add(cmd);
            }
        }
    }

    private void RefreshShortcutList()
    {
        var vi = IsVietnamese;
        var all = new List<ShortcutRowItem>
        {
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Mở tệp PDF" : "Open PDF", "Ctrl+O"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Lưu tài liệu (ISO 32000 /Annots)" : "Save Document", "Ctrl+S"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Lưu thành bản sao mới" : "Save As...", "Ctrl+Shift+S"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "In tài liệu" : "Print Document", "Ctrl+P"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Đóng tab hiện tại" : "Close Tab", "Ctrl+W"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Chuyển nhanh tab 1–9" : "Jump to Tab 1–9", "Ctrl+1..9"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Mở Bảng Lệnh Nhanh" : "Command Palette", "Ctrl+K"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Cài Đặt & Kiểm tra cập nhật" : "Settings & Check for Updates", "Ctrl+,"),
            new(vi ? "Tệp tin & Tab" : "Files & Tabs", vi ? "Mở Bảng Phím Tắt" : "Keyboard Shortcuts", "Ctrl+/ or ?"),

            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Sao chép văn bản đang chọn" : "Copy Selected Text", "Ctrl+C"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Phóng to / Thu nhỏ / 100%" : "Zoom In / Out / 100%", "Ctrl++ / - / 0"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Vừa chiều rộng / Vừa trang" : "Fit Width / Fit Page", "Ctrl+Shift+1 / 2"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Xoay góc nhìn Trái / Phải 90°" : "Rotate View Left / Right", "Ctrl+Shift+L / R"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Giấy tối thông minh Obsidian" : "Smart Dark Obsidian Paper", "Ctrl+Shift+D"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Bật/Tắt Split-View so sánh" : "Toggle Split-View", "Ctrl+\\"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Tìm kiếm (+Regex) / Kết quả kế" : "Search (+Regex) / Next Match", "Ctrl+F / F3"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Trang trước / Trang sau" : "Previous / Next Page", "[ / ]  or PgUp/Dn"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Bắt đầu trình chiếu toàn màn hình" : "Fullscreen Presentation", "F5"),
            new(vi ? "Xem & Điều hướng" : "View & Navigation", vi ? "Ẩn/Hiện Ngăn Trái / Ngăn Phải" : "Toggle Left / Right Dock", "Ctrl+B / Ctrl+I"),

            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Chọn chữ / Kéo trang" : "Select Text / Hand Pan", "V / H"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Highlight / Gạch chân / Gạch ngang" : "Highlight / Underline / Strike", "M / U / X"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Bút vẽ tay / Cục tẩy" : "Freehand Ink / Eraser", "P / E"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Thêm hộp văn bản Tiếng Việt" : "Add Unicode Text Box", "T"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Hình chữ nhật / Elip / Mũi tên / Đường" : "Rect / Ellipse / Arrow / Line", "R / O / A / L"),
            new(vi ? "Công cụ 1 phím" : "Single-Key Tools", vi ? "Ghi chú / Con dấu / Cắt lề / Che xóa / Đo" : "Note / Stamp / Crop / Redact / Measure", "N / S / C / B / D"),

            new(vi ? "Chỉnh sửa & Bảo mật" : "Editing & Security", vi ? "Hoàn tác / Làm lại" : "Undo / Redo", "Ctrl+Z / Ctrl+Y"),
            new(vi ? "Chỉnh sửa & Bảo mật" : "Editing & Security", vi ? "Xóa đối tượng đang chọn" : "Delete Selected", "Del / Backspace"),
            new(vi ? "Chỉnh sửa & Bảo mật" : "Editing & Security", vi ? "Gắn dấu trang nhanh" : "Quick Bookmark", "Alt+D"),
            new(vi ? "Chỉnh sửa & Bảo mật" : "Editing & Security", vi ? "Studio Nén / Gộp / Tách / Xuất / Layout" : "Studio Compress / Merge / Split / Export", "Alt+C / Alt+M"),
            new(vi ? "Chỉnh sửa & Bảo mật" : "Editing & Security", vi ? "Bảo mật AES-256, Redaction & Chữ ký số" : "Security AES-256, Redact & Signatures", "Alt+P")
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
