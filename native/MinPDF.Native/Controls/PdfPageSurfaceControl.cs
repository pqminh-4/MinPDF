using System;
using System.Collections.Generic;
using System.Linq;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using Avalonia.Rendering.SceneGraph;
using Avalonia.Skia;
using MinPDF.Native.Models;
using MinPDF.Native.Services;
using SkiaSharp;

namespace MinPDF.Native.Controls;

public sealed class QuickSelectionEventArgs : EventArgs
{
    public int PageNumber { get; init; }
    public string SelectedText { get; init; } = string.Empty;
    public List<NormalizedRect> Rects { get; init; } = new();
    public Point AnchorInControl { get; init; }
}

/// <summary>
/// High-performance native Skia GPU interactive PDF page surface:
/// - Renders PDFium HiDPI bitmap crisply with soft studio shadow
/// - Draws live Skia vector overlays (highlights, Bézier ink, shapes, stamps, Vietnamese Unicode text)
/// - Handles native PDFium text selection, inline markup, drawing, dragging, and erasing at 120fps.
/// </summary>
public sealed class PdfPageSurfaceControl : Control
{
    public static readonly StyledProperty<WriteableBitmap?> PageBitmapProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, WriteableBitmap?>(nameof(PageBitmap));

    public static readonly StyledProperty<int> PageNumberProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, int>(nameof(PageNumber), 1);

    public static readonly StyledProperty<int?> SourcePageProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, int?>(nameof(SourcePage));

    public static readonly StyledProperty<int> RotationDeltaProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, int>(nameof(RotationDelta));

    public static readonly StyledProperty<ActiveTool> ActiveToolProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, ActiveTool>(nameof(ActiveTool), ActiveTool.Select);

    public static readonly StyledProperty<string> StrokeColorProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, string>(nameof(StrokeColor), "#3B82F6");

    public static readonly StyledProperty<double> StrokeWidthProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, double>(nameof(StrokeWidth), 2.5);

    public static readonly StyledProperty<double> ToolOpacityProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, double>(nameof(ToolOpacity), 0.85);

    public static readonly StyledProperty<bool> ToolDashedProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, bool>(nameof(ToolDashed));

    public static readonly StyledProperty<string> SelectedItemIdProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, string>(nameof(SelectedItemId), string.Empty);

    public static readonly StyledProperty<int> OverlayRevisionProperty =
        AvaloniaProperty.Register<PdfPageSurfaceControl, int>(nameof(OverlayRevision));

    public WriteableBitmap? PageBitmap { get => GetValue(PageBitmapProperty); set => SetValue(PageBitmapProperty, value); }
    public int PageNumber { get => GetValue(PageNumberProperty); set => SetValue(PageNumberProperty, value); }
    public int? SourcePage { get => GetValue(SourcePageProperty); set => SetValue(SourcePageProperty, value); }
    public int RotationDelta { get => GetValue(RotationDeltaProperty); set => SetValue(RotationDeltaProperty, value); }
    public ActiveTool ActiveTool { get => GetValue(ActiveToolProperty); set => SetValue(ActiveToolProperty, value); }
    public string StrokeColor { get => GetValue(StrokeColorProperty); set => SetValue(StrokeColorProperty, value); }
    public double StrokeWidth { get => GetValue(StrokeWidthProperty); set => SetValue(StrokeWidthProperty, value); }
    public double ToolOpacity { get => GetValue(ToolOpacityProperty); set => SetValue(ToolOpacityProperty, value); }
    public bool ToolDashed { get => GetValue(ToolDashedProperty); set => SetValue(ToolDashedProperty, value); }
    public string SelectedItemId { get => GetValue(SelectedItemIdProperty); set => SetValue(SelectedItemIdProperty, value); }
    public int OverlayRevision { get => GetValue(OverlayRevisionProperty); set => SetValue(OverlayRevisionProperty, value); }

    public PdfiumNative.PdfiumDocumentHandle? DocumentHandle { get; set; }
    public bool IsDarkPaper { get; set; }
    public IReadOnlyList<PdfAnnotationItem> PageAnnotations { get; set; } = Array.Empty<PdfAnnotationItem>();
    public IReadOnlyList<PdfTextEditItem> PageTextEdits { get; set; } = Array.Empty<PdfTextEditItem>();
    public IReadOnlyList<NormalizedRect> SearchHighlights { get; set; } = Array.Empty<NormalizedRect>();

    public event Action<PdfAnnotationItem>? AnnotationCommitted;
    public event Action<string>? AnnotationErased;
    public event Action<int, NormalizedPoint>? AddTextRequested;
    public event Action<int, NormalizedRect>? CropRequested;
    public event Action<string?>? ItemSelected;
    public event Action<string, double, double>? ItemMoved;
    public event Action<string>? ItemDoubleClicked;
    public event EventHandler<QuickSelectionEventArgs>? TextSelectionCompleted;

    // Live interaction draft state
    private bool _isDragging;
    private NormalizedPoint _dragStart = new(0, 0);
    private NormalizedPoint _dragCurrent = new(0, 0);
    private readonly List<NormalizedPoint> _liveInkPoints = new();
    private List<NormalizedRect> _liveSelectionRects = new();
    private string _liveSelectedText = string.Empty;
    private string? _draggingItemId;
    private NormalizedPoint _lastMoveNorm = new(0, 0);
    private DateTime _lastClickTime = DateTime.MinValue;
    private string? _lastClickItemId;

    static PdfPageSurfaceControl()
    {
        AffectsRender<PdfPageSurfaceControl>(
            PageBitmapProperty,
            SelectedItemIdProperty,
            OverlayRevisionProperty,
            ActiveToolProperty);
    }

    public PdfPageSurfaceControl()
    {
        ClipToBounds = true;
    }

    public void ClearLiveSelection()
    {
        _liveSelectionRects.Clear();
        _liveSelectedText = string.Empty;
        InvalidateVisual();
    }

    private NormalizedPoint ToNorm(Point p)
    {
        double w = Math.Max(1, Bounds.Width);
        double h = Math.Max(1, Bounds.Height);
        return new NormalizedPoint(Math.Clamp(p.X / w, 0, 1), Math.Clamp(p.Y / h, 0, 1));
    }

    protected override void OnPointerPressed(PointerPressedEventArgs e)
    {
        base.OnPointerPressed(e);
        if (!e.GetCurrentPoint(this).Properties.IsLeftButtonPressed) return;
        if (ActiveTool == ActiveTool.Hand) return;

        var pos = e.GetPosition(this);
        var norm = ToNorm(pos);
        _dragStart = norm;
        _dragCurrent = norm;
        _liveSelectionRects.Clear();
        _liveSelectedText = string.Empty;

        switch (ActiveTool)
        {
            case ActiveTool.Select:
            {
                var hitId = HitTestOverlay(norm);
                ItemSelected?.Invoke(hitId);
                if (hitId != null)
                {
                    var now = DateTime.UtcNow;
                    if (_lastClickItemId == hitId && (now - _lastClickTime).TotalMilliseconds < 420)
                    {
                        ItemDoubleClicked?.Invoke(hitId);
                        _lastClickItemId = null;
                        e.Handled = true;
                        return;
                    }
                    _lastClickItemId = hitId;
                    _lastClickTime = now;
                    _draggingItemId = hitId;
                    _lastMoveNorm = norm;
                    _isDragging = true;
                    e.Pointer.Capture(this);
                    e.Handled = true;
                    return;
                }
                // Drag-select PDF text cleanly via PDFium
                _draggingItemId = null;
                _isDragging = true;
                e.Pointer.Capture(this);
                e.Handled = true;
                break;
            }

            case ActiveTool.Highlight:
            case ActiveTool.Underline:
            case ActiveTool.Strikethrough:
            case ActiveTool.Rect:
            case ActiveTool.Ellipse:
            case ActiveTool.Arrow:
            case ActiveTool.Line:
            case ActiveTool.Crop:
                _isDragging = true;
                e.Pointer.Capture(this);
                e.Handled = true;
                break;

            case ActiveTool.Ink:
                _liveInkPoints.Clear();
                _liveInkPoints.Add(norm);
                _isDragging = true;
                e.Pointer.Capture(this);
                e.Handled = true;
                break;

            case ActiveTool.Eraser:
                TryEraseAt(norm);
                _isDragging = true;
                e.Pointer.Capture(this);
                e.Handled = true;
                break;

            case ActiveTool.AddText:
                AddTextRequested?.Invoke(PageNumber, norm);
                e.Handled = true;
                break;

            case ActiveTool.Note:
                AnnotationCommitted?.Invoke(new PdfAnnotationItem
                {
                    PageNumber = PageNumber,
                    Kind = AnnotationKind.Note,
                    ColorHex = "#FDE68A",
                    Opacity = 0.94,
                    Rect = new NormalizedRect(Math.Clamp(norm.X, 0.02, 0.72), Math.Clamp(norm.Y, 0.02, 0.88), 0.25, 0.09),
                    Text = "Ghi chú mới..."
                });
                e.Handled = true;
                break;

            case ActiveTool.Stamp:
                AnnotationCommitted?.Invoke(new PdfAnnotationItem
                {
                    PageNumber = PageNumber,
                    Kind = AnnotationKind.Stamp,
                    ColorHex = StrokeColor,
                    Opacity = 0.92,
                    Rect = new NormalizedRect(Math.Clamp(norm.X - 0.13, 0.02, 0.72), Math.Clamp(norm.Y - 0.03, 0.02, 0.90), 0.26, 0.06),
                    Text = "ĐÃ DUYỆT / APPROVED"
                });
                e.Handled = true;
                break;
        }
    }

    protected override void OnPointerMoved(PointerEventArgs e)
    {
        base.OnPointerMoved(e);
        if (!_isDragging) return;

        var norm = ToNorm(e.GetPosition(this));
        _dragCurrent = norm;

        if (ActiveTool == ActiveTool.Select && _draggingItemId != null)
        {
            double dx = norm.X - _lastMoveNorm.X;
            double dy = norm.Y - _lastMoveNorm.Y;
            _lastMoveNorm = norm;
            ItemMoved?.Invoke(_draggingItemId, dx, dy);
            InvalidateVisual();
            return;
        }

        if (ActiveTool == ActiveTool.Ink)
        {
            if (_liveInkPoints.Count == 0 ||
                Math.Abs(_liveInkPoints[^1].X - norm.X) + Math.Abs(_liveInkPoints[^1].Y - norm.Y) > 0.0025)
            {
                _liveInkPoints.Add(norm);
                InvalidateVisual();
            }
            return;
        }

        if (ActiveTool == ActiveTool.Eraser)
        {
            TryEraseAt(norm);
            return;
        }

        if (ActiveTool is ActiveTool.Select or ActiveTool.Highlight or ActiveTool.Underline or ActiveTool.Strikethrough)
        {
            if (DocumentHandle != null && SourcePage.HasValue)
            {
                var (txt, rects) = DocumentHandle.SelectTextByNormalizedPoints(
                    SourcePage.Value - 1, RotationDelta, _dragStart, _dragCurrent);
                _liveSelectedText = txt;
                _liveSelectionRects = rects;
            }
        }

        InvalidateVisual();
    }

    protected override void OnPointerReleased(PointerReleasedEventArgs e)
    {
        base.OnPointerReleased(e);
        if (!_isDragging) return;
        _isDragging = false;
        e.Pointer.Capture(null);

        var endPos = e.GetPosition(this);
        var norm = ToNorm(endPos);
        _dragCurrent = norm;

        if (_draggingItemId != null)
        {
            _draggingItemId = null;
            return;
        }

        switch (ActiveTool)
        {
            case ActiveTool.Select:
                if (_liveSelectionRects.Count > 0 && !string.IsNullOrWhiteSpace(_liveSelectedText))
                {
                    var first = _liveSelectionRects[0];
                    TextSelectionCompleted?.Invoke(this, new QuickSelectionEventArgs
                    {
                        PageNumber = PageNumber,
                        SelectedText = _liveSelectedText,
                        Rects = new List<NormalizedRect>(_liveSelectionRects),
                        AnchorInControl = new Point((first.X + first.Width * 0.5) * Bounds.Width, first.Y * Bounds.Height)
                    });
                }
                break;

            case ActiveTool.Highlight:
            case ActiveTool.Underline:
            case ActiveTool.Strikethrough:
            {
                var kind = ActiveTool switch
                {
                    ActiveTool.Underline => AnnotationKind.Underline,
                    ActiveTool.Strikethrough => AnnotationKind.Strikethrough,
                    _ => AnnotationKind.Highlight
                };
                var quadRects = _liveSelectionRects.Count > 0
                    ? new List<NormalizedRect>(_liveSelectionRects)
                    : BuildDragRectIfLarge();

                if (quadRects.Count > 0)
                {
                    AnnotationCommitted?.Invoke(new PdfAnnotationItem
                    {
                        PageNumber = PageNumber,
                        Kind = kind,
                        ColorHex = ActiveTool == ActiveTool.Highlight ? (StrokeColor == "#3B82F6" ? "#F59E0B" : StrokeColor) : StrokeColor,
                        Opacity = ActiveTool == ActiveTool.Highlight ? Math.Min(ToolOpacity, 0.45) : Math.Max(ToolOpacity, 0.85),
                        StrokeWidth = StrokeWidth,
                        QuadRects = quadRects,
                        Text = _liveSelectedText
                    });
                }
                _liveSelectionRects.Clear();
                break;
            }

            case ActiveTool.Ink:
                if (_liveInkPoints.Count >= 2)
                {
                    AnnotationCommitted?.Invoke(new PdfAnnotationItem
                    {
                        PageNumber = PageNumber,
                        Kind = AnnotationKind.Ink,
                        ColorHex = StrokeColor,
                        Opacity = ToolOpacity,
                        StrokeWidth = StrokeWidth,
                        Dashed = ToolDashed,
                        Points = new List<NormalizedPoint>(_liveInkPoints)
                    });
                }
                _liveInkPoints.Clear();
                break;

            case ActiveTool.Rect:
            case ActiveTool.Ellipse:
            {
                var r = MakeDragRect();
                if (r.Width > 0.01 && r.Height > 0.01)
                {
                    AnnotationCommitted?.Invoke(new PdfAnnotationItem
                    {
                        PageNumber = PageNumber,
                        Kind = ActiveTool == ActiveTool.Rect ? AnnotationKind.Rect : AnnotationKind.Ellipse,
                        ColorHex = StrokeColor,
                        Opacity = ToolOpacity,
                        StrokeWidth = StrokeWidth,
                        Dashed = ToolDashed,
                        Rect = r
                    });
                }
                break;
            }

            case ActiveTool.Arrow:
            case ActiveTool.Line:
                if (Math.Abs(_dragCurrent.X - _dragStart.X) + Math.Abs(_dragCurrent.Y - _dragStart.Y) > 0.015)
                {
                    AnnotationCommitted?.Invoke(new PdfAnnotationItem
                    {
                        PageNumber = PageNumber,
                        Kind = ActiveTool == ActiveTool.Arrow ? AnnotationKind.Arrow : AnnotationKind.Line,
                        ColorHex = StrokeColor,
                        Opacity = ToolOpacity,
                        StrokeWidth = StrokeWidth,
                        Dashed = ToolDashed,
                        Points = new List<NormalizedPoint> { _dragStart, _dragCurrent }
                    });
                }
                break;

            case ActiveTool.Crop:
            {
                var r = MakeDragRect();
                if (r.Width > 0.15 && r.Height > 0.15)
                {
                    CropRequested?.Invoke(PageNumber, r);
                }
                break;
            }
        }

        InvalidateVisual();
    }

    private NormalizedRect MakeDragRect()
    {
        double x = Math.Min(_dragStart.X, _dragCurrent.X);
        double y = Math.Min(_dragStart.Y, _dragCurrent.Y);
        double w = Math.Abs(_dragCurrent.X - _dragStart.X);
        double h = Math.Abs(_dragCurrent.Y - _dragStart.Y);
        return new NormalizedRect(x, y, w, h);
    }

    private List<NormalizedRect> BuildDragRectIfLarge()
    {
        var r = MakeDragRect();
        return r.Width > 0.01 && r.Height > 0.006 ? new List<NormalizedRect> { r } : new List<NormalizedRect>();
    }

    private string? HitTestOverlay(NormalizedPoint p)
    {
        // Prefer text edits first, then annotations (top-most reverse order)
        for (int i = PageTextEdits.Count - 1; i >= 0; i--)
        {
            var r = PageTextEdits[i].Rect;
            if (p.X >= r.X && p.X <= r.X + r.Width && p.Y >= r.Y && p.Y <= r.Y + r.Height)
                return PageTextEdits[i].Id;
        }
        for (int i = PageAnnotations.Count - 1; i >= 0; i--)
        {
            var ann = PageAnnotations[i];
            if (ann.Rect != null)
            {
                var r = ann.Rect;
                if (p.X >= r.X && p.X <= r.X + r.Width && p.Y >= r.Y && p.Y <= r.Y + r.Height)
                    return ann.Id;
            }
            foreach (var q in ann.QuadRects)
            {
                if (p.X >= q.X && p.X <= q.X + q.Width && p.Y >= q.Y && p.Y <= q.Y + q.Height)
                    return ann.Id;
            }
        }
        return null;
    }

    private void TryEraseAt(NormalizedPoint p)
    {
        for (int i = PageAnnotations.Count - 1; i >= 0; i--)
        {
            var ann = PageAnnotations[i];
            bool hit = false;
            if (ann.Rect != null)
            {
                var r = ann.Rect;
                hit = p.X >= r.X - 0.01 && p.X <= r.X + r.Width + 0.01 && p.Y >= r.Y - 0.01 && p.Y <= r.Y + r.Height + 0.01;
            }
            if (!hit && ann.QuadRects.Any(q => p.X >= q.X && p.X <= q.X + q.Width && p.Y >= q.Y && p.Y <= q.Y + q.Height))
                hit = true;
            if (!hit && ann.Points.Any(pt => Math.Abs(pt.X - p.X) < 0.02 && Math.Abs(pt.Y - p.Y) < 0.02))
                hit = true;

            if (hit)
            {
                AnnotationErased?.Invoke(ann.Id);
                return;
            }
        }
    }

    public override void Render(DrawingContext context)
    {
        var rect = new Rect(0, 0, Bounds.Width, Bounds.Height);
        if (rect.Width <= 1 || rect.Height <= 1) return;

        // 1. Crisp PDFium HiDPI page bitmap (or smooth white loading canvas)
        if (PageBitmap != null)
        {
            context.DrawImage(PageBitmap, rect);
        }
        else
        {
            context.FillRectangle(Brushes.White, rect);
        }

        // 2. Direct Skia GPU vector overlay pass (annotations, text edits, search hits, live drafts)
        var draft = BuildLiveDraft();
        context.Custom(new SkiaOverlayDrawOp(
            rect,
            PageAnnotations.ToList(),
            PageTextEdits.ToList(),
            SearchHighlights.ToList(),
            _liveSelectionRects.ToList(),
            SelectedItemId,
            draft,
            _isDragging && ActiveTool == ActiveTool.Crop ? MakeDragRect() : null,
            IsDarkPaper));
    }

    private PdfAnnotationItem? BuildLiveDraft()
    {
        if (!_isDragging) return null;
        return ActiveTool switch
        {
            ActiveTool.Ink when _liveInkPoints.Count >= 2 => new PdfAnnotationItem
            {
                Kind = AnnotationKind.Ink,
                ColorHex = StrokeColor,
                Opacity = ToolOpacity,
                StrokeWidth = StrokeWidth,
                Dashed = ToolDashed,
                Points = new List<NormalizedPoint>(_liveInkPoints)
            },
            ActiveTool.Rect or ActiveTool.Ellipse => new PdfAnnotationItem
            {
                Kind = ActiveTool == ActiveTool.Rect ? AnnotationKind.Rect : AnnotationKind.Ellipse,
                ColorHex = StrokeColor,
                Opacity = ToolOpacity,
                StrokeWidth = StrokeWidth,
                Dashed = ToolDashed,
                Rect = MakeDragRect()
            },
            ActiveTool.Arrow or ActiveTool.Line => new PdfAnnotationItem
            {
                Kind = ActiveTool == ActiveTool.Arrow ? AnnotationKind.Arrow : AnnotationKind.Line,
                ColorHex = StrokeColor,
                Opacity = ToolOpacity,
                StrokeWidth = StrokeWidth,
                Dashed = ToolDashed,
                Points = new List<NormalizedPoint> { _dragStart, _dragCurrent }
            },
            _ => null
        };
    }

    private sealed class SkiaOverlayDrawOp : ICustomDrawOperation
    {
        private readonly List<PdfAnnotationItem> _annotations;
        private readonly List<PdfTextEditItem> _textEdits;
        private readonly List<NormalizedRect> _searchHits;
        private readonly List<NormalizedRect> _selectionRects;
        private readonly string _selectedId;
        private readonly PdfAnnotationItem? _draft;
        private readonly NormalizedRect? _cropDraft;
        private readonly bool _isDarkPaper;

        public Rect Bounds { get; }

        public SkiaOverlayDrawOp(
            Rect bounds,
            List<PdfAnnotationItem> annotations,
            List<PdfTextEditItem> textEdits,
            List<NormalizedRect> searchHits,
            List<NormalizedRect> selectionRects,
            string selectedId,
            PdfAnnotationItem? draft,
            NormalizedRect? cropDraft,
            bool isDarkPaper)
        {
            Bounds = bounds;
            _annotations = annotations;
            _textEdits = textEdits;
            _searchHits = searchHits;
            _selectionRects = selectionRects;
            _selectedId = selectedId;
            _draft = draft;
            _cropDraft = cropDraft;
            _isDarkPaper = isDarkPaper;
        }

        public void Dispose() { }
        public bool Equals(ICustomDrawOperation? other) => false;
        public bool HitTest(Point p) => Bounds.Contains(p);

        public void Render(ImmediateDrawingContext context)
        {
            var leaseFeature = context.TryGetFeature<ISkiaSharpApiLeaseFeature>();
            if (leaseFeature == null) return;
            using var lease = leaseFeature.Lease();
            var canvas = lease.SkCanvas;

            float w = (float)Bounds.Width;
            float h = (float)Bounds.Height;

            // Search match highlights
            if (_searchHits.Count > 0)
            {
                using var paint = new SKPaint { Color = new SKColor(0xF5, 0x9E, 0x0B, 0x66), IsAntialias = true };
                foreach (var r in _searchHits)
                {
                    canvas.DrawRoundRect(
                        new SKRect((float)(r.X * w), (float)(r.Y * h), (float)((r.X + r.Width) * w), (float)((r.Y + r.Height) * h)),
                        2, 2, paint);
                }
            }

            // Committed vector annotations + Vietnamese text edits
            SkiaPdfOverlayService.DrawOverlays(canvas, w, h, _annotations, _textEdits, _selectedId, _isDarkPaper);

            // In-progress draft shape/ink
            if (_draft != null)
            {
                SkiaPdfOverlayService.DrawOverlays(canvas, w, h, new[] { _draft }, Array.Empty<PdfTextEditItem>(), null, _isDarkPaper);
            }

            // Live text selection overlay (soft sapphire frost)
            if (_selectionRects.Count > 0)
            {
                using var selPaint = new SKPaint { Color = new SKColor(0x60, 0xA5, 0xFA, 0x58), IsAntialias = true };
                foreach (var r in _selectionRects)
                {
                    canvas.DrawRoundRect(
                        new SKRect((float)(r.X * w), (float)(r.Y * h), (float)((r.X + r.Width) * w), (float)((r.Y + r.Height) * h)),
                        2, 2, selPaint);
                }
            }

            // Crop rubber-band box
            if (_cropDraft != null)
            {
                var cr = new SKRect(
                    (float)(_cropDraft.X * w),
                    (float)(_cropDraft.Y * h),
                    (float)((_cropDraft.X + _cropDraft.Width) * w),
                    (float)((_cropDraft.Y + _cropDraft.Height) * h));
                using var shade = new SKPaint { Color = new SKColor(0x09, 0x0D, 0x16, 0x70) };
                canvas.DrawRect(0, 0, w, cr.Top, shade);
                canvas.DrawRect(0, cr.Bottom, w, h - cr.Bottom, shade);
                canvas.DrawRect(0, cr.Top, cr.Left, cr.Height, shade);
                canvas.DrawRect(cr.Right, cr.Top, w - cr.Right, cr.Height, shade);
                using var border = new SKPaint { Color = new SKColor(0x60, 0xA5, 0xFA), Style = SKPaintStyle.Stroke, StrokeWidth = 2 };
                canvas.DrawRect(cr, border);
            }
        }
    }
}
