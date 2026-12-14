using System;
using System.Collections.Generic;
using System.Text.Json.Serialization;

namespace MinPDF.Native.Models;

public enum WorkspaceMode
{
    View,
    Annotate,
    Edit,
    Organize,
    Security
}

public enum ActiveTool
{
    Select,
    Hand,
    Highlight,
    Underline,
    Strikethrough,
    Squiggly,
    Ink,
    Eraser,
    Rect,
    Ellipse,
    Arrow,
    Line,
    Note,
    Stamp,
    AddText,
    Crop,
    Redact,
    MeasureDistance,
    MeasureArea
}

public enum PaperTheme
{
    Original,
    Obsidian,
    Sepia,
    Slate
}

public enum ViewLayoutMode
{
    Continuous,
    Single,
    Spread
}

public enum LeftDockTab
{
    Thumbnails,
    Bookmarks,
    Annotations
}

public enum RightDockTab
{
    Properties,
    Search,
    Security
}

public enum SettingsTab
{
    General,
    System,
    Updates
}

public sealed class AppSettingsDto
{
    public bool IsDarkTheme { get; set; } = true;
    public bool IsVietnamese { get; set; } = true;
    public PaperTheme DefaultPaperTheme { get; set; } = PaperTheme.Original;
    public ViewLayoutMode DefaultViewLayout { get; set; } = ViewLayoutMode.Continuous;
    public double DefaultZoom { get; set; } = 0.92;
    public string DefaultAuthor { get; set; } = Environment.UserName;
    /// <summary>Strictly false by default to guarantee 100% Offline behavior until user opts in.</summary>
    public bool AutoCheckUpdates { get; set; } = false;
    public string? SkippedUpdateVersion { get; set; }
    public DateTime? LastUpdateCheckUtc { get; set; }
}

public sealed record UpdateDownloadProgress(long BytesReceived, long TotalBytes, double Percent);

public sealed class UpdateCheckResult
{
    public bool IsUpdateAvailable { get; init; }
    public string CurrentVersion { get; init; } = "2.1.0";
    public string LatestVersion { get; init; } = "2.1.0";
    public string ReleaseTitle { get; init; } = string.Empty;
    public string ReleaseNotes { get; init; } = string.Empty;
    public DateTimeOffset? PublishedAt { get; init; }
    public string ReleaseUrl { get; init; } = "https://github.com/pqminh-4/MinPDF/releases";
    public string? InstallerDownloadUrl { get; init; }
    public string? InstallerFileName { get; init; }
    public long InstallerSizeBytes { get; init; }
    public string? ChecksumsDownloadUrl { get; init; }
}

public enum AnnotationKind
{
    Highlight,
    Underline,
    Strikethrough,
    Squiggly,
    Ink,
    Rect,
    Ellipse,
    Arrow,
    Line,
    Note,
    Stamp,
    Redact,
    MeasureDistance,
    MeasureArea
}

public record NormalizedRect(double X, double Y, double Width, double Height);

public record NormalizedPoint(double X, double Y);

public class AnnotationReplyItem
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public string Author { get; set; } = "MinPDF User";
    public string Text { get; set; } = string.Empty;
    public DateTime CreatedAt { get; set; } = DateTime.Now;
}

public class PdfAnnotationItem
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    /// <summary>Stable link to PageDescriptorItem.Uid so page insert/delete/reorder NEVER shifts annotations onto wrong pages.</summary>
    public string PageUid { get; set; } = string.Empty;
    public int PageNumber { get; set; } = 1; // 1-based visual page (synced from PageUid)
    public AnnotationKind Kind { get; set; }
    public string ColorHex { get; set; } = "#F59E0B";
    public string? FillColorHex { get; set; }
    public double Opacity { get; set; } = 0.45;
    public double StrokeWidth { get; set; } = 2.5;
    public bool Dashed { get; set; }
    public NormalizedRect? Rect { get; set; }
    public List<NormalizedRect> QuadRects { get; set; } = new();
    public List<NormalizedPoint> Points { get; set; } = new();
    public string Text { get; set; } = string.Empty;
    public string Author { get; set; } = "MinPDF User";
    public DateTime CreatedAt { get; set; } = DateTime.Now;
    public List<AnnotationReplyItem> Replies { get; set; } = new();
    /// <summary>If imported from native PDF `/Annots`, holds its original object number for round-trip update/deletion.</summary>
    public uint? NativeObjNum { get; set; }
    /// <summary>True once a native imported annotation is moved, restyled, edited, or replied to.</summary>
    public bool IsModified { get; set; }

    public PdfAnnotationItem DeepClone() => new()
    {
        Id = Id,
        PageUid = PageUid,
        PageNumber = PageNumber,
        Kind = Kind,
        ColorHex = ColorHex,
        FillColorHex = FillColorHex,
        Opacity = Opacity,
        StrokeWidth = StrokeWidth,
        Dashed = Dashed,
        Rect = Rect,
        QuadRects = new List<NormalizedRect>(QuadRects),
        Points = new List<NormalizedPoint>(Points),
        Text = Text,
        Author = Author,
        CreatedAt = CreatedAt,
        Replies = Replies.ConvertAll(r => new AnnotationReplyItem { Id = r.Id, Author = r.Author, Text = r.Text, CreatedAt = r.CreatedAt }),
        NativeObjNum = NativeObjNum,
        IsModified = IsModified
    };
}

public class PdfTextEditItem
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public string PageUid { get; set; } = string.Empty;
    public int PageNumber { get; set; } = 1;
    public NormalizedRect Rect { get; set; } = new(0.15, 0.15, 0.35, 0.08);
    public string Text { get; set; } = "Văn bản mới";
    public string FontFamily { get; set; } = "Be Vietnam Pro";
    public double FontSize { get; set; } = 14;
    public bool Bold { get; set; }
    public bool Italic { get; set; }
    public bool Underline { get; set; }
    public string Align { get; set; } = "left"; // left | center | right
    public string ColorHex { get; set; } = "#111827";
    public string BackgroundHex { get; set; } = "transparent";
    public double Opacity { get; set; } = 1.0;

    public PdfTextEditItem DeepClone() => new()
    {
        Id = Id,
        PageUid = PageUid,
        PageNumber = PageNumber,
        Rect = Rect,
        Text = Text,
        FontFamily = FontFamily,
        FontSize = FontSize,
        Bold = Bold,
        Italic = Italic,
        Underline = Underline,
        Align = Align,
        ColorHex = ColorHex,
        BackgroundHex = BackgroundHex,
        Opacity = Opacity
    };
}

public class PageDescriptorItem
{
    public string Uid { get; set; } = Guid.NewGuid().ToString("N");
    public int? SourcePage { get; set; } // 1-based original PDF page, or null for blank page
    public int RotationDelta { get; set; } // 0, 90, 180, 270
    public double WidthPt { get; set; } = 595.28;
    public double HeightPt { get; set; } = 841.89;
    public bool Deleted { get; set; }
    public double[]? CropMargins { get; set; } // [left, top, right, bottom] 0..0.95
}

public class PdfBookmarkNode
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public string Title { get; set; } = string.Empty;
    public int PageNumber { get; set; } = 1;
    public int Depth { get; set; }
    public double IndentLeft => Math.Min(Depth, 5) * 14.0;
}

public class PdfSearchMatch
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public int PageNumber { get; set; }
    public string Snippet { get; set; } = string.Empty;
    public List<NormalizedRect> Rects { get; set; } = new();
}

public class RecentDocumentEntry
{
    public string FilePath { get; set; } = string.Empty;
    public string FileName { get; set; } = string.Empty;
    public int PageCount { get; set; }
    public long SizeBytes { get; set; }
    public DateTime OpenedAt { get; set; } = DateTime.Now;
}

public class PdfMetadataDto
{
    [JsonPropertyName("title")] public string Title { get; set; } = string.Empty;
    [JsonPropertyName("author")] public string Author { get; set; } = string.Empty;
    [JsonPropertyName("subject")] public string Subject { get; set; } = string.Empty;
    [JsonPropertyName("keywords")] public string Keywords { get; set; } = string.Empty;
    [JsonPropertyName("creator")] public string Creator { get; set; } = "MinPDF Native";
    [JsonPropertyName("producer")] public string Producer { get; set; } = "MinPDF Studio (Avalonia + Rust)";
}

public class PdfPermissionsDto
{
    [JsonPropertyName("print")] public bool Print { get; set; } = true;
    [JsonPropertyName("highResPrint")] public bool HighResPrint { get; set; } = true;
    [JsonPropertyName("modify")] public bool Modify { get; set; } = true;
    [JsonPropertyName("copy")] public bool Copy { get; set; } = true;
    [JsonPropertyName("annotate")] public bool Annotate { get; set; } = true;
    [JsonPropertyName("fillForms")] public bool FillForms { get; set; } = true;
    [JsonPropertyName("extractAccessibility")] public bool ExtractAccessibility { get; set; } = true;
    [JsonPropertyName("assemble")] public bool Assemble { get; set; } = true;
}

public class PdfEncryptOptionsDto
{
    [JsonPropertyName("userPassword")] public string UserPassword { get; set; } = string.Empty;
    [JsonPropertyName("ownerPassword")] public string OwnerPassword { get; set; } = string.Empty;
    [JsonPropertyName("permissions")] public PdfPermissionsDto Permissions { get; set; } = new();
    [JsonPropertyName("currentPassword")] public string? CurrentPassword { get; set; }
}

public class PdfEncryptionInfoDto
{
    [JsonPropertyName("isEncrypted")] public bool IsEncrypted { get; set; }
    [JsonPropertyName("version")] public long Version { get; set; }
    [JsonPropertyName("revision")] public long Revision { get; set; }
    [JsonPropertyName("keyBits")] public long KeyBits { get; set; }
    [JsonPropertyName("permissions")] public PdfPermissionsDto Permissions { get; set; } = new();
}

public class PdfRedactionRegionDto
{
    [JsonPropertyName("pageNumber")] public uint PageNumber { get; set; }
    [JsonPropertyName("x")] public double X { get; set; }
    [JsonPropertyName("y")] public double Y { get; set; }
    [JsonPropertyName("width")] public double Width { get; set; }
    [JsonPropertyName("height")] public double Height { get; set; }
    [JsonPropertyName("isNormalized")] public bool IsNormalized { get; set; } = true;
    [JsonPropertyName("fillColorHex")] public string? FillColorHex { get; set; } = "#000000";
    [JsonPropertyName("overlayText")] public string? OverlayText { get; set; } = "[REDACTED]";
}

public class PdfRedactionRequestDto
{
    [JsonPropertyName("regions")] public List<PdfRedactionRegionDto> Regions { get; set; } = new();
    [JsonPropertyName("scrubMetadata")] public bool ScrubMetadata { get; set; } = true;
    [JsonPropertyName("drawRedactionBoxes")] public bool DrawRedactionBoxes { get; set; } = true;
    [JsonPropertyName("password")] public string? Password { get; set; }
}

public class PdfSignatureRequestDto
{
    [JsonPropertyName("signerName")] public string SignerName { get; set; } = string.Empty;
    [JsonPropertyName("reason")] public string Reason { get; set; } = string.Empty;
    [JsonPropertyName("location")] public string Location { get; set; } = string.Empty;
    [JsonPropertyName("contactInfo")] public string ContactInfo { get; set; } = string.Empty;
    [JsonPropertyName("pageNumber")] public uint PageNumber { get; set; } = 1;
    [JsonPropertyName("visibleRect")] public double[]? VisibleRect { get; set; }
    [JsonPropertyName("signingTimePdf")] public string? SigningTimePdf { get; set; }
    [JsonPropertyName("subFilter")] public string? SubFilter { get; set; }
}

public class PreparedIncrementalSigMetaDto
{
    [JsonPropertyName("fieldName")] public string FieldName { get; set; } = string.Empty;
    [JsonPropertyName("byteRange")] public int[] ByteRange { get; set; } = Array.Empty<int>();
    [JsonPropertyName("contentsHexOffset")] public int ContentsHexOffset { get; set; }
    [JsonPropertyName("contentsHexLen")] public int ContentsHexLen { get; set; }
    [JsonPropertyName("sha256Hex")] public string Sha256Hex { get; set; } = string.Empty;
}

public class InspectedPdfSignatureDto
{
    [JsonPropertyName("fieldName")] public string FieldName { get; set; } = string.Empty;
    [JsonPropertyName("signerName")] public string SignerName { get; set; } = string.Empty;
    [JsonPropertyName("reason")] public string Reason { get; set; } = string.Empty;
    [JsonPropertyName("location")] public string Location { get; set; } = string.Empty;
    [JsonPropertyName("contactInfo")] public string ContactInfo { get; set; } = string.Empty;
    [JsonPropertyName("signingTime")] public string SigningTime { get; set; } = string.Empty;
    [JsonPropertyName("subFilter")] public string SubFilter { get; set; } = string.Empty;
    [JsonPropertyName("byteRange")] public int[] ByteRange { get; set; } = Array.Empty<int>();
    [JsonPropertyName("byteRangeValid")] public bool ByteRangeValid { get; set; }
    [JsonPropertyName("coversWholeDocument")] public bool CoversWholeDocument { get; set; }
    [JsonPropertyName("cmsDerHex")] public string CmsDerHex { get; set; } = string.Empty;
    [JsonPropertyName("sha256Hex")] public string Sha256Hex { get; set; } = string.Empty;
    [JsonPropertyName("sha384Hex")] public string Sha384Hex { get; set; } = string.Empty;
    [JsonPropertyName("sha512Hex")] public string Sha512Hex { get; set; } = string.Empty;
}

public class VerifiedPdfSignatureInfo
{
    public string FieldName { get; init; } = string.Empty;
    public string SignerName { get; init; } = string.Empty;
    public string IssuerName { get; init; } = string.Empty;
    public string Reason { get; init; } = string.Empty;
    public string Location { get; init; } = string.Empty;
    public string SigningTime { get; init; } = string.Empty;
    public string Algorithm { get; init; } = string.Empty;
    public bool DocumentIntact { get; init; }
    public bool CoversWholeDocument { get; init; }
    public bool CertificateDateValid { get; init; }
    public bool IsSelfSigned { get; init; }
    public bool ChainTrusted { get; init; }
    public DateTime? NotBefore { get; init; }
    public DateTime? NotAfter { get; init; }
    public string SummaryBadge { get; init; } = string.Empty;
    public string DetailNote { get; init; } = string.Empty;
}

public class WatermarkConfig
{
    public bool Enabled { get; set; }
    public string Text { get; set; } = "BẢN NHÁP / CONFIDENTIAL";
    public string ColorHex { get; set; } = "#64748B";
    public double Opacity { get; set; } = 0.22;
    public double FontSize { get; set; } = 44;
    public double AngleDeg { get; set; } = -35;
}

public class HeaderFooterConfig
{
    public bool Enabled { get; set; }
    public string HeaderLeft { get; set; } = string.Empty;
    public string HeaderCenter { get; set; } = string.Empty;
    public string HeaderRight { get; set; } = string.Empty;
    public string FooterLeft { get; set; } = string.Empty;
    public string FooterCenter { get; set; } = "Trang {page} / {total}";
    public string FooterRight { get; set; } = "{bates}";
    public string BatesPrefix { get; set; } = "DOC-";
    public int BatesStart { get; set; } = 1;
    public int BatesDigits { get; set; } = 4;
    public double FontSize { get; set; } = 9.5;
    public string ColorHex { get; set; } = "#475569";
}

public sealed class PendingEncryptedPdfRequest
{
    public string Name { get; init; } = string.Empty;
    public string? FilePath { get; init; }
    public byte[] Bytes { get; init; } = Array.Empty<byte>();
}

public record CommandPaletteItem(string Id, string Label, string Shortcut, string Keywords);

public class DocumentUndoSnapshot
{
    public List<PdfAnnotationItem> Annotations { get; set; } = new();
    public List<PdfTextEditItem> TextEdits { get; set; } = new();
    public List<PageDescriptorItem> Pages { get; set; } = new();
    public List<uint> DeletedNativeAnnotIds { get; set; } = new();
}
