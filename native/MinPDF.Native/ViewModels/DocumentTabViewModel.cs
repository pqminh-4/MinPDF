using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using MinPDF.Native.Models;
using MinPDF.Native.Services;

namespace MinPDF.Native.ViewModels;

public partial class PageThumbnailViewModel : ObservableObject, IDisposable
{
    public string PageUid { get; init; } = string.Empty;
    public int? SourcePage { get; init; }
    public double WidthPt { get; init; } = 595.28;
    public double HeightPt { get; init; } = 841.89;
    [ObservableProperty] private int _logicalPageNumber;
    [ObservableProperty] private int _rotationDelta;
    [ObservableProperty] private bool _isCurrent;
    [ObservableProperty] private WriteableBitmap? _thumbnail;

    public void SetThumbnailAndDisposeOld(WriteableBitmap? bmp)
    {
        var old = Thumbnail;
        Thumbnail = bmp;
        if (old != null && !ReferenceEquals(old, bmp))
        {
            old.Dispose();
        }
    }

    public void Dispose()
    {
        var old = Thumbnail;
        Thumbnail = null;
        old?.Dispose();
    }
}

public partial class DocumentTabViewModel : ObservableObject, IDisposable
{
    public string Id { get; } = Guid.NewGuid().ToString("N");

    [ObservableProperty] private string _name = "Document.pdf";
    [ObservableProperty] private string? _filePath;
    [ObservableProperty] private bool _isDirty;
    [ObservableProperty] private bool _isActive;
    [ObservableProperty] private int _currentPage = 1;
    [ObservableProperty] private double _zoom = 0.92;
    [ObservableProperty] private int _viewRotationDelta;
    [ObservableProperty] private int _overlayRevision;
    [ObservableProperty] private string _selectedItemId = string.Empty;
    [ObservableProperty] private bool _isEncrypted;

    public string? Password { get; set; }
    public PdfEncryptionInfoDto EncryptionInfo { get; private set; } = new();
    public PdfiumNative.PdfiumDocumentHandle PdfHandle { get; private set; }
    public byte[] RawBytes => PdfHandle.RawBytes;
    public List<PageDescriptorItem> Pages { get; private set; } = new();
    public ObservableCollection<PageThumbnailViewModel> Thumbnails { get; } = new();
    public ObservableCollection<PdfBookmarkNode> Bookmarks { get; } = new();
    public ObservableCollection<PdfAnnotationItem> Annotations { get; } = new();
    public ObservableCollection<PdfTextEditItem> TextEdits { get; } = new();
    public ObservableCollection<PdfSearchMatch> SearchMatches { get; } = new();
    public ObservableCollection<VerifiedPdfSignatureInfo> Signatures { get; } = new();
    public HashSet<uint> DeletedNativeAnnotIds { get; } = new();

    public WatermarkConfig Watermark { get; set; } = new();
    public HeaderFooterConfig HeaderFooter { get; set; } = new();

    private readonly Stack<string> _undoStack = new();
    private readonly Stack<string> _redoStack = new();
    private CancellationTokenSource? _thumbCts;
    private bool _disposed;

    public bool CanUndo => _undoStack.Count > 0;
    public bool CanRedo => _redoStack.Count > 0;
    public int VisiblePageCount => Math.Max(1, Pages.Count(p => !p.Deleted));
    public string SizeFormatted => FormatSize(RawBytes.LongLength);
    public string ZoomLabel => $"{Math.Round(Zoom * 100)}%";
    public int PendingRedactionCount => Annotations.Count(a => a.Kind == AnnotationKind.Redact);

    partial void OnZoomChanged(double value) => OnPropertyChanged(nameof(ZoomLabel));

    public DocumentTabViewModel(string name, string? filePath, PdfiumNative.PdfiumDocumentHandle handle, string? password = null)
    {
        _name = name;
        _filePath = filePath;
        Password = password ?? handle.PasswordUsed;
        PdfHandle = handle;

        InitializeFromHandle(handle);
    }

    private void InitializeFromHandle(PdfiumNative.PdfiumDocumentHandle handle)
    {
        Pages.Clear();
        for (int i = 0; i < handle.PageCount; i++)
        {
            var (w, h) = handle.GetPageSizePt(i);
            Pages.Add(new PageDescriptorItem
            {
                SourcePage = i + 1,
                WidthPt = w,
                HeightPt = h
            });
        }

        Bookmarks.Clear();
        foreach (var bm in handle.ReadBookmarks())
            Bookmarks.Add(bm);

        // Inspect encryption status & load interactive ISO 32000 `/Annots` cleanly via Rust core
        try
        {
            EncryptionInfo = RustPdfBridge.InspectEncryption(handle.RawBytes);
            IsEncrypted = EncryptionInfo.IsEncrypted;
        }
        catch
        {
            EncryptionInfo = new PdfEncryptionInfoDto();
            IsEncrypted = !string.IsNullOrEmpty(Password);
        }

        Annotations.Clear();
        DeletedNativeAnnotIds.Clear();
        try
        {
            var imported = RustPdfBridge.ReadInteractiveAnnotations(handle.RawBytes, GetVisiblePages(), Password);
            foreach (var ann in imported)
                Annotations.Add(ann);
        }
        catch { }

        RefreshSignaturesSync();
        RebuildThumbnails();
    }

    public void RefreshSignaturesSync()
    {
        Signatures.Clear();
        try
        {
            foreach (var sig in DigitalSignatureService.VerifyPdfSignatures(RawBytes))
                Signatures.Add(sig);
        }
        catch { }
    }

    public List<PageDescriptorItem> GetVisiblePages() => Pages.Where(p => !p.Deleted).ToList();

    /// <summary>
    /// Keeps every annotation and text edit's 1-based `PageNumber` synchronized with its stable `PageUid`,
    /// removing items whose owning page was deleted so page edits NEVER shift annotations onto wrong pages!
    /// </summary>
    public void SyncPageNumbersFromUids()
    {
        var vis = GetVisiblePages();
        var uidToNum = new Dictionary<string, int>(StringComparer.Ordinal);
        for (int i = 0; i < vis.Count; i++)
            uidToNum[vis[i].Uid] = i + 1;

        for (int i = Annotations.Count - 1; i >= 0; i--)
        {
            var ann = Annotations[i];
            if (!string.IsNullOrEmpty(ann.PageUid))
            {
                if (uidToNum.TryGetValue(ann.PageUid, out int num))
                    ann.PageNumber = num;
                else
                {
                    if (ann.NativeObjNum.HasValue) DeletedNativeAnnotIds.Add(ann.NativeObjNum.Value);
                    Annotations.RemoveAt(i);
                }
            }
            else if (ann.PageNumber >= 1 && ann.PageNumber <= vis.Count)
            {
                ann.PageUid = vis[ann.PageNumber - 1].Uid;
            }
        }

        for (int i = TextEdits.Count - 1; i >= 0; i--)
        {
            var txt = TextEdits[i];
            if (!string.IsNullOrEmpty(txt.PageUid))
            {
                if (uidToNum.TryGetValue(txt.PageUid, out int num))
                    txt.PageNumber = num;
                else
                    TextEdits.RemoveAt(i);
            }
            else if (txt.PageNumber >= 1 && txt.PageNumber <= vis.Count)
            {
                txt.PageUid = vis[txt.PageNumber - 1].Uid;
            }
        }
        OnPropertyChanged(nameof(PendingRedactionCount));
    }

    private void DisposeThumbnails()
    {
        _thumbCts?.Cancel();
        _thumbCts?.Dispose();
        _thumbCts = null;
        foreach (var t in Thumbnails)
            t.Dispose();
        Thumbnails.Clear();
    }

    public void RebuildThumbnails()
    {
        if (_disposed) return;
        DisposeThumbnails();
        var visible = GetVisiblePages();
        for (int i = 0; i < visible.Count; i++)
        {
            var p = visible[i];
            Thumbnails.Add(new PageThumbnailViewModel
            {
                PageUid = p.Uid,
                SourcePage = p.SourcePage,
                WidthPt = p.WidthPt,
                HeightPt = p.HeightPt,
                LogicalPageNumber = i + 1,
                RotationDelta = p.RotationDelta,
                IsCurrent = (i + 1) == CurrentPage
            });
        }
        OnPropertyChanged(nameof(VisiblePageCount));

        _thumbCts = new CancellationTokenSource();
        _ = RenderThumbnailsAsync(_thumbCts.Token);
    }

    public void UpdateCurrentPageHighlight(int pageNum)
    {
        CurrentPage = Math.Clamp(pageNum, 1, VisiblePageCount);
        foreach (var t in Thumbnails)
            t.IsCurrent = t.LogicalPageNumber == CurrentPage;
    }

    private async Task RenderThumbnailsAsync(CancellationToken ct)
    {
        var items = Thumbnails.ToList();
        var handle = PdfHandle;
        await Task.Run(() =>
        {
            foreach (var item in items)
            {
                if (ct.IsCancellationRequested || _disposed) return;
                if (item.SourcePage is null) continue;

                // Preserve true aspect ratio (handles landscape & rotated pages without distortion!)
                bool swapped = (((item.RotationDelta % 360) + 360) % 360) is 90 or 270;
                double wPt = Math.Max(10, swapped ? item.HeightPt : item.WidthPt);
                double hPt = Math.Max(10, swapped ? item.WidthPt : item.HeightPt);
                int thumbW = 152;
                int thumbH = Math.Clamp((int)Math.Round(thumbW * (hPt / wPt)), 64, 240);

                var bmp = handle.RenderPage(item.SourcePage.Value - 1, thumbW, thumbH, item.RotationDelta, PaperTheme.Original);
                if (bmp == null) continue;
                if (ct.IsCancellationRequested || _disposed)
                {
                    bmp.Dispose();
                    return;
                }
                Dispatcher.UIThread.Post(() =>
                {
                    if (ct.IsCancellationRequested || _disposed)
                        bmp.Dispose();
                    else
                        item.SetThumbnailAndDisposeOld(bmp);
                });
            }
        }, ct);
    }

    public void PushUndoCheckpoint()
    {
        _undoStack.Push(SerializeCurrentState());
        if (_undoStack.Count > 40)
        {
            var arr = _undoStack.ToArray();
            _undoStack.Clear();
            for (int i = Math.Min(arr.Length - 1, 39); i >= 0; i--) _undoStack.Push(arr[i]);
        }
        _redoStack.Clear();
        OnPropertyChanged(nameof(CanUndo));
        OnPropertyChanged(nameof(CanRedo));
    }

    public bool Undo()
    {
        if (_undoStack.Count == 0) return false;
        _redoStack.Push(SerializeCurrentState());
        RestoreState(_undoStack.Pop());
        OnPropertyChanged(nameof(CanUndo));
        OnPropertyChanged(nameof(CanRedo));
        return true;
    }

    public bool Redo()
    {
        if (_redoStack.Count == 0) return false;
        _undoStack.Push(SerializeCurrentState());
        RestoreState(_redoStack.Pop());
        OnPropertyChanged(nameof(CanUndo));
        OnPropertyChanged(nameof(CanRedo));
        return true;
    }

    private string SerializeCurrentState() =>
        JsonSerializer.Serialize(new DocumentUndoSnapshot
        {
            Annotations = Annotations.ToList(),
            TextEdits = TextEdits.ToList(),
            Pages = Pages.ToList(),
            DeletedNativeAnnotIds = DeletedNativeAnnotIds.ToList()
        });

    private void RestoreState(string json)
    {
        var snap = JsonSerializer.Deserialize<DocumentUndoSnapshot>(json);
        if (snap is null) return;
        Annotations.Clear();
        foreach (var a in snap.Annotations) Annotations.Add(a);
        TextEdits.Clear();
        foreach (var t in snap.TextEdits) TextEdits.Add(t);
        Pages = snap.Pages;
        DeletedNativeAnnotIds.Clear();
        foreach (var id in snap.DeletedNativeAnnotIds) DeletedNativeAnnotIds.Add(id);
        SyncPageNumbersFromUids();
        IsDirty = true;
        OverlayRevision++;
        OnPropertyChanged(nameof(PendingRedactionCount));
        RebuildThumbnails();
    }

    public string ResolvePageUid(int logicalPageNumber)
    {
        var vis = GetVisiblePages();
        if (logicalPageNumber >= 1 && logicalPageNumber <= vis.Count)
            return vis[logicalPageNumber - 1].Uid;
        return vis.Count > 0 ? vis[0].Uid : string.Empty;
    }

    public void AddAnnotation(PdfAnnotationItem item)
    {
        if (string.IsNullOrEmpty(item.PageUid))
            item.PageUid = ResolvePageUid(item.PageNumber);
        PushUndoCheckpoint();
        Annotations.Add(item);
        IsDirty = true;
        OverlayRevision++;
        OnPropertyChanged(nameof(PendingRedactionCount));
    }

    public void RemoveAnnotation(string id)
    {
        var target = Annotations.FirstOrDefault(a => a.Id == id);
        if (target == null) return;
        PushUndoCheckpoint();
        if (target.NativeObjNum.HasValue)
            DeletedNativeAnnotIds.Add(target.NativeObjNum.Value);
        Annotations.Remove(target);
        if (SelectedItemId == id) SelectedItemId = string.Empty;
        IsDirty = true;
        OverlayRevision++;
        OnPropertyChanged(nameof(PendingRedactionCount));
    }

    public void AddTextEdit(PdfTextEditItem item)
    {
        if (string.IsNullOrEmpty(item.PageUid))
            item.PageUid = ResolvePageUid(item.PageNumber);
        PushUndoCheckpoint();
        TextEdits.Add(item);
        SelectedItemId = item.Id;
        IsDirty = true;
        OverlayRevision++;
    }

    public void RemoveTextEdit(string id)
    {
        var target = TextEdits.FirstOrDefault(t => t.Id == id);
        if (target == null) return;
        PushUndoCheckpoint();
        TextEdits.Remove(target);
        if (SelectedItemId == id) SelectedItemId = string.Empty;
        IsDirty = true;
        OverlayRevision++;
    }

    /// <summary>
    /// Serializes all pending interactive `/Annots`, Unicode text edits, page changes, watermarks,
    /// and headers/footers cleanly into PDF bytes so Compress / Metadata / Redact / Sign / Save NEVER lose edits!
    /// </summary>
    public byte[] SerializeCurrentBytes()
    {
        SyncPageNumbersFromUids();
        bool hasStructuralOrEditChanges =
            IsDirty ||
            TextEdits.Count > 0 ||
            DeletedNativeAnnotIds.Count > 0 ||
            Watermark.Enabled ||
            HeaderFooter.Enabled ||
            Annotations.Any(a => a.Kind != AnnotationKind.Redact && (!a.NativeObjNum.HasValue || a.IsModified)) ||
            Pages.Any(p => p.Deleted || p.SourcePage == null || p.RotationDelta != 0 || p.CropMargins != null);

        if (!hasStructuralOrEditChanges)
            return RawBytes;

        // Only pass annotations that were created or modified (plus keep existing native annots cleanly)
        var visible = GetVisiblePages();
        var nonRedactAnns = Annotations.Where(a => a.Kind != AnnotationKind.Redact).ToList();
        return RustPdfBridge.ApplyEditsAndOverlays(
            RawBytes,
            visible,
            nonRedactAnns,
            TextEdits.ToList(),
            DeletedNativeAnnotIds.ToList(),
            Watermark,
            HeaderFooter,
            Password,
            preserveEncryption: true);
    }

    public void ReloadFromSerializedBytes(byte[] newBytes, bool markClean, string? passwordOverride = null)
    {
        string? effectivePwd = passwordOverride ?? Password;
        var (nextHandle, _, err) = PdfiumNative.PdfiumDocumentHandle.Load(newBytes, effectivePwd);
        if (nextHandle == null && !string.IsNullOrEmpty(effectivePwd))
        {
            // Document may have just been decrypted — retry without password
            (nextHandle, _, err) = PdfiumNative.PdfiumDocumentHandle.Load(newBytes, null);
            if (nextHandle != null) effectivePwd = null;
        }
        if (nextHandle == null) throw new InvalidOperationException(err ?? "Failed to reload PDF");

        Password = effectivePwd;
        var old = PdfHandle;
        PdfHandle = nextHandle;
        old.Dispose();

        // Clear undo/redo stacks to prevent post-save Ctrl+Z corruption & duplication!
        _undoStack.Clear();
        _redoStack.Clear();
        OnPropertyChanged(nameof(CanUndo));
        OnPropertyChanged(nameof(CanRedo));

        TextEdits.Clear();
        SearchMatches.Clear();
        SelectedItemId = string.Empty;
        ViewRotationDelta = 0;
        Watermark.Enabled = false;
        HeaderFooter.Enabled = false;

        InitializeFromHandle(nextHandle);
        CurrentPage = Math.Clamp(CurrentPage, 1, VisiblePageCount);
        IsDirty = !markClean;
        OverlayRevision++;
        OnPropertyChanged(nameof(SizeFormatted));
        OnPropertyChanged(nameof(PendingRedactionCount));
    }

    public static string FormatSize(long bytes)
    {
        if (bytes < 1024) return $"{bytes} B";
        if (bytes < 1024 * 1024) return $"{bytes / 1024.0:0.0} KB";
        return $"{bytes / (1024.0 * 1024.0):0.00} MB";
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        DisposeThumbnails();
        PdfHandle.Dispose();
    }
}
