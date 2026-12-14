using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Documents;
using Avalonia.Media;
using Avalonia.Platform;
using Avalonia.Rendering.SceneGraph;
using Avalonia.Skia;
using SkiaSharp;

namespace MinPDF.Native.Controls;

#if MINPDF_SETUP_INTERNAL
internal enum LucideIconKind
#else
public enum LucideIconKind
#endif
{
    // Core PDF Studio Tools (Floating Tool Capsule)
    Pointer,
    Hand,
    Highlighter,
    Underline,
    Strikethrough,
    PenLine,
    TypeBox,
    Square,
    ArrowUpRight,
    StickyNote,
    Stamp,
    Eraser,
    Crop,
    Circle,
    MinusLine,
    Squiggly,
    EyeOff,
    Ruler,
    Lock,
    Unlock,
    FileSignature,
    Scissors,
    Printer,
    FileOutput,
    Columns,

    // Top Chrome & Window Controls
    Undo,
    Redo,
    Save,
    Search,
    Sparkles,
    Play,
    SunMoon,
    Keyboard,
    HelpCircle,
    Plus,
    Minus,
    Close,
    Minimize,
    Maximize,

    // Docks, Navigation & Organization
    LayoutGrid,
    Bookmark,
    AnnotationsList,
    PanelLeft,
    PanelRight,
    ChevronLeft,
    ChevronRight,
    RotateCcw,
    RotateCw,
    Trash,
    FilePlus,
    Layers,
    Upload,
    Copy,

    // Paper Themes & Presentation
    Sun,
    Moon,
    BookOpen,
    Palette,
    Crosshair,
    ScreenDark,
    ScreenLight,
    Sliders,

    // Installer & System Integration Icons
    Download,
    FolderOpen,
    Check,
    CheckCircle,
    ShieldCheck,
    Cpu,
    Zap,
    ChevronDown,
    ChevronUp,
    AlertTriangle,
    ExternalLink,
    RefreshCw,
    User,
    Users,
    Settings
}

/// <summary>
/// Ultra-crisp native Skia/Avalonia 24x24 thin-stroke vector icon control (Lucide / Apple SF Symbols style).
/// Replaces chunky filled PathIcons and inconsistent OS Unicode glyphs with uniform 1.55px rounded vector strokes.
/// </summary>
#if MINPDF_SETUP_INTERNAL
internal sealed class LucideIcon : Control
#else
public sealed class LucideIcon : Control
#endif
{
    public static readonly StyledProperty<LucideIconKind> KindProperty =
        AvaloniaProperty.Register<LucideIcon, LucideIconKind>(nameof(Kind), LucideIconKind.Pointer);

    public static readonly StyledProperty<double> SizeProperty =
        AvaloniaProperty.Register<LucideIcon, double>(nameof(Size), 15.0);

    public static readonly StyledProperty<double> StrokeWidthProperty =
        AvaloniaProperty.Register<LucideIcon, double>(nameof(StrokeWidth), 1.65);

    public static readonly StyledProperty<IBrush?> ForegroundProperty =
        TextElement.ForegroundProperty.AddOwner<LucideIcon>();

    public LucideIconKind Kind
    {
        get => GetValue(KindProperty);
        set => SetValue(KindProperty, value);
    }

    public double Size
    {
        get => GetValue(SizeProperty);
        set => SetValue(SizeProperty, value);
    }

    public double StrokeWidth
    {
        get => GetValue(StrokeWidthProperty);
        set => SetValue(StrokeWidthProperty, value);
    }

    public IBrush? Foreground
    {
        get => GetValue(ForegroundProperty);
        set => SetValue(ForegroundProperty, value);
    }

    private static readonly ConcurrentDictionary<LucideIconKind, SKPath[]> PathCache = new();

    static LucideIcon()
    {
        AffectsRender<LucideIcon>(KindProperty, SizeProperty, StrokeWidthProperty, ForegroundProperty);
        AffectsMeasure<LucideIcon>(SizeProperty);
    }

    public LucideIcon()
    {
        IsHitTestVisible = false;
        HorizontalAlignment = Avalonia.Layout.HorizontalAlignment.Center;
        VerticalAlignment = Avalonia.Layout.VerticalAlignment.Center;
    }

    protected override Size MeasureOverride(Size availableSize)
    {
        double s = Math.Max(8, Size);
        return new Size(s, s);
    }

    public override void Render(DrawingContext context)
    {
        double s = Math.Max(8, Math.Min(Bounds.Width > 0 ? Bounds.Width : Size, Bounds.Height > 0 ? Bounds.Height : Size));
        var color = ResolveColor(Foreground);
        var paths = GetSkPaths(Kind);
        context.Custom(new LucideDrawOp(
            new Rect(0, 0, Math.Max(Bounds.Width, s), Math.Max(Bounds.Height, s)),
            paths,
            (float)s,
            (float)StrokeWidth,
            color));
    }

    private static SKColor ResolveColor(IBrush? brush)
    {
        if (brush is ISolidColorBrush scb)
        {
            var c = scb.Color;
            byte a = (byte)Math.Clamp((int)Math.Round(c.A * scb.Opacity), 0, 255);
            return new SKColor(c.R, c.G, c.B, a);
        }
        return new SKColor(0xF3, 0xF6, 0xFA, 0xFF);
    }

    public static SKPath[] GetSkPaths(LucideIconKind kind) =>
        PathCache.GetOrAdd(kind, BuildPaths);

    private static SKPath[] BuildPaths(LucideIconKind kind)
    {
        var raw = GetSvgPaths(kind);
        var list = new List<SKPath>(raw.Length);
        foreach (var d in raw)
        {
            var path = SKPath.ParseSvgPathData(d)
                ?? throw new InvalidOperationException($"Invalid SVG path in LucideIcon.{kind}: {d}");
            list.Add(path);
        }
        return list.ToArray();
    }

    private sealed class LucideDrawOp : ICustomDrawOperation
    {
        private readonly SKPath[] _paths;
        private readonly float _size;
        private readonly float _strokeWidth;
        private readonly SKColor _color;

        public Rect Bounds { get; }

        public LucideDrawOp(Rect bounds, SKPath[] paths, float size, float strokeWidth, SKColor color)
        {
            Bounds = bounds;
            _paths = paths;
            _size = size;
            _strokeWidth = strokeWidth;
            _color = color;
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

            float scale = _size / 24f;
            float ox = (float)((Bounds.Width - _size) * 0.5);
            float oy = (float)((Bounds.Height - _size) * 0.5);

            // Crisp optical hairline stroke in 24x24 design space (~1.35–1.55px logical on screen)
            float designStroke = Math.Clamp(_strokeWidth / Math.Max(scale, 0.25f) * (_size <= 13f ? 0.90f : 1.0f), 1.50f, 2.20f);

            canvas.Save();
            canvas.Translate(ox, oy);
            canvas.Scale(scale, scale);

            using var paint = new SKPaint
            {
                Color = _color,
                Style = SKPaintStyle.Stroke,
                StrokeWidth = designStroke,
                StrokeCap = SKStrokeCap.Round,
                StrokeJoin = SKStrokeJoin.Round,
                IsAntialias = true
            };

            foreach (var p in _paths)
            {
                canvas.DrawPath(p, paint);
            }

            canvas.Restore();
        }
    }

    /// <summary>
    /// Precision 24x24 Lucide / SF-Symbols open-stroke vector geometry definitions.
    /// Every path uses clean M/L/H/V/C/A/Z commands verified on the 0..24 optical grid.
    /// </summary>
    private static string[] GetSvgPaths(LucideIconKind kind) => kind switch
    {
        // 1. Floating Tool Capsule (Concept 3 Signature Precision Set)
        LucideIconKind.Pointer => new[]
        {
            "M 5 3.5 L 18.8 11.4 L 12.6 13.1 L 9.8 19.3 Z"
        },
        LucideIconKind.Hand => new[]
        {
            "M 18 11 V 6.5 A 1.5 1.5 0 0 0 15 6.5 V 10",
            "M 15 10 V 4.5 A 1.5 1.5 0 0 0 12 4.5 V 10",
            "M 12 10 V 5.5 A 1.5 1.5 0 0 0 9 5.5 V 12.5",
            "M 18 9.5 A 1.5 1.5 0 0 1 21 9.5 V 14 A 7 7 0 0 1 14 21 H 11.5 C 9.2 21 7.6 20.1 6.3 18.7 L 3.4 15.6 A 1.6 1.6 0 0 1 5.7 13.4 L 9 15.2"
        },
        LucideIconKind.Highlighter => new[]
        {
            "M 9 11 L 4 16 V 20 H 10 L 14.5 15.5",
            "M 20.5 11.5 L 16.5 15.5 A 1.5 1.5 0 0 1 14.4 15.5 L 9.5 10.6 A 1.5 1.5 0 0 1 9.5 8.5 L 13.5 4.5",
            "M 3 20 H 21"
        },
        LucideIconKind.Underline => new[]
        {
            "M 6.5 4 V 10.5 A 5.5 5.5 0 0 0 17.5 10.5 V 4",
            "M 4.5 20 H 19.5"
        },
        LucideIconKind.Strikethrough => new[]
        {
            "M 16 4 H 9.5 A 3.5 3.5 0 0 0 9.5 11 H 14.5 A 3.5 3.5 0 0 1 14.5 18 H 6",
            "M 4 12 H 20"
        },
        LucideIconKind.PenLine => new[]
        {
            "M 12 20 H 20.5",
            "M 16.4 3.6 A 2.1 2.1 0 0 1 19.4 6.6 L 7.6 18.4 L 3.5 19.5 L 4.6 15.4 Z"
        },
        LucideIconKind.TypeBox => new[]
        {
            "M 4 6 A 2 2 0 0 1 6 4 H 18 A 2 2 0 0 1 20 6 V 18 A 2 2 0 0 1 18 20 H 6 A 2 2 0 0 1 4 18 Z",
            "M 8.5 9 H 15.5",
            "M 12 9 V 16"
        },
        LucideIconKind.Square => new[]
        {
            "M 3.5 6 A 2.5 2.5 0 0 1 6 3.5 H 18 A 2.5 2.5 0 0 1 20.5 6 V 18 A 2.5 2.5 0 0 1 18 20.5 H 6 A 2.5 2.5 0 0 1 3.5 18 Z"
        },
        LucideIconKind.ArrowUpRight => new[]
        {
            "M 6.5 17.5 L 17.5 6.5",
            "M 8.5 6.5 H 17.5 V 15.5"
        },
        LucideIconKind.StickyNote => new[]
        {
            "M 15.5 3.5 H 5.5 A 2 2 0 0 0 3.5 5.5 V 18.5 A 2 2 0 0 0 5.5 20.5 H 18.5 A 2 2 0 0 0 20.5 18.5 V 8.5 Z",
            "M 15 3.5 V 8 A 1 1 0 0 0 16 9 H 20.5"
        },
        LucideIconKind.Stamp => new[]
        {
            "M 4.5 21 H 19.5",
            "M 4.5 17.5 V 15.5 A 2 2 0 0 1 6.5 13.5 H 17.5 A 2 2 0 0 1 19.5 15.5 V 17.5 Z",
            "M 10 13.5 V 9.5 C 10 8 9 7.4 9 5.8 A 3 3 0 0 1 15 5.8 C 15 7.4 14 8 14 9.5 V 13.5"
        },
        LucideIconKind.Eraser => new[]
        {
            "M 7.5 20.5 L 3.3 16.3 A 2.2 2.2 0 0 1 3.3 13.2 L 12.7 3.8 A 2.2 2.2 0 0 1 15.8 3.8 L 20.7 8.7 A 2.2 2.2 0 0 1 20.7 11.8 L 12 20.5 Z",
            "M 12 20.5 H 21",
            "M 6.2 10.5 L 13.8 18.1"
        },
        LucideIconKind.Crop => new[]
        {
            "M 6.5 2.5 V 16 A 1.5 1.5 0 0 0 8 17.5 H 21.5",
            "M 17.5 21.5 V 8 A 1.5 1.5 0 0 0 16 6.5 H 2.5"
        },
        LucideIconKind.Circle => new[]
        {
            "M 12 3.5 A 8.5 8.5 0 1 0 12 20.5 A 8.5 8.5 0 1 0 12 3.5 Z"
        },
        LucideIconKind.MinusLine => new[]
        {
            "M 4.5 19.5 L 19.5 4.5"
        },
        LucideIconKind.Squiggly => new[]
        {
            "M 3 14 Q 5.25 10 7.5 14 T 12 14 T 16.5 14 T 21 14"
        },
        LucideIconKind.EyeOff => new[]
        {
            "M 3 3 L 21 21",
            "M 10.6 10.6 A 2 2 0 0 0 13.4 13.4",
            "M 9.9 4.2 A 9.1 9.1 0 0 1 12 4 C 17 4 20.5 8 21.5 12 A 11.4 11.4 0 0 1 18.8 16.2",
            "M 6.6 6.6 A 11.5 11.5 0 0 0 2.5 12 C 3.5 16 7 20 12 20 A 9.4 9.4 0 0 0 15.8 19.2"
        },
        LucideIconKind.Ruler => new[]
        {
            "M 3.5 15.5 L 15.5 3.5 L 20.5 8.5 L 8.5 20.5 Z",
            "M 13 6 L 15 8",
            "M 10 9 L 12 11",
            "M 7 12 L 9 14"
        },
        LucideIconKind.Lock => new[]
        {
            "M 5 11 A 2 2 0 0 1 7 9 H 17 A 2 2 0 0 1 19 11 V 19 A 2 2 0 0 1 17 21 H 7 A 2 2 0 0 1 5 19 Z",
            "M 8 9 V 6.5 A 4 4 0 0 1 16 6.5 V 9"
        },
        LucideIconKind.Unlock => new[]
        {
            "M 5 11 A 2 2 0 0 1 7 9 H 17 A 2 2 0 0 1 19 11 V 19 A 2 2 0 0 1 17 21 H 7 A 2 2 0 0 1 5 19 Z",
            "M 8 9 V 6.5 A 4 4 0 0 1 15.7 5"
        },
        LucideIconKind.FileSignature => new[]
        {
            "M 14 3 H 6.5 A 2 2 0 0 0 4.5 5 V 19 A 2 2 0 0 0 6.5 21 H 17.5 A 2 2 0 0 0 19.5 19 V 8.5 Z",
            "M 14 3 V 8.5 H 19.5",
            "M 8 16.5 C 9.2 14.5 10.5 14.5 11.2 16 C 12 17.2 13 15 14.2 15.5 L 16 16.5"
        },
        LucideIconKind.Scissors => new[]
        {
            "M 6 6 A 2.5 2.5 0 1 0 6 11 A 2.5 2.5 0 1 0 6 6 Z",
            "M 6 13 A 2.5 2.5 0 1 0 6 18 A 2.5 2.5 0 1 0 6 13 Z",
            "M 20 5 L 8.2 14.2",
            "M 8.2 9.8 L 20 19"
        },
        LucideIconKind.Printer => new[]
        {
            "M 6 9 V 3.5 H 18 V 9",
            "M 6 18 H 4.5 A 1.5 1.5 0 0 1 3 16.5 V 11 A 2 2 0 0 1 5 9 H 19 A 2 2 0 0 1 21 11 V 16.5 A 1.5 1.5 0 0 1 19.5 18 H 18",
            "M 6 14 H 18 V 20.5 H 6 Z"
        },
        LucideIconKind.FileOutput => new[]
        {
            "M 14 3 H 6.5 A 2 2 0 0 0 4.5 5 V 19 A 2 2 0 0 0 6.5 21 H 17.5 A 2 2 0 0 0 19.5 19 V 13",
            "M 13 11 L 20.5 3.5",
            "M 15 3.5 H 20.5 V 9"
        },
        LucideIconKind.Columns => new[]
        {
            "M 3.5 5.5 A 2 2 0 0 1 5.5 3.5 H 18.5 A 2 2 0 0 1 20.5 5.5 V 18.5 A 2 2 0 0 1 18.5 20.5 H 5.5 A 2 2 0 0 1 3.5 18.5 Z",
            "M 12 3.5 V 20.5"
        },

        // 2. Top Chrome & Window Controls
        LucideIconKind.Undo => new[]
        {
            "M 4 7.5 V 12.5 H 9",
            "M 20 17.5 A 8.5 8.5 0 0 0 11.5 9 C 8.4 9 5.7 10.5 4.2 12.5"
        },
        LucideIconKind.Redo => new[]
        {
            "M 20 7.5 V 12.5 H 15",
            "M 4 17.5 A 8.5 8.5 0 0 1 12.5 9 C 15.6 9 18.3 10.5 19.8 12.5"
        },
        LucideIconKind.Save => new[]
        {
            "M 5 3.5 H 16 L 20.5 8 V 19 A 1.5 1.5 0 0 1 19 20.5 H 5 A 1.5 1.5 0 0 1 3.5 19 V 5 A 1.5 1.5 0 0 1 5 3.5 Z",
            "M 7.5 20.5 V 13.5 H 16.5 V 20.5",
            "M 7.5 3.5 V 8 H 14.5"
        },
        LucideIconKind.Search => new[]
        {
            "M 10.5 4 A 6.5 6.5 0 1 0 10.5 17 A 6.5 6.5 0 1 0 10.5 4 Z",
            "M 15.4 15.4 L 20.5 20.5"
        },
        LucideIconKind.Sparkles => new[]
        {
            "M 11 3 L 12.9 8.6 L 18.5 10.5 L 12.9 12.4 L 11 18 L 9.1 12.4 L 3.5 10.5 L 9.1 8.6 Z",
            "M 18.5 15.5 L 19.3 17.7 L 21.5 18.5 L 19.3 19.3 L 18.5 21.5 L 17.7 19.3 L 15.5 18.5 L 17.7 17.7 Z"
        },
        LucideIconKind.Play => new[]
        {
            "M 6.5 4.5 L 19.5 12 L 6.5 19.5 Z"
        },
        LucideIconKind.SunMoon => new[]
        {
            "M 12 8 A 2.8 2.8 0 0 0 16 12 A 4 4 0 1 1 12 8 Z",
            "M 12 2.5 V 4.5",
            "M 12 19.5 V 21.5",
            "M 4.9 4.9 L 6.3 6.3",
            "M 17.7 17.7 L 19.1 19.1",
            "M 2.5 12 H 4.5",
            "M 19.5 12 H 21.5",
            "M 6.3 17.7 L 4.9 19.1",
            "M 19.1 4.9 L 17.7 6.3"
        },
        LucideIconKind.Keyboard => new[]
        {
            "M 3 6.5 A 2 2 0 0 1 5 4.5 H 19 A 2 2 0 0 1 21 6.5 V 17.5 A 2 2 0 0 1 19 19.5 H 5 A 2 2 0 0 1 3 17.5 Z",
            "M 7 9.5 H 7.1",
            "M 11 9.5 H 11.1",
            "M 15 9.5 H 15.1",
            "M 17 13 H 17.1",
            "M 7 13 H 7.1",
            "M 8.5 16 H 15.5"
        },
        LucideIconKind.HelpCircle => new[]
        {
            "M 12 3 A 9 9 0 1 0 12 21 A 9 9 0 1 0 12 3 Z",
            "M 9.3 9.2 A 2.8 2.8 0 0 1 14.7 10.2 C 14.7 12 12 12.6 12 14",
            "M 12 17.2 H 12.1"
        },
        LucideIconKind.Plus => new[]
        {
            "M 12 5 V 19",
            "M 5 12 H 19"
        },
        LucideIconKind.Minus => new[]
        {
            "M 5 12 H 19"
        },
        LucideIconKind.Close => new[]
        {
            "M 6 6 L 18 18",
            "M 18 6 L 6 18"
        },
        LucideIconKind.Minimize => new[]
        {
            "M 5 12 H 19"
        },
        LucideIconKind.Maximize => new[]
        {
            "M 5.5 5.5 H 18.5 V 18.5 H 5.5 Z"
        },

        // 3. Docks, Navigation & Organization
        LucideIconKind.LayoutGrid => new[]
        {
            "M 4 5 A 1 1 0 0 1 5 4 H 9.5 A 1 1 0 0 1 10.5 5 V 9.5 A 1 1 0 0 1 9.5 10.5 H 5 A 1 1 0 0 1 4 9.5 Z",
            "M 13.5 5 A 1 1 0 0 1 14.5 4 H 19 A 1 1 0 0 1 20 5 V 9.5 A 1 1 0 0 1 19 10.5 H 14.5 A 1 1 0 0 1 13.5 9.5 Z",
            "M 4 14.5 A 1 1 0 0 1 5 13.5 H 9.5 A 1 1 0 0 1 10.5 14.5 V 19 A 1 1 0 0 1 9.5 20 H 5 A 1 1 0 0 1 4 19 Z",
            "M 13.5 14.5 A 1 1 0 0 1 14.5 13.5 H 19 A 1 1 0 0 1 20 14.5 V 19 A 1 1 0 0 1 19 20 H 14.5 A 1 1 0 0 1 13.5 19 Z"
        },
        LucideIconKind.Bookmark => new[]
        {
            "M 6 4 A 1.5 1.5 0 0 1 7.5 2.5 H 16.5 A 1.5 1.5 0 0 1 18 4 V 21 L 12 17 L 6 21 Z"
        },
        LucideIconKind.AnnotationsList => new[]
        {
            "M 4 6 A 2 2 0 0 1 6 4 H 18 A 2 2 0 0 1 20 6 V 14.5 A 2 2 0 0 1 18 16.5 H 9 L 4.5 20.5 V 16.5 A 1 1 0 0 1 4 15.5 Z",
            "M 8 9 H 16",
            "M 8 12.5 H 13"
        },
        LucideIconKind.PanelLeft => new[]
        {
            "M 3.5 5.5 A 2 2 0 0 1 5.5 3.5 H 18.5 A 2 2 0 0 1 20.5 5.5 V 18.5 A 2 2 0 0 1 18.5 20.5 H 5.5 A 2 2 0 0 1 3.5 18.5 Z",
            "M 9 3.5 V 20.5"
        },
        LucideIconKind.PanelRight => new[]
        {
            "M 3.5 5.5 A 2 2 0 0 1 5.5 3.5 H 18.5 A 2 2 0 0 1 20.5 5.5 V 18.5 A 2 2 0 0 1 18.5 20.5 H 5.5 A 2 2 0 0 1 3.5 18.5 Z",
            "M 15 3.5 V 20.5"
        },
        LucideIconKind.ChevronLeft => new[]
        {
            "M 15 5.5 L 8.5 12 L 15 18.5"
        },
        LucideIconKind.ChevronRight => new[]
        {
            "M 9 5.5 L 15.5 12 L 9 18.5"
        },
        LucideIconKind.RotateCcw => new[]
        {
            "M 3.5 12 A 8.5 8.5 0 1 0 6.5 5.5 L 3.5 8.5",
            "M 3.5 3.5 V 8.5 H 8.5"
        },
        LucideIconKind.RotateCw => new[]
        {
            "M 20.5 12 A 8.5 8.5 0 1 1 17.5 5.5 L 20.5 8.5",
            "M 20.5 3.5 V 8.5 H 15.5"
        },
        LucideIconKind.Trash => new[]
        {
            "M 4 6.5 H 20",
            "M 9 6.5 V 4.5 A 1 1 0 0 1 10 3.5 H 14 A 1 1 0 0 1 15 4.5 V 6.5",
            "M 6 6.5 L 7 19.2 A 1.5 1.5 0 0 0 8.5 20.5 H 15.5 A 1.5 1.5 0 0 0 17 19.2 L 18 6.5",
            "M 10 10.5 V 16.5",
            "M 14 10.5 V 16.5"
        },
        LucideIconKind.FilePlus => new[]
        {
            "M 14.5 3 H 6.5 A 2 2 0 0 0 4.5 5 V 19 A 2 2 0 0 0 6.5 21 H 17.5 A 2 2 0 0 0 19.5 19 V 8 Z",
            "M 14 3 V 8 H 19.5",
            "M 12 11.5 V 17.5",
            "M 9 14.5 H 15"
        },
        LucideIconKind.Layers => new[]
        {
            "M 12 3 L 2.5 8 L 12 13 L 21.5 8 Z",
            "M 2.5 12.5 L 12 17.5 L 21.5 12.5",
            "M 2.5 16.8 L 12 21.5 L 21.5 16.8"
        },
        LucideIconKind.Upload => new[]
        {
            "M 12 15.5 V 4",
            "M 7.5 8.5 L 12 4 L 16.5 8.5",
            "M 4 15.5 V 18 A 2 2 0 0 0 6 20 H 18 A 2 2 0 0 0 20 18 V 15.5"
        },
        LucideIconKind.Copy => new[]
        {
            "M 8.5 8.5 H 18.5 A 1.5 1.5 0 0 1 20 10 V 18.5 A 1.5 1.5 0 0 1 18.5 20 H 10 A 1.5 1.5 0 0 1 8.5 18.5 Z",
            "M 5.5 15.5 H 5 A 1.5 1.5 0 0 1 3.5 14 V 5.5 A 1.5 1.5 0 0 1 5 4 H 13.5 A 1.5 1.5 0 0 1 15 5.5 V 6"
        },

        // 4. Paper Themes & Presentation
        LucideIconKind.Sun => new[]
        {
            "M 12 8 A 4 4 0 1 0 12 16 A 4 4 0 1 0 12 8 Z",
            "M 12 2.5 V 4.5",
            "M 12 19.5 V 21.5",
            "M 4.9 4.9 L 6.3 6.3",
            "M 17.7 17.7 L 19.1 19.1",
            "M 2.5 12 H 4.5",
            "M 19.5 12 H 21.5",
            "M 4.9 19.1 L 6.3 17.7",
            "M 17.7 6.3 L 19.1 4.9"
        },
        LucideIconKind.Moon => new[]
        {
            "M 19.5 14.5 A 7.8 7.8 0 1 1 9.5 4.5 A 6.2 6.2 0 0 0 19.5 14.5 Z"
        },
        LucideIconKind.BookOpen => new[]
        {
            "M 12 6.5 A 3.5 3.5 0 0 0 8.5 3.5 H 3 V 18 H 9 A 3 3 0 0 1 12 20.5 A 3 3 0 0 1 15 18 H 21 V 3.5 H 15.5 A 3.5 3.5 0 0 0 12 6.5 Z",
            "M 12 6.5 V 20.5"
        },
        LucideIconKind.Palette => new[]
        {
            "M 12 3 A 9 9 0 0 0 12 21 A 1.8 1.8 0 0 0 13.8 19.2 C 13.8 18.7 13.6 18.2 13.4 17.8 A 1.5 1.5 0 0 1 14.7 15.5 H 17 A 4 4 0 0 0 21 11.5 C 21 6.8 17 3 12 3 Z",
            "M 8 10.5 H 8.1",
            "M 11.5 7.5 H 11.6",
            "M 15.5 9 H 15.6"
        },
        LucideIconKind.Crosshair => new[]
        {
            "M 12 4 A 8 8 0 1 0 12 20 A 8 8 0 1 0 12 4 Z",
            "M 12 2 V 6",
            "M 12 18 V 22",
            "M 2 12 H 6",
            "M 18 12 H 22"
        },
        LucideIconKind.ScreenDark => new[]
        {
            "M 3 5.5 A 2 2 0 0 1 5 3.5 H 19 A 2 2 0 0 1 21 5.5 V 15.5 A 2 2 0 0 1 19 17.5 H 5 A 2 2 0 0 1 3 15.5 Z",
            "M 8 21 H 16",
            "M 12 17.5 V 21",
            "M 6.5 7 L 17.5 14"
        },
        LucideIconKind.ScreenLight => new[]
        {
            "M 3 5.5 A 2 2 0 0 1 5 3.5 H 19 A 2 2 0 0 1 21 5.5 V 15.5 A 2 2 0 0 1 19 17.5 H 5 A 2 2 0 0 1 3 15.5 Z",
            "M 8 21 H 16",
            "M 12 17.5 V 21"
        },
        LucideIconKind.Sliders => new[]
        {
            "M 4 7 H 10",
            "M 14 7 H 20",
            "M 10 5 V 9",
            "M 4 17 H 14",
            "M 18 17 H 20",
            "M 14 15 V 19"
        },

        // 5. Installer & System Integration Icons
        LucideIconKind.Download => new[]
        {
            "M 12 4 V 15.5",
            "M 7.5 11 L 12 15.5 L 16.5 11",
            "M 4 16 V 18.5 A 2 2 0 0 0 6 20.5 H 18 A 2 2 0 0 0 20 18.5 V 16"
        },
        LucideIconKind.FolderOpen => new[]
        {
            "M 3 7 A 2 2 0 0 1 5 5 H 9.5 L 11.5 7.5 H 19 A 2 2 0 0 1 21 9.5 V 11",
            "M 3 11 H 21 L 19.2 18.5 A 2 2 0 0 1 17.3 20 H 5.2 A 2 2 0 0 1 3.3 18.3 Z"
        },
        LucideIconKind.Check => new[]
        {
            "M 5 12.5 L 9.8 17.3 L 19.2 7.2"
        },
        LucideIconKind.CheckCircle => new[]
        {
            "M 12 3 A 9 9 0 1 0 12 21 A 9 9 0 1 0 12 3 Z",
            "M 8.5 12.3 L 10.9 14.7 L 15.8 9.6"
        },
        LucideIconKind.ShieldCheck => new[]
        {
            "M 12 3 L 4.5 6 V 11.5 C 4.5 16.3 7.7 20 12 21.5 C 16.3 20 19.5 16.3 19.5 11.5 V 6 Z",
            "M 8.8 12.2 L 11 14.4 L 15.5 9.8"
        },
        LucideIconKind.Cpu => new[]
        {
            "M 6 6 H 18 V 18 H 6 Z",
            "M 9.5 9.5 H 14.5 V 14.5 H 9.5 Z",
            "M 9 3 V 6",
            "M 15 3 V 6",
            "M 9 18 V 21",
            "M 15 18 V 21",
            "M 3 9 H 6",
            "M 3 15 H 6",
            "M 18 9 H 21",
            "M 18 15 H 21"
        },
        LucideIconKind.Zap => new[]
        {
            "M 13.2 2.8 L 4.5 13.5 H 11.5 L 10.8 21.2 L 19.5 10.5 H 12.5 Z"
        },
        LucideIconKind.ChevronDown => new[]
        {
            "M 6 9 L 12 15 L 18 9"
        },
        LucideIconKind.ChevronUp => new[]
        {
            "M 6 15 L 12 9 L 18 15"
        },
        LucideIconKind.AlertTriangle => new[]
        {
            "M 10.3 4.5 L 2.8 17.8 A 1.8 1.8 0 0 0 4.4 20.5 H 19.6 A 1.8 1.8 0 0 0 21.2 17.8 L 13.7 4.5 A 1.9 1.9 0 0 0 10.3 4.5 Z",
            "M 12 9.5 V 13.8",
            "M 12 17 H 12.1"
        },
        LucideIconKind.ExternalLink => new[]
        {
            "M 14 4 H 20 V 10",
            "M 10.5 13.5 L 20 4",
            "M 18 13.5 V 18.5 A 1.5 1.5 0 0 1 16.5 20 H 5.5 A 1.5 1.5 0 0 1 4 18.5 V 7.5 A 1.5 1.5 0 0 1 5.5 6 H 10.5"
        },
        LucideIconKind.RefreshCw => new[]
        {
            "M 20 11 A 8 8 0 0 0 6.2 5.8 L 4 8",
            "M 4 4 V 8 H 8",
            "M 4 13 A 8 8 0 0 0 17.8 18.2 L 20 16",
            "M 20 20 V 16 H 16"
        },
        LucideIconKind.User => new[]
        {
            "M 12 4.5 A 3.8 3.8 0 1 0 12 12.1 A 3.8 3.8 0 1 0 12 4.5 Z",
            "M 5 20 A 7 7 0 0 1 19 20"
        },
        LucideIconKind.Users => new[]
        {
            "M 9.5 5 A 3.5 3.5 0 1 0 9.5 12 A 3.5 3.5 0 1 0 9.5 5 Z",
            "M 3 19.5 A 6.5 6.5 0 0 1 16 19.5",
            "M 16 5.5 A 3 3 0 0 1 16 11.5",
            "M 17.5 14.5 A 5.5 5.5 0 0 1 21 19.5"
        },
        LucideIconKind.Settings => new[]
        {
            "M 12 9 A 3 3 0 1 0 12 15 A 3 3 0 1 0 12 9 Z",
            "M 19.4 15 A 1.65 1.65 0 0 0 19.73 16.82 L 19.79 16.88 A 2 2 0 1 1 16.96 19.71 L 16.9 19.65 A 1.65 1.65 0 0 0 15.08 19.32 A 1.65 1.65 0 0 0 14.08 20.83 V 21 A 2 2 0 1 1 10.08 21 V 20.91 A 1.65 1.65 0 0 0 9 19.4 A 1.65 1.65 0 0 0 7.18 19.73 L 7.12 19.79 A 2 2 0 1 1 4.29 16.96 L 4.35 16.9 A 1.65 1.65 0 0 0 4.68 15.08 A 1.65 1.65 0 0 0 3.17 14.08 H 3 A 2 2 0 1 1 3 10.08 H 3.09 A 1.65 1.65 0 0 0 4.6 9 A 1.65 1.65 0 0 0 4.27 7.18 L 4.21 7.12 A 2 2 0 1 1 7.04 4.29 L 7.1 4.35 A 1.65 1.65 0 0 0 8.92 4.68 H 9 A 1.65 1.65 0 0 0 10 3.17 V 3 A 2 2 0 1 1 14 3 V 3.09 A 1.65 1.65 0 0 0 15 4.6 A 1.65 1.65 0 0 0 16.82 4.27 L 16.88 4.21 A 2 2 0 1 1 19.71 7.04 L 19.65 7.1 A 1.65 1.65 0 0 0 19.32 8.92 V 9 A 1.65 1.65 0 0 0 20.83 10 H 21 A 2 2 0 1 1 21 14 H 20.91 A 1.65 1.65 0 0 0 19.4 15 Z"
        },
        _ => new[] { "M 12 4 A 8 8 0 1 0 12 20 A 8 8 0 1 0 12 4 Z" }
    };
}
