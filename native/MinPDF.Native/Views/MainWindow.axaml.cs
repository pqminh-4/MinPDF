using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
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
    private CancellationTokenSource? _renderCts;
    private QuickSelectionEventArgs? _pendingSelection;
    private PdfPageSurfaceControl? _pendingSelectionControl;
    private bool _syncingTextBox;

    private WorkspaceViewModel? Vm => DataContext as WorkspaceViewModel;

    public MainWindow()
    {
        InitializeComponent();

        AddHandler(DragDrop.DragOverEvent, OnWindowDragOver);
        AddHandler(DragDrop.DropEvent, OnWindowDrop);
        AddHandler(KeyDownEvent, OnWindowKeyDown, RoutingStrategies.Tunnel);

        DataContextChanged += (_, _) => BindViewModelEvents();
        Opened += (_, _) =>
        {
            UpdateToolButtonHighlights();
            UpdateDockTabHighlights();
            UpdateStageMargins();
        };
    }

    private void BindViewModelEvents()
    {
        if (Vm == null) return;
        Vm.PagesRefreshRequested += () => Dispatcher.UIThread.Post(RebuildAndRenderPages);
        Vm.JumpToPageRequested += (pageNum) => Dispatcher.UIThread.Post(() => ScrollToLogicalPage(pageNum));
        Vm.FitZoomRequested += (mode) => Dispatcher.UIThread.Post(() => ApplyFitZoom(mode));
        Vm.PresentationRequested += () => Dispatcher.UIThread.Post(LaunchPresentation);
        Vm.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(WorkspaceViewModel.ActiveTool))
            {
                UpdateToolButtonHighlights();
                SyncToolPropsToPageControls();
            }
            else if (e.PropertyName is nameof(WorkspaceViewModel.LeftDockOpen) or nameof(WorkspaceViewModel.RightDockOpen))
            {
                UpdateStageMargins();
            }
            else if (e.PropertyName is nameof(WorkspaceViewModel.LeftDockTab) or nameof(WorkspaceViewModel.RightDockTab))
            {
                UpdateDockTabHighlights();
            }
            else if (e.PropertyName is nameof(WorkspaceViewModel.StrokeColor)
                or nameof(WorkspaceViewModel.StrokeWidth)
                or nameof(WorkspaceViewModel.ToolOpacity)
                or nameof(WorkspaceViewModel.ToolDashed))
            {
                SyncToolPropsToPageControls();
            }
        };
    }

    private void UpdateStageMargins()
    {
        if (Vm == null) return;
        double left = Vm.LeftDockOpen ? 246 : 62;
        double right = Vm.RightDockOpen ? 296 : 62;
        PagesHostPanel.Margin = new Thickness(left, 18, right, 86);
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
            (ToolInkBtn, ActiveTool.Ink),
            (ToolAddTextBtn, ActiveTool.AddText),
            (ToolRectBtn, ActiveTool.Rect),
            (ToolArrowBtn, ActiveTool.Arrow),
            (ToolNoteBtn, ActiveTool.Note),
            (ToolStampBtn, ActiveTool.Stamp),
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
    }

    private void SyncToolPropsToPageControls()
    {
        if (Vm == null) return;
        foreach (var ctrl in _pageControls)
        {
            ctrl.ActiveTool = Vm.ActiveTool;
            ctrl.StrokeColor = Vm.StrokeColor;
            ctrl.StrokeWidth = Vm.StrokeWidth;
            ctrl.ToolOpacity = Vm.ToolOpacity;
            ctrl.ToolDashed = Vm.ToolDashed;
            ctrl.SelectedItemId = Vm.ActiveTab?.SelectedItemId ?? string.Empty;
        }
    }

    private void RebuildAndRenderPages()
    {
        _renderCts?.Cancel();
        _renderCts = new CancellationTokenSource();
        var ct = _renderCts.Token;

        PagesHostPanel.Children.Clear();
        _pageControls.Clear();
        DismissQuickSelection();

        var tab = Vm?.ActiveTab;
        if (Vm == null || tab == null) return;

        var visiblePages = tab.GetVisiblePages();
        double renderScale = Math.Clamp(RenderScaling, 1.0, 2.5);
        double baseScale = tab.Zoom * 1.15;

        for (int i = 0; i < visiblePages.Count; i++)
        {
            int logicalPage = i + 1;
            var desc = visiblePages[i];
            int totalRot = (desc.RotationDelta + tab.ViewRotationDelta) % 360;
            bool swap = totalRot is 90 or 270;
            double logicalW = (swap ? desc.HeightPt : desc.WidthPt) * baseScale;
            double logicalH = (swap ? desc.WidthPt : desc.HeightPt) * baseScale;

            var surface = new PdfPageSurfaceControl
            {
                Width = logicalW,
                Height = logicalH,
                PageNumber = logicalPage,
                SourcePage = desc.SourcePage,
                RotationDelta = totalRot,
                DocumentHandle = tab.PdfHandle,
                IsDarkPaper = Vm.PaperTheme is PaperTheme.Obsidian or PaperTheme.Slate,
                ActiveTool = Vm.ActiveTool,
                StrokeColor = Vm.StrokeColor,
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
            surface.AddTextRequested += (pg, pt) =>
            {
                var item = new PdfTextEditItem
                {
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
                    tab.IsDirty = true;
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
                SelectedTextContentBox.Focus();
            };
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
                if (ann?.Rect != null)
                {
                    ann.Rect = new NormalizedRect(
                        Math.Clamp(ann.Rect.X + dx, 0, 1 - ann.Rect.Width),
                        Math.Clamp(ann.Rect.Y + dy, 0, 1 - ann.Rect.Height),
                        ann.Rect.Width, ann.Rect.Height);
                    tab.IsDirty = true;
                    tab.OverlayRevision++;
                    RefreshPageOverlaysInPlace();
                }
            };
            surface.TextSelectionCompleted += (sender, args) =>
            {
                _pendingSelection = args;
                _pendingSelectionControl = sender as PdfPageSurfaceControl;
                QuickSelectionBar.IsVisible = true;
            };

            var pageFrame = new Border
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

            _pageControls.Add(surface);
            PagesHostPanel.Children.Add(pageFrame);
        }

        // Snapshot layout metrics on UI thread before entering worker pool (Avalonia Controls are UI-thread affine!)
        var paperTheme = Vm.PaperTheme;
        var renderJobs = _pageControls
            .Where(c => c.SourcePage.HasValue)
            .OrderBy(c => Math.Abs(c.PageNumber - tab.CurrentPage))
            .Select(c => (
                Control: c,
                SourcePageIndex: c.SourcePage!.Value - 1,
                PxW: Math.Max(64, (int)Math.Round(c.Width * renderScale)),
                PxH: Math.Max(64, (int)Math.Round(c.Height * renderScale)),
                Rot: c.RotationDelta
            ))
            .ToList();

        _ = Task.Run(() =>
        {
            foreach (var job in renderJobs)
            {
                if (ct.IsCancellationRequested) return;
                var bmp = tab.PdfHandle.RenderPage(job.SourcePageIndex, job.PxW, job.PxH, job.Rot, paperTheme);
                if (ct.IsCancellationRequested) return;
                if (bmp != null)
                {
                    var targetCtrl = job.Control;
                    Dispatcher.UIThread.Post(() =>
                    {
                        if (!ct.IsCancellationRequested) targetCtrl.PageBitmap = bmp;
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
            ctrl.SelectedItemId = tab.SelectedItemId;
            ctrl.OverlayRevision = tab.OverlayRevision;
            ctrl.InvalidateVisual();
        }
    }

    private void SyncSelectedItemToInspector(string? id)
    {
        if (Vm == null || Vm.ActiveTab == null) return;
        _syncingTextBox = true;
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
                Vm.TextColor = txt.ColorHex;
                SelectedTextContentBox.Text = txt.Text;
            }
            else
            {
                var ann = Vm.ActiveTab.Annotations.FirstOrDefault(a => a.Id == id);
                if (ann != null)
                {
                    Vm.StrokeColor = ann.ColorHex;
                    Vm.StrokeWidth = ann.StrokeWidth;
                    Vm.ToolOpacity = ann.Opacity;
                    Vm.ToolDashed = ann.Dashed;
                }
                SelectedTextContentBox.Text = string.Empty;
            }
        }
        finally
        {
            _syncingTextBox = false;
        }
    }

    private void ScrollToLogicalPage(int pageNum)
    {
        int idx = pageNum - 1;
        if (idx < 0 || idx >= PagesHostPanel.Children.Count) return;
        double y = 0;
        for (int i = 0; i < idx; i++)
        {
            y += _pageControls[i].Height + PagesHostPanel.Spacing;
        }
        PdfScrollViewer.Offset = new Vector(PdfScrollViewer.Offset.X, y);
    }

    private void ApplyFitZoom(string mode)
    {
        if (Vm?.ActiveTab == null) return;
        var vis = Vm.ActiveTab.GetVisiblePages();
        if (vis.Count == 0) return;
        var desc = vis[Math.Clamp(Vm.ActiveTab.CurrentPage - 1, 0, vis.Count - 1)];
        int rot = (desc.RotationDelta + Vm.ActiveTab.ViewRotationDelta) % 360;
        bool swap = rot is 90 or 270;
        double pageW = swap ? desc.HeightPt : desc.WidthPt;
        double pageH = swap ? desc.WidthPt : desc.HeightPt;

        double availW = Math.Max(320, PdfScrollViewer.Viewport.Width - (Vm.LeftDockOpen ? 260 : 80) - (Vm.RightDockOpen ? 310 : 80));
        double availH = Math.Max(320, PdfScrollViewer.Viewport.Height - 110);

        double targetZoom = mode == "page"
            ? Math.Min(availW / (pageW * 1.15), availH / (pageH * 1.15))
            : availW / (pageW * 1.15);

        Vm.ActiveTab.Zoom = Math.Clamp(targetZoom, 0.4, 3.0);
        RebuildAndRenderPages();
    }

    private void LaunchPresentation()
    {
        if (Vm?.ActiveTab == null) return;
        var win = new PresentationWindow(Vm.ActiveTab, Vm.PaperTheme);
        win.ShowDialog(this);
    }

    private void DismissQuickSelection()
    {
        QuickSelectionBar.IsVisible = false;
        _pendingSelection = null;
        _pendingSelectionControl?.ClearLiveSelection();
        _pendingSelectionControl = null;
    }

    // ==================== GLOBAL KEYBOARD SHORTCUTS (NON-CONFLICTING) ====================
    private async void OnWindowKeyDown(object? sender, KeyEventArgs e)
    {
        if (Vm == null) return;

        bool mod = e.KeyModifiers.HasFlag(KeyModifiers.Control) || e.KeyModifiers.HasFlag(KeyModifiers.Meta);
        bool shift = e.KeyModifiers.HasFlag(KeyModifiers.Shift);
        bool alt = e.KeyModifiers.HasFlag(KeyModifiers.Alt);
        bool isEditingText = FocusManager?.GetFocusedElement() is TextBox;

        if (e.Key == Key.F5 && Vm.HasActiveDocument && !isEditingText)
        {
            e.Handled = true;
            LaunchPresentation();
            return;
        }

        if (e.Key == Key.Escape)
        {
            if (Vm.CommandPaletteOpen || Vm.ShortcutsModalOpen || Vm.ToolsModalOpen)
            {
                Vm.CommandPaletteOpen = false;
                Vm.ShortcutsModalOpen = false;
                Vm.ToolsModalOpen = false;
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

        if (mod && e.Key == Key.OemQuestion)
        {
            Vm.ShortcutsModalOpen = !Vm.ShortcutsModalOpen;
            if (Vm.ShortcutsModalOpen) Dispatcher.UIThread.Post(() => ShortcutsSearchBox.Focus());
            e.Handled = true;
            return;
        }

        if (!mod && !alt && !isEditingText && shift && e.Key == Key.OemQuestion && !Vm.CommandPaletteOpen && !Vm.ToolsModalOpen)
        {
            Vm.ShortcutsModalOpen = !Vm.ShortcutsModalOpen;
            if (Vm.ShortcutsModalOpen) Dispatcher.UIThread.Post(() => ShortcutsSearchBox.Focus());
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
            Dispatcher.UIThread.Post(() =>
            {
                SearchInputBox.Focus();
                SearchInputBox.SelectAll();
            });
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
            Vm.CloseTab(Vm.ActiveTab);
            return;
        }

        if (mod && !shift && !alt && e.Key >= Key.D1 && e.Key <= Key.D9)
        {
            int idx = e.Key - Key.D1;
            if (idx < Vm.Tabs.Count)
            {
                Vm.ActiveTab = Vm.Tabs[idx];
                e.Handled = true;
            }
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
            if (e.Key == Key.D && Vm.HasActiveDocument) { Vm.AddQuickBookmark(); e.Handled = true; return; }
        }

        // Single-key Navigation & Studio Tools (strictly blocked while typing or inside any overlay)
        bool hasOverlay = Vm.CommandPaletteOpen || Vm.ShortcutsModalOpen || Vm.ToolsModalOpen;
        if (isEditingText || hasOverlay || !Vm.HasActiveDocument || mod || alt) return;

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
                if (!string.IsNullOrEmpty(Vm.ActiveTab?.SelectedItemId))
                {
                    Vm.DeleteSelectedObject();
                    e.Handled = true;
                }
                return;
        }

        if (shift) return;

        ActiveTool? mapped = e.Key switch
        {
            Key.V => ActiveTool.Select,
            Key.H => ActiveTool.Hand,
            Key.M => ActiveTool.Highlight,
            Key.U => ActiveTool.Underline,
            Key.P => ActiveTool.Ink,
            Key.E => ActiveTool.Eraser,
            Key.T => ActiveTool.AddText,
            Key.R => ActiveTool.Rect,
            Key.O => ActiveTool.Ellipse,
            Key.A => ActiveTool.Arrow,
            Key.L => ActiveTool.Line,
            Key.N => ActiveTool.Note,
            Key.S => ActiveTool.Stamp,
            Key.C => ActiveTool.Crop,
            _ => null
        };
        if (mapped.HasValue)
        {
            Vm.SelectTool(mapped.Value);
            e.Handled = true;
        }
    }

    // ==================== FILE DIALOGS & DRAG-DROP ====================
    private async Task OpenPdfDialogAsync()
    {
        if (Vm == null) return;
        var files = await StorageProvider.OpenFilePickerAsync(new FilePickerOpenOptions
        {
            Title = Vm.IsVietnamese ? "Mở tệp PDF" : "Open PDF File(s)",
            AllowMultiple = true,
            FileTypeFilter = new[]
            {
                new FilePickerFileType("PDF Documents") { Patterns = new[] { "*.pdf" } }
            }
        });
        foreach (var file in files)
        {
            var path = file.TryGetLocalPath();
            if (!string.IsNullOrWhiteSpace(path))
                await Vm.OpenFileFromPathAsync(path);
        }
    }

    private async Task SavePdfInteractiveAsync(bool saveAs)
    {
        if (Vm?.ActiveTab == null) return;
        string? path = saveAs ? null : Vm.ActiveTab.FilePath;
        if (string.IsNullOrWhiteSpace(path))
        {
            var picked = await StorageProvider.SaveFilePickerAsync(new FilePickerSaveOptions
            {
                Title = Vm.IsVietnamese ? "Lưu tệp PDF" : "Save PDF As",
                SuggestedFileName = Vm.ActiveTab.Name,
                DefaultExtension = "pdf",
                FileTypeChoices = new[]
                {
                    new FilePickerFileType("PDF Document") { Patterns = new[] { "*.pdf" } }
                }
            });
            path = picked?.TryGetLocalPath();
        }
        if (!string.IsNullOrWhiteSpace(path))
        {
            await Vm.SaveActiveDocumentAsync(path);
        }
    }

    private void OnWindowDragOver(object? sender, DragEventArgs e)
    {
        e.DragEffects = e.DataTransfer.Contains(DataFormat.File) ? DragDropEffects.Copy : DragDropEffects.None;
    }

    private async void OnWindowDrop(object? sender, DragEventArgs e)
    {
        if (Vm == null || !e.DataTransfer.Contains(DataFormat.File)) return;
        var items = e.DataTransfer.TryGetFiles();
        if (items == null) return;
        foreach (var item in items)
        {
            var path = item.TryGetLocalPath();
            if (!string.IsNullOrWhiteSpace(path) && path.EndsWith(".pdf", StringComparison.OrdinalIgnoreCase))
            {
                await Vm.OpenFileFromPathAsync(path);
            }
        }
    }

    // ==================== TITLEBAR & WINDOW CONTROLS ====================
    private void OnTitleBarPointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (e.GetCurrentPoint(this).Properties.IsLeftButtonPressed && e.Source is Border or Grid or StackPanel or TextBlock)
        {
            if (e.ClickCount == 2)
                WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
            else
                BeginMoveDrag(e);
        }
    }

    private void OnMinimizeClick(object? sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;
    private void OnMaximizeClick(object? sender, RoutedEventArgs e) =>
        WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
    private void OnCloseWindowClick(object? sender, RoutedEventArgs e) => Close();

    // ==================== UI EVENT HANDLERS ====================
    private async void OnOpenPdfClick(object? sender, RoutedEventArgs e) => await OpenPdfDialogAsync();
    private async void OnOpenPdfPortalPressed(object? sender, PointerPressedEventArgs e) => await OpenPdfDialogAsync();
    private async void OnSavePdfClick(object? sender, RoutedEventArgs e) => await SavePdfInteractiveAsync(false);

    private async void OnOpenRecentClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string path)
            await Vm.OpenFileFromPathAsync(path);
    }

    private async void OnMergeExternalClick(object? sender, RoutedEventArgs e)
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

    private void OnTabChipPressed(object? sender, PointerPressedEventArgs e)
    {
        if (Vm != null && sender is Border b && b.Tag is DocumentTabViewModel tab)
            Vm.ActiveTab = tab;
    }

    private void OnCloseTabClick(object? sender, RoutedEventArgs e)
    {
        e.Handled = true;
        if (Vm != null && sender is Button b && b.Tag is DocumentTabViewModel tab)
            Vm.CloseTab(tab);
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

    private void OnOpenToolsModalClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null) Vm.ToolsModalOpen = true;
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

    private void OnRotateThumbPageClick(object? sender, RoutedEventArgs e)
    {
        e.Handled = true;
        if (Vm != null && sender is Button b && b.Tag is int pg) Vm.RotateLogicalPage(pg, 90);
    }

    private void OnDeleteThumbPageClick(object? sender, RoutedEventArgs e)
    {
        e.Handled = true;
        if (Vm != null && sender is Button b && b.Tag is int pg) Vm.DeleteLogicalPage(pg);
    }

    private void OnInsertBlankPageClick(object? sender, RoutedEventArgs e) => Vm?.InsertBlankPageAfterCurrent();
    private void OnAddQuickBookmarkClick(object? sender, RoutedEventArgs e) => Vm?.AddQuickBookmark();

    private void OnBookmarkClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is int pg) Vm.JumpToPage(pg);
    }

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
        }
    }

    private void OnColorOrbClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string hex)
        {
            Vm.StrokeColor = hex;
            Vm.ApplyStyleToSelected();
        }
    }

    private void OnTextColorOrbClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is string hex)
        {
            Vm.TextColor = hex;
            Vm.ApplyStyleToSelected();
        }
    }

    private void OnInspectorStyleSliderChanged(object? sender, AvaloniaPropertyChangedEventArgs e)
    {
        if (e.Property == Slider.ValueProperty) Vm?.ApplyStyleToSelected();
    }

    private void OnInspectorDashedChanged(object? sender, RoutedEventArgs e) => Vm?.ApplyStyleToSelected();
    private void OnFontStyleChanged(object? sender, SelectionChangedEventArgs e) => Vm?.ApplyStyleToSelected();
    private void OnTextToggleStyleClick(object? sender, RoutedEventArgs e) => Vm?.ApplyStyleToSelected();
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

    private void OnSearchBoxKeyDown(object? sender, KeyEventArgs e)
    {
        if (e.Key == Key.Enter)
        {
            _ = Vm?.RunSearchAsync();
            e.Handled = true;
        }
    }

    private void OnSearchResultClick(object? sender, RoutedEventArgs e)
    {
        if (Vm != null && sender is Button b && b.Tag is int pg) Vm.JumpToPage(pg);
    }

    // Quick Selection Floating Pill Actions
    private void ApplyQuickSelectionMarkup(AnnotationKind kind, string colorHex, double opacity)
    {
        if (Vm?.ActiveTab == null || _pendingSelection == null) return;
        Vm.ActiveTab.AddAnnotation(new PdfAnnotationItem
        {
            PageNumber = _pendingSelection.PageNumber,
            Kind = kind,
            ColorHex = colorHex,
            Opacity = opacity,
            StrokeWidth = 2.0,
            QuadRects = new List<NormalizedRect>(_pendingSelection.Rects),
            Text = _pendingSelection.SelectedText
        });
        DismissQuickSelection();
        RefreshPageOverlaysInPlace();
    }

    private void OnQuickHighlightClick(object? sender, RoutedEventArgs e) =>
        ApplyQuickSelectionMarkup(AnnotationKind.Highlight, "#F59E0B", 0.42);
    private void OnQuickUnderlineClick(object? sender, RoutedEventArgs e) =>
        ApplyQuickSelectionMarkup(AnnotationKind.Underline, "#60A5FA", 0.90);
    private void OnQuickStrikeClick(object? sender, RoutedEventArgs e) =>
        ApplyQuickSelectionMarkup(AnnotationKind.Strikethrough, "#F43F5E", 0.90);
    private async void OnQuickCopyClick(object? sender, RoutedEventArgs e)
    {
        if (_pendingSelection != null && Clipboard != null)
        {
            await Clipboard.SetTextAsync(_pendingSelection.SelectedText);
            Vm?.ShowToast(Vm.IsVietnamese ? "Đã sao chép đoạn văn bản" : "Copied selected text");
        }
        DismissQuickSelection();
    }
    private void OnDismissQuickSelectionClick(object? sender, RoutedEventArgs e) => DismissQuickSelection();

    // Smooth Ctrl+Wheel Zoom & Page Scroll Tracking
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

    // Modal / Command Palette Actions
    private void OnDismissModalsPressed(object? sender, PointerPressedEventArgs e)
    {
        if (Vm == null) return;
        Vm.CommandPaletteOpen = false;
        Vm.ShortcutsModalOpen = false;
        Vm.ToolsModalOpen = false;
    }

    private void OnSwallowModalClick(object? sender, PointerPressedEventArgs e) => e.Handled = true;
    private void OnCloseOverlaysClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        Vm.CommandPaletteOpen = false;
        Vm.ShortcutsModalOpen = false;
        Vm.ToolsModalOpen = false;
    }

    private void OnCommandPaletteKeyDown(object? sender, KeyEventArgs e)
    {
        if (Vm == null || e.Key != Key.Enter) return;
        string q = (Vm.CommandQuery ?? string.Empty).Trim();
        if (q.StartsWith(':') && int.TryParse(q[1..], out int targetPage))
        {
            Vm.JumpToPage(targetPage);
            Vm.CommandPaletteOpen = false;
            e.Handled = true;
        }
    }

    private async void OnCmdOpenPdf(object? sender, RoutedEventArgs e) { if (Vm != null) Vm.CommandPaletteOpen = false; await OpenPdfDialogAsync(); }
    private void OnCmdSample(object? sender, RoutedEventArgs e) { if (Vm != null) { Vm.CommandPaletteOpen = false; Vm.OpenSampleDocument(); } }
    private async void OnCmdSave(object? sender, RoutedEventArgs e) { if (Vm != null) Vm.CommandPaletteOpen = false; await SavePdfInteractiveAsync(false); }
    private void OnCmdDarkPaper(object? sender, RoutedEventArgs e) { if (Vm != null) { Vm.CommandPaletteOpen = false; Vm.ToggleSmartDarkPaper(); } }
    private void OnCmdPresent(object? sender, RoutedEventArgs e) { if (Vm != null) { Vm.CommandPaletteOpen = false; LaunchPresentation(); } }
    private void OnCmdTools(object? sender, RoutedEventArgs e) { if (Vm != null) { Vm.CommandPaletteOpen = false; Vm.ToolsModalOpen = true; } }
    private void OnCmdShortcuts(object? sender, RoutedEventArgs e) { if (Vm != null) { Vm.CommandPaletteOpen = false; Vm.ShortcutsModalOpen = true; } }
}
