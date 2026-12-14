using System;
using System.Buffers;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Text;
using Avalonia.Platform;
using MinPDF.Native.Models;
using SkiaSharp;

namespace MinPDF.Native.Services;

/// <summary>
/// Leak-free native SkiaSharp vector overlay, watermark, header/footer, sample PDF &amp; export service:
/// - Thread-safe cached `SKTypeface` registry (zero per-frame native handle leaks!)
/// - Every `SKPaint`, `SKFont`, `SKPathEffect`, and `SKData` cleanly disposed
/// - Adaptive contrast on Obsidian/Slate dark paper &amp; clipped word-wrapping
/// - Supports Export to PNG/JPEG images, Markdown, HTML, and Plain Text.
/// </summary>
public static class SkiaPdfOverlayService
{
    private static readonly object FontInitLock = new();
    private static bool _fontsInitialized;
    private static SKTypeface? _sansRegular;
    private static SKTypeface? _sansBold;
    private static SKTypeface? _sansItalic;
    private static SKTypeface? _serifRegular;
    private static SKTypeface? _serifBold;
    private static SKTypeface? _monoRegular;
    private static readonly ConcurrentDictionary<(string Family, int Weight, int Slant), SKTypeface> SystemTypefaceCache = new();

    private static SKTypeface LoadEmbeddedOrSystem(string assetUri, string fallbackFamily, SKFontStyle style)
    {
        try
        {
            var uri = new Uri(assetUri);
            if (AssetLoader.Exists(uri))
            {
                using var stream = AssetLoader.Open(uri);
                using var ms = new MemoryStream();
                stream.CopyTo(ms);
                using var data = SKData.CreateCopy(ms.ToArray());
                var tf = SKTypeface.FromData(data);
                if (tf != null) return tf;
            }
        }
        catch { }

        try
        {
            string fileName = Path.GetFileName(assetUri);
            string[] probeDirs =
            {
                Path.Combine(AppContext.BaseDirectory, "Assets", "Fonts"),
                Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "..", "..", "..", "..", "..", "public", "fonts"))
            };
            foreach (var dir in probeDirs)
            {
                var p = Path.Combine(dir, fileName);
                if (File.Exists(p))
                {
                    var tf = SKTypeface.FromFile(p);
                    if (tf != null) return tf;
                }
            }
        }
        catch { }

        return SKTypeface.FromFamilyName(fallbackFamily, style) ?? SKTypeface.Default;
    }

    private static void EnsureEmbeddedFonts()
    {
        if (_fontsInitialized) return;
        lock (FontInitLock)
        {
            if (_fontsInitialized) return;
            _sansRegular = LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/sans-regular.ttf", "Segoe UI", SKFontStyle.Normal);
            _sansBold = LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/sans-bold.ttf", "Segoe UI", SKFontStyle.Bold);
            _sansItalic = LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/sans-italic.ttf", "Segoe UI", SKFontStyle.Italic);
            _serifRegular = LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/serif-regular.ttf", "Georgia", SKFontStyle.Normal);
            _serifBold = LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/serif-bold.ttf", "Georgia", SKFontStyle.Bold);
            _monoRegular = LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/mono-regular.ttf", "Consolas", SKFontStyle.Normal);
            _fontsInitialized = true;
        }
    }

    public static SKTypeface ResolveTypeface(string family, bool bold, bool italic)
    {
        EnsureEmbeddedFonts();

        var low = (family ?? string.Empty).Trim().ToLowerInvariant();
        if (low is "" or "sans" or "be vietnam pro")
            return bold ? _sansBold! : (italic ? _sansItalic! : _sansRegular!);
        if (low is "serif" or "noto serif")
            return bold ? _serifBold! : _serifRegular!;
        if (low is "mono" or "jetbrains mono")
            return _monoRegular!;

        var style = (bold, italic) switch
        {
            (true, true) => SKFontStyle.BoldItalic,
            (true, false) => SKFontStyle.Bold,
            (false, true) => SKFontStyle.Italic,
            _ => SKFontStyle.Normal
        };
        var key = (low, style.Weight, (int)style.Slant);
        return SystemTypefaceCache.GetOrAdd(key, _ => SKTypeface.FromFamilyName(family, style) ?? _sansRegular!);
    }

    public static SKColor ParseColor(string? hex, double opacity = 1.0)
    {
        if (string.IsNullOrWhiteSpace(hex) || hex.Equals("transparent", StringComparison.OrdinalIgnoreCase))
            return SKColors.Transparent;
        if (!SKColor.TryParse(hex, out var c))
            c = new SKColor(0x3B, 0x82, 0xF6);
        byte alpha = (byte)Math.Clamp((int)Math.Round(c.Alpha * opacity), 0, 255);
        return c.WithAlpha(alpha);
    }

    public static void DrawOverlays(
        SKCanvas canvas,
        float width,
        float height,
        IReadOnlyList<PdfAnnotationItem> annotations,
        IReadOnlyList<PdfTextEditItem> textEdits,
        string? selectedId = null,
        bool isDarkPaper = false,
        WatermarkConfig? watermark = null,
        HeaderFooterConfig? headerFooter = null,
        int pageNumber = 1,
        int totalPages = 1)
    {
        float scaleRef = Math.Max(width / 595.28f, 0.25f);

        if (watermark?.Enabled == true && !string.IsNullOrWhiteSpace(watermark.Text))
        {
            DrawWatermark(canvas, width, height, scaleRef, watermark);
        }

        if (headerFooter?.Enabled == true)
        {
            DrawHeaderFooter(canvas, width, height, scaleRef, headerFooter, pageNumber, totalPages, isDarkPaper);
        }

        foreach (var ann in annotations)
        {
            DrawAnnotation(canvas, width, height, scaleRef, ann, ann.Id == selectedId, isDarkPaper);
        }

        foreach (var txt in textEdits)
        {
            DrawTextEdit(canvas, width, height, scaleRef, txt, txt.Id == selectedId, isDarkPaper);
        }
    }

    private static float MeasureTextWidth(SKFont font, string text)
    {
        if (string.IsNullOrEmpty(text)) return 0f;
        using var mp = new SKPaint { Typeface = font.Typeface, TextSize = font.Size };
        return mp.MeasureText(text);
    }

    private static void DrawWatermark(SKCanvas canvas, float w, float h, float scaleRef, WatermarkConfig wm)
    {
        canvas.Save();
        canvas.Translate(w * 0.5f, h * 0.5f);
        canvas.RotateDegrees((float)wm.AngleDeg);
        using var font = new SKFont(ResolveTypeface("Be Vietnam Pro", true, false), (float)wm.FontSize * scaleRef);
        using var paint = new SKPaint { Color = ParseColor(wm.ColorHex, wm.Opacity), IsAntialias = true };
        float tw = MeasureTextWidth(font, wm.Text);
        canvas.DrawText(wm.Text, -tw * 0.5f, font.Size * 0.35f, font, paint);
        canvas.Restore();
    }

    private static string FormatSlot(string template, int pageNumber, int totalPages, HeaderFooterConfig cfg)
    {
        if (string.IsNullOrWhiteSpace(template)) return string.Empty;
        string batesNum = (cfg.BatesStart + Math.Max(0, pageNumber - 1)).ToString().PadLeft(Math.Clamp(cfg.BatesDigits, 1, 10), '0');
        return template
            .Replace("{page}", pageNumber.ToString())
            .Replace("{total}", totalPages.ToString())
            .Replace("{date}", DateTime.Now.ToString("yyyy-MM-dd"))
            .Replace("{bates}", $"{cfg.BatesPrefix}{batesNum}");
    }

    private static void DrawHeaderFooter(
        SKCanvas canvas, float w, float h, float scaleRef, HeaderFooterConfig cfg, int pageNumber, int totalPages, bool isDarkPaper)
    {
        float marginX = 34f * scaleRef;
        float topY = 24f * scaleRef;
        float botY = h - 18f * scaleRef;
        var col = ParseColor(cfg.ColorHex, 0.9);
        if (isDarkPaper && (col.Red + col.Green + col.Blue) < 280)
            col = new SKColor(0xCB, 0xD5, 0xE1, col.Alpha);

        using var font = new SKFont(ResolveTypeface("Be Vietnam Pro", false, false), (float)cfg.FontSize * scaleRef);
        using var paint = new SKPaint { Color = col, IsAntialias = true };

        void DrawSlot(string raw, float y, string align)
        {
            string s = FormatSlot(raw, pageNumber, totalPages, cfg);
            if (string.IsNullOrEmpty(s)) return;
            float tw = MeasureTextWidth(font, s);
            float x = align switch
            {
                "center" => (w - tw) * 0.5f,
                "right" => w - marginX - tw,
                _ => marginX
            };
            canvas.DrawText(s, x, y, font, paint);
        }

        DrawSlot(cfg.HeaderLeft, topY, "left");
        DrawSlot(cfg.HeaderCenter, topY, "center");
        DrawSlot(cfg.HeaderRight, topY, "right");
        DrawSlot(cfg.FooterLeft, botY, "left");
        DrawSlot(cfg.FooterCenter, botY, "center");
        DrawSlot(cfg.FooterRight, botY, "right");
    }

    private static void DrawAnnotation(SKCanvas canvas, float w, float h, float scaleRef, PdfAnnotationItem ann, bool isSelected, bool isDarkPaper)
    {
        // Unmodified annotations imported from native PDF `/Annots` are already rendered crisply by PDFium (FPDF_ANNOT).
        // Skip re-drawing their body to prevent double-opacity artifacts, while still showing the selection frame!
        if (ann.NativeObjNum.HasValue && !ann.IsModified)
        {
            if (isSelected)
            {
                var nativeSr = ComputeSelectionBounds(ann, w, h);
                if (nativeSr.HasValue)
                {
                    using var selDash = SKPathEffect.CreateDash(new[] { 4f, 3f }, 0);
                    using var selPaint = new SKPaint
                    {
                        Color = new SKColor(0x60, 0xA5, 0xFA),
                        Style = SKPaintStyle.Stroke,
                        StrokeWidth = 1.6f,
                        PathEffect = selDash,
                        IsAntialias = true
                    };
                    canvas.DrawRoundRect(nativeSr.Value, 4, 4, selPaint);
                }
            }
            return;
        }

        var color = ParseColor(ann.ColorHex, ann.Opacity);

        switch (ann.Kind)
        {
            case AnnotationKind.Highlight:
                using (var paint = new SKPaint
                {
                    Color = ParseColor(ann.ColorHex, isDarkPaper ? Math.Min(ann.Opacity, 0.34) : Math.Min(ann.Opacity, 0.42)),
                    Style = SKPaintStyle.Fill,
                    IsAntialias = true,
                    BlendMode = isDarkPaper ? SKBlendMode.SrcOver : SKBlendMode.Multiply
                })
                {
                    var targets = ann.QuadRects.Count > 0
                        ? ann.QuadRects
                        : (ann.Rect != null ? new List<NormalizedRect> { ann.Rect } : new List<NormalizedRect>());
                    foreach (var r in targets)
                    {
                        var skRect = new SKRect((float)(r.X * w), (float)(r.Y * h), (float)((r.X + r.Width) * w), (float)((r.Y + r.Height) * h));
                        canvas.DrawRoundRect(skRect, 2.5f * scaleRef, 2.5f * scaleRef, paint);
                    }
                }
                break;

            case AnnotationKind.Underline:
            case AnnotationKind.Strikethrough:
            case AnnotationKind.Squiggly:
                using (var paint = new SKPaint
                {
                    Color = ParseColor(ann.ColorHex, Math.Max(ann.Opacity, 0.85)),
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = Math.Max(1.5f, (float)ann.StrokeWidth * 0.65f) * scaleRef,
                    StrokeCap = SKStrokeCap.Round,
                    IsAntialias = true
                })
                {
                    var targets = ann.QuadRects.Count > 0
                        ? ann.QuadRects
                        : (ann.Rect != null ? new List<NormalizedRect> { ann.Rect } : new List<NormalizedRect>());
                    foreach (var r in targets)
                    {
                        float x0 = (float)(r.X * w);
                        float x1 = (float)((r.X + r.Width) * w);
                        if (ann.Kind == AnnotationKind.Squiggly)
                        {
                            float baseY = (float)((r.Y + r.Height) * h);
                            float amp = 2.4f * scaleRef;
                            float step = Math.Max(4f * scaleRef, 3.5f);
                            using var wave = new SKPath();
                            wave.MoveTo(x0, baseY);
                            bool up = true;
                            for (float cx = x0 + step; cx < x1; cx += step)
                            {
                                wave.LineTo(cx, up ? baseY - amp : baseY);
                                up = !up;
                            }
                            wave.LineTo(x1, baseY);
                            canvas.DrawPath(wave, paint);
                        }
                        else
                        {
                            float y = ann.Kind == AnnotationKind.Underline
                                ? (float)((r.Y + r.Height) * h)
                                : (float)((r.Y + r.Height * 0.52) * h);
                            canvas.DrawLine(x0, y, x1, y, paint);
                        }
                    }
                }
                break;

            case AnnotationKind.Ink:
                if (ann.Points.Count < 2) break;
                using (var path = new SKPath())
                using (var dash = ann.Dashed ? SKPathEffect.CreateDash(new[] { 6f * scaleRef, 4f * scaleRef }, 0) : null)
                using (var paint = new SKPaint
                {
                    Color = color,
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = (float)ann.StrokeWidth * scaleRef,
                    StrokeCap = SKStrokeCap.Round,
                    StrokeJoin = SKStrokeJoin.Round,
                    PathEffect = dash,
                    IsAntialias = true
                })
                {
                    path.MoveTo((float)(ann.Points[0].X * w), (float)(ann.Points[0].Y * h));
                    for (int i = 1; i < ann.Points.Count - 1; i++)
                    {
                        float x1 = (float)(ann.Points[i].X * w);
                        float y1 = (float)(ann.Points[i].Y * h);
                        float x2 = (float)(ann.Points[i + 1].X * w);
                        float y2 = (float)(ann.Points[i + 1].Y * h);
                        path.QuadTo(x1, y1, (x1 + x2) * 0.5f, (y1 + y2) * 0.5f);
                    }
                    var last = ann.Points[^1];
                    path.LineTo((float)(last.X * w), (float)(last.Y * h));
                    canvas.DrawPath(path, paint);
                }
                break;

            case AnnotationKind.Rect:
            case AnnotationKind.Ellipse:
                if (ann.Rect is null) break;
                var shapeRect = new SKRect(
                    (float)(ann.Rect.X * w),
                    (float)(ann.Rect.Y * h),
                    (float)((ann.Rect.X + ann.Rect.Width) * w),
                    (float)((ann.Rect.Y + ann.Rect.Height) * h));
                if (!string.IsNullOrWhiteSpace(ann.FillColorHex) &&
                    !ann.FillColorHex.Equals("transparent", StringComparison.OrdinalIgnoreCase))
                {
                    using var fillPaint = new SKPaint
                    {
                        Color = ParseColor(ann.FillColorHex, ann.Opacity * 0.35),
                        Style = SKPaintStyle.Fill,
                        IsAntialias = true
                    };
                    if (ann.Kind == AnnotationKind.Rect)
                        canvas.DrawRoundRect(shapeRect, 4f * scaleRef, 4f * scaleRef, fillPaint);
                    else
                        canvas.DrawOval(shapeRect, fillPaint);
                }
                using (var dash = ann.Dashed ? SKPathEffect.CreateDash(new[] { 6f * scaleRef, 4f * scaleRef }, 0) : null)
                using (var paint = new SKPaint
                {
                    Color = color,
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = (float)ann.StrokeWidth * scaleRef,
                    PathEffect = dash,
                    IsAntialias = true
                })
                {
                    if (ann.Kind == AnnotationKind.Rect)
                        canvas.DrawRoundRect(shapeRect, 4f * scaleRef, 4f * scaleRef, paint);
                    else
                        canvas.DrawOval(shapeRect, paint);
                }
                break;

            case AnnotationKind.Line:
            case AnnotationKind.Arrow:
                if (ann.Points.Count < 2) break;
                float lx1 = (float)(ann.Points[0].X * w);
                float ly1 = (float)(ann.Points[0].Y * h);
                float lx2 = (float)(ann.Points[^1].X * w);
                float ly2 = (float)(ann.Points[^1].Y * h);
                using (var dash = ann.Dashed ? SKPathEffect.CreateDash(new[] { 6f * scaleRef, 4f * scaleRef }, 0) : null)
                using (var paint = new SKPaint
                {
                    Color = color,
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = (float)ann.StrokeWidth * scaleRef,
                    StrokeCap = SKStrokeCap.Round,
                    PathEffect = dash,
                    IsAntialias = true
                })
                {
                    canvas.DrawLine(lx1, ly1, lx2, ly2, paint);
                    if (ann.Kind == AnnotationKind.Arrow)
                    {
                        double angle = Math.Atan2(ly2 - ly1, lx2 - lx1);
                        float headLen = Math.Max(10f, (float)ann.StrokeWidth * 4.2f) * scaleRef;
                        float ax1 = lx2 - headLen * (float)Math.Cos(angle - Math.PI / 6.5);
                        float ay1 = ly2 - headLen * (float)Math.Sin(angle - Math.PI / 6.5);
                        float ax2 = lx2 - headLen * (float)Math.Cos(angle + Math.PI / 6.5);
                        float ay2 = ly2 - headLen * (float)Math.Sin(angle + Math.PI / 6.5);
                        canvas.DrawLine(lx2, ly2, ax1, ay1, paint);
                        canvas.DrawLine(lx2, ly2, ax2, ay2, paint);
                    }
                }
                break;

            case AnnotationKind.MeasureDistance:
            case AnnotationKind.MeasureArea:
                if (ann.Points.Count < 2) break;
                using (var path = new SKPath())
                using (var stroke = new SKPaint
                {
                    Color = ParseColor(ann.ColorHex, 0.95),
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = 1.8f * scaleRef,
                    IsAntialias = true
                })
                using (var badgeBg = new SKPaint { Color = new SKColor(0x0F, 0x17, 0x2A, 0xDE), IsAntialias = true })
                using (var badgeTxt = new SKPaint { Color = new SKColor(0x38, 0xBD, 0xF8), IsAntialias = true })
                using (var font = new SKFont(ResolveTypeface("JetBrains Mono", false, false), 9.5f * scaleRef))
                {
                    path.MoveTo((float)(ann.Points[0].X * w), (float)(ann.Points[0].Y * h));
                    for (int i = 1; i < ann.Points.Count; i++)
                        path.LineTo((float)(ann.Points[i].X * w), (float)(ann.Points[i].Y * h));
                    if (ann.Kind == AnnotationKind.MeasureArea)
                    {
                        path.Close();
                        using var fill = new SKPaint { Color = ParseColor(ann.ColorHex, 0.18), Style = SKPaintStyle.Fill, IsAntialias = true };
                        canvas.DrawPath(path, fill);
                    }
                    canvas.DrawPath(path, stroke);

                    var mid = ann.Points[ann.Points.Count / 2];
                    float mx = (float)(mid.X * w);
                    float my = (float)(mid.Y * h);
                    string lbl = string.IsNullOrWhiteSpace(ann.Text) ? "0.0 mm" : ann.Text;
                    float tw = MeasureTextWidth(font, lbl);
                    var pill = new SKRect(mx - tw * 0.5f - 6 * scaleRef, my - 12 * scaleRef, mx + tw * 0.5f + 6 * scaleRef, my + 4 * scaleRef);
                    canvas.DrawRoundRect(pill, 4 * scaleRef, 4 * scaleRef, badgeBg);
                    canvas.DrawText(lbl, pill.Left + 6 * scaleRef, pill.Bottom - 4 * scaleRef, font, badgeTxt);
                }
                break;

            case AnnotationKind.Redact:
                if (ann.Rect is null) break;
                var redRect = new SKRect(
                    (float)(ann.Rect.X * w),
                    (float)(ann.Rect.Y * h),
                    (float)((ann.Rect.X + ann.Rect.Width) * w),
                    (float)((ann.Rect.Y + ann.Rect.Height) * h));
                using (var rFill = new SKPaint { Color = new SKColor(0x0B, 0x0F, 0x19, 0xD8), IsAntialias = true })
                using (var rDash = SKPathEffect.CreateDash(new[] { 5f * scaleRef, 3f * scaleRef }, 0))
                using (var rBorder = new SKPaint
                {
                    Color = new SKColor(0xF4, 0x3F, 0x5E),
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = 1.8f * scaleRef,
                    PathEffect = rDash,
                    IsAntialias = true
                })
                using (var rFont = new SKFont(ResolveTypeface("JetBrains Mono", true, false), Math.Clamp(redRect.Height * 0.45f, 7f * scaleRef, 12f * scaleRef)))
                using (var rTxt = new SKPaint { Color = new SKColor(0xFD, 0xA4, 0xAF), IsAntialias = true })
                {
                    canvas.DrawRect(redRect, rFill);
                    canvas.DrawRect(redRect, rBorder);
                    string lbl = string.IsNullOrWhiteSpace(ann.Text) ? "[REDACTED]" : ann.Text;
                    float tw = MeasureTextWidth(rFont, lbl);
                    canvas.Save();
                    canvas.ClipRect(redRect);
                    canvas.DrawText(lbl, redRect.MidX - tw * 0.5f, redRect.MidY + rFont.Size * 0.35f, rFont, rTxt);
                    canvas.Restore();
                }
                break;

            case AnnotationKind.Note:
                if (ann.Rect is null) break;
                float nx = (float)(ann.Rect.X * w);
                float ny = (float)(ann.Rect.Y * h);
                float nw = Math.Max(110f * scaleRef, (float)(ann.Rect.Width * w));
                float nh = Math.Max(46f * scaleRef, (float)(ann.Rect.Height * h));
                var noteRect = new SKRect(nx, ny, nx + nw, ny + nh);
                using (var bg = new SKPaint { Color = ParseColor(ann.ColorHex, 0.93), IsAntialias = true })
                using (var border = new SKPaint { Color = SKColors.Black.WithAlpha(55), Style = SKPaintStyle.Stroke, StrokeWidth = 1f * scaleRef, IsAntialias = true })
                using (var font = new SKFont(ResolveTypeface("Be Vietnam Pro", false, false), 10f * scaleRef))
                using (var txtPaint = new SKPaint { Color = new SKColor(0x18, 0x18, 0x1B), IsAntialias = true })
                {
                    canvas.DrawRoundRect(noteRect, 8f * scaleRef, 8f * scaleRef, bg);
                    canvas.DrawRoundRect(noteRect, 8f * scaleRef, 8f * scaleRef, border);
                    string body = string.IsNullOrWhiteSpace(ann.Text) ? "Ghi chú..." : ann.Text;
                    if (ann.Replies.Count > 0)
                        body += $"\n({ann.Replies.Count} phản hồi)";
                    DrawWrappedText(canvas, body, font, txtPaint,
                        new SKRect(nx + 7 * scaleRef, ny + 6 * scaleRef, nx + nw - 7 * scaleRef, ny + nh - 6 * scaleRef), "left");
                }
                break;

            case AnnotationKind.Stamp:
                if (ann.Rect is null) break;
                var stRect = new SKRect(
                    (float)(ann.Rect.X * w),
                    (float)(ann.Rect.Y * h),
                    (float)((ann.Rect.X + ann.Rect.Width) * w),
                    (float)((ann.Rect.Y + ann.Rect.Height) * h));
                using (var bg = new SKPaint { Color = ParseColor(ann.ColorHex, 0.14), IsAntialias = true })
                using (var border = new SKPaint { Color = ParseColor(ann.ColorHex, 0.88), Style = SKPaintStyle.Stroke, StrokeWidth = 2.2f * scaleRef, IsAntialias = true })
                using (var font = new SKFont(ResolveTypeface("Be Vietnam Pro", true, false), Math.Clamp(stRect.Height * 0.42f, 9f * scaleRef, 16f * scaleRef)))
                using (var txtPaint = new SKPaint { Color = ParseColor(ann.ColorHex, 0.95), IsAntialias = true })
                {
                    canvas.DrawRoundRect(stRect, 6f * scaleRef, 6f * scaleRef, bg);
                    canvas.DrawRoundRect(stRect, 6f * scaleRef, 6f * scaleRef, border);
                    string label = string.IsNullOrWhiteSpace(ann.Text) ? "ĐÃ DUYỆT / APPROVED" : ann.Text;
                    float tw = MeasureTextWidth(font, label);
                    canvas.Save();
                    canvas.ClipRect(stRect);
                    canvas.DrawText(label, stRect.MidX - tw * 0.5f, stRect.MidY + font.Size * 0.36f, font, txtPaint);
                    canvas.Restore();
                }
                break;
        }

        if (isSelected)
        {
            var sr = ComputeSelectionBounds(ann, w, h);
            if (sr.HasValue)
            {
                using var selDash = SKPathEffect.CreateDash(new[] { 4f, 3f }, 0);
                using var selPaint = new SKPaint
                {
                    Color = new SKColor(0x60, 0xA5, 0xFA),
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = 1.6f,
                    PathEffect = selDash,
                    IsAntialias = true
                };
                canvas.DrawRoundRect(sr.Value, 4, 4, selPaint);
            }
        }
    }

    private static SKRect? ComputeSelectionBounds(PdfAnnotationItem ann, float w, float h)
    {
        if (ann.Rect != null)
        {
            return new SKRect(
                (float)(ann.Rect.X * w) - 3,
                (float)(ann.Rect.Y * h) - 3,
                (float)((ann.Rect.X + ann.Rect.Width) * w) + 3,
                (float)((ann.Rect.Y + ann.Rect.Height) * h) + 3);
        }
        if (ann.QuadRects.Count > 0)
        {
            float minX = float.MaxValue, minY = float.MaxValue, maxX = float.MinValue, maxY = float.MinValue;
            foreach (var q in ann.QuadRects)
            {
                minX = Math.Min(minX, (float)(q.X * w));
                minY = Math.Min(minY, (float)(q.Y * h));
                maxX = Math.Max(maxX, (float)((q.X + q.Width) * w));
                maxY = Math.Max(maxY, (float)((q.Y + q.Height) * h));
            }
            return new SKRect(minX - 3, minY - 3, maxX + 3, maxY + 3);
        }
        if (ann.Points.Count > 0)
        {
            float minX = float.MaxValue, minY = float.MaxValue, maxX = float.MinValue, maxY = float.MinValue;
            foreach (var p in ann.Points)
            {
                minX = Math.Min(minX, (float)(p.X * w));
                minY = Math.Min(minY, (float)(p.Y * h));
                maxX = Math.Max(maxX, (float)(p.X * w));
                maxY = Math.Max(maxY, (float)(p.Y * h));
            }
            return new SKRect(minX - 5, minY - 5, maxX + 5, maxY + 5);
        }
        return null;
    }

    private static void DrawTextEdit(SKCanvas canvas, float w, float h, float scaleRef, PdfTextEditItem item, bool isSelected, bool isDarkPaper)
    {
        var rect = new SKRect(
            (float)(item.Rect.X * w),
            (float)(item.Rect.Y * h),
            (float)((item.Rect.X + item.Rect.Width) * w),
            (float)((item.Rect.Y + item.Rect.Height) * h));

        bool hasBg = !string.IsNullOrWhiteSpace(item.BackgroundHex) &&
                     !item.BackgroundHex.Equals("transparent", StringComparison.OrdinalIgnoreCase);
        if (hasBg)
        {
            using var bg = new SKPaint { Color = ParseColor(item.BackgroundHex, item.Opacity), IsAntialias = true };
            canvas.DrawRoundRect(rect, 4f * scaleRef, 4f * scaleRef, bg);
        }

        var tf = ResolveTypeface(item.FontFamily, item.Bold, item.Italic);
        using var font = new SKFont(tf, (float)item.FontSize * scaleRef);
        var txtColor = ParseColor(item.ColorHex, item.Opacity);
        // Adapt dark text on dark Obsidian/Slate paper when there is no opaque background fill!
        if (isDarkPaper && !hasBg && (txtColor.Red + txtColor.Green + txtColor.Blue) < 180)
        {
            txtColor = new SKColor(0xE6, 0xEB, 0xF7, txtColor.Alpha);
        }

        using var paint = new SKPaint { Color = txtColor, IsAntialias = true };
        var inner = new SKRect(rect.Left + 4 * scaleRef, rect.Top + 4 * scaleRef, rect.Right - 4 * scaleRef, rect.Bottom - 4 * scaleRef);
        DrawWrappedText(canvas, item.Text, font, paint, inner, item.Align, item.Underline);

        if (isSelected)
        {
            using var sel = new SKPaint
            {
                Color = new SKColor(0x60, 0xA5, 0xFA),
                Style = SKPaintStyle.Stroke,
                StrokeWidth = 1.5f,
                IsAntialias = true
            };
            canvas.DrawRoundRect(rect, 4, 4, sel);
        }
    }

    private static void DrawWrappedText(SKCanvas canvas, string text, SKFont font, SKPaint paint, SKRect bounds, string align, bool underline = false)
    {
        if (bounds.Width <= 2 || bounds.Height <= 2) return;
        canvas.Save();
        canvas.ClipRect(bounds);

        float lineHeight = font.Size * 1.32f;
        float y = bounds.Top + font.Size;
        float maxW = Math.Max(16f, bounds.Width);

        foreach (var rawLine in (text ?? string.Empty).Replace("\r", "").Split('\n'))
        {
            var words = rawLine.Split(' ');
            string current = string.Empty;
            foreach (var word in words)
            {
                string candidate = string.IsNullOrEmpty(current) ? word : $"{current} {word}";
                if (MeasureTextWidth(font, candidate) > maxW && !string.IsNullOrEmpty(current))
                {
                    DrawAlignedLine(canvas, current, font, paint, bounds, y, align, underline);
                    y += lineHeight;
                    current = word;
                }
                else
                {
                    current = candidate;
                }
            }
            if (!string.IsNullOrEmpty(current))
            {
                DrawAlignedLine(canvas, current, font, paint, bounds, y, align, underline);
                y += lineHeight;
            }
            else
            {
                y += lineHeight;
            }
            if (y - font.Size > bounds.Bottom + lineHeight) break;
        }

        canvas.Restore();
    }

    private static void DrawAlignedLine(SKCanvas canvas, string line, SKFont font, SKPaint paint, SKRect bounds, float y, string align, bool underline)
    {
        float tw = MeasureTextWidth(font, line);
        float x = align switch
        {
            "center" => bounds.MidX - tw * 0.5f,
            "right" => bounds.Right - tw,
            _ => bounds.Left
        };
        canvas.DrawText(line, x, y, font, paint);
        if (underline)
        {
            using var ul = new SKPaint { Color = paint.Color, StrokeWidth = Math.Max(1f, font.Size * 0.07f), IsAntialias = true };
            canvas.DrawLine(x, y + font.Size * 0.14f, x + tw, y + font.Size * 0.14f, ul);
        }
    }

    public static byte[] RenderVectorOverlayPdf(
        float widthPt,
        float heightPt,
        IReadOnlyList<PdfAnnotationItem> annotations,
        IReadOnlyList<PdfTextEditItem> textEdits,
        WatermarkConfig? watermark = null,
        HeaderFooterConfig? headerFooter = null,
        int pageNumber = 1,
        int totalPages = 1)
    {
        using var ms = new MemoryStream();
        using (var doc = SKDocument.CreatePdf(ms))
        {
            using var canvas = doc.BeginPage(widthPt, heightPt);
            DrawOverlays(canvas, widthPt, heightPt, annotations, textEdits, null, false, watermark, headerFooter, pageNumber, totalPages);
            doc.EndPage();
            doc.Close();
        }
        return ms.ToArray();
    }

    /// <summary>
    /// Exports a rendered PDF page (including overlays &amp; paper theme) directly to PNG or JPEG bytes at custom DPI.
    /// </summary>
    public static byte[] ExportPageToImage(
        PdfiumNative.PdfiumDocumentHandle handle,
        PageDescriptorItem desc,
        int viewRotationDelta,
        PaperTheme paperTheme,
        IReadOnlyList<PdfAnnotationItem> pageAnnotations,
        IReadOnlyList<PdfTextEditItem> pageTextEdits,
        int dpi = 150,
        bool asJpeg = false,
        int quality = 90)
    {
        int rot = (desc.RotationDelta + viewRotationDelta + 360) % 360;
        bool swap = rot is 90 or 270;
        double ptW = swap ? desc.HeightPt : desc.WidthPt;
        double ptH = swap ? desc.WidthPt : desc.HeightPt;
        int pxW = Math.Clamp((int)Math.Round(ptW * dpi / 72.0), 64, 4096);
        int pxH = Math.Clamp((int)Math.Round(ptH * dpi / 72.0), 64, 4096);

        var info = new SKImageInfo(pxW, pxH, SKColorType.Bgra8888, SKAlphaType.Opaque);
        using var bmp = new SKBitmap(info);
        using var canvas = new SKCanvas(bmp);
        canvas.Clear(SKColors.White);

        if (desc.SourcePage.HasValue)
        {
            int byteCount = pxW * pxH * 4;
            byte[] pooled = ArrayPool<byte>.Shared.Rent(byteCount);
            try
            {
                if (handle.RenderPageToBgra(desc.SourcePage.Value - 1, pxW, pxH, rot, paperTheme, pooled))
                {
                    System.Runtime.InteropServices.Marshal.Copy(pooled, 0, bmp.GetPixels(), byteCount);
                }
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(pooled);
            }
        }

        DrawOverlays(canvas, pxW, pxH, pageAnnotations, pageTextEdits, null, paperTheme is PaperTheme.Obsidian or PaperTheme.Slate);
        canvas.Flush();

        using var img = SKImage.FromBitmap(bmp);
        using var data = img.Encode(asJpeg ? SKEncodedImageFormat.Jpeg : SKEncodedImageFormat.Png, quality);
        return data.ToArray();
    }

    public static string ExportDocumentText(
        PdfiumNative.PdfiumDocumentHandle handle,
        IReadOnlyList<PageDescriptorItem> visiblePages,
        IReadOnlyList<PdfTextEditItem> textEdits,
        string format)
    {
        var sb = new StringBuilder();
        bool isMd = format.Equals("md", StringComparison.OrdinalIgnoreCase);
        bool isHtml = format.Equals("html", StringComparison.OrdinalIgnoreCase);

        if (isHtml)
        {
            sb.AppendLine("<!DOCTYPE html><html lang=\"vi\"><head><meta charset=\"utf-8\"><title>MinPDF Export</title>");
            sb.AppendLine("<style>body{font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;padding:0 1rem;line-height:1.6;color:#0f172a}section{margin-bottom:2rem;border-bottom:1px solid #e2e8f0;padding-bottom:1.25rem}pre{white-space:pre-wrap;font-family:inherit}</style></head><body>");
        }

        for (int i = 0; i < visiblePages.Count; i++)
        {
            int pageNum = i + 1;
            var desc = visiblePages[i];
            string body = desc.SourcePage.HasValue ? handle.ExtractPageText(desc.SourcePage.Value - 1).Trim() : string.Empty;
            var added = new List<string>();
            foreach (var t in textEdits)
            {
                if ((t.PageUid == desc.Uid || t.PageNumber == pageNum) && !string.IsNullOrWhiteSpace(t.Text))
                    added.Add(t.Text.Trim());
            }
            if (added.Count > 0)
            {
                body = string.IsNullOrEmpty(body) ? string.Join("\n", added) : body + "\n\n" + string.Join("\n", added);
            }

            if (isMd)
            {
                sb.AppendLine($"## Page {pageNum}\n");
                sb.AppendLine(body);
                sb.AppendLine("\n---\n");
            }
            else if (isHtml)
            {
                sb.AppendLine($"<section><h2>Page {pageNum}</h2><pre>{System.Net.WebUtility.HtmlEncode(body)}</pre></section>");
            }
            else
            {
                sb.AppendLine($"===== Page {pageNum} =====");
                sb.AppendLine(body);
                sb.AppendLine();
            }
        }

        if (isHtml) sb.AppendLine("</body></html>");
        return sb.ToString();
    }

    public static byte[] GenerateInteractiveSamplePdf()
    {
        using var ms = new MemoryStream();
        var meta = new SKDocumentPdfMetadata
        {
            Title = "Hồ Sơ Thiết Kế & Hợp Đồng Mẫu — MinPDF Native Studio",
            Author = "MinPDF Studio",
            Subject = "Avalonia UI + Skia GPU + PDFium + Rust Core",
            Creator = "MinPDF Native 2.0",
            Producer = "SkiaSharp Native PDF Engine"
        };

        using (var doc = SKDocument.CreatePdf(ms, meta))
        {
            const float w = 595.28f;
            const float h = 841.89f;

            var bold = ResolveTypeface("Be Vietnam Pro", true, false);
            var reg = ResolveTypeface("Be Vietnam Pro", false, false);
            var mono = ResolveTypeface("JetBrains Mono", false, false);

            // ================= PAGE 1 =================
            using (var c = doc.BeginPage(w, h))
            {
                c.Clear(SKColors.White);

                using var headerBg = new SKPaint { Color = new SKColor(0x13, 0x18, 0x26) };
                using var accentLine = new SKPaint { Color = new SKColor(0x3B, 0x82, 0xF6) };
                using var fEyebrow = new SKFont(mono, 9.5f);
                using var pAccent = new SKPaint { Color = new SKColor(0x60, 0xA5, 0xFA), IsAntialias = true };
                using var fTitle = new SKFont(bold, 21f);
                using var pWhite = new SKPaint { Color = SKColors.White, IsAntialias = true };
                using var fSub = new SKFont(reg, 10.5f);
                using var pSlate = new SKPaint { Color = new SKColor(0x94, 0xA3, 0xB8), IsAntialias = true };
                using var fH2 = new SKFont(bold, 13.5f);
                using var pDark = new SKPaint { Color = new SKColor(0x0F, 0x17, 0x2A), IsAntialias = true };
                using var fBody = new SKFont(reg, 10.5f);
                using var pBody = new SKPaint { Color = new SKColor(0x33, 0x41, 0x55), IsAntialias = true };
                using var fCardTitle = new SKFont(bold, 11f);
                using var pBlue = new SKPaint { Color = new SKColor(0x1D, 0x4E, 0xD8), IsAntialias = true };
                using var fBarLbl = new SKFont(reg, 9.5f);
                using var fMonoLine = new SKFont(mono, 9.8f);
                using var fSmall = new SKFont(reg, 8.8f);
                using var fHint = new SKFont(reg, 10f);
                using var cardBg = new SKPaint { Color = new SKColor(0xF8, 0xFA, 0xFC) };
                using var cardBorder = new SKPaint { Color = new SKColor(0xCB, 0xD5, 0xE1), Style = SKPaintStyle.Stroke, StrokeWidth = 1 };
                using var trackBg = new SKPaint { Color = new SKColor(0xE2, 0xE8, 0xF0) };
                using var boxFill = new SKPaint { Color = new SKColor(0xF1, 0xF5, 0xF9) };
                using var dashEff = SKPathEffect.CreateDash(new[] { 6f, 4f }, 0);
                using var boxDash = new SKPaint { Color = new SKColor(0x3B, 0x82, 0xF6), Style = SKPaintStyle.Stroke, StrokeWidth = 1.2f, PathEffect = dashEff };

                c.DrawRect(0, 0, w, 118, headerBg);
                c.DrawRect(0, 118, w, 3.5f, accentLine);
                c.DrawText("MINPDF NATIVE STUDIO  •  AVALONIA UI + SKIA GPU + PDFIUM + RUST CORE", 44, 42, fEyebrow, pAccent);
                c.DrawText("HỒ SƠ KỸ THUẬT & HỢP ĐỒNG MẪU TƯƠNG TÁC", 44, 78, fTitle, pWhite);
                c.DrawText("Trải nghiệm tốc độ đọc 120fps không dùng WebView2 — Hỗ trợ trọn vẹn Unicode Tiếng Việt", 44, 100, fSub, pSlate);

                c.DrawText("1. Tổng Quan Kiến Trúc Native Không WebView2", 44, 160, fH2, pDark);
                DrawWrappedText(c,
                    "MinPDF Native 2.0 kết hợp động cơ Google PDFium C++ cho hiển thị trang sắc nét HiDPI, Skia GPU cho giao diện Smoked Liquid Glass mượt mà 120fps, và thư viện lõi Rust minpdf_core.dll (lopdf + AES-256 + ISO 32000 /Annots + Incremental Signatures) để xử lý PDF an toàn 100% cục bộ.",
                    fBody, pBody, new SKRect(44, 174, w - 44, 255), "left");

                var chartRect = new SKRect(44, 260, w - 44, 385);
                c.DrawRoundRect(chartRect, 10, 10, cardBg);
                c.DrawRoundRect(chartRect, 10, 10, cardBorder);
                c.DrawText("Hiệu Năng Động Cơ Kép Native (PDFium C++ & Rust minpdf-core)", 60, 284, fCardTitle, pBlue);

                (string Label, float Ratio, SKColor BarColor)[] bars =
                {
                    ("PDFium Native Render (HiDPI)", 0.96f, new SKColor(0x25, 0x63, 0xEB)),
                    ("Skia GPU Smoked Glass 120fps", 0.94f, new SKColor(0x0F, 0x76, 0x6E)),
                    ("Rust minpdf_core.dll ISO 32000", 0.92f, new SKColor(0x4F, 0x46, 0xE5))
                };
                float by = 304;
                foreach (var (lbl, ratio, col) in bars)
                {
                    using var barPaint = new SKPaint { Color = col };
                    c.DrawText(lbl, 60, by + 11, fBarLbl, pBody);
                    c.DrawRoundRect(new SKRect(250, by, w - 64, by + 14), 4, 4, trackBg);
                    c.DrawRoundRect(new SKRect(250, by, 250 + (w - 314) * ratio, by + 14), 4, 4, barPaint);
                    by += 24;
                }

                c.DrawText("2. Khu Vực Kiểm Thử Bôi Đen, Tìm Kiếm (Ctrl+F) & True Redaction", 44, 424, fH2, pDark);
                string[] lines =
                {
                    "Đại diện pháp lý: Nguyễn Minh Khôi — Giám đốc Kỹ thuật",
                    "Mã hợp đồng: MINPDF-2026-VN-0891",
                    "Email liên hệ: khoi.nguyen@minpdf-studio.vn",
                    "Điện thoại: 0912 345 678 • CCCD: 079092001234"
                };
                float ly = 446;
                foreach (var ln in lines)
                {
                    c.DrawText(ln, 44, ly, fMonoLine, pBody);
                    ly += 20;
                }

                c.DrawText("3. Khung Sơ Đồ Kỹ Thuật (Vẽ Tay P / Hình Khối R / Đo Đạc / Thêm Chữ T)", 44, 558, fH2, pDark);
                var boxRect = new SKRect(44, 574, w - 44, 745);
                c.DrawRoundRect(boxRect, 8, 8, boxFill);
                c.DrawRoundRect(boxRect, 8, 8, boxDash);
                c.DrawText("Vùng trống thực hành vẽ vector, đóng con dấu (S) hoặc thêm hộp văn bản Unicode (T)", 78, 664, fHint, pSlate);
                c.DrawText("Trang 1 / 3  —  MinPDF Native Showcase (Avalonia UI + Skia GPU)", 44, h - 30, fSmall, pSlate);
            }
            doc.EndPage();

            // ================= PAGE 2 =================
            using (var c = doc.BeginPage(w, h))
            {
                c.Clear(SKColors.White);
                using var fH1 = new SKFont(bold, 18f);
                using var fH2 = new SKFont(bold, 12.5f);
                using var fBody = new SKFont(reg, 10.5f);
                using var fRowKey = new SKFont(bold, 10f);
                using var fRowVal = new SKFont(reg, 10f);
                using var fSmall = new SKFont(reg, 8.8f);
                using var pDark = new SKPaint { Color = new SKColor(0x0F, 0x17, 0x2A), IsAntialias = true };
                using var pBody = new SKPaint { Color = new SKColor(0x33, 0x41, 0x55), IsAntialias = true };
                using var pMuted = new SKPaint { Color = new SKColor(0x64, 0x74, 0x8B), IsAntialias = true };
                using var pBlueBar = new SKPaint { Color = new SKColor(0x3B, 0x82, 0xF6) };
                using var pTblBg = new SKPaint { Color = new SKColor(0xF8, 0xFA, 0xFC) };
                using var pTblBorder = new SKPaint { Color = new SKColor(0xCB, 0xD5, 0xE1), Style = SKPaintStyle.Stroke };
                using var pDiv = new SKPaint { Color = new SKColor(0xE2, 0xE8, 0xF0) };

                c.DrawText("ĐIỀU KHOẢN BẢO MẬT & TIÊU CHUẨN CHẤT LƯỢNG", 44, 68, fH1, pDark);
                c.DrawRect(44, 82, w - 88, 2, pBlueBar);

                c.DrawText("Điều 1. Xử lý tài liệu 100% cục bộ (Offline Privacy)", 44, 120, fH2, pDark);
                DrawWrappedText(c,
                    "Mọi tệp PDF đều được nạp và xử lý trực tiếp trên máy tính cá nhân bằng bộ nhớ cục bộ. Ứng dụng không gửi nội dung tài liệu lên bất kỳ máy chủ bên thứ ba nào, đảm bảo an toàn tuyệt đối cho hợp đồng tài chính và bản vẽ mật.",
                    fBody, pBody, new SKRect(44, 134, w - 44, 220), "left");

                c.DrawText("Điều 2. Chú thích tương tác ISO 32000 & Chữ ký số Incremental Update", 44, 240, fH2, pDark);
                DrawWrappedText(c,
                    "Mọi chú thích (Highlight, Underline, Ink, Shapes, Sticky Notes + Replies) được lưu chuẩn PDF /Annots tương tác mở sửa lại được trên MinPDF và Adobe Acrobat. Chữ ký số PKCS#12 dùng chuẩn Incremental Update bảo toàn đa chữ ký, kèm mã hóa AES-256 và True Redaction xóa vĩnh viễn dữ liệu mật.",
                    fBody, pBody, new SKRect(44, 254, w - 44, 345), "left");

                var tbl = new SKRect(44, 370, w - 44, 580);
                c.DrawRoundRect(tbl, 10, 10, pTblBg);
                c.DrawRoundRect(tbl, 10, 10, pTblBorder);
                string[,] rows =
                {
                    { "Động cơ giao diện", "Avalonia UI 11 + Skia GPU (0% WebView2)" },
                    { "Động cơ hiển thị PDF", "Google PDFium Native C++ (HiDPI + Virtualized)" },
                    { "Chú thích & Lưu trữ", "Chuẩn ISO 32000 /Annots + Skia Form XObject" },
                    { "Bảo mật & Chữ ký số", "AES-256 R=6 + PKCS#12 Incremental Update + Redact" },
                    { "Chế độ đọc ban đêm", "Ctrl+Shift+D (Smart Obsidian / Sepia / Slate)" },
                    { "Trình chiếu toàn màn hình", "Nhấn F5 (Laser, Bút vẽ trực tiếp, Black/Whiteout)" }
                };
                float ry = 402;
                for (int i = 0; i < rows.GetLength(0); i++)
                {
                    c.DrawText(rows[i, 0], 62, ry, fRowKey, pDark);
                    c.DrawText(rows[i, 1], 245, ry, fRowVal, pBody);
                    if (i < rows.GetLength(0) - 1)
                        c.DrawLine(62, ry + 11, w - 62, ry + 11, pDiv);
                    ry += 30;
                }

                c.DrawText("Trang 2 / 3  —  MinPDF Native Showcase", 44, h - 30, fSmall, pMuted);
            }
            doc.EndPage();

            // ================= PAGE 3 =================
            using (var c = doc.BeginPage(w, h))
            {
                c.Clear(SKColors.White);
                using var fH1 = new SKFont(bold, 18f);
                using var fBody = new SKFont(reg, 10.5f);
                using var fMono = new SKFont(mono, 10f);
                using var fSmall = new SKFont(reg, 8.8f);
                using var pDark = new SKPaint { Color = new SKColor(0x0F, 0x17, 0x2A), IsAntialias = true };
                using var pBlue = new SKPaint { Color = new SKColor(0x1D, 0x4E, 0xD8), IsAntialias = true };
                using var pMuted = new SKPaint { Color = new SKColor(0x64, 0x74, 0x8B), IsAntialias = true };
                using var pTeal = new SKPaint { Color = new SKColor(0x0F, 0x76, 0x6E) };
                using var pChipBg = new SKPaint { Color = new SKColor(0xEF, 0xF6, 0xFF) };

                c.DrawText("PHỤ LỤC: PHÍM TẮT NHANH TRÊN MINPDF NATIVE", 44, 68, fH1, pDark);
                c.DrawRect(44, 82, w - 88, 2, pTeal);

                (string Key, string Desc)[] tips =
                {
                    ("Ctrl + O / Ctrl + S / Ctrl + P", "Mở tệp PDF / Lưu chuẩn ISO 32000 / In tài liệu"),
                    ("Ctrl + K / Ctrl + /", "Mở Bảng Lệnh Nhanh (Command Palette) / Phím Tắt"),
                    ("Ctrl + F / F3", "Tìm kiếm văn bản + Regex / Kết quả tiếp theo"),
                    ("Ctrl + Shift + D", "Bật/Tắt giấy tối Smart Obsidian (GPU Filter)"),
                    ("F5", "Trình chiếu toàn màn hình (Laser, Bút, Đen/Trắng)"),
                    ("V / H / M / U / X / P / T / R / O / A / L / N / S / C", "Toàn bộ bộ công cụ chú thích, vẽ & biên tập"),
                    ("[ / ]  hoặc  PageUp / PageDown", "Chuyển trang trước / trang sau siêu mượt"),
                    ("Ctrl + B / Ctrl + I / Ctrl + C", "Ẩn/Hiện Ngăn Trái / Phải / Sao chép văn bản")
                };

                float ty = 128;
                foreach (var (k, d) in tips)
                {
                    c.DrawRoundRect(new SKRect(44, ty - 15, 240, ty + 8), 5, 5, pChipBg);
                    c.DrawText(k, 52, ty, fMono, pBlue);
                    c.DrawText(d, 250, ty, fBody, pDark);
                    ty += 38;
                }

                c.DrawText("Trang 3 / 3  —  MinPDF Native Showcase", 44, h - 30, fSmall, pMuted);
            }
            doc.EndPage();
            doc.Close();
        }
        return ms.ToArray();
    }
}
