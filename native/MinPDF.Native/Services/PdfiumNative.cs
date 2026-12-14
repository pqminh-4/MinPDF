using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using Avalonia;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using MinPDF.Native.Models;
using SkiaSharp;

namespace MinPDF.Native.Services;

/// <summary>
/// Direct P/Invoke wrapper over native Google PDFium (pdfium.dll from bblanchon.PDFium.Win32).
/// Zero WebView2, zero JavaScript — renders HiDPI pages directly into Avalonia WriteableBitmaps
/// and provides native Unicode text extraction, search coordinates, and PDF bookmark outlines.
/// </summary>
public static class PdfiumNative
{
    private const string DllName = "pdfium";
    private static readonly object SyncLock = new();
    private static bool _initialized;

    // FPDFBitmap formats
    private const int FPDFBitmap_BGRA = 4;
    // Render flags: FPDF_ANNOT (0x01) | FPDF_LCD_TEXT (0x02)
    private const int FPDF_ANNOT = 0x01;
    private const int FPDF_LCD_TEXT = 0x02;

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDF_InitLibrary();

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDF_DestroyLibrary();

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr FPDF_LoadMemDocument(IntPtr dataBuf, int size, [MarshalAs(UnmanagedType.LPStr)] string? password);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint FPDF_GetLastError();

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDF_CloseDocument(IntPtr document);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDF_GetPageCount(IntPtr document);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDF_GetPageSizeByIndex(IntPtr document, int pageIndex, out double width, out double height);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr FPDF_LoadPage(IntPtr document, int pageIndex);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDF_ClosePage(IntPtr page);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr FPDFBitmap_CreateEx(int width, int height, int format, IntPtr firstScan, int stride);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDFBitmap_FillRect(IntPtr bitmap, int left, int top, int width, int height, uint color);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDF_RenderPageBitmap(IntPtr bitmap, IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, int flags);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDFBitmap_Destroy(IntPtr bitmap);

    // Text Layer APIs
    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr FPDFText_LoadPage(IntPtr page);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDFText_ClosePage(IntPtr textPage);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDFText_CountChars(IntPtr textPage);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDFText_GetText(IntPtr textPage, int startIndex, int count, ushort[] result);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDFText_CountRects(IntPtr textPage, int startIndex, int count);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDFText_GetRect(IntPtr textPage, int rectIndex, out double left, out double top, out double right, out double bottom);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDFText_GetCharBox(IntPtr textPage, int index, out double left, out double right, out double bottom, out double top);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDFText_GetCharIndexAtPos(IntPtr textPage, double x, double y, double xTolerance, double yTolerance);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDF_DeviceToPage(IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, int deviceX, int deviceY, out double pageX, out double pageY);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void FPDF_PageToDevice(IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, double pageX, double pageY, out int deviceX, out int deviceY);

    // Bookmarks / Outline APIs
    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr FPDFBookmark_GetFirstChild(IntPtr document, IntPtr bookmark);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr FPDFBookmark_GetNextSibling(IntPtr document, IntPtr bookmark);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint FPDFBookmark_GetTitle(IntPtr bookmark, byte[]? buffer, uint buflen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr FPDFBookmark_GetDest(IntPtr document, IntPtr bookmark);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern int FPDFDest_GetDestPageIndex(IntPtr document, IntPtr dest);

    public static void EnsureInitialized()
    {
        lock (SyncLock)
        {
            if (!_initialized)
            {
                FPDF_InitLibrary();
                _initialized = true;
            }
        }
    }

    public static object GlobalLock => SyncLock;

    public sealed class PdfiumDocumentHandle : IDisposable
    {
        private GCHandle _pinnedBytes;
        private IntPtr _docHandle;
        private bool _disposed;

        public byte[] RawBytes { get; }
        public int PageCount { get; }
        public bool NeedsPassword { get; private set; }

        private PdfiumDocumentHandle(byte[] bytes, GCHandle pinned, IntPtr handle, int pageCount)
        {
            RawBytes = bytes;
            _pinnedBytes = pinned;
            _docHandle = handle;
            PageCount = pageCount;
        }

        public static (PdfiumDocumentHandle? Doc, bool NeedsPassword, string? Error) Load(byte[] bytes, string? password = null)
        {
            EnsureInitialized();
            lock (SyncLock)
            {
                var copy = new byte[bytes.Length];
                Buffer.BlockCopy(bytes, 0, copy, 0, bytes.Length);
                var pinned = GCHandle.Alloc(copy, GCHandleType.Pinned);
                var handle = FPDF_LoadMemDocument(pinned.AddrOfPinnedObject(), copy.Length, password);
                if (handle == IntPtr.Zero)
                {
                    uint err = FPDF_GetLastError();
                    pinned.Free();
                    if (err == 4) // FPDF_ERR_PASSWORD
                        return (null, true, "Password required or incorrect password.");
                    return (null, false, $"PDFium failed to open PDF (error code {err}).");
                }
                int count = FPDF_GetPageCount(handle);
                return (new PdfiumDocumentHandle(copy, pinned, handle, count), false, null);
            }
        }

        public (double WidthPt, double HeightPt) GetPageSizePt(int zeroBasedPageIndex)
        {
            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return (595.28, 841.89);
                if (FPDF_GetPageSizeByIndex(_docHandle, zeroBasedPageIndex, out double w, out double h) != 0)
                {
                    return (Math.Max(w, 10), Math.Max(h, 10));
                }
                return (595.28, 841.89);
            }
        }

        public List<PdfBookmarkNode> ReadBookmarks()
        {
            var list = new List<PdfBookmarkNode>();
            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return list;
                TraverseBookmark(IntPtr.Zero, 0, list);
            }
            return list;
        }

        private void TraverseBookmark(IntPtr parent, int depth, List<PdfBookmarkNode> acc)
        {
            if (depth > 8 || acc.Count > 500) return;
            var cur = FPDFBookmark_GetFirstChild(_docHandle, parent);
            while (cur != IntPtr.Zero)
            {
                uint needed = FPDFBookmark_GetTitle(cur, null, 0);
                string title = string.Empty;
                if (needed >= 2)
                {
                    var buf = new byte[needed];
                    FPDFBookmark_GetTitle(cur, buf, needed);
                    title = Encoding.Unicode.GetString(buf).TrimEnd('\0').Trim();
                }

                int pageNum = 1;
                var dest = FPDFBookmark_GetDest(_docHandle, cur);
                if (dest != IntPtr.Zero)
                {
                    int idx = FPDFDest_GetDestPageIndex(_docHandle, dest);
                    if (idx >= 0) pageNum = idx + 1;
                }

                if (!string.IsNullOrEmpty(title))
                {
                    acc.Add(new PdfBookmarkNode
                    {
                        Title = title,
                        PageNumber = pageNum,
                        Depth = depth
                    });
                }

                TraverseBookmark(cur, depth + 1, acc);
                cur = FPDFBookmark_GetNextSibling(_docHandle, cur);
            }
        }

        /// <summary>
        /// Renders a PDF page directly via native PDFium into an Avalonia WriteableBitmap (BGRA8888),
        /// applying optional hardware-accelerated Skia Smart Dark Paper color transforms.
        /// </summary>
        public WriteableBitmap? RenderPage(int zeroBasedPageIndex, int pixelWidth, int pixelHeight, int rotationDeltaDeg, PaperTheme paperTheme)
        {
            pixelWidth = Math.Clamp(pixelWidth, 16, 4096);
            pixelHeight = Math.Clamp(pixelHeight, 16, 4096);
            int rotCode = (((rotationDeltaDeg % 360) + 360) % 360) / 90; // 0, 1, 2, 3

            byte[] bgraBuffer = new byte[pixelWidth * pixelHeight * 4];

            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return null;
                var page = FPDF_LoadPage(_docHandle, zeroBasedPageIndex);
                if (page == IntPtr.Zero) return null;
                try
                {
                    var pin = GCHandle.Alloc(bgraBuffer, GCHandleType.Pinned);
                    try
                    {
                        var bmp = FPDFBitmap_CreateEx(pixelWidth, pixelHeight, FPDFBitmap_BGRA, pin.AddrOfPinnedObject(), pixelWidth * 4);
                        if (bmp == IntPtr.Zero) return null;
                        try
                        {
                            FPDFBitmap_FillRect(bmp, 0, 0, pixelWidth, pixelHeight, 0xFFFFFFFF);
                            FPDF_RenderPageBitmap(bmp, page, 0, 0, pixelWidth, pixelHeight, rotCode, FPDF_ANNOT | FPDF_LCD_TEXT);
                        }
                        finally
                        {
                            FPDFBitmap_Destroy(bmp);
                        }
                    }
                    finally
                    {
                        pin.Free();
                    }
                }
                finally
                {
                    FPDF_ClosePage(page);
                }
            }

            // Apply Smart Dark Paper GPU-style color transform via SkiaSharp SKColorFilter
            if (paperTheme != PaperTheme.Original)
            {
                ApplyPaperThemeFilterInPlace(bgraBuffer, pixelWidth, pixelHeight, paperTheme);
            }

            var wb = new WriteableBitmap(
                new PixelSize(pixelWidth, pixelHeight),
                new Vector(96, 96),
                PixelFormat.Bgra8888,
                AlphaFormat.Premul);

            using (var fb = wb.Lock())
            {
                Marshal.Copy(bgraBuffer, 0, fb.Address, bgraBuffer.Length);
            }
            return wb;
        }

        private static void ApplyPaperThemeFilterInPlace(byte[] bgra, int width, int height, PaperTheme theme)
        {
            // Smart Hue-Preserving Luminance Inversion (inverts dark text / bright white paper
            // cleanly while preserving blues, greens, ambers, and charts!)
            var info = new SKImageInfo(width, height, SKColorType.Bgra8888, SKAlphaType.Premul);
            using var srcBmp = new SKBitmap(info);
            Marshal.Copy(bgra, 0, srcBmp.GetPixels(), bgra.Length);

            using var dstBmp = new SKBitmap(info);
            using var canvas = new SKCanvas(dstBmp);

            // Perceptually calibrated color matrices:
            // - Obsidian: exact hue-preserving 180° luminance inversion mapped to #151A26 .. #E6EBF7 (preserves blue/green/amber charts!)
            // - Sepia: warm editorial parchment #FAF0D9 with rich espresso ink (non-inverted comfortable daytime book reading)
            // - Slate: cool midnight slate-blue #1B2433 .. #E2ECF7 for extended late-night reading
            float[] matrix = theme switch
            {
                PaperTheme.Obsidian => new float[]
                {
                     0.471f, -1.173f, -0.118f, 0, 0.902f,
                    -0.349f, -0.353f, -0.118f, 0, 0.922f,
                    -0.349f, -1.173f,  0.702f, 0, 0.969f,
                     0,       0,       0,      1, 0
                },
                PaperTheme.Sepia => new float[]
                {
                    0.96f, 0.02f, 0.00f, 0, 0.00f,
                    0.01f, 0.93f, 0.00f, 0, 0.00f,
                    0.00f, 0.00f, 0.85f, 0, 0.00f,
                    0,     0,     0,     1, 0
                },
                _ => new float[] // Slate
                {
                     0.448f, -1.115f, -0.112f, 0, 0.886f,
                    -0.332f, -0.335f, -0.112f, 0, 0.921f,
                    -0.332f, -1.115f,  0.668f, 0, 0.980f,
                     0,       0,       0,      1, 0
                }
            };

            using var filter = SKColorFilter.CreateColorMatrix(matrix);
            using var paint = new SKPaint { ColorFilter = filter };
            canvas.DrawBitmap(srcBmp, 0, 0, paint);
            canvas.Flush();

            Marshal.Copy(dstBmp.GetPixels(), bgra, 0, bgra.Length);
        }

        public string ExtractPageText(int zeroBasedPageIndex)
        {
            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return string.Empty;
                var page = FPDF_LoadPage(_docHandle, zeroBasedPageIndex);
                if (page == IntPtr.Zero) return string.Empty;
                try
                {
                    var textPage = FPDFText_LoadPage(page);
                    if (textPage == IntPtr.Zero) return string.Empty;
                    try
                    {
                        int count = FPDFText_CountChars(textPage);
                        if (count <= 0) return string.Empty;
                        var utf16 = new ushort[count + 1];
                        int written = FPDFText_GetText(textPage, 0, count, utf16);
                        if (written <= 1) return string.Empty;
                        var chars = new char[written - 1];
                        for (int i = 0; i < written - 1; i++) chars[i] = (char)utf16[i];
                        return new string(chars);
                    }
                    finally
                    {
                        FPDFText_ClosePage(textPage);
                    }
                }
                finally
                {
                    FPDF_ClosePage(page);
                }
            }
        }

        /// <summary>
        /// Computes normalized visual bounding boxes (0..1 top-left origin) for a selected drag range on a page.
        /// </summary>
        public (string SelectedText, List<NormalizedRect> Rects) SelectTextByNormalizedPoints(
            int zeroBasedPageIndex,
            int rotationDeltaDeg,
            NormalizedPoint startNorm,
            NormalizedPoint endNorm)
        {
            var rects = new List<NormalizedRect>();
            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return (string.Empty, rects);
                var page = FPDF_LoadPage(_docHandle, zeroBasedPageIndex);
                if (page == IntPtr.Zero) return (string.Empty, rects);
                try
                {
                    var textPage = FPDFText_LoadPage(page);
                    if (textPage == IntPtr.Zero) return (string.Empty, rects);
                    try
                    {
                        int rotCode = (((rotationDeltaDeg % 360) + 360) % 360) / 90;
                        const int devSize = 1000;

                        FPDF_DeviceToPage(page, 0, 0, devSize, devSize, rotCode,
                            (int)(startNorm.X * devSize), (int)(startNorm.Y * devSize),
                            out double px1, out double py1);
                        FPDF_DeviceToPage(page, 0, 0, devSize, devSize, rotCode,
                            (int)(endNorm.X * devSize), (int)(endNorm.Y * devSize),
                            out double px2, out double py2);

                        int idx1 = FPDFText_GetCharIndexAtPos(textPage, px1, py1, 18.0, 18.0);
                        int idx2 = FPDFText_GetCharIndexAtPos(textPage, px2, py2, 18.0, 18.0);
                        if (idx1 < 0 || idx2 < 0) return (string.Empty, rects);

                        int from = Math.Min(idx1, idx2);
                        int to = Math.Max(idx1, idx2);
                        int len = to - from + 1;
                        if (len <= 0) return (string.Empty, rects);

                        var utf16 = new ushort[len + 1];
                        int written = FPDFText_GetText(textPage, from, len, utf16);
                        string selected = string.Empty;
                        if (written > 1)
                        {
                            var chars = new char[written - 1];
                            for (int i = 0; i < written - 1; i++) chars[i] = (char)utf16[i];
                            selected = new string(chars).Trim();
                        }

                        int rectCount = FPDFText_CountRects(textPage, from, len);
                        for (int r = 0; r < rectCount; r++)
                        {
                            if (FPDFText_GetRect(textPage, r, out double l, out double t, out double rt, out double b) != 0)
                            {
                                FPDF_PageToDevice(page, 0, 0, devSize, devSize, rotCode, l, t, out int dx1, out int dy1);
                                FPDF_PageToDevice(page, 0, 0, devSize, devSize, rotCode, rt, b, out int dx2, out int dy2);
                                double nx0 = Math.Clamp(Math.Min(dx1, dx2) / (double)devSize, 0, 1);
                                double ny0 = Math.Clamp(Math.Min(dy1, dy2) / (double)devSize, 0, 1);
                                double nx1 = Math.Clamp(Math.Max(dx1, dx2) / (double)devSize, 0, 1);
                                double ny1 = Math.Clamp(Math.Max(dy1, dy2) / (double)devSize, 0, 1);
                                if (nx1 > nx0 && ny1 > ny0)
                                {
                                    rects.Add(new NormalizedRect(nx0, ny0, nx1 - nx0, ny1 - ny0));
                                }
                            }
                        }

                        return (selected, rects);
                    }
                    finally
                    {
                        FPDFText_ClosePage(textPage);
                    }
                }
                finally
                {
                    FPDF_ClosePage(page);
                }
            }
        }

        /// <summary>
        /// Searches all visible pages for `query` (case-insensitive) and returns snippets + normalized highlight rects.
        /// </summary>
        public List<PdfSearchMatch> SearchDocument(string query, IReadOnlyList<PageDescriptorItem> visiblePages, bool caseSensitive = false)
        {
            var results = new List<PdfSearchMatch>();
            if (string.IsNullOrWhiteSpace(query)) return results;

            var comparison = caseSensitive ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;

            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return results;

                for (int visIdx = 0; visIdx < visiblePages.Count; visIdx++)
                {
                    var desc = visiblePages[visIdx];
                    if (desc.SourcePage is null) continue;
                    int zeroIdx = desc.SourcePage.Value - 1;
                    int rotCode = (((desc.RotationDelta % 360) + 360) % 360) / 90;

                    var page = FPDF_LoadPage(_docHandle, zeroIdx);
                    if (page == IntPtr.Zero) continue;
                    try
                    {
                        var textPage = FPDFText_LoadPage(page);
                        if (textPage == IntPtr.Zero) continue;
                        try
                        {
                            int count = FPDFText_CountChars(textPage);
                            if (count <= 0) continue;
                            var utf16 = new ushort[count + 1];
                            int written = FPDFText_GetText(textPage, 0, count, utf16);
                            if (written <= 1) continue;
                            var chars = new char[written - 1];
                            for (int i = 0; i < written - 1; i++) chars[i] = (char)utf16[i];
                            string fullText = new string(chars);

                            int searchFrom = 0;
                            while (searchFrom < fullText.Length && results.Count < 400)
                            {
                                int pos = fullText.IndexOf(query, searchFrom, comparison);
                                if (pos < 0) break;

                                int snStart = Math.Max(0, pos - 28);
                                int snLen = Math.Min(fullText.Length - snStart, query.Length + 64);
                                string snippet = fullText.Substring(snStart, snLen).Replace("\r", " ").Replace("\n", " ").Trim();

                                var matchRects = new List<NormalizedRect>();
                                const int devSize = 1000;
                                int rc = FPDFText_CountRects(textPage, pos, query.Length);
                                for (int r = 0; r < rc; r++)
                                {
                                    if (FPDFText_GetRect(textPage, r, out double l, out double t, out double rt, out double b) != 0)
                                    {
                                        FPDF_PageToDevice(page, 0, 0, devSize, devSize, rotCode, l, t, out int dx1, out int dy1);
                                        FPDF_PageToDevice(page, 0, 0, devSize, devSize, rotCode, rt, b, out int dx2, out int dy2);
                                        double nx0 = Math.Clamp(Math.Min(dx1, dx2) / (double)devSize, 0, 1);
                                        double ny0 = Math.Clamp(Math.Min(dy1, dy2) / (double)devSize, 0, 1);
                                        double nx1 = Math.Clamp(Math.Max(dx1, dx2) / (double)devSize, 0, 1);
                                        double ny1 = Math.Clamp(Math.Max(dy1, dy2) / (double)devSize, 0, 1);
                                        if (nx1 > nx0 && ny1 > ny0)
                                            matchRects.Add(new NormalizedRect(nx0, ny0, nx1 - nx0, ny1 - ny0));
                                    }
                                }

                                results.Add(new PdfSearchMatch
                                {
                                    PageNumber = visIdx + 1,
                                    Snippet = snippet,
                                    Rects = matchRects
                                });

                                searchFrom = pos + Math.Max(1, query.Length);
                            }
                        }
                        finally
                        {
                            FPDFText_ClosePage(textPage);
                        }
                    }
                    finally
                    {
                        FPDF_ClosePage(page);
                    }
                }
            }

            return results;
        }

        public void Dispose()
        {
            lock (SyncLock)
            {
                if (_disposed) return;
                _disposed = true;
                if (_docHandle != IntPtr.Zero)
                {
                    FPDF_CloseDocument(_docHandle);
                    _docHandle = IntPtr.Zero;
                }
                if (_pinnedBytes.IsAllocated)
                {
                    _pinnedBytes.Free();
                }
            }
        }
    }
}
