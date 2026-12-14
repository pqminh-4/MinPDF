using System;
using System.Collections.Generic;
using System.Text.Json.Serialization;

namespace MinPDF.Native.Models;

public enum WorkspaceMode
{
    View,
    Annotate,
    Edit,
    Organize
}

public enum ActiveTool
{
    Select,
    Hand,
    Highlight,
    Underline,
    Strikethrough,
    Ink,
    Eraser,
    Rect,
    Ellipse,
    Arrow,
    Line,
    Note,
    Stamp,
    AddText,
    Crop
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
    Search
}

public enum AnnotationKind
{
    Highlight,
    Underline,
    Strikethrough,
    Ink,
    Rect,
    Ellipse,
    Arrow,
    Line,
    Note,
    Stamp
}

public record NormalizedRect(double X, double Y, double Width, double Height);

public record NormalizedPoint(double X, double Y);

public class PdfAnnotationItem
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public int PageNumber { get; set; } = 1; // 1-based visual page
    public AnnotationKind Kind { get; set; }
    public string ColorHex { get; set; } = "#F59E0B";
    public double Opacity { get; set; } = 0.45;
    public double StrokeWidth { get; set; } = 2.5;
    public bool Dashed { get; set; }
    public NormalizedRect? Rect { get; set; }
    public List<NormalizedRect> QuadRects { get; set; } = new();
    public List<NormalizedPoint> Points { get; set; } = new();
    public string Text { get; set; } = string.Empty;
    public string Author { get; set; } = "MinPDF User";
    public DateTime CreatedAt { get; set; } = DateTime.Now;
}

public class PdfTextEditItem
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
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
}

public class PageDescriptorItem
{
    public string Uid { get; set; } = Guid.NewGuid().ToString("N");
    public int? SourcePage { get; set; } // 1-based original PDF page, or null for blank page
    public int RotationDelta { get; set; } // 0, 90, 180, 270
    public double WidthPt { get; set; } = 595.28;
    public double HeightPt { get; set; } = 841.89;
    public bool Deleted { get; set; }
    public double[]? CropMargins { get; set; } // [left, top, right, bottom] 0..0.45
}

public class PdfBookmarkNode
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public string Title { get; set; } = string.Empty;
    public int PageNumber { get; set; } = 1;
    public int Depth { get; set; }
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

public class DocumentUndoSnapshot
{
    public List<PdfAnnotationItem> Annotations { get; set; } = new();
    public List<PdfTextEditItem> TextEdits { get; set; } = new();
    public List<PageDescriptorItem> Pages { get; set; } = new();
}
