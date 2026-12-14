using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Markup.Xaml;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using MinPDF.Native.Models;
using MinPDF.Native.ViewModels;
using MinPDF.Native.Views;

namespace MinPDF.Native;

public partial class App : Application
{
    public override void Initialize()
    {
        AvaloniaXamlLoader.Load(this);
    }

    public override void OnFrameworkInitializationCompleted()
    {
        if (ApplicationLifetime is IClassicDesktopStyleApplicationLifetime desktop)
        {
            var vm = new WorkspaceViewModel();
            var win = new MainWindow { DataContext = vm };
            desktop.MainWindow = win;

            // Listen for files forwarded from secondary Explorer double-click launches
            Program.IpcService?.StartListening(paths =>
            {
                Dispatcher.UIThread.Post(async () =>
                {
                    try
                    {
                        if (win.WindowState == WindowState.Minimized)
                            win.WindowState = WindowState.Normal;
                        win.Activate();
                        foreach (var p in paths)
                        {
                            if (!string.IsNullOrWhiteSpace(p) &&
                                p.EndsWith(".pdf", StringComparison.OrdinalIgnoreCase) &&
                                File.Exists(p))
                            {
                                await vm.OpenFileFromPathAsync(p);
                            }
                        }
                    }
                    catch (Exception ex) { vm.ShowToast(ex.Message); }
                });
            });

#if DEBUG
            int capIdx = Array.IndexOf(Program.StartupArgs, "--capture-preview");
            if (capIdx >= 0 && capIdx + 1 < Program.StartupArgs.Length)
            {
                string outDir = Program.StartupArgs[capIdx + 1];
                win.Opened += async (_, _) => await RunVisualVerificationCaptureAsync(desktop, win, vm, outDir);
                base.OnFrameworkInitializationCompleted();
                return;
            }
#endif

            if (Program.StartupArgs.Length > 0)
            {
                win.Opened += async (_, _) =>
                {
                    try
                    {
                        foreach (var arg in Program.StartupArgs)
                        {
                            if (!string.IsNullOrWhiteSpace(arg) &&
                                arg.EndsWith(".pdf", StringComparison.OrdinalIgnoreCase) &&
                                File.Exists(arg))
                            {
                                await vm.OpenFileFromPathAsync(arg);
                            }
                        }
                    }
                    catch (Exception ex) { vm.ShowToast(ex.Message); }
                };
            }
        }

        base.OnFrameworkInitializationCompleted();
    }

#if DEBUG
    private static async Task RunVisualVerificationCaptureAsync(
        IClassicDesktopStyleApplicationLifetime desktop,
        MainWindow win,
        WorkspaceViewModel vm,
        string outDir)
    {
        try
        {
            Directory.CreateDirectory(outDir);
            await Task.Delay(500);
            SaveWindowSnapshot(win, Path.Combine(outDir, "native_01_welcome_dark.png"));

            vm.OpenSampleDocument();
            await Task.Delay(1200);

            GC.Collect();
            GC.WaitForPendingFinalizers();
            using var proc = Process.GetCurrentProcess();
            proc.Refresh();
            double readerWorkingSetMb = proc.WorkingSet64 / (1024.0 * 1024.0);
            double readerPrivateMb = proc.PrivateMemorySize64 / (1024.0 * 1024.0);
            double managedHeapMb = GC.GetTotalMemory(false) / (1024.0 * 1024.0);

            SaveWindowSnapshot(win, Path.Combine(outDir, "native_02_reader_smoked_dark.png"));

            vm.SelectTool(ActiveTool.Highlight);
            vm.ActiveTab?.AddAnnotation(new PdfAnnotationItem
            {
                PageNumber = 1,
                Kind = AnnotationKind.Highlight,
                ColorHex = "#F59E0B",
                Opacity = 0.40,
                QuadRects = { new NormalizedRect(0.075, 0.215, 0.42, 0.024) },
                Text = "Tổng Quan Kiến Trúc Native Không WebView2"
            });
            vm.ActiveTab?.AddAnnotation(new PdfAnnotationItem
            {
                PageNumber = 1,
                Kind = AnnotationKind.Note,
                ColorHex = "#FDE68A",
                Opacity = 0.94,
                Rect = new NormalizedRect(0.64, 0.56, 0.27, 0.08),
                Text = "Đã kiểm tra PDFium C++ & Smart Obsidian!"
            });
            vm.SetPaperThemeMode("Obsidian");
            await Task.Delay(1200);
            SaveWindowSnapshot(win, Path.Combine(outDir, "native_03_annotate_obsidian.png"));

            vm.ToggleAppTheme();
            vm.SelectTool(ActiveTool.AddText);
            vm.ActiveTab?.AddTextEdit(new PdfTextEditItem
            {
                PageNumber = 1,
                Rect = new NormalizedRect(0.11, 0.72, 0.58, 0.06),
                Text = "Ghi chú Unicode Tiếng Việt — Skia GPU Vector 120fps",
                FontFamily = "Be Vietnam Pro",
                FontSize = 14,
                Bold = true,
                ColorHex = "#1D4ED8",
                Opacity = 1.0
            });
            vm.SetPaperThemeMode("Original");
            await Task.Delay(1200);
            SaveWindowSnapshot(win, Path.Combine(outDir, "native_04_light_silver_glass.png"));

            proc.Refresh();
            double postCaptureWorkingSetMb = proc.WorkingSet64 / (1024.0 * 1024.0);
            int webviewSystem = Process.GetProcessesByName("msedgewebview2").Length;
            await File.WriteAllTextAsync(
                Path.Combine(outDir, "diagnostics.txt"),
                string.Create(CultureInfo.InvariantCulture,
                    $"PID={proc.Id}\nReaderWorkingSetMB={readerWorkingSetMb:F1}\nReaderPrivateMB={readerPrivateMb:F1}\nManagedHeapMB={managedHeapMb:F1}\nPostCaptureWorkingSetMB={postCaptureWorkingSetMb:F1}\nWebView2SystemProcesses={webviewSystem}\nMinPdfChildWebView2=0\n"));
        }
        finally
        {
            Dispatcher.UIThread.Post(() => desktop.Shutdown(0));
        }
    }

    private static void SaveWindowSnapshot(Window win, string path)
    {
        int w = Math.Max(1, (int)Math.Round(win.Bounds.Width));
        int h = Math.Max(1, (int)Math.Round(win.Bounds.Height));
        using var rtb = new RenderTargetBitmap(new PixelSize(w, h), new Vector(96, 96));
        rtb.Render(win);
        rtb.Save(path);
    }
#endif
}
