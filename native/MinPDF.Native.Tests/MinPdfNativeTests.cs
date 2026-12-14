using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using MinPDF.Native.Controls;
using MinPDF.Native.Models;
using MinPDF.Native.Services;
using MinPDF.Native.ViewModels;
using MinPDF.Setup.Models;
using MinPDF.Setup.Services;
using MinPDF.Setup.ViewModels;
using Xunit;

namespace MinPDF.Native.Tests;

public class MinPdfNativeTests
{
    [Fact]
    public void SkiaSamplePdf_LoadsInPdfium_AndExtractsVietnameseUnicodeText()
    {
        byte[] sampleBytes = SkiaPdfOverlayService.GenerateInteractiveSamplePdf();
        Assert.True(sampleBytes.Length > 5_000, "Generated sample PDF should be substantial");

        var (doc, needsPwd, error) = PdfiumNative.PdfiumDocumentHandle.Load(sampleBytes);
        Assert.Null(error);
        Assert.False(needsPwd);
        Assert.NotNull(doc);

        using (doc!)
        {
            Assert.Equal(3, doc.PageCount);
            string page1Text = doc.ExtractPageText(0);
            Assert.Contains("MINPDF", page1Text);
            Assert.Contains("MINPDF-2026-VN-0891", page1Text);

            var pages = Enumerable.Range(1, doc.PageCount)
                .Select(i => new PageDescriptorItem { SourcePage = i })
                .ToList();
            var matches = doc.SearchDocument("MINPDF-2026-VN-0891", pages);
            Assert.Single(matches);
            Assert.Equal(1, matches[0].PageNumber);
            Assert.NotEmpty(matches[0].Rects);
        }
    }

    [Fact]
    public void RustCoreFfi_MergesCompressesUpdatesMetadata_AndStampsVectorOverlays()
    {
        Assert.Equal("2.0.0", RustPdfBridge.GetCoreVersion());

        byte[] sample = SkiaPdfOverlayService.GenerateInteractiveSamplePdf();

        // 1. Merge 2 copies -> 6 pages
        byte[] merged = RustPdfBridge.MergePdfs(new[] { sample, sample });
        var (mergedDoc, _, err1) = PdfiumNative.PdfiumDocumentHandle.Load(merged);
        Assert.Null(err1);
        Assert.NotNull(mergedDoc);
        using (mergedDoc!)
        {
            Assert.Equal(6, mergedDoc!.PageCount);
        }

        // 2. Unicode Metadata Roundtrip + Scrub
        var meta = new PdfMetadataDto
        {
            Title = "Hợp Đồng Native Avalonia 2026",
            Author = "Nguyễn Minh Khôi",
            Subject = "Kiểm thử Unicode UTF-16BE",
            Keywords = "minpdf, avalonia, rust",
            Creator = "MinPDF Native",
            Producer = "minpdf_core"
        };
        byte[] withMeta = RustPdfBridge.UpdateMetadata(sample, meta);
        var loadedMeta = RustPdfBridge.ReadMetadata(withMeta);
        Assert.Equal(meta.Title, loadedMeta.Title);
        Assert.Equal(meta.Author, loadedMeta.Author);

        byte[] scrubbed = RustPdfBridge.ScrubMetadata(withMeta);
        var afterScrub = RustPdfBridge.ReadMetadata(scrubbed);
        Assert.Equal(string.Empty, afterScrub.Title);

        // 3. Compress PDF via Rust Rayon
        byte[] compressed = RustPdfBridge.CompressPdf(sample, "lossless");
        var (compDoc, _, err2) = PdfiumNative.PdfiumDocumentHandle.Load(compressed);
        Assert.Null(err2);
        Assert.NotNull(compDoc);
        using (compDoc!)
        {
            Assert.Equal(3, compDoc!.PageCount);
        }

        // 4. Stamp Skia Vietnamese Unicode Text Box + Highlight via Rust Form XObject
        var visiblePages = new List<PageDescriptorItem>
        {
            new() { SourcePage = 1, WidthPt = 595.28, HeightPt = 841.89 },
            new() { SourcePage = 2, RotationDelta = 90, WidthPt = 595.28, HeightPt = 841.89 },
            new() { SourcePage = null, WidthPt = 595.28, HeightPt = 841.89 } // Blank page inserted
        };
        var anns = new List<PdfAnnotationItem>
        {
            new()
            {
                PageNumber = 1,
                Kind = AnnotationKind.Highlight,
                ColorHex = "#F59E0B",
                Opacity = 0.42,
                QuadRects = new List<NormalizedRect> { new(0.1, 0.2, 0.4, 0.04) }
            }
        };
        var texts = new List<PdfTextEditItem>
        {
            new()
            {
                PageNumber = 1,
                Text = "Đã phê duyệt — Chữ Việt Unicode Native!",
                FontFamily = "Be Vietnam Pro",
                FontSize = 14,
                Bold = true,
                Rect = new NormalizedRect(0.1, 0.72, 0.5, 0.08)
            }
        };

        byte[] stamped = RustPdfBridge.ApplyEditsAndOverlays(sample, visiblePages, anns, texts);
        var (finalDoc, _, err3) = PdfiumNative.PdfiumDocumentHandle.Load(stamped);
        Assert.Null(err3);
        Assert.NotNull(finalDoc);
        using (finalDoc!)
        {
            Assert.Equal(3, finalDoc!.PageCount);
            string p1 = finalDoc.ExtractPageText(0);
            Assert.Contains("MINPDF", p1);
        }

        // 5. Atomic Save via Rust
        string tmpFile = Path.Combine(Path.GetTempPath(), $"minpdf_native_test_{System.Guid.NewGuid():N}.pdf");
        try
        {
            RustPdfBridge.SaveAtomic(tmpFile, stamped);
            Assert.True(File.Exists(tmpFile));
            Assert.Equal(stamped.Length, new FileInfo(tmpFile).Length);
        }
        finally
        {
            if (File.Exists(tmpFile)) File.Delete(tmpFile);
        }
    }

    [Fact]
    public void WorkspaceViewModel_ContextualInspectorAndUndoRedo_WorkCleanly()
    {
        var vm = new WorkspaceViewModel();
        Assert.True(vm.ShowWelcomeHub);
        Assert.False(vm.HasActiveDocument);

        vm.OpenSampleDocument();
        Assert.True(vm.HasActiveDocument);
        Assert.NotNull(vm.ActiveTab);
        Assert.Equal(3, vm.ActiveTab!.VisiblePageCount);
        Assert.True(vm.ShowReadOverview);
        Assert.False(vm.ShowStrokeInspector);
        Assert.False(vm.ShowTypographyInspector);

        // Switching to Highlight activates strictly Stroke Inspector
        vm.SelectTool(ActiveTool.Highlight);
        Assert.True(vm.ShowStrokeInspector);
        Assert.False(vm.ShowTypographyInspector);

        // Switching to AddText activates strictly Typography Inspector
        vm.SelectTool(ActiveTool.AddText);
        Assert.True(vm.ShowTypographyInspector);
        Assert.False(vm.ShowStrokeInspector);

        // Undo / Redo annotation lifecycle
        vm.ActiveTab.AddAnnotation(new PdfAnnotationItem { PageNumber = 1, Kind = AnnotationKind.Note, Text = "Ghi chú test" });
        Assert.Single(vm.ActiveTab.Annotations);
        Assert.True(vm.ActiveTab.CanUndo);
        vm.Undo();
        Assert.Empty(vm.ActiveTab.Annotations);
        vm.Redo();
        Assert.Single(vm.ActiveTab.Annotations);

        // Shortcuts filtering
        vm.ShortcutFilter = "Obsidian";
        Assert.Contains(vm.FilteredShortcuts, s => s.KeysBadge.Contains("Ctrl+Shift+D"));
    }

    [Fact]
    public void LucideIcons_AllKindsParseCleanlyWithValidGeometry()
    {
        var allKinds = Enum.GetValues<LucideIconKind>();
        Assert.True(allKinds.Length >= 40);
        foreach (var kind in allKinds)
        {
            var paths = LucideIcon.GetSkPaths(kind);
            Assert.NotEmpty(paths);
            foreach (var p in paths)
            {
                Assert.NotNull(p);
                Assert.True(p.PointCount > 0, $"LucideIcon.{kind} parsed to empty SKPath");
            }
        }
    }

    [Fact]
    public void SetupCliArgs_ParsesSilentElevatedUninstallAndOptionsCleanly()
    {
        var cli = SetupCliArgs.Parse(new[]
        {
            "--payload-dir", @"C:\Temp\Stage",
            "--install-dir", @"D:\Apps\MinPDF",
            "--scope", "machine",
            "--silent",
            "--elevated",
            "--desktop", "false",
            "--assoc", "true",
            "--context-menu", "false"
        });

        Assert.Equal(@"C:\Temp\Stage", cli.PayloadDir);
        Assert.Equal(@"D:\Apps\MinPDF", cli.InstallDir);
        Assert.Equal(InstallScope.AllUsers, cli.Scope);
        Assert.True(cli.Silent);
        Assert.True(cli.Elevated);
        Assert.False(cli.CreateDesktopShortcut);
        Assert.True(cli.RegisterPdfAssociation);
        Assert.False(cli.RegisterExplorerContextMenu);

        var uninst = SetupCliArgs.Parse(new[] { "--uninstall", "--remove-data", "--silent" });
        Assert.True(uninst.Uninstall);
        Assert.True(uninst.RemoveUserData);
        Assert.True(uninst.Silent);
    }

    [Fact]
    public void SetupLocalization_AllKeysPopulatedInViAndEn_AndExcludesWebView2Copy()
    {
        var keys = LocalizationService.AllKeys.ToList();
        Assert.True(keys.Count >= 40);
        foreach (var k in keys)
        {
            string vi = LocalizationService.Get(k, isVietnamese: true);
            string en = LocalizationService.Get(k, isVietnamese: false);
            Assert.False(string.IsNullOrWhiteSpace(vi), $"Empty VI string for key {k}");
            Assert.False(string.IsNullOrWhiteSpace(en), $"Empty EN string for key {k}");
            Assert.DoesNotContain("WebView2", vi, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("WebView2", en, StringComparison.OrdinalIgnoreCase);
        }

        // Verify SetupViewModel live scope switching updates default install path automatically
        var vm = new SetupViewModel(new SetupCliArgs());
        vm.SetScope("AllUsers");
        Assert.Equal(InstallScope.AllUsers, vm.Scope);
        Assert.Contains("Program Files", vm.InstallDir, StringComparison.OrdinalIgnoreCase);
        vm.SetScope("CurrentUser");
        Assert.Equal(InstallScope.CurrentUser, vm.Scope);
        Assert.Contains("Programs", vm.InstallDir, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public async Task SetupInstallEngine_CopiesPayloadRenamesUninstallerAndCleansUpInSandbox()
    {
        string root = Path.Combine(Path.GetTempPath(), $"minpdf_setup_unit_{Guid.NewGuid():N}");
        string payloadDir = Path.Combine(root, "payload");
        string installDir = Path.Combine(root, "installed");
        Directory.CreateDirectory(payloadDir);

        try
        {
            await File.WriteAllTextAsync(Path.Combine(payloadDir, "MinPDF.exe"), "fake-app-binary");
            await File.WriteAllTextAsync(Path.Combine(payloadDir, "MinPDF.Setup.exe"), "fake-setup-binary");
            await File.WriteAllTextAsync(Path.Combine(payloadDir, "pdfium.dll"), "fake-pdfium");
            await File.WriteAllTextAsync(Path.Combine(payloadDir, "minpdf_core.dll"), "fake-rust");
            await File.WriteAllTextAsync(Path.Combine(payloadDir, ".ready"), "should-be-skipped");
            await File.WriteAllTextAsync(Path.Combine(payloadDir, "debug.pdb"), "should-be-skipped");

            var opts = new InstallOptions
            {
                PayloadDir = payloadDir,
                InstallDir = installDir,
                Scope = InstallScope.CurrentUser,
                CreateDesktopShortcut = false,
                CreateStartMenuShortcut = false,
                RegisterPdfAssociation = false,
                RegisterExplorerContextMenu = false,
                RegisterAppsAndFeatures = false
            };

            long bytes = await InstallEngineService.RunInstallAsync(opts, null, default);
            Assert.True(bytes > 0);
            Assert.True(File.Exists(Path.Combine(installDir, "MinPDF.exe")));
            Assert.True(File.Exists(Path.Combine(installDir, "MinPDF-Uninstall.exe")));
            Assert.False(File.Exists(Path.Combine(installDir, "MinPDF.Setup.exe")));
            Assert.False(File.Exists(Path.Combine(installDir, ".ready")));
            Assert.False(File.Exists(Path.Combine(installDir, "debug.pdb")));
        }
        finally
        {
            if (Directory.Exists(root)) Directory.Delete(root, recursive: true);
        }
    }
}
