using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using MinPDF.Native.Models;

namespace MinPDF.Native.Services;

/// <summary>
/// Safe C-FFI P/Invoke bridge into our shared Rust `minpdf_core.dll` (lopdf + flate2 + image + rayon).
/// Every returned FfiBuffer is guaranteed freed via `minpdf_free_buffer` inside a `finally` block.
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
    private static extern FfiBuffer minpdf_extract_pages(byte[] pdf, nuint pdfLen, byte[] pagesJson, nuint pagesJsonLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_compress_pdf(byte[] pdf, nuint pdfLen, byte[] preset, nuint presetLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_read_metadata(byte[] pdf, nuint pdfLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_update_metadata(byte[] pdf, nuint pdfLen, byte[] metaJson, nuint metaJsonLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_scrub_metadata(byte[] pdf, nuint pdfLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_apply_edits_and_overlays(
        byte[] pdf, nuint pdfLen,
        byte[] planJson, nuint planJsonLen,
        byte[] overlaysPacked, nuint overlaysPackedLen);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern FfiBuffer minpdf_save_atomic(byte[] pathUtf8, nuint pathLen, byte[] pdf, nuint pdfLen);

    private static byte[] UnwrapBuffer(FfiBuffer buf)
    {
        try
        {
            if (buf.ErrPtr != IntPtr.Zero && buf.ErrLen > 0)
            {
                byte[] errBytes = new byte[(int)buf.ErrLen];
                Marshal.Copy(buf.ErrPtr, errBytes, 0, errBytes.Length);
                throw new InvalidOperationException(Encoding.UTF8.GetString(errBytes));
            }
            if (buf.Ptr == IntPtr.Zero || buf.Len == 0)
            {
                return Array.Empty<byte>();
            }
            byte[] data = new byte[(int)buf.Len];
            Marshal.Copy(buf.Ptr, data, 0, data.Length);
            return data;
        }
        finally
        {
            minpdf_free_buffer(buf);
        }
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

    public static string GetCoreVersion()
    {
        var bytes = UnwrapBuffer(minpdf_core_version());
        return Encoding.UTF8.GetString(bytes);
    }

    public static byte[] MergePdfs(IReadOnlyList<byte[]> pdfBuffers)
    {
        var packed = PackBuffers(pdfBuffers);
        return UnwrapBuffer(minpdf_merge_pdfs(packed, (nuint)packed.Length));
    }

    public static byte[] ExtractPages(byte[] pdfBytes, IReadOnlyList<uint> pagesOneBased)
    {
        var json = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(pagesOneBased));
        return UnwrapBuffer(minpdf_extract_pages(pdfBytes, (nuint)pdfBytes.Length, json, (nuint)json.Length));
    }

    public static byte[] CompressPdf(byte[] pdfBytes, string preset = "balanced")
    {
        var presetBytes = Encoding.UTF8.GetBytes(preset);
        return UnwrapBuffer(minpdf_compress_pdf(pdfBytes, (nuint)pdfBytes.Length, presetBytes, (nuint)presetBytes.Length));
    }

    public static PdfMetadataDto ReadMetadata(byte[] pdfBytes)
    {
        var jsonBytes = UnwrapBuffer(minpdf_read_metadata(pdfBytes, (nuint)pdfBytes.Length));
        return JsonSerializer.Deserialize<PdfMetadataDto>(jsonBytes) ?? new PdfMetadataDto();
    }

    public static byte[] UpdateMetadata(byte[] pdfBytes, PdfMetadataDto meta)
    {
        var jsonBytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(meta));
        return UnwrapBuffer(minpdf_update_metadata(pdfBytes, (nuint)pdfBytes.Length, jsonBytes, (nuint)jsonBytes.Length));
    }

    public static byte[] ScrubMetadata(byte[] pdfBytes)
    {
        return UnwrapBuffer(minpdf_scrub_metadata(pdfBytes, (nuint)pdfBytes.Length));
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
    }

    public static byte[] ApplyEditsAndOverlays(
        byte[] originalPdf,
        IReadOnlyList<PageDescriptorItem> visiblePages,
        IReadOnlyList<PdfAnnotationItem> annotations,
        IReadOnlyList<PdfTextEditItem> textEdits)
    {
        var overlayPdfs = new List<byte[]>();
        var plan = new RustDocumentPlanDto();

        for (int i = 0; i < visiblePages.Count; i++)
        {
            var page = visiblePages[i];
            int logicalPageNum = i + 1;

            var pageAnns = new List<PdfAnnotationItem>();
            foreach (var a in annotations)
                if (a.PageNumber == logicalPageNum) pageAnns.Add(a);

            var pageTexts = new List<PdfTextEditItem>();
            foreach (var tx in textEdits)
                if (tx.PageNumber == logicalPageNum) pageTexts.Add(tx);

            int? overlayIdx = null;
            if (pageAnns.Count > 0 || pageTexts.Count > 0)
            {
                bool swapped = (((page.RotationDelta % 360) + 360) % 360) is 90 or 270;
                float vw = (float)(swapped ? page.HeightPt : page.WidthPt);
                float vh = (float)(swapped ? page.WidthPt : page.HeightPt);
                var ovBytes = SkiaPdfOverlayService.RenderVectorOverlayPdf(vw, vh, pageAnns, pageTexts);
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
