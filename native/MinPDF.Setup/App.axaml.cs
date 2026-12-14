using System;
using System.IO;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Markup.Xaml;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using MinPDF.Setup.Models;
using MinPDF.Setup.ViewModels;
using MinPDF.Setup.Views;

namespace MinPDF.Setup;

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
            var cli = Program.ParsedArgs;
            var vm = new SetupViewModel(cli);
            var win = new SetupWindow
            {
                DataContext = vm
            };
            desktop.MainWindow = win;

            if (!vm.IsDarkTheme)
            {
                RequestedThemeVariant = Avalonia.Styling.ThemeVariant.Light;
            }

#if DEBUG
            if (!string.IsNullOrWhiteSpace(cli.CapturePreviewDir))
            {
                win.Opened += async (_, _) => await RunVisualVerificationCaptureAsync(desktop, win, vm, cli.CapturePreviewDir!);
            }
            else
#endif
            if (cli.Elevated && !cli.Uninstall)
            {
                // Auto-resume installation immediately after UAC elevation handoff!
                win.Opened += async (_, _) => await vm.StartInstallAsync();
            }
            else if (cli.UninstallFromTemp)
            {
                // Auto-start uninstall cleanly after temp-folder handoff
                win.Opened += async (_, _) => await vm.StartUninstallAsync();
            }
        }

        base.OnFrameworkInitializationCompleted();
    }

#if DEBUG
    private static async Task RunVisualVerificationCaptureAsync(
        IClassicDesktopStyleApplicationLifetime desktop,
        SetupWindow win,
        SetupViewModel vm,
        string outDir)
    {
        try
        {
            Directory.CreateDirectory(outDir);

            // 1. Express 1-Click Dark (Smoked Liquid Glass)
            vm.Screen = SetupScreenState.Express;
            vm.IsCustomExpanded = false;
            await Task.Delay(450);
            SaveWindowSnapshot(win, Path.Combine(outDir, "setup_01_express_dark.png"));

            // 2. Expanded Customization Drawer Dark
            vm.IsCustomExpanded = true;
            await Task.Delay(450);
            SaveWindowSnapshot(win, Path.Combine(outDir, "setup_02_custom_drawer_dark.png"));

            // 3. Live Installing Progress (74%)
            vm.IsCustomExpanded = false;
            vm.Screen = SetupScreenState.Installing;
            vm.ProgressPercent = 74;
            vm.CurrentStepIndex = 3;
            vm.StatusKey = "StepIntegrate";
            vm.StatusDetail = "MinPDF.Document (.pdf)  •  MinPDF.lnk";
            await Task.Delay(450);
            SaveWindowSnapshot(win, Path.Combine(outDir, "setup_03_installing_progress.png"));

            // 4. Completion Screen in Companion Light Silver Glass
            vm.ToggleTheme();
            vm.Screen = SetupScreenState.Completed;
            await Task.Delay(450);
            SaveWindowSnapshot(win, Path.Combine(outDir, "setup_04_complete_light_silver.png"));

            // 5. Uninstall Confirmation Screen in Dark Smoked Glass
            vm.ToggleTheme();
            vm.Screen = SetupScreenState.UninstallConfirm;
            await Task.Delay(450);
            SaveWindowSnapshot(win, Path.Combine(outDir, "setup_05_uninstall_dark.png"));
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
