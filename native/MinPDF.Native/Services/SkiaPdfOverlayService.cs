using System;
using System.Collections.Generic;
using System.IO;
using Avalonia.Platform;
using MinPDF.Native.Models;
using SkiaSharp;

namespace MinPDF.Native.Services;

/// <summary>
/// Pure native SkiaSharp vector PDF generator:
/// 1. Renders user annotations (Highlight, Underline, Strikethrough, Bézier Ink, Shapes, Stamps, Notes)
///    and Vietnamese Unicode text edits into crisp transparent vector PDF pages that Rust `minpdf_core.dll`
///    stamps losslessly as Form XObjects onto the original PDF.
/// 2. Generates the built-in multi-page Vietnamese Interactive Sample PDF instantaneously offline.
/// </summary>
public static class SkiaPdfOverlayService
{
    private static SKTypeface? _sansRegular;
    private static SKTypeface? _sansBold;
    private static SKTypeface? _sansItalic;
    private static SKTypeface? _serifRegular;
    private static SKTypeface? _monoRegular;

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
                var data = SKData.CreateCopy(ms.ToArray());
                var tf = SKTypeface.FromData(data);
                if (tf != null) return tf;
            }
        }
        catch
        {
            // Unit tests without Avalonia AssetLoader fall back cleanly to system font
        }

        // Also check local repo public/fonts fallback for headless xUnit tests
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

    public static SKTypeface ResolveTypeface(string family, bool bold, bool italic)
    {
        _sansRegular ??= LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/sans-regular.ttf", "Segoe UI", SKFontStyle.Normal);
        _sansBold ??= LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/sans-bold.ttf", "Segoe UI", SKFontStyle.Bold);
        _sansItalic ??= LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/sans-italic.ttf", "Segoe UI", SKFontStyle.Italic);
        _serifRegular ??= LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/serif-regular.ttf", "Georgia", SKFontStyle.Normal);
        _monoRegular ??= LoadEmbeddedOrSystem("avares://MinPDF/Assets/Fonts/mono-regular.ttf", "Consolas", SKFontStyle.Normal);

        var low = (family ?? string.Empty).Trim().ToLowerInvariant();
        if (low is "" or "sans" or "be vietnam pro")
            return bold ? _sansBold : (italic ? _sansItalic : _sansRegular);
        if (low is "serif" or "noto serif")
            return _serifRegular;
        if (low is "mono" or "jetbrains mono")
            return _monoRegular;

        var style = (bold, italic) switch
        {
            (true, true) => SKFontStyle.BoldItalic,
            (true, false) => SKFontStyle.Bold,
            (false, true) => SKFontStyle.Italic,
            _ => SKFontStyle.Normal
        };
        return SKTypeface.FromFamilyName(family, style) ?? _sansRegular;
    }

    public static SKColor ParseColor(string hex, double opacity = 1.0)
    {
        if (string.IsNullOrWhiteSpace(hex) || hex.Equals("transparent", StringComparison.OrdinalIgnoreCase))
            return SKColors.Transparent;
        if (!SKColor.TryParse(hex, out var c))
            c = new SKColor(0x3B, 0x82, 0xF6);
        byte alpha = (byte)Math.Clamp((int)Math.Round(c.Alpha * opacity), 0, 255);
        return c.WithAlpha(alpha);
    }

    /// <summary>
    /// Shared Skia vector drawing routine used BOTH for live 120fps canvas rendering AND for PDF export!
    /// </summary>
    public static void DrawOverlays(
        SKCanvas canvas,
        float width,
        float height,
        IReadOnlyList<PdfAnnotationItem> annotations,
        IReadOnlyList<PdfTextEditItem> textEdits,
        string? selectedId = null,
        bool isDarkPaper = false)
    {
        float scaleRef = Math.Max(width / 595.28f, 0.25f);

        foreach (var ann in annotations)
        {
            DrawAnnotation(canvas, width, height, scaleRef, ann, ann.Id == selectedId, isDarkPaper);
        }

        foreach (var txt in textEdits)
        {
            DrawTextEdit(canvas, width, height, scaleRef, txt, txt.Id == selectedId);
        }
    }

    private static float MeasureTextWidth(SKFont font, string text)
    {
        if (string.IsNullOrEmpty(text)) return 0f;
        using var mp = new SKPaint { Typeface = font.Typeface, TextSize = font.Size, IsAntialias = true };
        return mp.MeasureText(text);
    }

    private static void DrawAnnotation(SKCanvas canvas, float w, float h, float scaleRef, PdfAnnotationItem ann, bool isSelected, bool isDarkPaper)
    {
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
                using (var paint = new SKPaint
                {
                    Color = ParseColor(ann.ColorHex, Math.Max(ann.Opacity, 0.85)),
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = Math.Max(1.6f, (float)ann.StrokeWidth * 0.7f) * scaleRef,
                    StrokeCap = SKStrokeCap.Round,
                    IsAntialias = true
                })
                {
                    var targets = ann.QuadRects.Count > 0
                        ? ann.QuadRects
                        : (ann.Rect != null ? new List<NormalizedRect> { ann.Rect } : new List<NormalizedRect>());
                    foreach (var r in targets)
                    {
                        float y = ann.Kind == AnnotationKind.Underline
                            ? (float)((r.Y + r.Height) * h)
                            : (float)((r.Y + r.Height * 0.52) * h);
                        canvas.DrawLine((float)(r.X * w), y, (float)((r.X + r.Width) * w), y, paint);
                    }
                }
                break;

            case AnnotationKind.Ink:
                if (ann.Points.Count < 2) break;
                using (var path = new SKPath())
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

                    using var paint = new SKPaint
                    {
                        Color = color,
                        Style = SKPaintStyle.Stroke,
                        StrokeWidth = (float)ann.StrokeWidth * scaleRef,
                        StrokeCap = SKStrokeCap.Round,
                        StrokeJoin = SKStrokeJoin.Round,
                        IsAntialias = true
                    };
                    if (ann.Dashed)
                        paint.PathEffect = SKPathEffect.CreateDash(new[] { 6f * scaleRef, 4f * scaleRef }, 0);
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
                using (var paint = new SKPaint
                {
                    Color = color,
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = (float)ann.StrokeWidth * scaleRef,
                    IsAntialias = true
                })
                {
                    if (ann.Dashed)
                        paint.PathEffect = SKPathEffect.CreateDash(new[] { 6f * scaleRef, 4f * scaleRef }, 0);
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
                using (var paint = new SKPaint
                {
                    Color = color,
                    Style = SKPaintStyle.Stroke,
                    StrokeWidth = (float)ann.StrokeWidth * scaleRef,
                    StrokeCap = SKStrokeCap.Round,
                    IsAntialias = true
                })
                {
                    if (ann.Dashed)
                        paint.PathEffect = SKPathEffect.CreateDash(new[] { 6f * scaleRef, 4f * scaleRef }, 0);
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

            case AnnotationKind.Note:
                if (ann.Rect is null) break;
                float nx = (float)(ann.Rect.X * w);
                float ny = (float)(ann.Rect.Y * h);
                float nw = Math.Max(130f * scaleRef, (float)(ann.Rect.Width * w));
                float nh = Math.Max(52f * scaleRef, (float)(ann.Rect.Height * h));
                var noteRect = new SKRect(nx, ny, nx + nw, ny + nh);
                using (var bg = new SKPaint { Color = ParseColor(ann.ColorHex, 0.92), IsAntialias = true })
                using (var border = new SKPaint { Color = SKColors.Black.WithAlpha(45), Style = SKPaintStyle.Stroke, StrokeWidth = 1f * scaleRef, IsAntialias = true })
                using (var font = new SKFont(ResolveTypeface("Be Vietnam Pro", false, false), 10.5f * scaleRef))
                using (var txtPaint = new SKPaint { Color = new SKColor(0x18, 0x18, 0x1B), IsAntialias = true })
                {
                    canvas.DrawRoundRect(noteRect, 8f * scaleRef, 8f * scaleRef, bg);
                    canvas.DrawRoundRect(noteRect, 8f * scaleRef, 8f * scaleRef, border);
                    string body = string.IsNullOrWhiteSpace(ann.Text) ? "Ghi chú..." : ann.Text;
                    DrawWrappedText(canvas, body, font, txtPaint, new SKRect(nx + 8 * scaleRef, ny + 8 * scaleRef, nx + nw - 8 * scaleRef, ny + nh - 8 * scaleRef), "left");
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
                using (var font = new SKFont(ResolveTypeface("Be Vietnam Pro", true, false), 13f * scaleRef))
                using (var txtPaint = new SKPaint { Color = ParseColor(ann.ColorHex, 0.95), IsAntialias = true })
                {
                    canvas.DrawRoundRect(stRect, 6f * scaleRef, 6f * scaleRef, bg);
                    canvas.DrawRoundRect(stRect, 6f * scaleRef, 6f * scaleRef, border);
                    string label = string.IsNullOrWhiteSpace(ann.Text) ? "ĐÃ DUYỆT / APPROVED" : ann.Text;
                    float tw = MeasureTextWidth(font, label);
                    canvas.DrawText(label, stRect.MidX - tw * 0.5f, stRect.MidY + font.Size * 0.36f, font, txtPaint);
                }
                break;
        }

        if (isSelected && ann.Rect != null)
        {
            var sr = new SKRect(
                (float)(ann.Rect.X * w) - 3,
                (float)(ann.Rect.Y * h) - 3,
                (float)((ann.Rect.X + ann.Rect.Width) * w) + 3,
                (float)((ann.Rect.Y + ann.Rect.Height) * h) + 3);
            using var selPaint = new SKPaint
            {
                Color = new SKColor(0x60, 0xA5, 0xFA),
                Style = SKPaintStyle.Stroke,
                StrokeWidth = 1.5f,
                PathEffect = SKPathEffect.CreateDash(new[] { 4f, 3f }, 0),
                IsAntialias = true
            };
            canvas.DrawRoundRect(sr, 4, 4, selPaint);
        }
    }

    private static void DrawTextEdit(SKCanvas canvas, float w, float h, float scaleRef, PdfTextEditItem item, bool isSelected)
    {
        var rect = new SKRect(
            (float)(item.Rect.X * w),
            (float)(item.Rect.Y * h),
            (float)((item.Rect.X + item.Rect.Width) * w),
            (float)((item.Rect.Y + item.Rect.Height) * h));

        if (!string.IsNullOrWhiteSpace(item.BackgroundHex) && !item.BackgroundHex.Equals("transparent", StringComparison.OrdinalIgnoreCase))
        {
            using var bg = new SKPaint { Color = ParseColor(item.BackgroundHex, item.Opacity), IsAntialias = true };
            canvas.DrawRoundRect(rect, 4f * scaleRef, 4f * scaleRef, bg);
        }

        var tf = ResolveTypeface(item.FontFamily, item.Bold, item.Italic);
        using var font = new SKFont(tf, (float)item.FontSize * scaleRef);
        using var paint = new SKPaint { Color = ParseColor(item.ColorHex, item.Opacity), IsAntialias = true };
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
        float lineHeight = font.Size * 1.32f;
        float y = bounds.Top + font.Size;
        float maxW = Math.Max(20f, bounds.Width);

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
        }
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

    /// <summary>
    /// Creates a crisp 1-page transparent vector PDF containing only the page's overlays for Rust Form XObject stamping.
    /// </summary>
    public static byte[] RenderVectorOverlayPdf(
        float widthPt,
        float heightPt,
        IReadOnlyList<PdfAnnotationItem> annotations,
        IReadOnlyList<PdfTextEditItem> textEdits)
    {
        using var ms = new MemoryStream();
        using (var doc = SKDocument.CreatePdf(ms))
        {
            using var canvas = doc.BeginPage(widthPt, heightPt);
            DrawOverlays(canvas, widthPt, heightPt, annotations, textEdits);
            doc.EndPage();
            doc.Close();
        }
        return ms.ToArray();
    }

    /// <summary>
    /// Generates a rich 3-page bilingual Vietnamese/English Interactive Showcase PDF natively in ~20ms using SkiaSharp.
    /// </summary>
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

            // ================= PAGE 1: Executive Technical Dossier =================
            using (var c = doc.BeginPage(w, h))
            {
                c.Clear(SKColors.White);

                // Top Obsidian Studio Banner
                using var headerBg = new SKPaint { Color = new SKColor(0x13, 0x18, 0x26) };
                c.DrawRect(0, 0, w, 118, headerBg);
                using var accentLine = new SKPaint { Color = new SKColor(0x3B, 0x82, 0xF6) };
                c.DrawRect(0, 118, w, 3.5f, accentLine);

                using var fEyebrow = new SKFont(mono, 9.5f);
                using var pAccent = new SKPaint { Color = new SKColor(0x60, 0xA5, 0xFA), IsAntialias = true };
                c.DrawText("MINPDF NATIVE STUDIO  •  AVALONIA UI + SKIA GPU + PDFIUM + RUST CORE", 44, 42, fEyebrow, pAccent);

                using var fTitle = new SKFont(bold, 21f);
                using var pWhite = new SKPaint { Color = SKColors.White, IsAntialias = true };
                c.DrawText("HỒ SƠ KỸ THUẬT & HỢP ĐỒNG MẪU TƯƠNG TÁC", 44, 78, fTitle, pWhite);

                using var fSub = new SKFont(reg, 10.5f);
                using var pSlate = new SKPaint { Color = new SKColor(0x94, 0xA3, 0xB8), IsAntialias = true };
                c.DrawText("Trải nghiệm tốc độ đọc 120fps không dùng WebView2 — Hỗ trợ trọn vẹn Unicode Tiếng Việt", 44, 100, fSub, pSlate);

                using var fH2 = new SKFont(bold, 13.5f);
                using var pDark = new SKPaint { Color = new SKColor(0x0F, 0x17, 0x2A), IsAntialias = true };
                using var fBody = new SKFont(reg, 10.5f);
                using var pBody = new SKPaint { Color = new SKColor(0x33, 0x41, 0x55), IsAntialias = true };

                c.DrawText("1. Tổng Quan Kiến Trúc Native Không WebView2", 44, 160, fH2, pDark);
                DrawWrappedText(c,
                    "MinPDF Native 2.0 kết hợp động cơ Google PDFium C++ cho hiển thị trang sắc nét HiDPI, Skia GPU cho giao diện Smoked Liquid Glass mượt mà 120fps, và thư viện lõi Rust minpdf_core.dll (lopdf + rayon) để gộp/tách, nén thông minh, xử lý Metadata Unicode và đóng dấu vector không suy giảm chất lượng.",
                    fBody, pBody, new SKRect(44, 174, w - 44, 255), "left");

                // Performance Comparison Card
                var chartRect = new SKRect(44, 260, w - 44, 385);
                using var cardBg = new SKPaint { Color = new SKColor(0xF8, 0xFA, 0xFC) };
                using var cardBorder = new SKPaint { Color = new SKColor(0xCB, 0xD5, 0xE1), Style = SKPaintStyle.Stroke, StrokeWidth = 1 };
                c.DrawRoundRect(chartRect, 10, 10, cardBg);
                c.DrawRoundRect(chartRect, 10, 10, cardBorder);

                using var fCardTitle = new SKFont(bold, 11f);
                c.DrawText("Hiệu Năng Động Cơ Kép Native (PDFium C++ & Rust lopdf)", 60, 284, fCardTitle, new SKPaint { Color = new SKColor(0x1D, 0x4E, 0xD8), IsAntialias = true });

                (string Label, float Ratio, SKColor BarColor)[] bars =
                {
                    ("PDFium Native Render (HiDPI)", 0.96f, new SKColor(0x25, 0x63, 0xEB)),
                    ("Skia GPU Smoked Glass 120fps", 0.94f, new SKColor(0x0F, 0x76, 0x6E)),
                    ("Rust minpdf_core.dll Atomic Save", 0.92f, new SKColor(0x4F, 0x46, 0xE5))
                };
                float by = 304;
                foreach (var (lbl, ratio, col) in bars)
                {
                    c.DrawText(lbl, 60, by + 11, new SKFont(reg, 9.5f), pBody);
                    c.DrawRoundRect(new SKRect(250, by, w - 64, by + 14), 4, 4, new SKPaint { Color = new SKColor(0xE2, 0xE8, 0xF0) });
                    c.DrawRoundRect(new SKRect(250, by, 250 + (w - 314) * ratio, by + 14), 4, 4, new SKPaint { Color = col });
                    by += 24;
                }

                // Section 2: Highlight & Search test block
                c.DrawText("2. Khu Vực Kiểm Thử Bôi Đen, Highlight & Tìm Kiếm (Ctrl+F)", 44, 424, fH2, pDark);
                string[] lines =
                {
                    "Đại diện pháp lý: Nguyễn Minh Khôi — Giám đốc Kỹ thuật",
                    "Mã hợp đồng: MINPDF-2026-VN-0891",
                    "Email liên hệ: khoi.nguyen@minpdf-studio.vn",
                    "Điện thoại: 0912 345 678 • TP. Hồ Chí Minh, Việt Nam"
                };
                float ly = 446;
                foreach (var ln in lines)
                {
                    c.DrawText(ln, 44, ly, new SKFont(mono, 9.8f), pBody);
                    ly += 20;
                }

                // Section 3: Technical blueprint box for Ink / Shapes / Text Box testing
                c.DrawText("3. Khung Sơ Đồ Kỹ Thuật (Thử Công Cụ Vẽ Tay P / Hình Khối R / Thêm Chữ T)", 44, 558, fH2, pDark);
                var boxRect = new SKRect(44, 574, w - 44, 745);
                using var boxFill = new SKPaint { Color = new SKColor(0xF1, 0xF5, 0xF9) };
                using var boxDash = new SKPaint { Color = new SKColor(0x3B, 0x82, 0xF6), Style = SKPaintStyle.Stroke, StrokeWidth = 1.2f, PathEffect = SKPathEffect.CreateDash(new[] { 6f, 4f }, 0) };
                c.DrawRoundRect(boxRect, 8, 8, boxFill);
                c.DrawRoundRect(boxRect, 8, 8, boxDash);
                c.DrawText("Vùng trống thực hành vẽ vector, đóng con dấu (S) hoặc thêm hộp văn bản Unicode (T)", 78, 664, new SKFont(reg, 10f), pSlate);

                c.DrawText("Trang 1 / 3  —  MinPDF Native Showcase (Avalonia UI + Skia GPU)", 44, h - 30, new SKFont(reg, 8.8f), pSlate);
            }
            doc.EndPage();

            // ================= PAGE 2: Editorial Layout & Smart Dark Paper Test =================
            using (var c = doc.BeginPage(w, h))
            {
                c.Clear(SKColors.White);
                using var fH1 = new SKFont(bold, 18f);
                using var fH2 = new SKFont(bold, 12.5f);
                using var fBody = new SKFont(reg, 10.5f);
                using var pDark = new SKPaint { Color = new SKColor(0x0F, 0x17, 0x2A), IsAntialias = true };
                using var pBody = new SKPaint { Color = new SKColor(0x33, 0x41, 0x55), IsAntialias = true };
                using var pMuted = new SKPaint { Color = new SKColor(0x64, 0x74, 0x8B), IsAntialias = true };

                c.DrawText("ĐIỀU KHOẢN BẢO MẬT & TIÊU CHUẨN CHẤT LƯỢNG", 44, 68, fH1, pDark);
                c.DrawRect(44, 82, w - 88, 2, new SKPaint { Color = new SKColor(0x3B, 0x82, 0xF6) });

                c.DrawText("Điều 1. Xử lý tài liệu 100% cục bộ (Offline Privacy)", 44, 120, fH2, pDark);
                DrawWrappedText(c,
                    "Mọi tệp PDF của người dùng đều được nạp và xử lý trực tiếp trên máy tính cá nhân bằng bộ nhớ cục bộ. Ứng dụng không gửi nội dung tài liệu lên bất kỳ máy chủ bên thứ ba nào, đảm bảo an toàn tuyệt đối cho hợp đồng tài chính, hồ sơ pháp lý và bản vẽ kỹ thuật mật.",
                    fBody, pBody, new SKRect(44, 134, w - 44, 220), "left");

                c.DrawText("Điều 2. Lưu trữ nguyên vẹn bằng Form XObject Vector", 44, 240, fH2, pDark);
                DrawWrappedText(c,
                    "Khi bạn tô sáng văn bản (M), gạch chân (U), vẽ tay (P), thêm hộp văn bản Tiếng Việt (T) hay xoay/cắt trang và nhấn Ctrl+S, MinPDF Native ghi đè các lớp vector trực tiếp lên cấu trúc PDF gốc bằng Rust lopdf mà không làm mờ chữ hay mất chỉ mục tìm kiếm.",
                    fBody, pBody, new SKRect(44, 254, w - 44, 340), "left");

                // 2-column summary table
                var tbl = new SKRect(44, 370, w - 44, 580);
                c.DrawRoundRect(tbl, 10, 10, new SKPaint { Color = new SKColor(0xF8, 0xFA, 0xFC) });
                c.DrawRoundRect(tbl, 10, 10, new SKPaint { Color = new SKColor(0xCB, 0xD5, 0xE1), Style = SKPaintStyle.Stroke });
                string[,] rows =
                {
                    { "Động cơ giao diện", "Avalonia UI 11 + Skia GPU (0% WebView2)" },
                    { "Động cơ hiển thị PDF", "Google PDFium Native C++ (HiDPI)" },
                    { "Động cơ cấu trúc PDF", "Rust minpdf_core.dll (lopdf + rayon)" },
                    { "Trình chiếu toàn màn hình", "Nhấn F5 (Laser, Bút vẽ trực tiếp, Blackout)" },
                    { "Chế độ đọc ban đêm", "Ctrl+Shift+D (Smart Obsidian / Sepia / Slate)" },
                    { "Bảng phím tắt nhanh", "Nhấn ? hoặc Ctrl+/ bất cứ lúc nào" }
                };
                float ry = 402;
                for (int i = 0; i < rows.GetLength(0); i++)
                {
                    c.DrawText(rows[i, 0], 62, ry, new SKFont(bold, 10f), pDark);
                    c.DrawText(rows[i, 1], 245, ry, new SKFont(reg, 10f), pBody);
                    if (i < rows.GetLength(0) - 1)
                        c.DrawLine(62, ry + 11, w - 62, ry + 11, new SKPaint { Color = new SKColor(0xE2, 0xE8, 0xF0) });
                    ry += 30;
                }

                c.DrawText("Trang 2 / 3  —  MinPDF Native Showcase", 44, h - 30, new SKFont(reg, 8.8f), pMuted);
            }
            doc.EndPage();

            // ================= PAGE 3: Quick Keyboard Shortcuts Reference =================
            using (var c = doc.BeginPage(w, h))
            {
                c.Clear(SKColors.White);
                using var fH1 = new SKFont(bold, 18f);
                using var fBody = new SKFont(reg, 10.5f);
                using var fMono = new SKFont(mono, 10f);
                using var pDark = new SKPaint { Color = new SKColor(0x0F, 0x17, 0x2A), IsAntialias = true };
                using var pBlue = new SKPaint { Color = new SKColor(0x1D, 0x4E, 0xD8), IsAntialias = true };
                using var pMuted = new SKPaint { Color = new SKColor(0x64, 0x74, 0x8B), IsAntialias = true };

                c.DrawText("PHỤ LỤC: PHÍM TẮT NHANH TRÊN MINPDF NATIVE", 44, 68, fH1, pDark);
                c.DrawRect(44, 82, w - 88, 2, new SKPaint { Color = new SKColor(0x0F, 0x76, 0x6E) });

                (string Key, string Desc)[] tips =
                {
                    ("Ctrl + O / Ctrl + S", "Mở tệp PDF / Lưu tài liệu nguyên vẹn qua Rust Core"),
                    ("Ctrl + K / Ctrl + /", "Mở Bảng Lệnh Nhanh (Command Palette) / Bảng Phím Tắt"),
                    ("Ctrl + F / F3", "Tìm kiếm văn bản trong PDF / Nhảy tới kết quả tiếp theo"),
                    ("Ctrl + Shift + D", "Bật/Tắt chế độ giấy tối Smart Obsidian (GPU Filter)"),
                    ("F5", "Bắt đầu trình chiếu toàn màn hình chuyên nghiệp"),
                    ("V / H / M / U / P / T / R / S", "Chọn chữ, Kéo trang, Highlight, Gạch chân, Bút vẽ, Thêm chữ, Hình khối, Con dấu"),
                    ("[ / ]  hoặc  PageUp / PageDown", "Chuyển trang trước / trang sau siêu mượt"),
                    ("Ctrl + B / Ctrl + I", "Ẩn/Hiện ngăn trang thu nhỏ Trái / ngăn Thuộc tính Phải")
                };

                float ty = 128;
                foreach (var (k, d) in tips)
                {
                    c.DrawRoundRect(new SKRect(44, ty - 15, 224, ty + 8), 5, 5, new SKPaint { Color = new SKColor(0xEF, 0xF6, 0xFF) });
                    c.DrawText(k, 54, ty, fMono, pBlue);
                    c.DrawText(d, 238, ty, fBody, pDark);
                    ty += 38;
                }

                c.DrawText("Trang 3 / 3  —  MinPDF Native Showcase", 44, h - 30, new SKFont(reg, 8.8f), pMuted);
            }
            doc.EndPage();

            doc.Close();
        }
        return ms.ToArray();
    }
}
