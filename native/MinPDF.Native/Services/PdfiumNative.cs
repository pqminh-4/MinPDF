using System;
using System.Buffers;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using Avalonia;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using MinPDF.Native.Models;
using SkiaSharp;

namespace MinPDF.Native.Services;

/// <summary>
/// Hardened direct P/Invoke wrapper over native Google PDFium (pdfium.dll from bblanchon.PDFium.Win32):
/// - Circular-bookmark & GoTo `/A` Action safe outline traversal
/// - UTF-8 password marshaling (`LPUTF8Str`) & finalizer-safe native handle lifecycle
/// - Exact PDFium `FPDFText_FindStart`/`FindNext` + ReDoS-safe Regex search with ViewRotationDelta support
/// - Stride-safe `WriteableBitmap` blitting, zero LCD fringing on rotated/dark themes, and `ArrayPool` buffer reuse.
/// </summary>
public static class PdfiumNative
{
    private const string DllName = "pdfium";
    private static readonly object SyncLock = new();
    private static bool _initialized;

    private const int FPDFBitmap_BGRA = 4;
    private const int FPDF_ANNOT = 0x01;
    private const int FPDF_LCD_TEXT = 0x02;
    private const uint FPDF_MATCHCASE = 0x00000001;

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDF_InitLibrary();

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDF_DestroyLibrary();

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDF_LoadMemDocument(IntPtr dataBuf, int size, [MarshalAs(UnmanagedType.LPUTF8Str)] string? password);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern uint FPDF_GetLastError();

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDF_CloseDocument(IntPtr document);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDF_GetPageCount(IntPtr document);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDF_GetPageSizeByIndex(IntPtr document, int pageIndex, out double width, out double height);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDF_LoadPage(IntPtr document, int pageIndex);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDF_ClosePage(IntPtr page);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFBitmap_CreateEx(int width, int height, int format, IntPtr firstScan, int stride);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFBitmap_FillRect(IntPtr bitmap, int left, int top, int width, int height, uint color);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDF_RenderPageBitmap(IntPtr bitmap, IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, int flags);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDFBitmap_Destroy(IntPtr bitmap);

    // Text Layer & Exact Search APIs
    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFText_LoadPage(IntPtr page);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDFText_ClosePage(IntPtr textPage);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_CountChars(IntPtr textPage);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern uint FPDFText_GetUnicode(IntPtr textPage, int index);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_GetText(IntPtr textPage, int startIndex, int count, ushort[] result);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_CountRects(IntPtr textPage, int startIndex, int count);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_GetRect(IntPtr textPage, int rectIndex, out double left, out double top, out double right, out double bottom);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_GetCharIndexAtPos(IntPtr textPage, double x, double y, double xTolerance, double yTolerance);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFText_FindStart(IntPtr textPage, ushort[] findWhat, uint flags, int startIndex);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_FindNext(IntPtr handle);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_GetSchResultIndex(IntPtr handle);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDFText_GetSchCount(IntPtr handle);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern void FPDFText_FindClose(IntPtr handle);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDF_DeviceToPage(IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, int deviceX, int deviceY, out double pageX, out double pageY);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern int FPDF_PageToDevice(IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, double pageX, double pageY, out int deviceX, out int deviceY);

    // Bookmarks / Outline & GoTo Action APIs
    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFBookmark_GetFirstChild(IntPtr document, IntPtr bookmark);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFBookmark_GetNextSibling(IntPtr document, IntPtr bookmark);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern uint FPDFBookmark_GetTitle(IntPtr bookmark, byte[]? buffer, uint buflen);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFBookmark_GetDest(IntPtr document, IntPtr bookmark);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFBookmark_GetAction(IntPtr bookmark);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
    private static extern IntPtr FPDFAction_GetDest(IntPtr document, IntPtr action);

    [DllImport(DllName, CallingConvention = CallingConvention.Winapi)]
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

    public static void Shutdown()
    {
        lock (SyncLock)
        {
            if (_initialized)
            {
                FPDF_DestroyLibrary();
                _initialized = false;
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
        public string? PasswordUsed { get; }

        private PdfiumDocumentHandle(byte[] bytes, GCHandle pinned, IntPtr handle, int pageCount, string? password)
        {
            RawBytes = bytes;
            _pinnedBytes = pinned;
            _docHandle = handle;
            PageCount = pageCount;
            PasswordUsed = password;
        }

        ~PdfiumDocumentHandle()
        {
            DisposeCore();
        }

        public static (PdfiumDocumentHandle? Doc, bool NeedsPassword, string? Error) Load(byte[] bytes, string? password = null)
        {
            if (bytes == null || bytes.Length == 0)
                return (null, false, "Empty PDF data.");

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
                return (new PdfiumDocumentHandle(copy, pinned, handle, count, password), false, null);
            }
        }

        public (double WidthPt, double HeightPt) GetPageSizePt(int zeroBasedPageIndex)
        {
            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return (595.28, 841.89);
                if (FPDF_GetPageSizeByIndex(_docHandle, zeroBasedPageIndex, out double w, out double h) != 0)
                    return (Math.Max(w, 10), Math.Max(h, 10));
                return (595.28, 841.89);
            }
        }

        public List<PdfBookmarkNode> ReadBookmarks()
        {
            var list = new List<PdfBookmarkNode>();
            var visited = new HashSet<IntPtr>();
            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return list;
                TraverseBookmark(IntPtr.Zero, 0, list, visited);
            }
            return list;
        }

        private void TraverseBookmark(IntPtr parent, int depth, List<PdfBookmarkNode> acc, HashSet<IntPtr> visited)
        {
            if (depth > 8 || acc.Count >= 500) return;
            var cur = FPDFBookmark_GetFirstChild(_docHandle, parent);
            int siblingGuard = 0;
            while (cur != IntPtr.Zero && acc.Count < 500 && siblingGuard++ < 1000)
            {
                if (!visited.Add(cur)) break; // Guard against circular sibling/tree references!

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
                if (dest == IntPtr.Zero)
                {
                    // Fallback to `/A` GoTo Action destination (widely used by Word/LaTeX/Acrobat!)
                    var action = FPDFBookmark_GetAction(cur);
                    if (action != IntPtr.Zero)
                        dest = FPDFAction_GetDest(_docHandle, action);
                }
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

                TraverseBookmark(cur, depth + 1, acc, visited);
                cur = FPDFBookmark_GetNextSibling(_docHandle, cur);
            }
        }

        /// <summary>
        /// Renders a PDF page directly via native PDFium into raw BGRA8888 bytes (`ArrayPool` backed internally).
        /// </summary>
        public bool RenderPageToBgra(int zeroBasedPageIndex, int pixelWidth, int pixelHeight, int rotationDeltaDeg, PaperTheme paperTheme, byte[] destBgra)
        {
            int rotCode = (((rotationDeltaDeg % 360) + 360) % 360) / 90;
            // Disable LCD subpixel antialiasing on rotated pages or dark inverted paper to prevent colored RGB fringing!
            int flags = FPDF_ANNOT;
            if (rotCode == 0 && paperTheme is PaperTheme.Original or PaperTheme.Sepia)
                flags |= FPDF_LCD_TEXT;

            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return false;
                var page = FPDF_LoadPage(_docHandle, zeroBasedPageIndex);
                if (page == IntPtr.Zero) return false;
                try
                {
                    var pin = GCHandle.Alloc(destBgra, GCHandleType.Pinned);
                    try
                    {
                        var bmp = FPDFBitmap_CreateEx(pixelWidth, pixelHeight, FPDFBitmap_BGRA, pin.AddrOfPinnedObject(), pixelWidth * 4);
                        if (bmp == IntPtr.Zero) return false;
                        try
                        {
                            _ = FPDFBitmap_FillRect(bmp, 0, 0, pixelWidth, pixelHeight, 0xFFFFFFFF);
                            FPDF_RenderPageBitmap(bmp, page, 0, 0, pixelWidth, pixelHeight, rotCode, flags);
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

            if (paperTheme != PaperTheme.Original)
            {
                ApplyPaperThemeFilterInPlace(destBgra, pixelWidth, pixelHeight, paperTheme);
            }
            return true;
        }

        public WriteableBitmap? RenderPage(int zeroBasedPageIndex, int pixelWidth, int pixelHeight, int rotationDeltaDeg, PaperTheme paperTheme)
        {
            pixelWidth = Math.Clamp(pixelWidth, 16, 4096);
            pixelHeight = Math.Clamp(pixelHeight, 16, 4096);
            int byteCount = pixelWidth * pixelHeight * 4;
            byte[] pooled = ArrayPool<byte>.Shared.Rent(byteCount);
            try
            {
                if (!RenderPageToBgra(zeroBasedPageIndex, pixelWidth, pixelHeight, rotationDeltaDeg, paperTheme, pooled))
                    return null;

                var wb = new WriteableBitmap(
                    new PixelSize(pixelWidth, pixelHeight),
                    new Vector(96, 96),
                    PixelFormat.Bgra8888,
                    AlphaFormat.Opaque);

                using (var fb = wb.Lock())
                {
                    int srcStride = pixelWidth * 4;
                    if (fb.RowBytes == srcStride)
                    {
                        Marshal.Copy(pooled, 0, fb.Address, byteCount);
                    }
                    else
                    {
                        for (int row = 0; row < pixelHeight; row++)
                        {
                            Marshal.Copy(pooled, row * srcStride, fb.Address + row * fb.RowBytes, srcStride);
                        }
                    }
                }
                return wb;
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(pooled);
            }
        }

        private static void ApplyPaperThemeFilterInPlace(byte[] bgra, int width, int height, PaperTheme theme)
        {
            var info = new SKImageInfo(width, height, SKColorType.Bgra8888, SKAlphaType.Opaque);
            using var srcBmp = new SKBitmap(info);
            Marshal.Copy(bgra, 0, srcBmp.GetPixels(), width * height * 4);

            using var dstBmp = new SKBitmap(info);
            using var canvas = new SKCanvas(dstBmp);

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

            Marshal.Copy(dstBmp.GetPixels(), bgra, 0, width * height * 4);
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

                        if (FPDF_DeviceToPage(page, 0, 0, devSize, devSize, rotCode,
                                (int)(startNorm.X * devSize), (int)(startNorm.Y * devSize),
                                out double px1, out double py1) == 0 ||
                            FPDF_DeviceToPage(page, 0, 0, devSize, devSize, rotCode,
                                (int)(endNorm.X * devSize), (int)(endNorm.Y * devSize),
                                out double px2, out double py2) == 0)
                        {
                            return (string.Empty, rects);
                        }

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

                        ExtractNormalizedRects(page, textPage, rotCode, from, len, rects);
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

        private static void ExtractNormalizedRects(IntPtr page, IntPtr textPage, int rotCode, int startIndex, int count, List<NormalizedRect> acc)
        {
            const int devSize = 1000;
            int rc = FPDFText_CountRects(textPage, startIndex, count);
            for (int r = 0; r < rc; r++)
            {
                if (FPDFText_GetRect(textPage, r, out double l, out double t, out double rt, out double b) != 0)
                {
                    if (FPDF_PageToDevice(page, 0, 0, devSize, devSize, rotCode, l, t, out int dx1, out int dy1) != 0 &&
                        FPDF_PageToDevice(page, 0, 0, devSize, devSize, rotCode, rt, b, out int dx2, out int dy2) != 0)
                    {
                        double nx0 = Math.Clamp(Math.Min(dx1, dx2) / (double)devSize, 0, 1);
                        double ny0 = Math.Clamp(Math.Min(dy1, dy2) / (double)devSize, 0, 1);
                        double nx1 = Math.Clamp(Math.Max(dx1, dx2) / (double)devSize, 0, 1);
                        double ny1 = Math.Clamp(Math.Max(dy1, dy2) / (double)devSize, 0, 1);
                        if (nx1 > nx0 && ny1 > ny0)
                            acc.Add(new NormalizedRect(nx0, ny0, nx1 - nx0, ny1 - ny0));
                    }
                }
            }
        }

        /// <summary>
        /// Searches all visible pages accurately with BOTH native PDFium `FPDFText_FindStart`/`FindNext`
        /// (exact char indices, zero drift!) and ReDoS-safe Regex mode, accounting for `viewRotationDelta`.
        /// </summary>
        public List<PdfSearchMatch> SearchDocument(
            string query,
            IReadOnlyList<PageDescriptorItem> visiblePages,
            bool caseSensitive = false,
            bool useRegex = false,
            int viewRotationDelta = 0)
        {
            var results = new List<PdfSearchMatch>();
            if (string.IsNullOrWhiteSpace(query)) return results;

            Regex? regex = null;
            if (useRegex)
            {
                try
                {
                    var opts = RegexOptions.Compiled | (caseSensitive ? RegexOptions.None : RegexOptions.IgnoreCase);
                    regex = new Regex(query, opts, TimeSpan.FromMilliseconds(250));
                }
                catch
                {
                    return results;
                }
            }

            ushort[]? needleUtf16 = null;
            if (!useRegex)
            {
                needleUtf16 = new ushort[query.Length + 1];
                for (int i = 0; i < query.Length; i++) needleUtf16[i] = query[i];
                needleUtf16[query.Length] = 0;
            }

            lock (SyncLock)
            {
                if (_disposed || _docHandle == IntPtr.Zero) return results;

                for (int visIdx = 0; visIdx < visiblePages.Count && results.Count < 400; visIdx++)
                {
                    var desc = visiblePages[visIdx];
                    if (desc.SourcePage is null) continue;
                    int zeroIdx = desc.SourcePage.Value - 1;
                    int rotCode = (((desc.RotationDelta + viewRotationDelta) % 360 + 360) % 360) / 90;

                    var page = FPDF_LoadPage(_docHandle, zeroIdx);
                    if (page == IntPtr.Zero) continue;
                    try
                    {
                        var textPage = FPDFText_LoadPage(page);
                        if (textPage == IntPtr.Zero) continue;
                        try
                        {
                            int charCount = FPDFText_CountChars(textPage);
                            if (charCount <= 0) continue;

                            // Build exact 1:1 char-index table using FPDFText_GetUnicode so char index == string index!
                            var exactChars = new char[charCount];
                            for (int ci = 0; ci < charCount; ci++)
                            {
                                uint u = FPDFText_GetUnicode(textPage, ci);
                                exactChars[ci] = u is > 0 and <= 0xFFFF ? (char)u : ' ';
                            }
                            string exactText = new string(exactChars);

                            if (!useRegex && needleUtf16 != null)
                            {
                                uint flags = caseSensitive ? FPDF_MATCHCASE : 0u;
                                var searchHandle = FPDFText_FindStart(textPage, needleUtf16, flags, 0);
                                if (searchHandle != IntPtr.Zero)
                                {
                                    try
                                    {
                                        while (FPDFText_FindNext(searchHandle) != 0 && results.Count < 400)
                                        {
                                            int startIdx = FPDFText_GetSchResultIndex(searchHandle);
                                            int matchLen = FPDFText_GetSchCount(searchHandle);
                                            if (startIdx < 0 || matchLen <= 0) continue;

                                            int snStart = Math.Max(0, startIdx - 28);
                                            int snLen = Math.Min(exactText.Length - snStart, matchLen + 64);
                                            string snippet = exactText.Substring(snStart, snLen).Replace("\r", " ").Replace("\n", " ").Trim();

                                            var matchRects = new List<NormalizedRect>();
                                            ExtractNormalizedRects(page, textPage, rotCode, startIdx, matchLen, matchRects);
                                            results.Add(new PdfSearchMatch
                                            {
                                                PageNumber = visIdx + 1,
                                                Snippet = snippet,
                                                Rects = matchRects
                                            });
                                        }
                                    }
                                    finally
                                    {
                                        FPDFText_FindClose(searchHandle);
                                    }
                                }
                            }
                            else if (regex != null)
                            {
                                try
                                {
                                    foreach (Match m in regex.Matches(exactText))
                                    {
                                        if (results.Count >= 400) break;
                                        if (m.Length <= 0) continue;

                                        int snStart = Math.Max(0, m.Index - 28);
                                        int snLen = Math.Min(exactText.Length - snStart, m.Length + 64);
                                        string snippet = exactText.Substring(snStart, snLen).Replace("\r", " ").Replace("\n", " ").Trim();

                                        var matchRects = new List<NormalizedRect>();
                                        ExtractNormalizedRects(page, textPage, rotCode, m.Index, m.Length, matchRects);
                                        results.Add(new PdfSearchMatch
                                        {
                                            PageNumber = visIdx + 1,
                                            Snippet = snippet,
                                            Rects = matchRects
                                        });
                                    }
                                }
                                catch (RegexMatchTimeoutException) { }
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

        private void DisposeCore()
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

        public void Dispose()
        {
            DisposeCore();
            GC.SuppressFinalize(this);
        }
    }
}
