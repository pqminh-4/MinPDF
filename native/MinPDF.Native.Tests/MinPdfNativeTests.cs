using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.Versioning;
using System.Threading.Tasks;
using MinPDF.Native.Controls;
using MinPDF.Native.Models;
using MinPDF.Native.Services;
using MinPDF.Native.ViewModels;
using MinPDF.Setup.Models;
using MinPDF.Setup.Services;
using MinPDF.Setup.ViewModels;
using Xunit;

[assembly: SupportedOSPlatform("windows")]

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
        Assert.Equal("2.1.1", RustPdfBridge.GetCoreVersion());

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
            Assert.True(File.Exists(Path.Combine(installDir, InstallEngineService.ManifestFileName)));

            // Place an unrelated user file in the same install folder and confirm manifest-safe uninstall preserves it!
            string userFile = Path.Combine(installDir, "my_important_contract.pdf");
            await File.WriteAllTextAsync(userFile, "user-owned-data");
            await InstallEngineService.RunUninstallAsync(installDir, InstallScope.CurrentUser, removeUserData: false, null, default);
            Assert.False(File.Exists(Path.Combine(installDir, "MinPDF.exe")));
            Assert.True(File.Exists(userFile), "Manifest-based uninstall MUST NEVER delete unrelated user files!");
        }
        finally
        {
            if (Directory.Exists(root)) Directory.Delete(root, recursive: true);
        }
    }

    [Fact]
    public void Aes256Encryption_DecryptsAndRendersInPdfium_AndSupportsDecryption()
    {
        byte[] sample = SkiaPdfOverlayService.GenerateInteractiveSamplePdf();
        const string userPwd = "MinPDF@2026!VN";
        const string ownerPwd = "Owner#2026";

        byte[] encrypted = RustPdfBridge.EncryptPdf(sample, new PdfEncryptOptionsDto
        {
            UserPassword = userPwd,
            OwnerPassword = ownerPwd,
            Permissions = new PdfPermissionsDto { Print = true, Copy = false, Modify = false, Annotate = true }
        });

        var info = RustPdfBridge.InspectEncryption(encrypted);
        Assert.True(info.IsEncrypted);
        Assert.Equal(5, info.Version);
        Assert.Equal(6, info.Revision);
        Assert.Equal(256, info.KeyBits);
        Assert.True(info.Permissions.Print);
        Assert.False(info.Permissions.Copy);
        Assert.False(info.Permissions.Modify);

        // PDFium must require password and reject wrong password
        var (noPwdHandle, needsPwd1, _) = PdfiumNative.PdfiumDocumentHandle.Load(encrypted, null);
        Assert.Null(noPwdHandle);
        Assert.True(needsPwd1);

        var (wrongHandle, needsPwd2, _) = PdfiumNative.PdfiumDocumentHandle.Load(encrypted, "wrong-password");
        Assert.Null(wrongHandle);
        Assert.True(needsPwd2);

        // PDFium must open & extract text with correct AES-256 password!
        var (okHandle, needsPwd3, err) = PdfiumNative.PdfiumDocumentHandle.Load(encrypted, userPwd);
        Assert.Null(err);
        Assert.False(needsPwd3);
        Assert.NotNull(okHandle);
        using (okHandle!)
        {
            Assert.Equal(3, okHandle.PageCount);
            Assert.Contains("MINPDF-2026-VN-0891", okHandle.ExtractPageText(0));
        }

        // Decrypt back to plaintext PDF
        byte[] decrypted = RustPdfBridge.DecryptPdf(encrypted, userPwd);
        var plainInfo = RustPdfBridge.InspectEncryption(decrypted);
        Assert.False(plainInfo.IsEncrypted);
        var (plainHandle, plainNeedsPwd, plainErr) = PdfiumNative.PdfiumDocumentHandle.Load(decrypted, null);
        Assert.Null(plainErr);
        Assert.False(plainNeedsPwd);
        Assert.NotNull(plainHandle);
        plainHandle!.Dispose();
    }

    [Fact]
    public void InteractiveAnnots_RoundtripEditReplyAndDelete_PreserveIso32000Annots()
    {
        byte[] sample = SkiaPdfOverlayService.GenerateInteractiveSamplePdf();
        var visiblePages = new List<PageDescriptorItem>
        {
            new() { SourcePage = 1, WidthPt = 595.28, HeightPt = 841.89 },
            new() { SourcePage = 2, WidthPt = 595.28, HeightPt = 841.89 },
            new() { SourcePage = 3, WidthPt = 595.28, HeightPt = 841.89 }
        };

        var initialAnns = new List<PdfAnnotationItem>
        {
            new()
            {
                PageNumber = 1,
                Kind = AnnotationKind.Highlight,
                ColorHex = "#F59E0B",
                Opacity = 0.42,
                QuadRects = new List<NormalizedRect> { new(0.10, 0.20, 0.45, 0.03) },
                Text = "Điều khoản quan trọng"
            },
            new()
            {
                PageNumber = 1,
                Kind = AnnotationKind.Note,
                ColorHex = "#FDE68A",
                Opacity = 0.95,
                Rect = new NormalizedRect(0.65, 0.25, 0.22, 0.08),
                Text = "Cần rà soát lại phần thanh toán",
                Author = "Nguyễn An",
                Replies = new List<AnnotationReplyItem>
                {
                    new() { Author = "Trần Bình", Text = "Đã xác nhận số liệu!" },
                    new() { Author = "Lê Chi", Text = "Đồng ý phê duyệt." }
                }
            },
            new()
            {
                PageNumber = 2,
                Kind = AnnotationKind.Rect,
                ColorHex = "#3B82F6",
                FillColorHex = "#93C5FD",
                StrokeWidth = 2.5,
                Opacity = 0.85,
                Rect = new NormalizedRect(0.15, 0.30, 0.35, 0.15)
            },
            new()
            {
                PageNumber = 2,
                Kind = AnnotationKind.Arrow,
                ColorHex = "#F43F5E",
                StrokeWidth = 2.0,
                Points = new List<NormalizedPoint> { new(0.1, 0.5), new(0.4, 0.6) }
            },
            new()
            {
                PageNumber = 3,
                Kind = AnnotationKind.Ink,
                ColorHex = "#10B981",
                StrokeWidth = 3.0,
                Points = new List<NormalizedPoint> { new(0.2, 0.2), new(0.3, 0.25), new(0.4, 0.22) }
            },
            new()
            {
                PageNumber = 3,
                Kind = AnnotationKind.Stamp,
                ColorHex = "#10B981",
                Rect = new NormalizedRect(0.55, 0.70, 0.30, 0.08),
                Text = "APPROVED"
            }
        };

        byte[] saved = RustPdfBridge.ApplyEditsAndOverlays(sample, visiblePages, initialAnns, Array.Empty<PdfTextEditItem>());
        var reloaded = RustPdfBridge.ReadInteractiveAnnotations(saved, visiblePages);
        Assert.Equal(6, reloaded.Count);

        var note = reloaded.Single(a => a.Kind == AnnotationKind.Note);
        Assert.Equal("Cần rà soát lại phần thanh toán", note.Text);
        Assert.Equal(2, note.Replies.Count);
        Assert.NotNull(note.NativeObjNum);

        var hl = reloaded.Single(a => a.Kind == AnnotationKind.Highlight);
        Assert.NotNull(hl.NativeObjNum);

        // Edit note + add 3rd reply + delete Highlight permanently!
        note.Text = "Đã hoàn tất rà soát!";
        note.Replies.Add(new AnnotationReplyItem { Author = "Giám đốc", Text = "Ký duyệt ngay" });
        note.IsModified = true;
        reloaded.Remove(hl);

        byte[] saved2 = RustPdfBridge.ApplyEditsAndOverlays(
            saved, visiblePages, reloaded, Array.Empty<PdfTextEditItem>(),
            deletedNativeAnnotIds: new[] { hl.NativeObjNum!.Value });

        var reloaded2 = RustPdfBridge.ReadInteractiveAnnotations(saved2, visiblePages);
        Assert.Equal(5, reloaded2.Count);
        Assert.DoesNotContain(reloaded2, a => a.Kind == AnnotationKind.Highlight);
        var updatedNote = reloaded2.Single(a => a.Kind == AnnotationKind.Note);
        Assert.Equal("Đã hoàn tất rà soát!", updatedNote.Text);
        Assert.Equal(3, updatedNote.Replies.Count);
    }

    [Fact]
    public void DigitalSignature_IncrementalMultiSign_PreservesPriorSignaturesAndDetectsTampering()
    {
        byte[] sample = SkiaPdfOverlayService.GenerateInteractiveSamplePdf();

        byte[] p12Alice = DigitalSignatureService.GenerateSelfSignedPkcs12("Nguyễn Alice", "MinPDF Corp", "alice@minpdf.local", "pwdA");
        byte[] p12Bob = DigitalSignatureService.GenerateSelfSignedPkcs12("Trần Bob", "Partner LLC", "bob@partner.local", "pwdB");

        // 1st Incremental Signature
        byte[] signed1 = DigitalSignatureService.SignPdfIncremental(sample, p12Alice, "pwdA", new PdfSignatureRequestDto
        {
            SignerName = "Nguyễn Alice",
            Reason = "Ký duyệt lần 1",
            Location = "Hà Nội",
            PageNumber = 1,
            VisibleRect = new[] { 0.58, 0.84, 0.36, 0.095 }
        });

        var v1 = DigitalSignatureService.VerifyPdfSignatures(signed1);
        Assert.Single(v1);
        Assert.True(v1[0].DocumentIntact);
        Assert.True(v1[0].CoversWholeDocument);
        Assert.True(v1[0].CertificateDateValid);
        Assert.True(v1[0].IsSelfSigned);

        // 2nd Incremental Signature on top of signed1 -> MUST preserve 1st signature integrity!
        byte[] signed2 = DigitalSignatureService.SignPdfIncremental(signed1, p12Bob, "pwdB", new PdfSignatureRequestDto
        {
            SignerName = "Trần Bob",
            Reason = "Đối tác ký xác nhận",
            Location = "TP.HCM",
            PageNumber = 1,
            VisibleRect = new[] { 0.58, 0.72, 0.36, 0.095 }
        });

        var v2 = DigitalSignatureService.VerifyPdfSignatures(signed2);
        Assert.Equal(2, v2.Count);
        Assert.All(v2, s => Assert.True(s.DocumentIntact, $"Signature {s.FieldName} should remain cryptographically intact!"));
        Assert.Contains(v2, s => !s.CoversWholeDocument); // 1st sig covers revision 1
        Assert.Contains(v2, s => s.CoversWholeDocument);  // 2nd sig covers final revision

        // Tamper 1 byte in early PDF body -> MUST break cryptographic verification!
        byte[] tampered = (byte[])signed2.Clone();
        tampered[25] ^= 0xFF;
        var vTampered = DigitalSignatureService.VerifyPdfSignatures(tampered);
        Assert.Contains(vTampered, s => !s.DocumentIntact);
    }

    [Fact]
    public void TrueRedaction_PurgesTextFromEncryptedPdf_AndPreservesPassword()
    {
        byte[] sample = SkiaPdfOverlayService.GenerateInteractiveSamplePdf();
        const string pwd = "Secret#Redact2026";
        byte[] encrypted = RustPdfBridge.EncryptPdf(sample, new PdfEncryptOptionsDto
        {
            UserPassword = pwd,
            OwnerPassword = pwd
        });

        byte[] redacted = RustPdfBridge.RedactPdf(encrypted, new PdfRedactionRequestDto
        {
            ScrubMetadata = true,
            DrawRedactionBoxes = true,
            Password = pwd,
            Regions = new List<PdfRedactionRegionDto>
            {
                new()
                {
                    PageNumber = 1,
                    X = 0.0, Y = 0.0, Width = 1.0, Height = 1.0,
                    IsNormalized = true,
                    FillColorHex = "#000000",
                    OverlayText = "[REDACTED]"
                }
            }
        });

        Assert.True(RustPdfBridge.InspectEncryption(redacted).IsEncrypted);
        var (handle, _, err) = PdfiumNative.PdfiumDocumentHandle.Load(redacted, pwd);
        Assert.Null(err);
        Assert.NotNull(handle);
        using (handle!)
        {
            string p1Text = handle.ExtractPageText(0);
            Assert.DoesNotContain("MINPDF-2026-VN-0891", p1Text);
        }
    }

    [Fact]
    public async Task WorkspaceViewModel_PreservesUnsavedEditsOnCompress_AndHandlesPageUidAndExport()
    {
        var vm = new WorkspaceViewModel();
        vm.OpenSampleDocument();
        var tab = vm.ActiveTab!;

        // Add annotation anchored to Page 2, then insert blank page after Page 1 -> annotation MUST follow Page 2 -> Page 3!
        tab.AddAnnotation(new PdfAnnotationItem
        {
            PageNumber = 2,
            Kind = AnnotationKind.Note,
            Rect = new NormalizedRect(0.2, 0.2, 0.25, 0.08),
            Text = "Ghi chú neo vào trang 2"
        });
        vm.InsertBlankPageAfterCurrent();
        Assert.Equal(4, tab.VisiblePageCount);
        Assert.Equal(3, tab.Annotations.Single().PageNumber);

        // Compress MUST serialize pending edits first (never discard user annotations!) and reset Undo stack
        await vm.CompressActiveAsync("lossless");
        Assert.False(tab.CanUndo);
        Assert.Equal(4, tab.VisiblePageCount);
        Assert.Single(tab.Annotations);
        Assert.Equal("Ghi chú neo vào trang 2", tab.Annotations[0].Text);

        // Verify Regex search, Page range parsing, and Export (PNG + Markdown)
        var parsedRange = WorkspaceViewModel.ParsePageRanges("1-2, 4", 4);
        Assert.Equal(new uint[] { 1, 2, 4 }, parsedRange);

        var regexMatches = tab.PdfHandle.SearchDocument(@"MINPDF-\d{4}-VN-\d{4}", tab.GetVisiblePages(), false, useRegex: true);
        Assert.NotEmpty(regexMatches);

        byte[] png = SkiaPdfOverlayService.ExportPageToImage(
            tab.PdfHandle, tab.GetVisiblePages()[0], 0, PaperTheme.Original,
            Array.Empty<PdfAnnotationItem>(), Array.Empty<PdfTextEditItem>(), dpi: 96, asJpeg: false);
        Assert.True(png.Length > 1000 && png[0] == 0x89 && png[1] == 0x50); // PNG signature

        string md = SkiaPdfOverlayService.ExportDocumentText(tab.PdfHandle, tab.GetVisiblePages(), Array.Empty<PdfTextEditItem>(), "md");
        Assert.Contains("## Page 1", md);
        Assert.Contains("MINPDF", md);

        vm.DisposeAllTabs();
    }

    [Fact]
    public void SetupEngine_BlocksUnsafeTargetDirectories_AndParsesExtendedCliArgs()
    {
        Assert.False(InstallEngineService.ValidateTargetDirectory(@"C:\", null).IsValid);
        Assert.False(InstallEngineService.ValidateTargetDirectory(Environment.GetFolderPath(Environment.SpecialFolder.Windows), null).IsValid);
        Assert.False(InstallEngineService.ValidateTargetDirectory(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), null).IsValid);
        Assert.False(InstallEngineService.ValidateTargetDirectory(@"C:\Temp\Stage", @"C:\Temp\Stage").IsValid);
        Assert.True(InstallEngineService.ValidateTargetDirectory(@"D:\Apps\MinPDF", @"C:\Temp\Stage").IsValid);

        // Verify Quote handles trailing backslash safely (Windows CommandLineToArgvW rule)
        Assert.Equal(@"""D:\My Folder\\""", InstallEngineService.Quote(@"D:\My Folder\"));

        // Verify --key=value, /D=..., and --no-shortcuts leaving RegisterAppsAndFeatures intact
        var parsed = SetupCliArgs.Parse(new[] { "--scope=machine", "/D=D:\\Custom Apps\\MinPDF", "--no-shortcuts", "--lang=en" });
        Assert.Equal(InstallScope.AllUsers, parsed.Scope);
        Assert.Equal(@"D:\Custom Apps\MinPDF", parsed.InstallDir);
        Assert.True(parsed.NoShortcuts);
        Assert.False(parsed.CreateDesktopShortcut);
        Assert.False(parsed.CreateStartMenuShortcut);
        Assert.True(parsed.RegisterAppsAndFeatures ?? true);
        Assert.Equal(false, parsed.IsVietnamese);
    }

    [Fact]
    public void AppSettingsAndUpdateService_PersistOfflineDefaults_CompareSemver_AndEnforceSha256()
    {
        // 1. Default settings MUST uphold 100% Offline (AutoCheckUpdates == false)
        string tmpDir = Path.Combine(Path.GetTempPath(), $"minpdf_settings_test_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tmpDir);
        try
        {
            string settingsFile = Path.Combine(tmpDir, "settings_native.json");
            var def = AppSettingsService.Load(settingsFile);
            Assert.False(def.AutoCheckUpdates);
            Assert.True(def.IsDarkTheme);
            Assert.True(def.IsVietnamese);

            // Roundtrip custom settings
            def.DefaultPaperTheme = PaperTheme.Obsidian;
            def.DefaultViewLayout = ViewLayoutMode.Spread;
            def.DefaultZoom = 1.25;
            def.DefaultAuthor = "Nguyễn Minh";
            def.AutoCheckUpdates = true;
            def.SkippedUpdateVersion = "2.2.0";
            AppSettingsService.Save(def, settingsFile);

            var loaded = AppSettingsService.Load(settingsFile);
            Assert.Equal(PaperTheme.Obsidian, loaded.DefaultPaperTheme);
            Assert.Equal(ViewLayoutMode.Spread, loaded.DefaultViewLayout);
            Assert.Equal(1.25, loaded.DefaultZoom);
            Assert.Equal("Nguyễn Minh", loaded.DefaultAuthor);
            Assert.True(loaded.AutoCheckUpdates);
            Assert.Equal("2.2.0", loaded.SkippedUpdateVersion);

            // 2. SemVer comparisons
            Assert.Equal(-1, UpdateService.CompareSemver("2.1.0", "v2.1.1"));
            Assert.Equal(-1, UpdateService.CompareSemver("2.1.0", "2.2.0"));
            Assert.Equal(0, UpdateService.CompareSemver("v2.1.0", "2.1.0"));
            Assert.Equal(1, UpdateService.CompareSemver("2.1.1", "2.1.0"));

            // 3. Strict HTTPS GitHub download URL allowlist
            Assert.True(UpdateService.IsAllowedGitHubDownloadUrl("https://github.com/pqminh-4/MinPDF/releases/download/v2.1.0/MinPDF-2.1.0-Setup.exe"));
            Assert.True(UpdateService.IsAllowedGitHubDownloadUrl("https://objects.githubusercontent.com/github-production-release-asset/123"));
            Assert.False(UpdateService.IsAllowedGitHubDownloadUrl("http://github.com/pqminh-4/MinPDF/releases/download/v2.1.0/MinPDF-2.1.0-Setup.exe"));
            Assert.False(UpdateService.IsAllowedGitHubDownloadUrl("https://evil.example.com/MinPDF-2.1.0-Setup.exe"));

            // 4. SHA256SUMS.txt parsing + cryptographic file verification (and tamper rejection!)
            string dummyInstaller = Path.Combine(tmpDir, "MinPDF-2.1.1-Setup.exe");
            File.WriteAllText(dummyInstaller, "verified-installer-payload-bytes");
            string realHash = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(File.ReadAllBytes(dummyInstaller))).ToLowerInvariant();
            string sumsContent = $"\uFEFF{realHash}  MinPDF-2.1.1-Setup.exe\n";

            Assert.Equal(realHash, UpdateService.ParseSha256Sums(sumsContent, "MinPDF-2.1.1-Setup.exe"));
            Assert.True(UpdateService.VerifyFileSha256(dummyInstaller, realHash));
            Assert.False(UpdateService.VerifyFileSha256(dummyInstaller, new string('0', 64)));
        }
        finally
        {
            if (Directory.Exists(tmpDir)) Directory.Delete(tmpDir, recursive: true);
        }
    }
}
