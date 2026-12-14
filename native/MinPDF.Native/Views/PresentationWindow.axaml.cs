using System;
using System.Buffers;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Collections;
using Avalonia.Controls;
using Avalonia.Controls.Shapes;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using Avalonia.Threading;
using MinPDF.Native.Models;
using MinPDF.Native.Services;
using MinPDF.Native.ViewModels;
using SkiaSharp;

namespace MinPDF.Native.Views;

public partial class PresentationWindow : Window
{
    private readonly DocumentTabViewModel? _tab;
    private readonly PaperTheme _paperTheme;
    private int _currentPage;
    private bool _laserMode;
    private bool _laserCyan;
    private bool _penMode;
    private bool _drawing;
    private int _veilMode; // 0 = off, 1 = black, 2 = white
    private bool _autoPlay;
    private Polyline? _activeStroke;
    private AvaloniaList<Point>? _activePoints;
    private readonly Ellipse _laserDot;
    private WriteableBitmap? _currentSlideBitmap;
    private CancellationTokenSource? _renderCts;
    private readonly DispatcherTimer _clockTimer;
    private readonly DispatcherTimer _autoPlayTimer;
    private readonly DateTime _startedAt = DateTime.UtcNow;

    public PresentationWindow()
    {
        InitializeComponent();
        _laserDot = new Ellipse { Width = 14, Height = 14, IsVisible = false };
        _clockTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _autoPlayTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(5) };
    }

    public PresentationWindow(DocumentTabViewModel tab, PaperTheme paperTheme)
    {
        InitializeComponent();
        _tab = tab;
        _paperTheme = paperTheme;
        _currentPage = Math.Clamp(tab.CurrentPage, 1, tab.VisiblePageCount);

        _laserDot = new Ellipse
        {
            Width = 14,
            Height = 14,
            Fill = new SolidColorBrush(Color.Parse("#EF4444")),
            Stroke = new SolidColorBrush(Color.Parse("#88FCA5A5")),
            StrokeThickness = 4,
            IsVisible = false
        };
        InkCanvas.Children.Add(_laserDot);

        _clockTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _clockTimer.Tick += (_, _) =>
        {
            var el = DateTime.UtcNow - _startedAt;
            ElapsedTimerText.Text = $"{(int)el.TotalMinutes:00}:{el.Seconds:00}";
        };
        _autoPlayTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(5) };
        _autoPlayTimer.Tick += (_, _) =>
        {
            if (_tab == null) return;
            if (_currentPage < _tab.VisiblePageCount) NextSlide();
            else ToggleAutoPlay();
        };

        Opened += (_, _) =>
        {
            _clockTimer.Start();
            BuildSlideOverviewGrid();
            RenderCurrentSlideAsync();
        };
        Closed += (_, _) =>
        {
            _clockTimer.Stop();
            _autoPlayTimer.Stop();
            _renderCts?.Cancel();
            _renderCts?.Dispose();
            SlideImage.Source = null;
            _currentSlideBitmap?.Dispose();
            _currentSlideBitmap = null;
        };
    }

    private void BuildSlideOverviewGrid()
    {
        SlideGridWrap.Children.Clear();
        if (_tab == null) return;
        int count = _tab.VisiblePageCount;
        for (int i = 1; i <= count; i++)
        {
            int pageNum = i;
            var btn = new Button
            {
                Width = 148,
                Height = 96,
                Margin = new Thickness(8),
                Classes = { "soft-btn" },
                Content = new StackPanel
                {
                    Spacing = 4,
                    HorizontalAlignment = Avalonia.Layout.HorizontalAlignment.Center,
                    Children =
                    {
                        new TextBlock { Text = $"Slide {pageNum}", FontWeight = FontWeight.SemiBold, FontSize = 14, HorizontalAlignment = Avalonia.Layout.HorizontalAlignment.Center },
                        new TextBlock { Text = $"Trang {pageNum} / {count}", FontSize = 11, Foreground = Brushes.LightGray, HorizontalAlignment = Avalonia.Layout.HorizontalAlignment.Center }
                    }
                }
            };
            btn.Click += (_, _) =>
            {
                _currentPage = pageNum;
                SlideGridOverlay.IsVisible = false;
                RenderCurrentSlideAsync();
            };
            SlideGridWrap.Children.Add(btn);
        }
    }

    private void RenderCurrentSlideAsync()
    {
        if (_tab == null) return;
        var vis = _tab.GetVisiblePages();
        if (vis.Count == 0) return;

        _currentPage = Math.Clamp(_currentPage, 1, vis.Count);
        var desc = vis[_currentPage - 1];
        SlideCounterText.Text = $"{_currentPage} / {vis.Count}";

        // Clear live ink strokes on slide change
        for (int i = InkCanvas.Children.Count - 1; i >= 0; i--)
        {
            if (InkCanvas.Children[i] != _laserDot) InkCanvas.Children.RemoveAt(i);
        }

        _renderCts?.Cancel();
        _renderCts?.Dispose();
        _renderCts = new CancellationTokenSource();
        var ct = _renderCts.Token;

        int pageNumber = _currentPage;
        int totalPages = vis.Count;
        int rot = (desc.RotationDelta + _tab.ViewRotationDelta + 360) % 360;
        bool swap = rot is 90 or 270;
        double aspect = (swap ? desc.HeightPt : desc.WidthPt) / Math.Max(1, swap ? desc.WidthPt : desc.HeightPt);
        int targetH = 1520;
        int targetW = Math.Clamp((int)Math.Round(targetH * aspect), 420, 2560);

        var handle = _tab.PdfHandle;
        var anns = _tab.Annotations.Where(a => a.PageNumber == pageNumber).Select(a => a.DeepClone()).ToList();
        var txts = _tab.TextEdits.Where(t => t.PageNumber == pageNumber).Select(t => t.DeepClone()).ToList();
        var wm = _tab.Watermark;
        var hf = _tab.HeaderFooter;
        var theme = _paperTheme;

        _ = Task.Run(() =>
        {
            if (ct.IsCancellationRequested) return;
            var info = new SKImageInfo(targetW, targetH, SKColorType.Bgra8888, SKAlphaType.Opaque);
            using var skBmp = new SKBitmap(info);
            using var canvas = new SKCanvas(skBmp);
            canvas.Clear(theme is PaperTheme.Obsidian or PaperTheme.Slate ? new SKColor(0x14, 0x19, 0x23) : SKColors.White);

            if (desc.SourcePage.HasValue)
            {
                int byteLen = targetW * targetH * 4;
                byte[] pooled = ArrayPool<byte>.Shared.Rent(byteLen);
                try
                {
                    if (handle.RenderPageToBgra(desc.SourcePage.Value - 1, targetW, targetH, rot, theme, pooled))
                    {
                        Marshal.Copy(pooled, 0, skBmp.GetPixels(), byteLen);
                    }
                }
                finally
                {
                    ArrayPool<byte>.Shared.Return(pooled);
                }
            }

            // Composite Skia annotations, Unicode text edits, watermark & header/footer onto the live slide!
            SkiaPdfOverlayService.DrawOverlays(
                canvas, targetW, targetH, anns, txts, null,
                theme is PaperTheme.Obsidian or PaperTheme.Slate,
                wm, hf, pageNumber, totalPages);
            canvas.Flush();

            if (ct.IsCancellationRequested) return;

            var wb = new WriteableBitmap(new PixelSize(targetW, targetH), new Vector(96, 96), PixelFormat.Bgra8888, AlphaFormat.Opaque);
            using (var fb = wb.Lock())
            {
                int srcRowBytes = targetW * 4;
                IntPtr srcPtr = skBmp.GetPixels();
                if (fb.RowBytes == srcRowBytes)
                {
                    unsafe
                    {
                        Buffer.MemoryCopy((void*)srcPtr, (void*)fb.Address, (long)srcRowBytes * targetH, (long)srcRowBytes * targetH);
                    }
                }
                else
                {
                    unsafe
                    {
                        byte* s = (byte*)srcPtr;
                        byte* d = (byte*)fb.Address;
                        for (int y = 0; y < targetH; y++)
                            Buffer.MemoryCopy(s + (long)y * srcRowBytes, d + (long)y * fb.RowBytes, fb.RowBytes, srcRowBytes);
                    }
                }
            }

            Dispatcher.UIThread.Post(() =>
            {
                if (ct.IsCancellationRequested)
                {
                    wb.Dispose();
                    return;
                }
                var old = _currentSlideBitmap;
                _currentSlideBitmap = wb;
                SlideImage.Source = wb;
                old?.Dispose();
            });
        }, ct);
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        base.OnKeyDown(e);
        switch (e.Key)
        {
            case Key.Escape:
                if (SlideGridOverlay.IsVisible)
                {
                    SlideGridOverlay.IsVisible = false;
                }
                else if (_veilMode != 0)
                {
                    _veilMode = 0;
                    ScreenVeil.IsVisible = false;
                }
                else
                {
                    Close();
                }
                e.Handled = true;
                break;
            case Key.Right:
            case Key.Down:
            case Key.Space:
            case Key.PageDown:
                NextSlide();
                e.Handled = true;
                break;
            case Key.Left:
            case Key.Up:
            case Key.PageUp:
                PrevSlide();
                e.Handled = true;
                break;
            case Key.L:
                ToggleLaser();
                e.Handled = true;
                break;
            case Key.T:
                ToggleLaserColor();
                e.Handled = true;
                break;
            case Key.P:
                TogglePen();
                e.Handled = true;
                break;
            case Key.C:
                ClearInk();
                e.Handled = true;
                break;
            case Key.A:
                ToggleAutoPlay();
                e.Handled = true;
                break;
            case Key.G:
                SlideGridOverlay.IsVisible = !SlideGridOverlay.IsVisible;
                e.Handled = true;
                break;
            case Key.B:
                _veilMode = _veilMode == 1 ? 0 : 1;
                ScreenVeil.Background = Brushes.Black;
                ScreenVeil.IsVisible = _veilMode != 0;
                e.Handled = true;
                break;
            case Key.W:
                // Properly switches from Blackout -> Whiteout instead of hiding!
                _veilMode = _veilMode == 2 ? 0 : 2;
                ScreenVeil.Background = Brushes.White;
                ScreenVeil.IsVisible = _veilMode != 0;
                e.Handled = true;
                break;
        }
    }

    private void PrevSlide()
    {
        if (_currentPage > 1)
        {
            _currentPage--;
            RenderCurrentSlideAsync();
        }
    }

    private void NextSlide()
    {
        if (_tab != null && _currentPage < _tab.VisiblePageCount)
        {
            _currentPage++;
            RenderCurrentSlideAsync();
        }
    }

    private void ToggleLaser()
    {
        _laserMode = !_laserMode;
        if (_laserMode) _penMode = false;
        _laserDot.IsVisible = _laserMode;
        LaserBtn.Classes.Set("active", _laserMode);
        PenBtn.Classes.Set("active", _penMode);
    }

    private void ToggleLaserColor()
    {
        _laserCyan = !_laserCyan;
        _laserDot.Fill = new SolidColorBrush(Color.Parse(_laserCyan ? "#06B6D4" : "#EF4444"));
        _laserDot.Stroke = new SolidColorBrush(Color.Parse(_laserCyan ? "#8867E8F9" : "#88FCA5A5"));
    }

    private void TogglePen()
    {
        _penMode = !_penMode;
        if (_penMode) _laserMode = false;
        _laserDot.IsVisible = false;
        PenBtn.Classes.Set("active", _penMode);
        LaserBtn.Classes.Set("active", _laserMode);
    }

    private void ToggleAutoPlay()
    {
        _autoPlay = !_autoPlay;
        AutoPlayBtn.Classes.Set("active", _autoPlay);
        if (_autoPlay) _autoPlayTimer.Start();
        else _autoPlayTimer.Stop();
    }

    private void ClearInk()
    {
        for (int i = InkCanvas.Children.Count - 1; i >= 0; i--)
            if (InkCanvas.Children[i] != _laserDot) InkCanvas.Children.RemoveAt(i);
    }

    private void OnStagePointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (!_penMode || SlideGridOverlay.IsVisible) return;
        _drawing = true;
        var pos = e.GetPosition(InkCanvas);
        // Use AvaloniaList<Point> so Avalonia automatically notifies visual invalidation on every Add()!
        _activePoints = new AvaloniaList<Point> { pos };
        _activeStroke = new Polyline
        {
            Stroke = new SolidColorBrush(Color.Parse(_laserCyan ? "#06B6D4" : "#EF4444")),
            StrokeThickness = 3.5,
            StrokeLineCap = PenLineCap.Round,
            StrokeJoin = PenLineJoin.Round,
            Points = _activePoints
        };
        InkCanvas.Children.Add(_activeStroke);
        e.Pointer.Capture(StageRoot);
    }

    private void OnStagePointerMoved(object? sender, PointerEventArgs e)
    {
        var pos = e.GetPosition(InkCanvas);
        if (_laserMode)
        {
            Canvas.SetLeft(_laserDot, pos.X - 7);
            Canvas.SetTop(_laserDot, pos.Y - 7);
        }
        if (_drawing && _activePoints != null)
        {
            _activePoints.Add(pos);
        }
    }

    private void OnStagePointerReleased(object? sender, PointerReleasedEventArgs e)
    {
        _drawing = false;
        _activeStroke = null;
        _activePoints = null;
        e.Pointer.Capture(null);
    }

    private void OnStagePointerCaptureLost(object? sender, PointerCaptureLostEventArgs e)
    {
        _drawing = false;
        _activeStroke = null;
        _activePoints = null;
    }

    private void OnPrevClick(object? sender, RoutedEventArgs e) => PrevSlide();
    private void OnNextClick(object? sender, RoutedEventArgs e) => NextSlide();
    private void OnToggleLaserClick(object? sender, RoutedEventArgs e) => ToggleLaser();
    private void OnTogglePenClick(object? sender, RoutedEventArgs e) => TogglePen();
    private void OnClearInkClick(object? sender, RoutedEventArgs e) => ClearInk();
    private void OnToggleAutoPlayClick(object? sender, RoutedEventArgs e) => ToggleAutoPlay();
    private void OnToggleGridClick(object? sender, RoutedEventArgs e) => SlideGridOverlay.IsVisible = !SlideGridOverlay.IsVisible;
    private void OnToggleBlackoutClick(object? sender, RoutedEventArgs e)
    {
        _veilMode = _veilMode == 1 ? 0 : 1;
        ScreenVeil.Background = Brushes.Black;
        ScreenVeil.IsVisible = _veilMode != 0;
    }
    private void OnExitClick(object? sender, RoutedEventArgs e) => Close();
}
