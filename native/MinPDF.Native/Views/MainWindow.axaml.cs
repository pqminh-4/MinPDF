using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Platform.Storage;
using Avalonia.Threading;
using MinPDF.Native.Controls;
using MinPDF.Native.Models;
using MinPDF.Native.Services;
using MinPDF.Native.ViewModels;

namespace MinPDF.Native.Views;

public partial class MainWindow : Window
{
    private readonly List<PdfPageSurfaceControl> _pageControls = new();
    private readonly List<PdfPageSurfaceControl> _secondaryPageControls = new();
    private readonly HashSet<PdfPageSurfaceControl> _inFlightRenders = new();
    private readonly object _renderLock = new();
    private CancellationTokenSource? _renderCts;
    private QuickSelectionEventArgs? _pendingSelection;
    private PdfPageSurfaceControl? _pendingSelectionControl;
    private bool _syncingTextBox;
    private WorkspaceViewModel? _boundVm;

    // Hand Pan drag state
    private bool _isPanning;
    private Point _panStartScreen;
    private Vector _panStartOffset;

    // Unsaved-changes confirmation & upgrade installer handoff state
    private DocumentTabViewModel? _pendingCloseTab;
    private bool _pendingWindowClose;
    private bool _allowCloseWithoutPrompt;
    private string? _pendingUpdateInstallerPath;

    private WorkspaceViewModel? Vm => DataContext as WorkspaceViewModel;

    public MainWindow()
    {
        InitializeComponent();

        AddHandler(DragDrop.DragOverEvent, OnWindowDragOver);
        AddHandler(DragDrop.DropEvent, OnWindowDrop);
        AddHandler(KeyDownEvent, OnWindowKeyDown, RoutingStrategies.Tunnel);

        // Hand-pan support directly on the PDF scroll stage
        PdfScrollViewer.AddHandler(PointerPressedEvent, OnStagePointerPressed, RoutingStrategies.Tunnel);
        PdfScrollViewer.AddHandler(PointerMovedEvent, OnStagePointerMoved, RoutingStrategies.Tunnel);
        PdfScrollViewer.AddHandler(PointerReleasedEvent, OnStagePointerReleased, RoutingStrategies.Tunnel);
        PdfScrollViewer.AddHandler(PointerCaptureLostEvent, OnStagePointerCaptureLost, RoutingStrategies.Tunnel);

        DataContextChanged += (_, _) => BindViewModelEvents();
        Opened += (_, _) =>
        {
            UpdateToolButtonHighlights();
            UpdateDockTabHighlights();
            UpdateSettingsTabHighlights();
            UpdateStageMargins();
            // Strictly no-op unless user opted in via Settings (100% Offline by default!)
            _ = Vm?.RunStartupUpdateCheckIfEnabledAsync();
        };
        Closing += OnWindowClosing;
    }

    private void BindViewModelEvents()
    {
        if (_boundVm != null)
        {
            _boundVm.PagesRefreshRequested -= OnPagesRefreshRequested;
            _boundVm.OverlayRefreshRequested -= OnOverlayRefreshRequested;
            _boundVm.JumpToPageRequested -= OnJumpToPageRequested;
            _boundVm.FitZoomRequested -= OnFitZoomRequested;
            _boundVm.PresentationRequested -= OnPresentationRequested;
            _boundVm.PrintRequested -= OnPrintRequested;
            _boundVm.UpdateInstallerReadyToLaunch -= OnUpdateInstallerReadyToLaunch;
            _boundVm.PropertyChanged -= OnVmPropertyChanged;
        }
        _boundVm = Vm;
        if (_boundVm == null) return;

        _boundVm.PagesRefreshRequested += OnPagesRefreshRequested;
        _boundVm.OverlayRefreshRequested += OnOverlayRefreshRequested;
        _boundVm.JumpToPageRequested += OnJumpToPageRequested;
        _boundVm.FitZoomRequested += OnFitZoomRequested;
        _boundVm.PresentationRequested += OnPresentationRequested;
        _boundVm.PrintRequested += OnPrintRequested;
        _boundVm.UpdateInstallerReadyToLaunch += OnUpdateInstallerReadyToLaunch;
        _boundVm.PropertyChanged += OnVmPropertyChanged;
    }

    private void OnUpdateInstallerReadyToLaunch(string installerPath) => Dispatcher.UIThread.Post(() =>
    {
        if (Vm == null) return;
        Vm.SettingsModalOpen = false;
        _pendingUpdateInstallerPath = installerPath;
        if (Vm.Tabs.Any(t => t.IsDirty))
        {
            _pendingWindowClose = true;
            _pendingCloseTab = null;
            Vm.UnsavedConfirmMessage = Vm.IsVietnamese
                ? "Bản cập nhật đã xác thực SHA-256 sẵn sàng. Bạn có thay đổi chưa lưu — lưu trước khi nâng cấp?"
                : "Verified update is ready. You have unsaved changes — save before upgrading?";
            Vm.UnsavedConfirmOpen = true;
            return;
        }
        LaunchPendingUpdateAndClose();
    });

    private void LaunchPendingUpdateAndClose()
    {
        if (!string.IsNullOrWhiteSpace(_pendingUpdateInstallerPath))
        {
            try { UpdateService.LaunchInstallerForUpgrade(_pendingUpdateInstallerPath); }
            catch (Exception ex) { Vm?.ShowToast(ex.Message); return; }
            _pendingUpdateInstallerPath = null;
        }
        _allowCloseWithoutPrompt = true;
        Close();
    }

    private void OnPagesRefreshRequested() => Dispatcher.UIThread.Post(RebuildAndRenderPages);
    private void OnOverlayRefreshRequested() => Dispatcher.UIThread.Post(RefreshPageOverlaysInPlace);
    private void OnJumpToPageRequested(int pageNum) => Dispatcher.UIThread.Post(() => ScrollToLogicalPage(pageNum));
    private void OnFitZoomRequested(string mode) => Dispatcher.UIThread.Post(() => ApplyFitZoom(mode));
    private void OnPresentationRequested() => Dispatcher.UIThread.Post(LaunchPresentation);
    private void OnPrintRequested() => Dispatcher.UIThread.Post(() => _ = PrintActiveDocumentAsync());

    private void OnVmPropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (Vm == null) return;
        if (e.PropertyName is nameof(WorkspaceViewModel.ActiveTool))
        {
            UpdateToolButtonHighlights();
            SyncToolPropsToPageControls();
            PdfScrollViewer.Cursor = Vm.ActiveTool == ActiveTool.Hand ? new Cursor(StandardCursorType.Hand) : Cursor.Default;
        }
        else if (e.PropertyName is nameof(WorkspaceViewModel.LeftDockOpen) or nameof(WorkspaceViewModel.RightDockOpen) or nameof(WorkspaceViewModel.SplitViewEnabled))
        {
            UpdateStageMargins();
            SplitViewBtn.Classes.Set("active", Vm.SplitViewEnabled);
        }
        else if (e.PropertyName is nameof(WorkspaceViewModel.LeftDockTab) or nameof(WorkspaceViewModel.RightDockTab))
        {
            UpdateDockTabHighlights();
        }
        else if (e.PropertyName is nameof(WorkspaceViewModel.ActiveSettingsTab))
        {
            UpdateSettingsTabHighlights();
        }
        else if (e.PropertyName is nameof(WorkspaceViewModel.PasswordModalOpen) && Vm.PasswordModalOpen)
        {
            Dispatcher.UIThread.Post(() => PasswordUnlockInput.Focus());
        }
        else if (e.PropertyName is nameof(WorkspaceViewModel.StrokeColor)
            or nameof(WorkspaceViewModel.FillColor)
            or nameof(WorkspaceViewModel.StrokeWidth)
            or nameof(WorkspaceViewModel.ToolOpacity)
            or nameof(WorkspaceViewModel.ToolDashed))
        {
            SyncToolPropsToPageControls();
        }
    }

    private void UpdateStageMargins()
    {
        if (Vm == null) return;
        double left = Vm.LeftDockOpen ? 246 : 62;
        double right = Vm.SplitViewEnabled ? 20 : (Vm.RightDockOpen ? 308 : 62);
        PagesHostPanel.Margin = new Thickness(left, 66, right, 86);
        SecondaryPagesHostPanel.Margin = new Thickness(18, 66, Vm.RightDockOpen ? 304 : 62, 86);
    }

    private void UpdateSettingsTabHighlights()
    {
        if (Vm == null) return;
        SettingsTabGeneralBtn.Classes.Set("active", Vm.ActiveSettingsTab == SettingsTab.General);
        SettingsTabSystemBtn.Classes.Set("active", Vm.ActiveSettingsTab == SettingsTab.System);
        SettingsTabUpdatesBtn.Classes.Set("active", Vm.ActiveSettingsTab == SettingsTab.Updates);
    }

    private void UpdateToolButtonHighlights()
    {
        if (Vm == null) return;
        (Button Btn, ActiveTool Tool)[] map =
        {
            (ToolSelectBtn, ActiveTool.Select),
            (ToolHandBtn, ActiveTool.Hand),
            (ToolHighlightBtn, ActiveTool.Highlight),
            (ToolUnderlineBtn, ActiveTool.Underline),
            (ToolStrikeBtn, ActiveTool.Strikethrough),
            (ToolSquigglyBtn, ActiveTool.Squiggly),
            (ToolInkBtn, ActiveTool.Ink),
            (ToolAddTextBtn, ActiveTool.AddText),
            (ToolRectBtn, ActiveTool.Rect),
            (ToolEllipseBtn, ActiveTool.Ellipse),
            (ToolArrowBtn, ActiveTool.Arrow),
            (ToolLineBtn, ActiveTool.Line),
            (ToolNoteBtn, ActiveTool.Note),
            (ToolStampBtn, ActiveTool.Stamp),
            (ToolRedactBtn, ActiveTool.Redact),
            (ToolMeasureDistBtn, ActiveTool.MeasureDistance),
            (ToolEraserBtn, ActiveTool.Eraser),
            (ToolCropBtn, ActiveTool.Crop),
        };
        foreach (var (btn, tool) in map)
            btn.Classes.Set("active", Vm.ActiveTool == tool);
    }

    private void UpdateDockTabHighlights()
    {
        if (Vm == null) return;
        LeftThumbTabBtn.Classes.Set("active", Vm.LeftDockTab == LeftDockTab.Thumbnails);
        LeftBookTabBtn.Classes.Set("active", Vm.LeftDockTab == LeftDockTab.Bookmarks);
        LeftAnnotTabBtn.Classes.Set("active", Vm.LeftDockTab == LeftDockTab.Annotations);
        RightPropsTabBtn.Classes.Set("active", Vm.RightDockTab == RightDockTab.Properties);
        RightSearchTabBtn.Classes.Set("active", Vm.RightDockTab == RightDockTab.Search);
        RightSecurityTabBtn.Classes.Set("active", Vm.RightDockTab == RightDockTab.Security);
    }

    private void SyncToolPropsToPageControls()
    {
        if (Vm == null) return;
        foreach (var ctrl in _pageControls)
        {
            ctrl.ActiveTool = Vm.ActiveTool;
            ctrl.StrokeColor = Vm.StrokeColor;
            ctrl.FillColor = Vm.FillColor;
            ctrl.StrokeWidth = Vm.StrokeWidth;
            ctrl.ToolOpacity = Vm.ToolOpacity;
            ctrl.ToolDashed = Vm.ToolDashed;
            ctrl.SelectedItemId = Vm.ActiveTab?.SelectedItemId ?? string.Empty;
        }
    }

    private void DisposeAllPageSurfaceBitmaps()
    {
        foreach (var c in _pageControls) c.DisposeBitmap();
        foreach (var c in _secondaryPageControls) c.DisposeBitmap();
        lock (_renderLock) _inFlightRenders.Clear();
    }

    private void RebuildAndRenderPages()
    {
        _renderCts?.Cancel();
        _renderCts?.Dispose();
        _renderCts = new CancellationTokenSource();

        DisposeAllPageSurfaceBitmaps();
        PagesHostPanel.Children.Clear();
        _pageControls.Clear();
        SecondaryPagesHostPanel.Children.Clear();
        _secondaryPageControls.Clear();
        DismissQuickSelection();

        var tab = Vm?.ActiveTab;
        if (Vm == null || tab == null) return;

        var visiblePages = tab.GetVisiblePages();
        double baseScale = tab.Zoom * 1.15;
        int totalPages = visiblePages.Count;

        // Build primary page layout according to ViewLayoutMode (Continuous / Single / Spread)
        if (Vm.ViewLayout == ViewLayoutMode.Single)
        {
            int idx = Math.Clamp(tab.CurrentPage - 1, 0, Math.Max(0, totalPages - 1));
            if (idx < totalPages)
            {
                var surface = CreatePrimarySurface(tab, visiblePages[idx], idx + 1, totalPages, baseScale);
                _pageControls.Add(surface);
                PagesHostPanel.Children.Add(WrapPageFrame(surface));
            }
        }
        else if (Vm.ViewLayout == ViewLayoutMode.Spread)
        {
            for (int i = 0; i < totalPages; i += 2)
            {
                var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 16, HorizontalAlignment = HorizontalAlignment.Center };
                var leftSurface = CreatePrimarySurface(tab, visiblePages[i], i + 1, totalPages, baseScale);
                _pageControls.Add(leftSurface);
                row.Children.Add(WrapPageFrame(leftSurface));
                if (i + 1 < totalPages)
                {
                    var rightSurface = CreatePrimarySurface(tab, visiblePages[i + 1], i + 2, totalPages, baseScale);
                    _pageControls.Add(rightSurface);
                    row.Children.Add(WrapPageFrame(rightSurface));
                }
                PagesHostPanel.Children.Add(row);
            }
        }
        else
        {
            for (int i = 0; i < totalPages; i++)
            {
                var surface = CreatePrimarySurface(tab, visiblePages[i], i + 1, totalPages, baseScale);
                _pageControls.Add(surface);
                PagesHostPanel.Children.Add(WrapPageFrame(surface));
            }
        }

        // Optional Split-View secondary comparison pane
        if (Vm.SplitViewEnabled && Vm.SecondaryTab != null)
        {
            var secTab = Vm.SecondaryTab;
            var secVis = secTab.GetVisiblePages();
            double secScale = Math.Min(tab.Zoom, 0.72) * 1.1;
            for (int i = 0; i < secVis.Count; i++)
            {
                var desc = secVis[i];
                int rot = (desc.RotationDelta + secTab.ViewRotationDelta + 360) % 360;
                bool swap = rot is 90 or 270;
                var secSurface = new PdfPageSurfaceControl
                {
                    Width = (swap ? desc.HeightPt : desc.WidthPt) * secScale,
                    Height = (swap ? desc.WidthPt : desc.HeightPt) * secScale,
                    PageNumber = i + 1,
                    PageUid = desc.Uid,
                    PageWidthPt = desc.WidthPt,
                    PageHeightPt = desc.HeightPt,
                    TotalPages = secVis.Count,
                    SourcePage = desc.SourcePage,
                    RotationDelta = rot,
                    DocumentHandle = secTab.PdfHandle,
                    IsDarkPaper = Vm.PaperTheme is PaperTheme.Obsidian or PaperTheme.Slate,
                    IsReadOnlySurface = true,
                    PageAnnotations = secTab.Annotations.Where(a => a.PageNumber == i + 1).ToList(),
                    PageTextEdits = secTab.TextEdits.Where(t => t.PageNumber == i + 1).ToList(),
                    Watermark = secTab.Watermark,
                    HeaderFooter = secTab.HeaderFooter
                };
                _secondaryPageControls.Add(secSurface);
                SecondaryPagesHostPanel.Children.Add(WrapPageFrame(secSurface));
            }
        }

        UpdateStageMargins();
        // Virtualized render pass: only render pages within the visible window (±2 buffer)!
        Dispatcher.UIThread.Post(UpdateVisiblePageRendering, DispatcherPriority.Background);
    }

    private Border WrapPageFrame(PdfPageSurfaceControl surface) => new()
    {
        CornerRadius = new CornerRadius(4),
        ClipToBounds = false,
        BoxShadow = Application.Current?.TryGetResource("PdfPageShadow", ActualThemeVariant, out var s) == true && s is BoxShadows bs ? bs : default,
        Child = new Border
        {
            CornerRadius = new CornerRadius(3),
            ClipToBounds = true,
            Background = Brushes.White,
            Child = surface
        }
    };

    private PdfPageSurfaceControl CreatePrimarySurface(
        DocumentTabViewModel tab, PageDescriptorItem desc, int logicalPage, int totalPages, double baseScale)
    {
        int totalRot = (desc.RotationDelta + tab.ViewRotationDelta + 360) % 360;
        bool swap = totalRot is 90 or 270;
        double logicalW = (swap ? desc.HeightPt : desc.WidthPt) * baseScale;
        double logicalH = (swap ? desc.WidthPt : desc.HeightPt) * baseScale;

        var surface = new PdfPageSurfaceControl
        {
            Width = logicalW,
            Height = logicalH,
            PageNumber = logicalPage,
            PageUid = desc.Uid,
            PageWidthPt = desc.WidthPt,
            PageHeightPt = desc.HeightPt,
            TotalPages = totalPages,
            CropMargins = desc.CropMargins,
            Watermark = tab.Watermark,
            HeaderFooter = tab.HeaderFooter,
            SourcePage = desc.SourcePage,
            RotationDelta = totalRot,
            DocumentHandle = tab.PdfHandle,
            IsDarkPaper = Vm!.PaperTheme is PaperTheme.Obsidian or PaperTheme.Slate,
            ActiveTool = Vm.ActiveTool,
            StrokeColor = Vm.StrokeColor,
            FillColor = Vm.FillColor,
            StrokeWidth = Vm.StrokeWidth,
            ToolOpacity = Vm.ToolOpacity,
            ToolDashed = Vm.ToolDashed,
            SelectedItemId = tab.SelectedItemId,
            OverlayRevision = tab.OverlayRevision,
            PageAnnotations = tab.Annotations.Where(a => a.PageNumber == logicalPage).ToList(),
            PageTextEdits = tab.TextEdits.Where(t => t.PageNumber == logicalPage).ToList(),
            SearchHighlights = tab.SearchMatches.Where(m => m.PageNumber == logicalPage).SelectMany(m => m.Rects).ToList()
        };

        surface.AnnotationCommitted += ann =>
        {
            if (string.IsNullOrWhiteSpace(ann.Author) || ann.Author == "MinPDF User")
                ann.Author = Vm.DefaultAuthor;
            tab.AddAnnotation(ann);
            RefreshPageOverlaysInPlace();
            Vm.NotifyInspectorVisibility();
        };
        surface.AnnotationErased += id =>
        {
            tab.RemoveAnnotation(id);
            RefreshPageOverlaysInPlace();
            Vm.NotifyInspectorVisibility();
        };
        surface.TextEditErased += id =>
        {
            tab.RemoveTextEdit(id);
            RefreshPageOverlaysInPlace();
            Vm.NotifyInspectorVisibility();
        };
        surface.AddTextRequested += (pg, uid, pt) =>
        {
            var item = new PdfTextEditItem
            {
                PageUid = uid,
                PageNumber = pg,
                Rect = new NormalizedRect(Math.Clamp(pt.X, 0.03, 0.62), Math.Clamp(pt.Y, 0.03, 0.90), 0.34, 0.075),
                Text = Vm.IsVietnamese ? "Văn bản Tiếng Việt mới" : "New Unicode Text",
                FontFamily = Vm.TextFontFamily,
                FontSize = Vm.TextFontSize,
                Bold = Vm.TextBold,
                Italic = Vm.TextItalic,
                Underline = Vm.TextUnderline,
                Align = Vm.TextAlign,
                ColorHex = Vm.TextColor,
                BackgroundHex = Vm.TextBackgroundColor,
                Opacity = Vm.ToolOpacity
            };
            tab.AddTextEdit(item);
            SyncSelectedItemToInspector(item.Id);
            RefreshPageOverlaysInPlace();
            Vm.RightDockOpen = true;
            Vm.RightDockTab = RightDockTab.Properties;
            SelectedTextContentBox.Focus();
            SelectedTextContentBox.SelectAll();
        };
        surface.CropRequested += (pg, r) =>
        {
            var vis = tab.GetVisiblePages();
            if (pg >= 1 && pg <= vis.Count)
            {
                tab.PushUndoCheckpoint();
                vis[pg - 1].CropMargins = new[] { r.X, r.Y, Math.Max(0, 1 - (r.X + r.Width)), Math.Max(0, 1 - (r.Y + r.Height)) };
                surface.CropMargins = vis[pg - 1].CropMargins;
                tab.IsDirty = true;
                surface.InvalidateVisual();
                Vm.ShowToast(Vm.IsVietnamese ? $"Đã đặt vùng cắt cho trang {pg} (Ctrl+S để áp dụng)" : $"Set crop region for page {pg} (Ctrl+S to apply)");
            }
        };
        surface.ItemSelected += id =>
        {
            tab.SelectedItemId = id ?? string.Empty;
            SyncSelectedItemToInspector(id);
            SyncToolPropsToPageControls();
            Vm.NotifyInspectorVisibility();
        };
        surface.ItemDoubleClicked += id =>
        {
            tab.SelectedItemId = id;
            SyncSelectedItemToInspector(id);
            Vm.RightDockOpen = true;
            Vm.RightDockTab = RightDockTab.Properties;
            if (tab.TextEdits.Any(t => t.Id == id)) SelectedTextContentBox.Focus();
            else if (tab.Annotations.Any(a => a.Id == id)) SelectedAnnotTextBox.Focus();
        };
        surface.ItemDragStarted += _ => tab.PushUndoCheckpoint();
        surface.ItemMoved += (id, dx, dy) =>
        {
            var txt = tab.TextEdits.FirstOrDefault(t => t.Id == id);
            if (txt != null)
            {
                txt.Rect = new NormalizedRect(
                    Math.Clamp(txt.Rect.X + dx, 0, 1 - txt.Rect.Width),
                    Math.Clamp(txt.Rect.Y + dy, 0, 1 - txt.Rect.Height),
                    txt.Rect.Width, txt.Rect.Height);
                tab.IsDirty = true;
                tab.OverlayRevision++;
                RefreshPageOverlaysInPlace();
                return;
            }
            var ann = tab.Annotations.FirstOrDefault(a => a.Id == id);
            if (ann != null)
            {
                if (ann.Rect != null)
                {
                    ann.Rect = new NormalizedRect(
                        Math.Clamp(ann.Rect.X + dx, 0, 1 - ann.Rect.Width),
                        Math.Clamp(ann.Rect.Y + dy, 0, 1 - ann.Rect.Height),
                        ann.Rect.Width, ann.Rect.Height);
                }
                if (ann.Points.Count > 0)
                {
                    for (int k = 0; k < ann.Points.Count; k++)
                    {
                        ann.Points[k] = new NormalizedPoint(
                            Math.Clamp(ann.Points[k].X + dx, 0, 1),
                            Math.Clamp(ann.Points[k].Y + dy, 0, 1));
                    }
                }
                ann.IsModified = true;
                tab.IsDirty = true;
                tab.OverlayRevision++;
                RefreshPageOverlaysInPlace();
            }
        };
        surface.TextSelectionCompleted += (sender, args) =>
        {
            _pendingSelection = args;
            _pendingSelectionControl = sender as PdfPageSurfaceControl;
            PositionQuickSelectionBar(surface, args.AnchorInControl);
            QuickSelectionBar.IsVisible = true;
        };

        return surface;
    }

    private void PositionQuickSelectionBar(PdfPageSurfaceControl surface, Point anchorInSurface)
    {
        var translated = surface.TranslatePoint(anchorInSurface, WorkspaceStageRoot);
        if (!translated.HasValue)
        {
            QuickSelectionBar.Margin = new Thickness(260, 12, 0, 0);
            return;
        }
        double stageW = Math.Max(480, WorkspaceStageRoot.Bounds.Width);
        double stageH = Math.Max(320, WorkspaceStageRoot.Bounds.Height);
        double barW = 420;
        double x = Math.Clamp(translated.Value.X - barW * 0.5, 16, Math.Max(16, stageW - barW - 16));
        double y = Math.Clamp(translated.Value.Y - 46, 58, Math.Max(58, stageH - 80));
        QuickSelectionBar.Margin = new Thickness(x, y, 0, 0);
    }

    /// <summary>
    /// Virtualized viewport rendering: renders ONLY pages in `[visibleStart - 2 .. visibleEnd + 2]`
    /// and disposes offscreen `WriteableBitmap`s outside `±4` pages so 500+ page PDFs stay low-memory!
    /// </summary>
    private void UpdateVisiblePageRendering()
    {
        if (Vm?.ActiveTab == null || _renderCts == null || _renderCts.IsCancellationRequested) return;
        var tab = Vm.ActiveTab;
        var ct = _renderCts.Token;
        double renderScale = Math.Clamp(RenderScaling, 1.0, 2.25);
        var paperTheme = Vm.PaperTheme;

        int centerIdx = Math.Clamp(tab.CurrentPage - 1, 0, Math.Max(0, _pageControls.Count - 1));
        int firstVis = centerIdx;
        int lastVis = centerIdx;

        if (Vm.ViewLayout == ViewLayoutMode.Continuous && _pageControls.Count > 1)
        {
            double topY = PdfScrollViewer.Offset.Y;
            double botY = topY + Math.Max(600, PdfScrollViewer.Viewport.Height);
            double acc = 0;
            bool foundFirst = false;
            for (int i = 0; i < _pageControls.Count; i++)
            {
                double h = _pageControls[i].Height + PagesHostPanel.Spacing;
                if (acc + h >= topY && acc <= botY)
                {
                    if (!foundFirst) { firstVis = i; foundFirst = true; }
                    lastVis = i;
                }
                acc += h;
            }
        }
        else if (Vm.ViewLayout == ViewLayoutMode.Spread)
        {
            firstVis = Math.Max(0, centerIdx - 1);
            lastVis = Math.Min(_pageControls.Count - 1, centerIdx + 2);
        }

        int renderMin = Math.Max(0, firstVis - 2);
        int renderMax = Math.Min(_pageControls.Count - 1, lastVis + 2);
        int keepMin = Math.Max(0, firstVis - 4);
        int keepMax = Math.Min(_pageControls.Count - 1, lastVis + 4);

        var jobs = new List<(PdfPageSurfaceControl Ctrl, PdfiumNative.PdfiumDocumentHandle Handle, int SourceIdx, int PxW, int PxH, int Rot)>();

        for (int i = 0; i < _pageControls.Count; i++)
        {
            var ctrl = _pageControls[i];
            if (i < keepMin || i > keepMax)
            {
                if (ctrl.PageBitmap != null) ctrl.DisposeBitmap();
                continue;
            }
            if (i >= renderMin && i <= renderMax && ctrl.PageBitmap == null && ctrl.SourcePage.HasValue)
            {
                bool shouldQueue;
                lock (_renderLock) shouldQueue = _inFlightRenders.Add(ctrl);
                if (shouldQueue)
                {
                    jobs.Add((ctrl, tab.PdfHandle, ctrl.SourcePage.Value - 1,
                        Math.Max(64, (int)Math.Round(ctrl.Width * renderScale)),
                        Math.Max(64, (int)Math.Round(ctrl.Height * renderScale)),
                        ctrl.RotationDelta));
                }
            }
        }

        // Also render visible slice of secondary Split-View tab if active
        if (Vm.SplitViewEnabled && Vm.SecondaryTab != null && _secondaryPageControls.Count > 0)
        {
            var secTab = Vm.SecondaryTab;
            int secMin = Math.Clamp(renderMin, 0, _secondaryPageControls.Count - 1);
            int secMax = Math.Clamp(renderMax, 0, _secondaryPageControls.Count - 1);
            for (int i = 0; i < _secondaryPageControls.Count; i++)
            {
                var ctrl = _secondaryPageControls[i];
                if (i < Math.Max(0, secMin - 2) || i > Math.Min(_secondaryPageControls.Count - 1, secMax + 2))
                {
                    if (ctrl.PageBitmap != null) ctrl.DisposeBitmap();
                    continue;
                }
                if (i >= secMin && i <= secMax && ctrl.PageBitmap == null && ctrl.SourcePage.HasValue)
                {
                    bool shouldQueue;
                    lock (_renderLock) shouldQueue = _inFlightRenders.Add(ctrl);
                    if (shouldQueue)
                    {
                        jobs.Add((ctrl, secTab.PdfHandle, ctrl.SourcePage.Value - 1,
                            Math.Max(64, (int)Math.Round(ctrl.Width * renderScale)),
                            Math.Max(64, (int)Math.Round(ctrl.Height * renderScale)),
                            ctrl.RotationDelta));
                    }
                }
            }
        }

        if (jobs.Count == 0) return;

        _ = Task.Run(() =>
        {
            foreach (var job in jobs)
            {
                if (ct.IsCancellationRequested) break;
                var bmp = job.Handle.RenderPage(job.SourceIdx, job.PxW, job.PxH, job.Rot, paperTheme);
                lock (_renderLock) _inFlightRenders.Remove(job.Ctrl);
                if (ct.IsCancellationRequested)
                {
                    bmp?.Dispose();
                    break;
                }
                if (bmp != null)
                {
                    Dispatcher.UIThread.Post(() =>
                    {
                        if (ct.IsCancellationRequested) bmp.Dispose();
                        else job.Ctrl.SetPageBitmapAndDisposeOld(bmp);
                    });
                }
            }
        }, ct);
    }

    private void RefreshPageOverlaysInPlace()
    {
        var tab = Vm?.ActiveTab;
        if (tab == null) return;
        foreach (var ctrl in _pageControls)
        {
            int p = ctrl.PageNumber;
            ctrl.PageAnnotations = tab.Annotations.Where(a => a.PageNumber == p).ToList();
            ctrl.PageTextEdits = tab.TextEdits.Where(t => t.PageNumber == p).ToList();
            ctrl.SearchHighlights = tab.SearchMatches.Where(m => m.PageNumber == p).SelectMany(m => m.Rects).ToList();
            ctrl.Watermark = tab.Watermark;
            ctrl.HeaderFooter = tab.HeaderFooter;
            ctrl.SelectedItemId = tab.SelectedItemId;
            ctrl.OverlayRevision = tab.OverlayRevision;
            ctrl.InvalidateVisual();
        }
    }

    private void SyncSelectedItemToInspector(string? id)
    {
        if (Vm == null || Vm.ActiveTab == null) return;
        _syncingTextBox = true;
        Vm.IsSyncingInspector = true;
        try
        {
            var txt = Vm.ActiveTab.TextEdits.FirstOrDefault(t => t.Id == id);
            if (txt != null)
            {
                Vm.TextFontFamily = txt.FontFamily;
                Vm.TextFontSize = txt.FontSize;
                Vm.TextBold = txt.Bold;
                Vm.TextItalic = txt.Italic;
                Vm.TextUnderline = txt.Underline;
                Vm.TextAlign = txt.Align;
                Vm.TextColor = txt.ColorHex;
                Vm.TextBackgroundColor = txt.BackgroundHex;
                SelectedTextContentBox.Text = txt.Text;
                SelectedAnnotTextBox.Text = string.Empty;
            }
            else
            {
                var ann = Vm.ActiveTab.Annotations.FirstOrDefault(a => a.Id == id);
                if (ann != null)
                {
                    Vm.StrokeColor = ann.ColorHex;
                    Vm.FillColor = string.IsNullOrWhiteSpace(ann.FillColorHex) ? "transparent" : ann.FillColorHex;
                    Vm.StrokeWidth = ann.StrokeWidth;
                    Vm.ToolOpacity = ann.Opacity;
                    Vm.ToolDashed = ann.Dashed;
                    SelectedAnnotTextBox.Text = ann.Text;
                }
                else
                {
                    SelectedAnnotTextBox.Text = string.Empty;
                }
                SelectedTextContentBox.Text = string.Empty;
            }
        }
        finally
        {
            _syncingTextBox = false;
            Vm.IsSyncingInspector = false;
        }
    }

    private void ScrollToLogicalPage(int pageNum)
    {
        if (Vm?.ViewLayout != ViewLayoutMode.Continuous)
        {
            RebuildAndRenderPages();
            return;
        }
        int idx = pageNum - 1;
        if (idx < 0 || idx >= _pageControls.Count) return;
        double y = 0;
        for (int i = 0; i < idx; i++)
            y += _pageControls[i].Height + PagesHostPanel.Spacing;
        PdfScrollViewer.Offset = new Vector(PdfScrollViewer.Offset.X, y);
        UpdateVisiblePageRendering();
    }

    private void ApplyFitZoom(string mode)
    {
        if (Vm?.ActiveTab == null) return;
        var vis = Vm.ActiveTab.GetVisiblePages();
        if (vis.Count == 0) return;
        var desc = vis[Math.Clamp(Vm.ActiveTab.CurrentPage - 1, 0, vis.Count - 1)];
        int rot = (desc.RotationDelta + Vm.ActiveTab.ViewRotationDelta + 360) % 360;
        bool swap = rot is 90 or 270;
        double pageW = swap ? desc.HeightPt : desc.WidthPt;
        double pageH = swap ? desc.WidthPt : desc.HeightPt;

        double availW = Math.Max(320, PdfScrollViewer.Viewport.Width - (Vm.LeftDockOpen ? 260 : 80) - (Vm.RightDockOpen ? 310 : 80));
        double availH = Math.Max(320, PdfScrollViewer.Viewport.Height - 110);

        double targetZoom = mode == "page"
            ? Math.Min(availW / (pageW * 1.15), availH / (pageH * 1.15))
            : availW / (pageW * 1.15);

        Vm.ActiveTab.Zoom = Math.Clamp(targetZoom, 0.35, 3.5);
        RebuildAndRenderPages();
    }

    private void LaunchPresentation()
    {
        if (Vm?.ActiveTab == null) return;
        var win = new PresentationWindow(Vm.ActiveTab, Vm.PaperTheme);
        win.ShowDialog(this);
    }

    private async Task PrintActiveDocumentAsync()
    {
        if (Vm?.ActiveTab == null) return;
        try
        {
            var tab = Vm.ActiveTab;
            byte[] bytes = await Task.Run(() => tab.SerializeCurrentBytes());
            string tmpPdf = Path.Combine(Path.GetTempPath(), $"MinPDF-Print-{Guid.NewGuid():N}.pdf");
            await File.WriteAllBytesAsync(tmpPdf, bytes);
            try
            {
                Process.Start(new ProcessStartInfo { FileName = tmpPdf, Verb = "print", UseShellExecute = true });
                Vm.ShowToast(Vm.IsVietnamese ? "Đã gửi tài liệu tới máy in hệ thống" : "Sent document to system printer");
            }
            catch
            {
                Process.Start(new ProcessStartInfo { FileName = tmpPdf, UseShellExecute = true });
                Vm.ShowToast(Vm.IsVietnamese ? "Đã mở hộp thoại in hệ thống" : "Opened PDF for system printing");
            }
        }
        catch (Exception ex)
        {
            Vm.ShowToast(Vm.IsVietnamese ? $"Không thể in tài liệu: {ex.Message}" : $"Print failed: {ex.Message}");
        }
    }

    private void DismissQuickSelection()
    {
        QuickSelectionBar.IsVisible = false;
        _pendingSelection = null;
        _pendingSelectionControl?.ClearLiveSelection();
        _pendingSelectionControl = null;
    }

    // ==================== HAND PAN TOOL (H) ====================
    private void OnStagePointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (Vm?.ActiveTool != ActiveTool.Hand) return;
        if (!e.GetCurrentPoint(PdfScrollViewer).Properties.IsLeftButtonPressed) return;
        _isPanning = true;
        _panStartScreen = e.GetPosition(PdfScrollViewer);
        _panStartOffset = PdfScrollViewer.Offset;
        e.Pointer.Capture(PdfScrollViewer);
        e.Handled = true;
    }

    private void OnStagePointerMoved(object? sender, PointerEventArgs e)
    {
        if (!_isPanning) return;
        var cur = e.GetPosition(PdfScrollViewer);
        double dx = cur.X - _panStartScreen.X;
        double dy = cur.Y - _panStartScreen.Y;
        PdfScrollViewer.Offset = new Vector(Math.Max(0, _panStartOffset.X - dx), Math.Max(0, _panStartOffset.Y - dy));
        e.Handled = true;
    }

    private void OnStagePointerReleased(object? sender, PointerReleasedEventArgs e)
    {
        if (!_isPanning) return;
        _isPanning = false;
        e.Pointer.Capture(null);
        e.Handled = true;
    }

    private void OnStagePointerCaptureLost(object? sender, PointerCaptureLostEventArgs e) => _isPanning = false;

    // ==================== UNSAVED-CHANGES PROTECTION & CLEAN SHUTDOWN ====================
    private void RequestCloseTabWithConfirmation(DocumentTabViewModel tab)
    {
        if (Vm == null) return;
        if (!tab.IsDirty)
        {
            Vm.CloseTab(tab);
            return;
        }
        _pendingCloseTab = tab;
        _pendingWindowClose = false;
        Vm.UnsavedConfirmMessage = Vm.IsVietnamese
            ? $"Tài liệu \"{tab.Name}\" có thay đổi chưa được lưu. Bạn muốn lưu lại trước khi đóng?"
            : $"\"{tab.Name}\" has unsaved changes. Save before closing?";
        Vm.UnsavedConfirmOpen = true;
    }

    private void OnWindowClosing(object? sender, WindowClosingEventArgs e)
    {
        if (!_allowCloseWithoutPrompt && Vm != null && Vm.Tabs.Any(t => t.IsDirty))
        {
            e.Cancel = true;
            _pendingWindowClose = true;
            _pendingCloseTab = null;
            int dirtyCount = Vm.Tabs.Count(t => t.IsDirty);
            Vm.UnsavedConfirmMessage = Vm.IsVietnamese
                ? $"Có {dirtyCount} tài liệu đang có thay đổi chưa được lưu. Bạn muốn lưu trước khi thoát?"
                : $"You have {dirtyCount} unsaved document(s). Save before exiting?";
            Vm.UnsavedConfirmOpen = true;
            return;
        }

        _renderCts?.Cancel();
        _renderCts?.Dispose();
        DisposeAllPageSurfaceBitmaps();
        Vm?.DisposeAllTabs();
        PdfiumNative.Shutdown();
    }

    private void OnUnsavedCancelClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null) Vm.UnsavedConfirmOpen = false;
        _pendingCloseTab = null;
        _pendingWindowClose = false;
        _pendingUpdateInstallerPath = null;
    }

    private void OnUnsavedDiscardClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        Vm.UnsavedConfirmOpen = false;
        if (_pendingWindowClose)
        {
            LaunchPendingUpdateAndClose();
        }
        else if (_pendingCloseTab != null)
        {
            var tab = _pendingCloseTab;
            _pendingCloseTab = null;
            Vm.CloseTab(tab);
        }
    }

    private async void OnUnsavedSaveAndCloseClick(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (Vm == null) return;
            Vm.UnsavedConfirmOpen = false;
            if (_pendingWindowClose)
            {
                foreach (var tab in Vm.Tabs.Where(t => t.IsDirty).ToList())
                {
                    Vm.ActiveTab = tab;
                    if (!await SavePdfInteractiveAsync(saveAs: false)) return;
                }
                LaunchPendingUpdateAndClose();
            }
            else if (_pendingCloseTab != null)
            {
                var tab = _pendingCloseTab;
                _pendingCloseTab = null;
                Vm.ActiveTab = tab;
                if (await SavePdfInteractiveAsync(saveAs: false))
                    Vm.CloseTab(tab);
            }
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    // ==================== GLOBAL KEYBOARD SHORTCUTS ====================
    private async void OnWindowKeyDown(object? sender, KeyEventArgs e)
    {
        try
        {
            if (Vm == null) return;

            bool mod = e.KeyModifiers.HasFlag(KeyModifiers.Control) || e.KeyModifiers.HasFlag(KeyModifiers.Meta);
            bool shift = e.KeyModifiers.HasFlag(KeyModifiers.Shift);
            bool alt = e.KeyModifiers.HasFlag(KeyModifiers.Alt);
            bool isEditingText = FocusManager?.GetFocusedElement() is TextBox;

            if (e.Key == Key.Escape)
            {
                if (Vm.HasOpenModal)
                {
                    Vm.CommandPaletteOpen = false;
                    Vm.ShortcutsModalOpen = false;
                    Vm.ToolsModalOpen = false;
                    if (!Vm.IsDownloadingUpdate) Vm.SettingsModalOpen = false;
                    Vm.CancelPasswordUnlock();
                    Vm.UnsavedConfirmOpen = false;
                    e.Handled = true;
                    return;
                }
                if (QuickSelectionBar.IsVisible)
                {
                    DismissQuickSelection();
                    e.Handled = true;
                    return;
                }
                if (!isEditingText && Vm.ActiveTab != null)
                {
                    if (!string.IsNullOrEmpty(Vm.ActiveTab.SelectedItemId))
                    {
                        Vm.ActiveTab.SelectedItemId = string.Empty;
                        SyncToolPropsToPageControls();
                        Vm.NotifyInspectorVisibility();
                        e.Handled = true;
                        return;
                    }
                    if (Vm.ActiveTool != ActiveTool.Select)
                    {
                        Vm.SelectTool(ActiveTool.Select);
                        e.Handled = true;
                        return;
                    }
                }
            }

            // Block background shortcuts while any modal is open!
            if (Vm.HasOpenModal) return;

            if (e.Key == Key.F5 && Vm.HasActiveDocument && !isEditingText)
            {
                e.Handled = true;
                LaunchPresentation();
                return;
            }

            if (mod && e.Key == Key.C && !isEditingText && _pendingSelection != null && Clipboard != null)
            {
                e.Handled = true;
                await Clipboard.SetTextAsync(_pendingSelection.SelectedText);
                Vm.ShowToast(Vm.IsVietnamese ? "Đã sao chép văn bản đang chọn" : "Copied selected text");
                return;
            }

            if (mod && e.Key == Key.P && Vm.HasActiveDocument)
            {
                e.Handled = true;
                await PrintActiveDocumentAsync();
                return;
            }

            if (mod && e.Key == Key.OemPipe && Vm.HasActiveDocument)
            {
                e.Handled = true;
                Vm.ToggleSplitView();
                return;
            }

            if ((mod && e.Key == Key.OemQuestion) || (!mod && !alt && !isEditingText && shift && e.Key == Key.OemQuestion))
            {
                Vm.ShortcutsModalOpen = !Vm.ShortcutsModalOpen;
                if (Vm.ShortcutsModalOpen) Dispatcher.UIThread.Post(() => ShortcutsSearchBox.Focus());
                e.Handled = true;
                return;
            }

            if (mod && e.Key == Key.OemComma)
            {
                Vm.SettingsModalOpen = !Vm.SettingsModalOpen;
                UpdateSettingsTabHighlights();
                e.Handled = true;
                return;
            }

            if (mod && e.Key == Key.K)
            {
                Vm.CommandPaletteOpen = !Vm.CommandPaletteOpen;
                if (Vm.CommandPaletteOpen)
                {
                    Vm.CommandQuery = string.Empty;
                    Dispatcher.UIThread.Post(() => CommandPaletteInput.Focus());
                }
                e.Handled = true;
                return;
            }

            if (mod && e.Key == Key.G && Vm.HasActiveDocument)
            {
                Vm.CommandPaletteOpen = true;
                Vm.CommandQuery = ":";
                Dispatcher.UIThread.Post(() =>
                {
                    CommandPaletteInput.Focus();
                    CommandPaletteInput.CaretIndex = 1;
                });
                e.Handled = true;
                return;
            }

            if (mod && e.Key == Key.O)
            {
                e.Handled = true;
                await OpenPdfDialogAsync();
                return;
            }

            if (mod && e.Key == Key.S && Vm.HasActiveDocument)
            {
                e.Handled = true;
                await SavePdfInteractiveAsync(saveAs: shift);
                return;
            }

            if (mod && e.Key == Key.F && Vm.HasActiveDocument)
            {
                e.Handled = true;
                Vm.RightDockOpen = true;
                Vm.RightDockTab = RightDockTab.Search;
                Dispatcher.UIThread.Post(() => { SearchInputBox.Focus(); SearchInputBox.SelectAll(); });
                return;
            }

            if (e.Key == Key.F3 && Vm.HasActiveDocument)
            {
                e.Handled = true;
                Vm.CycleSearchMatch(shift ? -1 : 1);
                return;
            }

            if (mod && e.Key == Key.W && Vm.ActiveTab != null)
            {
                e.Handled = true;
                RequestCloseTabWithConfirmation(Vm.ActiveTab);
                return;
            }

            if (mod && !shift && !alt && e.Key >= Key.D1 && e.Key <= Key.D9)
            {
                int idx = e.Key - Key.D1;
                if (idx < Vm.Tabs.Count) { Vm.ActiveTab = Vm.Tabs[idx]; e.Handled = true; }
                return;
            }

            if (mod && shift && Vm.HasActiveDocument)
            {
                if (e.Key == Key.D1) { Vm.FitWidth(); e.Handled = true; return; }
                if (e.Key == Key.D2) { Vm.FitPage(); e.Handled = true; return; }
                if (e.Key == Key.L) { Vm.RotateViewLeft(); e.Handled = true; return; }
                if (e.Key == Key.R) { Vm.RotateViewRight(); e.Handled = true; return; }
                if (e.Key == Key.D) { Vm.ToggleSmartDarkPaper(); e.Handled = true; return; }
            }

            if (mod && !isEditingText && Vm.HasActiveDocument)
            {
                if (e.Key == Key.B) { Vm.LeftDockOpen = !Vm.LeftDockOpen; e.Handled = true; return; }
                if (e.Key == Key.I) { Vm.RightDockOpen = !Vm.RightDockOpen; e.Handled = true; return; }
                if (e.Key == Key.Z) { if (shift) Vm.Redo(); else Vm.Undo(); e.Handled = true; return; }
                if (e.Key == Key.Y) { Vm.Redo(); e.Handled = true; return; }
                if (e.Key is Key.OemPlus or Key.Add) { Vm.ZoomIn(); e.Handled = true; return; }
                if (e.Key is Key.OemMinus or Key.Subtract) { Vm.ZoomOut(); e.Handled = true; return; }
                if (e.Key is Key.D0 or Key.NumPad0) { Vm.ZoomReset(); e.Handled = true; return; }
            }

            if (alt && !mod && !isEditingText)
            {
                if (e.Key == Key.C || e.Key == Key.M) { Vm.ToolsModalOpen = true; e.Handled = true; return; }
                if (e.Key == Key.P && Vm.HasActiveDocument) { Vm.RightDockOpen = true; Vm.RightDockTab = RightDockTab.Security; e.Handled = true; return; }
                if (e.Key == Key.D && Vm.HasActiveDocument) { Vm.AddQuickBookmark(); e.Handled = true; return; }
            }

            if (isEditingText || !Vm.HasActiveDocument || mod || alt) return;

            switch (e.Key)
            {
                case Key.OemOpenBrackets:
                case Key.PageUp:
                    Vm.PrevPage(); e.Handled = true; return;
                case Key.OemCloseBrackets:
                case Key.PageDown:
                    Vm.NextPage(); e.Handled = true; return;
                case Key.Home:
                    Vm.JumpToPage(1); e.Handled = true; return;
                case Key.End:
                    Vm.JumpToPage(Vm.ActiveTab!.VisiblePageCount); e.Handled = true; return;
                case Key.Delete:
                case Key.Back:
                    if (!string.IsNullOrEmpty(Vm.ActiveTab?.SelectedItemId)) { Vm.DeleteSelectedObject(); e.Handled = true; }
                    return;
            }

            if (shift) return;

            ActiveTool? mapped = e.Key switch
            {
                Key.V => ActiveTool.Select,
                Key.H => ActiveTool.Hand,
                Key.M => ActiveTool.Highlight,
                Key.U => ActiveTool.Underline,
                Key.X => ActiveTool.Strikethrough,
                Key.P => ActiveTool.Ink,
                Key.E => ActiveTool.Eraser,
                Key.T => ActiveTool.AddText,
                Key.R => ActiveTool.Rect,
                Key.O => ActiveTool.Ellipse,
                Key.A => ActiveTool.Arrow,
                Key.L => ActiveTool.Line,
                Key.N => ActiveTool.Note,
                Key.S => ActiveTool.Stamp,
                Key.B => ActiveTool.Redact,
                Key.D => ActiveTool.MeasureDistance,
                Key.C => ActiveTool.Crop,
                _ => null
            };
            if (mapped.HasValue)
            {
                Vm.SelectTool(mapped.Value);
                e.Handled = true;
            }
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    // ==================== FILE DIALOGS, EXPORT & DRAG-DROP ====================
    private async Task OpenPdfDialogAsync()
    {
        if (Vm == null) return;
        var files = await StorageProvider.OpenFilePickerAsync(new FilePickerOpenOptions
        {
            Title = Vm.IsVietnamese ? "Mở tệp PDF" : "Open PDF File(s)",
            AllowMultiple = true,
            FileTypeFilter = new[] { new FilePickerFileType("PDF Documents") { Patterns = new[] { "*.pdf" } } }
        });
        foreach (var file in files)
        {
            var path = file.TryGetLocalPath();
            if (!string.IsNullOrWhiteSpace(path)) await Vm.OpenFileFromPathAsync(path);
        }
    }

    private async Task<bool> SavePdfInteractiveAsync(bool saveAs)
    {
        if (Vm?.ActiveTab == null) return false;
        string? path = saveAs ? null : Vm.ActiveTab.FilePath;
        if (string.IsNullOrWhiteSpace(path))
        {
            var picked = await StorageProvider.SaveFilePickerAsync(new FilePickerSaveOptions
            {
                Title = Vm.IsVietnamese ? "Lưu tệp PDF" : "Save PDF As",
                SuggestedFileName = Vm.ActiveTab.Name,
                DefaultExtension = "pdf",
                FileTypeChoices = new[] { new FilePickerFileType("PDF Document") { Patterns = new[] { "*.pdf" } } }
            });
            path = picked?.TryGetLocalPath();
        }
        if (string.IsNullOrWhiteSpace(path)) return false;
        return await Vm.SaveActiveDocumentAsync(path);
    }

    private async void OnLoadP12Click(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (Vm == null) return;
            var files = await StorageProvider.OpenFilePickerAsync(new FilePickerOpenOptions
            {
                Title = Vm.IsVietnamese ? "Chọn chứng thư số (.p12 / .pfx)" : "Select PKCS#12 Certificate (.p12 / .pfx)",
                AllowMultiple = false,
                FileTypeFilter = new[] { new FilePickerFileType("PKCS#12 Certificate") { Patterns = new[] { "*.p12", "*.pfx" } } }
            });
            var path = files.FirstOrDefault()?.TryGetLocalPath();
            if (!string.IsNullOrWhiteSpace(path) && File.Exists(path))
            {
                Vm.LoadedP12Bytes = await File.ReadAllBytesAsync(path);
                Vm.SignP12Label = Path.GetFileName(path);
                Vm.ShowToast(Vm.IsVietnamese ? $"Đã nạp chứng thư: {Vm.SignP12Label}" : $"Loaded certificate: {Vm.SignP12Label}");
            }
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    private async void OnExportImagesClick(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (Vm?.ActiveTab == null || sender is not Button btn || btn.Tag is not string fmt) return;
            var folders = await StorageProvider.OpenFolderPickerAsync(new FolderPickerOpenOptions
            {
                Title = Vm.IsVietnamese ? "Chọn thư mục xuất ảnh từng trang" : "Choose output folder for exported page images",
                AllowMultiple = false
            });
            var dir = folders.FirstOrDefault()?.TryGetLocalPath();
            if (string.IsNullOrWhiteSpace(dir)) return;

            var tab = Vm.ActiveTab;
            var vis = tab.GetVisiblePages();
            bool asJpg = fmt.Equals("jpg", StringComparison.OrdinalIgnoreCase);
            string ext = asJpg ? "jpg" : "png";
            string stem = Path.GetFileNameWithoutExtension(tab.Name);
            var theme = Vm.PaperTheme;

            await Task.Run(() =>
            {
                for (int i = 0; i < vis.Count; i++)
                {
                    int pg = i + 1;
                    var imgBytes = SkiaPdfOverlayService.ExportPageToImage(
                        tab.PdfHandle, vis[i], tab.ViewRotationDelta, theme,
                        tab.Annotations.Where(a => a.PageNumber == pg).ToList(),
                        tab.TextEdits.Where(t => t.PageNumber == pg).ToList(),
                        dpi: 150, asJpeg: asJpg);
                    File.WriteAllBytes(Path.Combine(dir, $"{stem}_page_{pg:000}.{ext}"), imgBytes);
                }
            });
            Vm.ToolsModalOpen = false;
            Vm.ShowToast(Vm.IsVietnamese ? $"Đã xuất {vis.Count} ảnh {ext.ToUpperInvariant()} vào {dir}" : $"Exported {vis.Count} {ext.ToUpperInvariant()} image(s)");
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    private async void OnExportTextClick(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (Vm?.ActiveTab == null || sender is not Button btn || btn.Tag is not string fmt) return;
            var tab = Vm.ActiveTab;
            string stem = Path.GetFileNameWithoutExtension(tab.Name);
            var picked = await StorageProvider.SaveFilePickerAsync(new FilePickerSaveOptions
            {
                Title = Vm.IsVietnamese ? $"Xuất tài liệu sang {fmt.ToUpperInvariant()}" : $"Export to {fmt.ToUpperInvariant()}",
                SuggestedFileName = $"{stem}.{fmt}",
                DefaultExtension = fmt
            });
            var path = picked?.TryGetLocalPath();
            if (string.IsNullOrWhiteSpace(path)) return;

            var vis = tab.GetVisiblePages();
            var txts = tab.TextEdits.ToList();
            string content = await Task.Run(() => SkiaPdfOverlayService.ExportDocumentText(tab.PdfHandle, vis, txts, fmt));
            await File.WriteAllTextAsync(path, content);
            Vm.ToolsModalOpen = false;
            Vm.ShowToast(Vm.IsVietnamese ? $"Đã xuất: {Path.GetFileName(path)}" : $"Exported: {Path.GetFileName(path)}");
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    private void OnWindowDragOver(object? sender, DragEventArgs e) =>
        e.DragEffects = e.DataTransfer.Contains(DataFormat.File) ? DragDropEffects.Copy : DragDropEffects.None;

    private async void OnWindowDrop(object? sender, DragEventArgs e)
    {
        try
        {
            if (Vm == null || !e.DataTransfer.Contains(DataFormat.File)) return;
            var items = e.DataTransfer.TryGetFiles();
            if (items == null) return;
            foreach (var item in items)
            {
                var path = item.TryGetLocalPath();
                if (!string.IsNullOrWhiteSpace(path) && path.EndsWith(".pdf", StringComparison.OrdinalIgnoreCase))
                    await Vm.OpenFileFromPathAsync(path);
            }
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    // ==================== TITLEBAR & WINDOW CONTROLS ====================
    private void OnTitleBarPointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (e.Handled) return;
        if (e.GetCurrentPoint(this).Properties.IsLeftButtonPressed && e.Source is Border or Grid or StackPanel or TextBlock)
        {
            if (e.ClickCount == 2) WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
            else BeginMoveDrag(e);
        }
    }

    private void OnMinimizeClick(object? sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;
    private void OnMaximizeClick(object? sender, RoutedEventArgs e) => WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
    private void OnCloseWindowClick(object? sender, RoutedEventArgs e) => Close();

    // ==================== UI EVENT HANDLERS ====================
    private async void OnOpenPdfClick(object? sender, RoutedEventArgs e) { try { await OpenPdfDialogAsync(); } catch (Exception ex) { Vm?.ShowToast(ex.Message); } }
    private async void OnOpenPdfPortalPressed(object? sender, PointerPressedEventArgs e) { try { await OpenPdfDialogAsync(); } catch (Exception ex) { Vm?.ShowToast(ex.Message); } }
    private async void OnSavePdfClick(object? sender, RoutedEventArgs e) { try { await SavePdfInteractiveAsync(false); } catch (Exception ex) { Vm?.ShowToast(ex.Message); } }

    private async void OnOpenRecentClick(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (Vm != null && sender is Button b && b.Tag is string path) await Vm.OpenFileFromPathAsync(path);
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    private async void OnMergeExternalClick(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (Vm == null) return;
            var files = await StorageProvider.OpenFilePickerAsync(new FilePickerOpenOptions
            {
                Title = Vm.IsVietnamese ? "Chọn từ 2 tệp PDF để gộp bằng Rust" : "Select 2+ PDF files to merge",
                AllowMultiple = true,
                FileTypeFilter = new[] { new FilePickerFileType("PDF") { Patterns = new[] { "*.pdf" } } }
            });
            var paths = files.Select(f => f.TryGetLocalPath()).Where(p => !string.IsNullOrWhiteSpace(p)).Cast<string>().ToList();
            if (paths.Count >= 2) await Vm.MergeExternalFilesAsync(paths);
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    private void OnTabChipPressed(object? sender, PointerPressedEventArgs e)
    {
        // Stop bubbling so clicking a document tab NEVER drags the window!
        e.Handled = true;
        if (Vm != null && sender is Border b && b.Tag is DocumentTabViewModel tab)
            Vm.ActiveTab = tab;
    }

    private void OnCloseTabClick(object? sender, RoutedEventArgs e)
    {
        e.Handled = true;
        if (Vm != null && sender is Button b && b.Tag is DocumentTabViewModel tab)
            RequestCloseTabWithConfirmation(tab);
    }

    private void OnToolClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string name && Enum.TryParse<ActiveTool>(name, out var tool))
            Vm.SelectTool(tool);
    }

    private void OnLeftTabClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string name && Enum.TryParse<LeftDockTab>(name, out var tab))
            Vm.LeftDockTab = tab;
    }

    private void OnRightTabClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string name && Enum.TryParse<RightDockTab>(name, out var tab))
            Vm.RightDockTab = tab;
    }

    private void OnToggleLeftDockClick(object? sender, RoutedEventArgs e) { if (Vm != null) Vm.LeftDockOpen = !Vm.LeftDockOpen; }
    private void OnToggleRightDockClick(object? sender, RoutedEventArgs e) { if (Vm != null) Vm.RightDockOpen = !Vm.RightDockOpen; }

    private void OnOpenSearchClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        Vm.RightDockOpen = true;
        Vm.RightDockTab = RightDockTab.Search;
        Dispatcher.UIThread.Post(() => SearchInputBox.Focus());
    }

    private void OnOpenSecurityClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        Vm.RightDockOpen = true;
        Vm.RightDockTab = RightDockTab.Security;
    }

    private void OnOpenToolsModalClick(object? sender, RoutedEventArgs e) { if (Vm != null) Vm.ToolsModalOpen = true; }
    private void OnOpenSettingsClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        Vm.SettingsModalOpen = true;
        UpdateSettingsTabHighlights();
    }
    private void OnSettingsTabClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string name && Enum.TryParse<SettingsTab>(name, out var tab))
            Vm.ActiveSettingsTab = tab;
    }
    private void OnOpenShortcutsClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        Vm.ShortcutsModalOpen = true;
        Dispatcher.UIThread.Post(() => ShortcutsSearchBox.Focus());
    }

    private void OnThumbnailPressed(object? sender, PointerPressedEventArgs e)
    {
        if (Vm != null && sender is Border b && b.Tag is int pg) Vm.JumpToPage(pg);
    }

    private void OnMoveThumbUpClick(object? sender, RoutedEventArgs e) { e.Handled = true; if (Vm != null && sender is Button b && b.Tag is int pg) Vm.MoveLogicalPage(pg, -1); }
    private void OnMoveThumbDownClick(object? sender, RoutedEventArgs e) { e.Handled = true; if (Vm != null && sender is Button b && b.Tag is int pg) Vm.MoveLogicalPage(pg, 1); }
    private void OnDuplicateThumbPageClick(object? sender, RoutedEventArgs e) { e.Handled = true; if (Vm != null && sender is Button b && b.Tag is int pg) Vm.DuplicateLogicalPage(pg); }
    private void OnRotateThumbPageClick(object? sender, RoutedEventArgs e) { e.Handled = true; if (Vm != null && sender is Button b && b.Tag is int pg) Vm.RotateLogicalPage(pg, 90); }
    private void OnDeleteThumbPageClick(object? sender, RoutedEventArgs e) { e.Handled = true; if (Vm != null && sender is Button b && b.Tag is int pg) Vm.DeleteLogicalPage(pg); }

    private void OnInsertBlankPageClick(object? sender, RoutedEventArgs e) => Vm?.InsertBlankPageAfterCurrent();
    private void OnAddQuickBookmarkClick(object? sender, RoutedEventArgs e) => Vm?.AddQuickBookmark();
    private void OnBookmarkClick(object? sender, RoutedEventArgs e) { if (Vm != null && sender is Button b && b.Tag is int pg) Vm.JumpToPage(pg); }

    private void OnAnnotationCardPressed(object? sender, PointerPressedEventArgs e)
    {
        if (Vm?.ActiveTab != null && sender is Border b && b.Tag is PdfAnnotationItem ann)
        {
            Vm.ActiveTab.SelectedItemId = ann.Id;
            Vm.JumpToPage(ann.PageNumber);
            SyncSelectedItemToInspector(ann.Id);
            SyncToolPropsToPageControls();
            Vm.NotifyInspectorVisibility();
        }
    }

    private void OnDeleteAnnotationClick(object? sender, RoutedEventArgs e)
    {
        e.Handled = true;
        if (Vm?.ActiveTab != null && sender is Button b && b.Tag is string id)
        {
            Vm.ActiveTab.RemoveAnnotation(id);
            RefreshPageOverlaysInPlace();
            Vm.NotifyInspectorVisibility();
        }
    }

    private void OnColorOrbClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string hex) { Vm.StrokeColor = hex; Vm.ApplyStyleToSelected(pushUndo: true); }
    }

    private void OnFillColorOrbClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string hex) { Vm.FillColor = hex; Vm.ApplyStyleToSelected(pushUndo: true); }
    }

    private void OnTextColorOrbClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string hex) { Vm.TextColor = hex; Vm.ApplyStyleToSelected(pushUndo: true); }
    }

    private void OnTextAlignClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string align) { Vm.TextAlign = align; Vm.ApplyStyleToSelected(pushUndo: true); }
    }

    private void OnInspectorStyleSliderChanged(object? sender, AvaloniaPropertyChangedEventArgs e)
    {
        if (e.Property == Slider.ValueProperty) Vm?.ApplyStyleToSelected();
    }

    private void OnInspectorDashedChanged(object? sender, RoutedEventArgs e) => Vm?.ApplyStyleToSelected(pushUndo: true);
    private void OnFontStyleChanged(object? sender, SelectionChangedEventArgs e) => Vm?.ApplyStyleToSelected(pushUndo: true);
    private void OnTextToggleStyleClick(object? sender, RoutedEventArgs e) => Vm?.ApplyStyleToSelected(pushUndo: true);
    private void OnDeleteSelectedClick(object? sender, RoutedEventArgs e) => Vm?.DeleteSelectedObject();

    private void OnSelectedTextContentChanged(object? sender, TextChangedEventArgs e)
    {
        if (_syncingTextBox || Vm?.ActiveTab == null) return;
        var txt = Vm.ActiveTab.TextEdits.FirstOrDefault(t => t.Id == Vm.ActiveTab.SelectedItemId);
        if (txt != null)
        {
            txt.Text = SelectedTextContentBox.Text ?? string.Empty;
            Vm.ActiveTab.IsDirty = true;
            Vm.ActiveTab.OverlayRevision++;
            RefreshPageOverlaysInPlace();
        }
    }

    private void OnSelectedAnnotTextChanged(object? sender, TextChangedEventArgs e)
    {
        if (_syncingTextBox || Vm?.ActiveTab == null) return;
        var ann = Vm.ActiveTab.Annotations.FirstOrDefault(a => a.Id == Vm.ActiveTab.SelectedItemId);
        if (ann != null)
        {
            ann.Text = SelectedAnnotTextBox.Text ?? string.Empty;
            ann.IsModified = true;
            Vm.ActiveTab.IsDirty = true;
            Vm.ActiveTab.OverlayRevision++;
            RefreshPageOverlaysInPlace();
        }
    }

    private void OnSearchBoxKeyDown(object? sender, KeyEventArgs e)
    {
        if (e.Key == Key.Enter) { _ = Vm?.RunSearchAsync(); e.Handled = true; }
    }

    private void OnSearchResultClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is int pg) Vm.JumpToPage(pg);
    }

    private void OnPasswordUnlockKeyDown(object? sender, KeyEventArgs e)
    {
        if (e.Key == Key.Enter && Vm != null) { Vm.SubmitPasswordUnlock(); e.Handled = true; }
    }

    // Quick Selection Floating Pill Actions
    private void ApplyQuickSelectionMarkup(AnnotationKind kind, string colorHex, double opacity)
    {
        if (Vm?.ActiveTab == null || _pendingSelection == null) return;
        if (kind == AnnotationKind.Redact)
        {
            foreach (var r in _pendingSelection.Rects)
            {
                Vm.ActiveTab.AddAnnotation(new PdfAnnotationItem
                {
                    PageUid = _pendingSelection.PageUid,
                    PageNumber = _pendingSelection.PageNumber,
                    Kind = AnnotationKind.Redact,
                    ColorHex = "#000000",
                    Opacity = 1.0,
                    Rect = r,
                    Text = "[REDACTED]"
                });
            }
        }
        else
        {
            Vm.ActiveTab.AddAnnotation(new PdfAnnotationItem
            {
                PageUid = _pendingSelection.PageUid,
                PageNumber = _pendingSelection.PageNumber,
                Kind = kind,
                ColorHex = colorHex,
                Opacity = opacity,
                StrokeWidth = 2.0,
                QuadRects = new List<NormalizedRect>(_pendingSelection.Rects),
                Text = _pendingSelection.SelectedText
            });
        }
        DismissQuickSelection();
        RefreshPageOverlaysInPlace();
    }

    private void OnQuickHighlightClick(object? sender, RoutedEventArgs e) => ApplyQuickSelectionMarkup(AnnotationKind.Highlight, "#F59E0B", 0.42);
    private void OnQuickUnderlineClick(object? sender, RoutedEventArgs e) => ApplyQuickSelectionMarkup(AnnotationKind.Underline, "#60A5FA", 0.90);
    private void OnQuickStrikeClick(object? sender, RoutedEventArgs e) => ApplyQuickSelectionMarkup(AnnotationKind.Strikethrough, "#F43F5E", 0.90);
    private void OnQuickRedactClick(object? sender, RoutedEventArgs e) => ApplyQuickSelectionMarkup(AnnotationKind.Redact, "#000000", 1.0);
    private async void OnQuickCopyClick(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (_pendingSelection != null && Clipboard != null)
            {
                await Clipboard.SetTextAsync(_pendingSelection.SelectedText);
                Vm?.ShowToast(Vm.IsVietnamese ? "Đã sao chép đoạn văn bản" : "Copied selected text");
            }
            DismissQuickSelection();
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }
    private void OnDismissQuickSelectionClick(object? sender, RoutedEventArgs e) => DismissQuickSelection();

    // Smooth Ctrl+Wheel Zoom & Virtualized Scroll Tracking (+ Synced Split-View Scroll!)
    private void OnViewportWheelChanged(object? sender, PointerWheelEventArgs e)
    {
        if (Vm?.ActiveTab == null) return;
        if (e.KeyModifiers.HasFlag(KeyModifiers.Control))
        {
            if (e.Delta.Y > 0) Vm.ZoomIn();
            else if (e.Delta.Y < 0) Vm.ZoomOut();
            e.Handled = true;
        }
    }

    private void OnViewportScrollChanged(object? sender, ScrollChangedEventArgs e)
    {
        if (Vm?.ActiveTab == null || _pageControls.Count == 0) return;

        if (Vm.ViewLayout == ViewLayoutMode.Continuous)
        {
            double midY = PdfScrollViewer.Offset.Y + PdfScrollViewer.Viewport.Height * 0.35;
            double acc = 0;
            for (int i = 0; i < _pageControls.Count; i++)
            {
                double next = acc + _pageControls[i].Height + PagesHostPanel.Spacing;
                if (midY <= next || i == _pageControls.Count - 1)
                {
                    if (Vm.ActiveTab.CurrentPage != i + 1)
                        Vm.ActiveTab.UpdateCurrentPageHighlight(i + 1);
                    break;
                }
                acc = next;
            }
        }

        if (Vm.SplitViewEnabled && PdfScrollViewer.Extent.Height > 1 && SecondaryScrollViewer.Extent.Height > 1)
        {
            double ratio = PdfScrollViewer.Offset.Y / Math.Max(1, PdfScrollViewer.Extent.Height - PdfScrollViewer.Viewport.Height);
            double secTarget = Math.Clamp(ratio, 0, 1) * Math.Max(0, SecondaryScrollViewer.Extent.Height - SecondaryScrollViewer.Viewport.Height);
            SecondaryScrollViewer.Offset = new Vector(SecondaryScrollViewer.Offset.X, secTarget);
        }

        UpdateVisiblePageRendering();
    }

    // Modal / Command Palette Actions
    private void OnDismissModalsPressed(object? sender, PointerPressedEventArgs e)
    {
        if (Vm == null) return;
        Vm.CommandPaletteOpen = false;
        Vm.ShortcutsModalOpen = false;
        Vm.ToolsModalOpen = false;
        if (!Vm.IsDownloadingUpdate) Vm.SettingsModalOpen = false;
    }

    private void OnSwallowModalClick(object? sender, PointerPressedEventArgs e) => e.Handled = true;
    private void OnCloseOverlaysClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        Vm.CommandPaletteOpen = false;
        Vm.ShortcutsModalOpen = false;
        Vm.ToolsModalOpen = false;
        if (!Vm.IsDownloadingUpdate) Vm.SettingsModalOpen = false;
    }

    private async Task ExecutePaletteCommandAsync(string id)
    {
        if (Vm == null) return;
        Vm.CommandPaletteOpen = false;
        switch (id)
        {
            case "open": await OpenPdfDialogAsync(); break;
            case "sample": Vm.OpenSampleDocument(); break;
            case "save": await SavePdfInteractiveAsync(false); break;
            case "saveAs": await SavePdfInteractiveAsync(true); break;
            case "print": await PrintActiveDocumentAsync(); break;
            case "darkPaper": Vm.ToggleSmartDarkPaper(); break;
            case "splitView": Vm.ToggleSplitView(); break;
            case "layout": Vm.CycleViewLayout(); break;
            case "present": LaunchPresentation(); break;
            case "security": Vm.RightDockOpen = true; Vm.RightDockTab = RightDockTab.Security; break;
            case "tools": Vm.ToolsModalOpen = true; break;
            case "settings": Vm.ActiveSettingsTab = SettingsTab.General; Vm.SettingsModalOpen = true; UpdateSettingsTabHighlights(); break;
            case "updates": Vm.ActiveSettingsTab = SettingsTab.Updates; Vm.SettingsModalOpen = true; UpdateSettingsTabHighlights(); await Vm.CheckForUpdatesAsync(); break;
            case "shortcuts": Vm.ShortcutsModalOpen = true; break;
        }
    }

    private async void OnCommandPaletteKeyDown(object? sender, KeyEventArgs e)
    {
        try
        {
            if (Vm == null || e.Key != Key.Enter) return;
            string q = (Vm.CommandQuery ?? string.Empty).Trim();
            if (q.StartsWith(':') && int.TryParse(q[1..], out int targetPage))
            {
                Vm.JumpToPage(targetPage);
                Vm.CommandPaletteOpen = false;
                e.Handled = true;
                return;
            }
            if (Vm.FilteredCommands.Count > 0)
            {
                e.Handled = true;
                await ExecutePaletteCommandAsync(Vm.FilteredCommands[0].Id);
            }
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }

    private async void OnCommandPaletteItemClick(object? sender, RoutedEventArgs e)
    {
        try
        {
            if (sender is Button b && b.Tag is string id) await ExecutePaletteCommandAsync(id);
        }
        catch (Exception ex) { Vm?.ShowToast(ex.Message); }
    }
}
