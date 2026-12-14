using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using MinPDF.Native.Models;

namespace MinPDF.Native.Services;

/// <summary>
/// Hardened C-FFI P/Invoke bridge into shared Rust `minpdf_core.dll` (lopdf + AES-256 + ISO 32000 `/Annots` +
/// True Redaction + Incremental Update Digital Signatures + Rayon Image Compression).
/// </summary>
public static class RustPdfBridge
{
    private const string DllName = "minpdf_core";

    [StructLayout(LayoutKind.Sequential)]
    private struct FfiBuffer
    {
        public IntPtr Ptr;
        public nuint Len;
        public nuint Cap;
        public IntPtr ErrPtr;
        public nuint ErrLen;
        public nuint ErrCap;
    }

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void minpdf_free_buffer(FfiBuffer buf);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_core_version();

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_merge_pdfs(byte[] packed, nuint packedLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_extract_pages_ex(
        byte[] pdf, nuint pdfLen, byte[] pagesJson, nuint pagesJsonLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_split_pdf_batch(
        byte[] pdf, nuint pdfLen, byte[] rangesJson, nuint rangesJsonLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_compress_pdf_ex(
        byte[] pdf, nuint pdfLen, byte[] preset, nuint presetLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_read_metadata_ex(
        byte[] pdf, nuint pdfLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_update_metadata_ex(
        byte[] pdf, nuint pdfLen, byte[] metaJson, nuint metaJsonLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_scrub_metadata_ex(
        byte[] pdf, nuint pdfLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_apply_edits_and_overlays(
        byte[] pdf, nuint pdfLen,
        byte[] planJson, nuint planJsonLen,
        byte[] overlaysPacked, nuint overlaysPackedLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_read_annotations(
        byte[] pdf, nuint pdfLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_redact_pdf(
        byte[] pdf, nuint pdfLen, byte[] reqJson, nuint reqJsonLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_remove_text_in_rect(
        byte[] pdf, nuint pdfLen, byte[] regionJson, nuint regionJsonLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_inspect_encryption(byte[] pdf, nuint pdfLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_encrypt_pdf(byte[] pdf, nuint pdfLen, byte[] optsJson, nuint optsJsonLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_decrypt_pdf(byte[] pdf, nuint pdfLen, byte[]? pwd, nuint pwdLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_prepare_incremental_sig(byte[] pdf, nuint pdfLen, byte[] reqJson, nuint reqJsonLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_finalize_incremental_sig(
        byte[] preparedPdf, nuint preparedLen,
        nuint contentsHexOffset, nuint contentsHexLen,
        byte[] cmsDer, nuint cmsDerLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_inspect_signatures(byte[] pdf, nuint pdfLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_save_atomic(byte[] pathUtf8, nuint pathLen, byte[] pdf, nuint pdfLen);

    private static byte[] UnwrapBuffer(FfiBuffer buf)
    {
        try
        {
            if (buf.ErrPtr != IntPtr.Zero)
            {
                int errLen = checked((int)buf.ErrLen);
                string errMsg = "Unknown minpdf-core error";
                if (errLen > 0)
                {
                    byte[] errBytes = new byte[errLen];
                    Marshal.Copy(buf.ErrPtr, errBytes, 0, errBytes.Length);
                    errMsg = Encoding.UTF8.GetString(errBytes);
                }
                throw new InvalidOperationException(errMsg);
            }
            if (buf.Ptr == IntPtr.Zero || buf.Len == 0)
            {
                return Array.Empty<byte>();
            }
            int len = checked((int)buf.Len);
            byte[] data = new byte[len];
            Marshal.Copy(buf.Ptr, data, 0, data.Length);
            return data;
        }
        finally
        {
            minpdf_free_buffer(buf);
        }
    }

    private static (byte[]? Bytes, nuint Len) EncodeOptionalPassword(string? password)
    {
        if (string.IsNullOrEmpty(password)) return (null, 0);
        var b = Encoding.UTF8.GetBytes(password);
        return (b, (nuint)b.Length);
    }

    public static byte[] PackBuffers(IReadOnlyList<byte[]> buffers)
    {
        using var ms = new MemoryStream();
        using var bw = new BinaryWriter(ms);
        bw.Write((uint)buffers.Count);
        foreach (var b in buffers)
        {
            bw.Write((uint)b.Length);
            bw.Write(b);
        }
        return ms.ToArray();
    }

    public static List<byte[]> UnpackBuffers(byte[] packed)
    {
        var list = new List<byte[]>();
        using var ms = new MemoryStream(packed);
        using var br = new BinaryReader(ms);
        uint count = br.ReadUInt32();
        for (uint i = 0; i < count; i++)
        {
            int len = checked((int)br.ReadUInt32());
            list.Add(br.ReadBytes(len));
        }
        return list;
    }

    public static string GetCoreVersion() =>
        Encoding.UTF8.GetString(UnwrapBuffer(minpdf_core_version()));

    public static byte[] MergePdfs(IReadOnlyList<byte[]> pdfBuffers)
    {
        var packed = PackBuffers(pdfBuffers);
        return UnwrapBuffer(minpdf_merge_pdfs(packed, (nuint)packed.Length));
    }

    public static byte[] ExtractPages(byte[] pdfBytes, IReadOnlyList<uint> pagesOneBased, string? password = null)
    {
        var json = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(pagesOneBased));
        var (pb, pl) = EncodeOptionalPassword(password);
        return UnwrapBuffer(minpdf_extract_pages_ex(pdfBytes, (nuint)pdfBytes.Length, json, (nuint)json.Length, pb, pl));
    }

    public static List<byte[]> SplitPdfBatch(byte[] pdfBytes, IReadOnlyList<IReadOnlyList<uint>> ranges, string? password = null)
    {
        var json = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(ranges));
        var (pb, pl) = EncodeOptionalPassword(password);
        var packed = UnwrapBuffer(minpdf_split_pdf_batch(pdfBytes, (nuint)pdfBytes.Length, json, (nuint)json.Length, pb, pl));
        return UnpackBuffers(packed);
    }

    public static byte[] CompressPdf(byte[] pdfBytes, string preset = "balanced", string? password = null)
    {
        var presetBytes = Encoding.UTF8.GetBytes(preset);
        var (pb, pl) = EncodeOptionalPassword(password);
        return UnwrapBuffer(minpdf_compress_pdf_ex(pdfBytes, (nuint)pdfBytes.Length, presetBytes, (nuint)presetBytes.Length, pb, pl));
    }

    public static PdfMetadataDto ReadMetadata(byte[] pdfBytes, string? password = null)
    {
        var (pb, pl) = EncodeOptionalPassword(password);
        var jsonBytes = UnwrapBuffer(minpdf_read_metadata_ex(pdfBytes, (nuint)pdfBytes.Length, pb, pl));
        return JsonSerializer.Deserialize<PdfMetadataDto>(jsonBytes) ?? new PdfMetadataDto();
    }

    public static byte[] UpdateMetadata(byte[] pdfBytes, PdfMetadataDto meta, string? password = null)
    {
        var jsonBytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(meta));
        var (pb, pl) = EncodeOptionalPassword(password);
        return UnwrapBuffer(minpdf_update_metadata_ex(pdfBytes, (nuint)pdfBytes.Length, jsonBytes, (nuint)jsonBytes.Length, pb, pl));
    }

    public static byte[] ScrubMetadata(byte[] pdfBytes, string? password = null)
    {
        var (pb, pl) = EncodeOptionalPassword(password);
        return UnwrapBuffer(minpdf_scrub_metadata_ex(pdfBytes, (nuint)pdfBytes.Length, pb, pl));
    }

    public static PdfEncryptionInfoDto InspectEncryption(byte[] pdfBytes)
    {
        var json = UnwrapBuffer(minpdf_inspect_encryption(pdfBytes, (nuint)pdfBytes.Length));
        return JsonSerializer.Deserialize<PdfEncryptionInfoDto>(json) ?? new PdfEncryptionInfoDto();
    }

    public static byte[] EncryptPdf(byte[] pdfBytes, PdfEncryptOptionsDto opts)
    {
        var json = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(opts));
        return UnwrapBuffer(minpdf_encrypt_pdf(pdfBytes, (nuint)pdfBytes.Length, json, (nuint)json.Length));
    }

    public static byte[] DecryptPdf(byte[] pdfBytes, string? password)
    {
        var (pb, pl) = EncodeOptionalPassword(password);
        return UnwrapBuffer(minpdf_decrypt_pdf(pdfBytes, (nuint)pdfBytes.Length, pb, pl));
    }

    public static byte[] RedactPdf(byte[] pdfBytes, PdfRedactionRequestDto req)
    {
        var json = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(req));
        return UnwrapBuffer(minpdf_redact_pdf(pdfBytes, (nuint)pdfBytes.Length, json, (nuint)json.Length));
    }

    public static byte[] RemoveTextInRect(byte[] pdfBytes, PdfRedactionRegionDto region, string? password = null)
    {
        var json = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(region));
        var (pb, pl) = EncodeOptionalPassword(password);
        return UnwrapBuffer(minpdf_remove_text_in_rect(pdfBytes, (nuint)pdfBytes.Length, json, (nuint)json.Length, pb, pl));
    }

    public static (byte[] PreparedPdf, PreparedIncrementalSigMetaDto Meta) PrepareIncrementalSignature(
        byte[] pdfBytes, PdfSignatureRequestDto req)
    {
        var json = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(req));
        var packed = UnwrapBuffer(minpdf_prepare_incremental_sig(pdfBytes, (nuint)pdfBytes.Length, json, (nuint)json.Length));
        var parts = UnpackBuffers(packed);
        var meta = JsonSerializer.Deserialize<PreparedIncrementalSigMetaDto>(parts[1])
            ?? throw new InvalidOperationException("Failed to deserialize signature preparation metadata.");
        return (parts[0], meta);
    }

    public static byte[] FinalizeIncrementalSignature(byte[] preparedPdf, int contentsHexOffset, int contentsHexLen, byte[] cmsDer)
    {
        return UnwrapBuffer(minpdf_finalize_incremental_sig(
            preparedPdf, (nuint)preparedPdf.Length,
            (nuint)contentsHexOffset, (nuint)contentsHexLen,
            cmsDer, (nuint)cmsDer.Length));
    }

    public static List<InspectedPdfSignatureDto> InspectSignatures(byte[] pdfBytes)
    {
        var json = UnwrapBuffer(minpdf_inspect_signatures(pdfBytes, (nuint)pdfBytes.Length));
        return JsonSerializer.Deserialize<List<InspectedPdfSignatureDto>>(json) ?? new List<InspectedPdfSignatureDto>();
    }

    // ==================== INTERACTIVE ISO 32000 /ANNOTS DTO MAPPING ====================

    private sealed class RustReplyDto
    {
        [JsonPropertyName("id")] public string Id { get; set; } = string.Empty;
        [JsonPropertyName("author")] public string Author { get; set; } = string.Empty;
        [JsonPropertyName("text")] public string Text { get; set; } = string.Empty;
        [JsonPropertyName("createdAt")] public string CreatedAt { get; set; } = string.Empty;
    }

    private sealed class RustInteractiveAnnotDto
    {
        [JsonPropertyName("id")] public string Id { get; set; } = string.Empty;
        [JsonPropertyName("pageNumber")] public uint PageNumber { get; set; }
        [JsonPropertyName("kind")] public string Kind { get; set; } = string.Empty;
        [JsonPropertyName("rect")] public double[]? Rect { get; set; }
        [JsonPropertyName("quadRects")] public List<double[]> QuadRects { get; set; } = new();
        [JsonPropertyName("points")] public List<double[]> Points { get; set; } = new();
        [JsonPropertyName("colorHex")] public string ColorHex { get; set; } = "#F59E0B";
        [JsonPropertyName("fillColorHex")] public string? FillColorHex { get; set; }
        [JsonPropertyName("opacity")] public double Opacity { get; set; } = 0.85;
        [JsonPropertyName("strokeWidth")] public double StrokeWidth { get; set; } = 2.2;
        [JsonPropertyName("text")] public string Text { get; set; } = string.Empty;
        [JsonPropertyName("author")] public string Author { get; set; } = string.Empty;
        [JsonPropertyName("subject")] public string Subject { get; set; } = string.Empty;
        [JsonPropertyName("createdAt")] public string CreatedAt { get; set; } = string.Empty;
        [JsonPropertyName("replies")] public List<RustReplyDto> Replies { get; set; } = new();
        [JsonPropertyName("nativeObjNum")] public uint? NativeObjNum { get; set; }
    }

    private static string KindToRust(AnnotationKind kind) => kind switch
    {
        AnnotationKind.Highlight => "highlight",
        AnnotationKind.Underline => "underline",
        AnnotationKind.Strikethrough => "strikeout",
        AnnotationKind.Squiggly => "squiggly",
        AnnotationKind.Ink => "ink",
        AnnotationKind.Rect => "rect",
        AnnotationKind.Ellipse => "ellipse",
        AnnotationKind.Line => "line",
        AnnotationKind.Arrow => "arrow",
        AnnotationKind.Note => "note",
        AnnotationKind.Stamp => "stamp",
        AnnotationKind.MeasureDistance => "measure_distance",
        AnnotationKind.MeasureArea => "measure_area",
        _ => "highlight"
    };

    private static AnnotationKind? KindFromRust(string kind) => kind.ToLowerInvariant() switch
    {
        "highlight" => AnnotationKind.Highlight,
        "underline" => AnnotationKind.Underline,
        "strikeout" => AnnotationKind.Strikethrough,
        "squiggly" => AnnotationKind.Squiggly,
        "ink" => AnnotationKind.Ink,
        "rect" => AnnotationKind.Rect,
        "ellipse" => AnnotationKind.Ellipse,
        "line" => AnnotationKind.Line,
        "arrow" => AnnotationKind.Arrow,
        "note" => AnnotationKind.Note,
        "stamp" => AnnotationKind.Stamp,
        "measure_distance" or "measure_perimeter" => AnnotationKind.MeasureDistance,
        "measure_area" => AnnotationKind.MeasureArea,
        _ => null
    };

    public static List<PdfAnnotationItem> ReadInteractiveAnnotations(
        byte[] pdfBytes, IReadOnlyList<PageDescriptorItem> visiblePages, string? password = null)
    {
        var (pb, pl) = EncodeOptionalPassword(password);
        var json = UnwrapBuffer(minpdf_read_annotations(pdfBytes, (nuint)pdfBytes.Length, pb, pl));
        var raw = JsonSerializer.Deserialize<List<RustInteractiveAnnotDto>>(json) ?? new();
        var list = new List<PdfAnnotationItem>(raw.Count);
        foreach (var r in raw)
        {
            var kind = KindFromRust(r.Kind);
            if (!kind.HasValue) continue;
            int pg = Math.Clamp((int)r.PageNumber, 1, Math.Max(1, visiblePages.Count));
            string uid = pg <= visiblePages.Count ? visiblePages[pg - 1].Uid : string.Empty;
            list.Add(new PdfAnnotationItem
            {
                Id = string.IsNullOrWhiteSpace(r.Id) ? Guid.NewGuid().ToString("N") : r.Id,
                PageUid = uid,
                PageNumber = pg,
                Kind = kind.Value,
                ColorHex = r.ColorHex,
                FillColorHex = r.FillColorHex,
                Opacity = r.Opacity,
                StrokeWidth = r.StrokeWidth,
                Rect = r.Rect is { Length: 4 } ? new NormalizedRect(r.Rect[0], r.Rect[1], r.Rect[2], r.Rect[3]) : null,
                QuadRects = r.QuadRects.Where(q => q.Length == 4).Select(q => new NormalizedRect(q[0], q[1], q[2], q[3])).ToList(),
                Points = r.Points.Where(p => p.Length >= 2).Select(p => new NormalizedPoint(p[0], p[1])).ToList(),
                Text = r.Text,
                Author = string.IsNullOrWhiteSpace(r.Author) ? "MinPDF User" : r.Author,
                Replies = r.Replies.Select(rp => new AnnotationReplyItem
                {
                    Id = rp.Id,
                    Author = rp.Author,
                    Text = rp.Text
                }).ToList(),
                NativeObjNum = r.NativeObjNum
            });
        }
        return list;
    }

    private sealed class RustPagePlanDto
    {
        [JsonPropertyName("sourcePage")] public int? SourcePage { get; set; }
        [JsonPropertyName("rotationDelta")] public int RotationDelta { get; set; }
        [JsonPropertyName("widthPt")] public double WidthPt { get; set; }
        [JsonPropertyName("heightPt")] public double HeightPt { get; set; }
        [JsonPropertyName("cropMargins")] public double[]? CropMargins { get; set; }
        [JsonPropertyName("overlayIndex")] public int? OverlayIndex { get; set; }
    }

    private sealed class RustDocumentPlanDto
    {
        [JsonPropertyName("pages")] public List<RustPagePlanDto> Pages { get; set; } = new();
        [JsonPropertyName("annotations")] public List<RustInteractiveAnnotDto> Annotations { get; set; } = new();
        [JsonPropertyName("deletedNativeAnnotIds")] public List<uint> DeletedNativeAnnotIds { get; set; } = new();
        [JsonPropertyName("password")] public string? Password { get; set; }
        [JsonPropertyName("preserveEncryption")] public bool PreserveEncryption { get; set; } = true;
    }

    /// <summary>
    /// Saves document edits cleanly via Rust `minpdf_core.dll`:
    /// - Interactive annotations are persisted as standard ISO 32000 `/Annots` (editable on reopen & in Adobe Acrobat!)
    /// - Unicode TextEdits + Watermarks + Headers/Footers/Bates are stamped as crisp Skia Form XObject overlays
    /// - Supports encrypted PDFs cleanly while preserving encryption & permissions.
    /// </summary>
    public static byte[] ApplyEditsAndOverlays(
        byte[] originalPdf,
        IReadOnlyList<PageDescriptorItem> visiblePages,
        IReadOnlyList<PdfAnnotationItem> annotations,
        IReadOnlyList<PdfTextEditItem> textEdits,
        IReadOnlyList<uint>? deletedNativeAnnotIds = null,
        WatermarkConfig? watermark = null,
        HeaderFooterConfig? headerFooter = null,
        string? password = null,
        bool preserveEncryption = true)
    {
        var overlayPdfs = new List<byte[]>();
        var plan = new RustDocumentPlanDto
        {
            DeletedNativeAnnotIds = deletedNativeAnnotIds?.ToList() ?? new List<uint>(),
            Password = password,
            PreserveEncryption = preserveEncryption
        };

        var uidToPageNum = new Dictionary<string, int>(StringComparer.Ordinal);
        for (int i = 0; i < visiblePages.Count; i++)
            uidToPageNum[visiblePages[i].Uid] = i + 1;

        // 1. Convert new or modified non-Redaction annotations to ISO 32000 interactive `/Annots` DTOs
        // (Untouched imported native `/Annots` stay bit-for-bit intact in the original PDF unless deleted/modified!)
        foreach (var ann in annotations)
        {
            if (ann.Kind == AnnotationKind.Redact) continue;
            if (ann.NativeObjNum.HasValue && !ann.IsModified) continue;
            int logicalPage = !string.IsNullOrEmpty(ann.PageUid) && uidToPageNum.TryGetValue(ann.PageUid, out var mapped)
                ? mapped
                : ann.PageNumber;
            if (logicalPage < 1 || logicalPage > visiblePages.Count) continue;

            plan.Annotations.Add(new RustInteractiveAnnotDto
            {
                Id = ann.Id,
                PageNumber = (uint)logicalPage,
                Kind = KindToRust(ann.Kind),
                Rect = ann.Rect != null ? new[] { ann.Rect.X, ann.Rect.Y, ann.Rect.Width, ann.Rect.Height } : null,
                QuadRects = ann.QuadRects.Select(q => new[] { q.X, q.Y, q.Width, q.Height }).ToList(),
                Points = ann.Points.Select(p => new[] { p.X, p.Y }).ToList(),
                ColorHex = ann.ColorHex,
                FillColorHex = ann.FillColorHex,
                Opacity = ann.Opacity,
                StrokeWidth = ann.StrokeWidth,
                Text = ann.Text,
                Author = ann.Author,
                Subject = ann.Kind.ToString(),
                CreatedAt = ann.CreatedAt.ToString("yyyy-MM-dd HH:mm"),
                Replies = ann.Replies.Select(r => new RustReplyDto
                {
                    Id = r.Id,
                    Author = r.Author,
                    Text = r.Text,
                    CreatedAt = r.CreatedAt.ToString("yyyy-MM-dd HH:mm")
                }).ToList(),
                NativeObjNum = ann.NativeObjNum
            });
        }

        // 2. Render Unicode TextEdits + Watermark + Header/Footer/Bates as crisp Skia vector Form XObjects
        bool hasGlobalWm = watermark?.Enabled == true && !string.IsNullOrWhiteSpace(watermark.Text);
        bool hasGlobalHf = headerFooter?.Enabled == true;

        for (int i = 0; i < visiblePages.Count; i++)
        {
            var page = visiblePages[i];
            int logicalPageNum = i + 1;

            var pageTexts = new List<PdfTextEditItem>();
            foreach (var tx in textEdits)
            {
                int txPage = !string.IsNullOrEmpty(tx.PageUid) && uidToPageNum.TryGetValue(tx.PageUid, out var mapped)
                    ? mapped
                    : tx.PageNumber;
                if (txPage == logicalPageNum) pageTexts.Add(tx);
            }

            int? overlayIdx = null;
            if (pageTexts.Count > 0 || hasGlobalWm || hasGlobalHf)
            {
                bool swapped = (((page.RotationDelta % 360) + 360) % 360) is 90 or 270;
                float vw = (float)(swapped ? page.HeightPt : page.WidthPt);
                float vh = (float)(swapped ? page.WidthPt : page.HeightPt);
                var ovBytes = SkiaPdfOverlayService.RenderVectorOverlayPdf(
                    vw, vh, Array.Empty<PdfAnnotationItem>(), pageTexts,
                    watermark, headerFooter, logicalPageNum, visiblePages.Count);
                if (ovBytes.Length > 0)
                {
                    overlayIdx = overlayPdfs.Count;
                    overlayPdfs.Add(ovBytes);
                }
            }

            plan.Pages.Add(new RustPagePlanDto
            {
                SourcePage = page.SourcePage,
                RotationDelta = page.RotationDelta,
                WidthPt = page.WidthPt,
                HeightPt = page.HeightPt,
                CropMargins = page.CropMargins,
                OverlayIndex = overlayIdx
            });
        }

        var planJson = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(plan));
        var packedOverlays = overlayPdfs.Count > 0 ? PackBuffers(overlayPdfs) : Array.Empty<byte>();
        return UnwrapBuffer(minpdf_apply_edits_and_overlays(
            originalPdf, (nuint)originalPdf.Length,
            planJson, (nuint)planJson.Length,
            packedOverlays, (nuint)packedOverlays.Length));
    }

    public static void SaveAtomic(string filePath, byte[] pdfBytes)
    {
        var pathBytes = Encoding.UTF8.GetBytes(filePath);
        _ = UnwrapBuffer(minpdf_save_atomic(pathBytes, (nuint)pathBytes.Length, pdfBytes, (nuint)pdfBytes.Length));
    }
}
