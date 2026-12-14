using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using MinPDF.Native.Models;
using MinPDF.Native.Services;

namespace MinPDF.Native.ViewModels;

public partial class PageThumbnailViewModel : ObservableObject
{
    public string PageUid { get; init; } = string.Empty;
    public int? SourcePage { get; init; }
    [ObservableProperty] private int _logicalPageNumber;
    [ObservableProperty] private int _rotationDelta;
    [ObservableProperty] private bool _isCurrent;
    [ObservableProperty] private WriteableBitmap? _thumbnail;
}

public partial class DocumentTabViewModel : ObservableObject, IDisposable
{
    public string Id { get; } = Guid.NewGuid().ToString("N");

    [ObservableProperty] private string _name = "Document.pdf";
    [ObservableProperty] private string? _filePath;
    [ObservableProperty] private bool _isDirty;
    [ObservableProperty] private int _currentPage = 1;
    [ObservableProperty] private double _zoom = 0.92;
    [ObservableProperty] private int _viewRotationDelta;
    [ObservableProperty] private int _overlayRevision;
    [ObservableProperty] private string _selectedItemId = string.Empty;

    public PdfiumNative.PdfiumDocumentHandle PdfHandle { get; private set; }
    public byte[] RawBytes => PdfHandle.RawBytes;
    public List<PageDescriptorItem> Pages { get; private set; } = new();
    public ObservableCollection<PageThumbnailViewModel> Thumbnails { get; } = new();
    public ObservableCollection<PdfBookmarkNode> Bookmarks { get; } = new();
    public ObservableCollection<PdfAnnotationItem> Annotations { get; } = new();
    public ObservableCollection<PdfTextEditItem> TextEdits { get; } = new();
    public ObservableCollection<PdfSearchMatch> SearchMatches { get; } = new();

    private readonly Stack<string> _undoStack = new();
    private readonly Stack<string> _redoStack = new();

    public bool CanUndo => _undoStack.Count > 0;
    public bool CanRedo => _redoStack.Count > 0;
    public int VisiblePageCount => Math.Max(1, Pages.Count(p => !p.Deleted));
    public string SizeFormatted => FormatSize(RawBytes.LongLength);
    public string ZoomLabel => $"{Math.Round(Zoom * 100)}%";

    partial void OnZoomChanged(double value) => OnPropertyChanged(nameof(ZoomLabel));

    public DocumentTabViewModel(string name, string? filePath, PdfiumNative.PdfiumDocumentHandle handle)
    {
        _name = name;
        _filePath = filePath;
        PdfHandle = handle;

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

        foreach (var bm in handle.ReadBookmarks())
            Bookmarks.Add(bm);

        RebuildThumbnails();
    }

    public List<PageDescriptorItem> GetVisiblePages() => Pages.Where(p => !p.Deleted).ToList();

    public void RebuildThumbnails()
    {
        var visible = GetVisiblePages();
        Thumbnails.Clear();
        for (int i = 0; i < visible.Count; i++)
        {
            var p = visible[i];
            Thumbnails.Add(new PageThumbnailViewModel
            {
                PageUid = p.Uid,
                SourcePage = p.SourcePage,
                LogicalPageNumber = i + 1,
                RotationDelta = p.RotationDelta,
                IsCurrent = (i + 1) == CurrentPage
            });
        }
        OnPropertyChanged(nameof(VisiblePageCount));
        _ = RenderThumbnailsAsync();
    }

    public void UpdateCurrentPageHighlight(int pageNum)
    {
        CurrentPage = Math.Clamp(pageNum, 1, VisiblePageCount);
        foreach (var t in Thumbnails)
            t.IsCurrent = t.LogicalPageNumber == CurrentPage;
    }

    private async Task RenderThumbnailsAsync()
    {
        var items = Thumbnails.ToList();
        await Task.Run(() =>
        {
            foreach (var item in items)
            {
                if (item.SourcePage is null) continue;
                var bmp = PdfHandle.RenderPage(item.SourcePage.Value - 1, 148, 206, item.RotationDelta, PaperTheme.Original);
                if (bmp != null)
                {
                    Dispatcher.UIThread.Post(() => item.Thumbnail = bmp);
                }
            }
        });
    }

    public void PushUndoCheckpoint()
    {
        var snap = new DocumentUndoSnapshot
        {
            Annotations = Annotations.ToList(),
            TextEdits = TextEdits.ToList(),
            Pages = Pages.ToList()
        };
        _undoStack.Push(JsonSerializer.Serialize(snap));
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
            Pages = Pages.ToList()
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
        IsDirty = true;
        OverlayRevision++;
        RebuildThumbnails();
    }

    public void AddAnnotation(PdfAnnotationItem item)
    {
        PushUndoCheckpoint();
        Annotations.Add(item);
        IsDirty = true;
        OverlayRevision++;
    }

    public void RemoveAnnotation(string id)
    {
        var target = Annotations.FirstOrDefault(a => a.Id == id);
        if (target == null) return;
        PushUndoCheckpoint();
        Annotations.Remove(target);
        if (SelectedItemId == id) SelectedItemId = string.Empty;
        IsDirty = true;
        OverlayRevision++;
    }

    public void AddTextEdit(PdfTextEditItem item)
    {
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

    public void ReloadFromSerializedBytes(byte[] newBytes, bool markClean)
    {
        var (nextHandle, _, err) = PdfiumNative.PdfiumDocumentHandle.Load(newBytes);
        if (nextHandle == null) throw new InvalidOperationException(err ?? "Failed to reload PDF");

        var old = PdfHandle;
        PdfHandle = nextHandle;
        old.Dispose();

        Annotations.Clear();
        TextEdits.Clear();
        Pages.Clear();
        for (int i = 0; i < nextHandle.PageCount; i++)
        {
            var (w, h) = nextHandle.GetPageSizePt(i);
            Pages.Add(new PageDescriptorItem { SourcePage = i + 1, WidthPt = w, HeightPt = h });
        }
        SelectedItemId = string.Empty;
        IsDirty = !markClean;
        OverlayRevision++;
        OnPropertyChanged(nameof(SizeFormatted));
        RebuildThumbnails();
    }

    public static string FormatSize(long bytes)
    {
        if (bytes < 1024) return $"{bytes} B";
        if (bytes < 1024 * 1024) return $"{bytes / 1024.0:0.0} KB";
        return $"{bytes / (1024.0 * 1024.0):0.00} MB";
    }

    public void Dispose()
    {
        PdfHandle.Dispose();
    }
}
