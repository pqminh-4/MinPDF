using System;
using System.Collections.Generic;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Shapes;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;
using MinPDF.Native.Models;
using MinPDF.Native.ViewModels;

namespace MinPDF.Native.Views;

public partial class PresentationWindow : Window
{
    private readonly DocumentTabViewModel? _tab;
    private readonly PaperTheme _paperTheme;
    private int _currentPage;
    private bool _laserMode;
    private bool _penMode;
    private bool _drawing;
    private bool _blackout;
    private Polyline? _activeStroke;
    private readonly Ellipse _laserDot;

    public PresentationWindow()
    {
        InitializeComponent();
        _laserDot = new Ellipse { Width = 14, Height = 14, IsVisible = false };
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

        Opened += (_, _) => RenderCurrentSlide();
    }

    private void RenderCurrentSlide()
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

        if (desc.SourcePage is null)
        {
            SlideImage.Source = null;
            return;
        }

        int rot = (desc.RotationDelta + _tab.ViewRotationDelta) % 360;
        bool swap = rot is 90 or 270;
        double aspect = (swap ? desc.HeightPt : desc.WidthPt) / Math.Max(1, swap ? desc.WidthPt : desc.HeightPt);
        int targetH = 1600;
        int targetW = Math.Clamp((int)(targetH * aspect), 400, 2600);
        SlideImage.Source = _tab.PdfHandle.RenderPage(desc.SourcePage.Value - 1, targetW, targetH, rot, _paperTheme);
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        base.OnKeyDown(e);
        switch (e.Key)
        {
            case Key.Escape:
                if (_blackout)
                {
                    _blackout = false;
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
            case Key.P:
                TogglePen();
                e.Handled = true;
                break;
            case Key.C:
                ClearInk();
                e.Handled = true;
                break;
            case Key.B:
                _blackout = !_blackout;
                ScreenVeil.Background = Brushes.Black;
                ScreenVeil.IsVisible = _blackout;
                e.Handled = true;
                break;
            case Key.W:
                _blackout = !_blackout;
                ScreenVeil.Background = Brushes.White;
                ScreenVeil.IsVisible = _blackout;
                e.Handled = true;
                break;
        }
    }

    private void PrevSlide()
    {
        if (_currentPage > 1)
        {
            _currentPage--;
            RenderCurrentSlide();
        }
    }

    private void NextSlide()
    {
        if (_tab != null && _currentPage < _tab.VisiblePageCount)
        {
            _currentPage++;
            RenderCurrentSlide();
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

    private void TogglePen()
    {
        _penMode = !_penMode;
        if (_penMode) _laserMode = false;
        _laserDot.IsVisible = false;
        PenBtn.Classes.Set("active", _penMode);
        LaserBtn.Classes.Set("active", _laserMode);
    }

    private void ClearInk()
    {
        for (int i = InkCanvas.Children.Count - 1; i >= 0; i--)
            if (InkCanvas.Children[i] != _laserDot) InkCanvas.Children.RemoveAt(i);
    }

    private void OnStagePointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (!_penMode) return;
        _drawing = true;
        var pos = e.GetPosition(InkCanvas);
        _activeStroke = new Polyline
        {
            Stroke = new SolidColorBrush(Color.Parse("#EF4444")),
            StrokeThickness = 3.5,
            StrokeLineCap = PenLineCap.Round,
            StrokeJoin = PenLineJoin.Round,
            Points = new List<Point> { pos }
        };
        InkCanvas.Children.Add(_activeStroke);
    }

    private void OnStagePointerMoved(object? sender, PointerEventArgs e)
    {
        var pos = e.GetPosition(InkCanvas);
        if (_laserMode)
        {
            Canvas.SetLeft(_laserDot, pos.X - 7);
            Canvas.SetTop(_laserDot, pos.Y - 7);
        }
        if (_drawing && _activeStroke != null)
        {
            _activeStroke.Points.Add(pos);
        }
    }

    private void OnStagePointerReleased(object? sender, PointerReleasedEventArgs e)
    {
        _drawing = false;
        _activeStroke = null;
    }

    private void OnPrevClick(object? sender, RoutedEventArgs e) => PrevSlide();
    private void OnNextClick(object? sender, RoutedEventArgs e) => NextSlide();
    private void OnToggleLaserClick(object? sender, RoutedEventArgs e) => ToggleLaser();
    private void OnTogglePenClick(object? sender, RoutedEventArgs e) => TogglePen();
    private void OnClearInkClick(object? sender, RoutedEventArgs e) => ClearInk();
    private void OnToggleBlackoutClick(object? sender, RoutedEventArgs e)
    {
        _blackout = !_blackout;
        ScreenVeil.Background = Brushes.Black;
        ScreenVeil.IsVisible = _blackout;
    }
    private void OnExitClick(object? sender, RoutedEventArgs e) => Close();
}
