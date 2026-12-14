using System;
using System.IO;
using System.Threading.Tasks;
using Avalonia;
using MinPDF.Setup.Models;
using MinPDF.Setup.Services;

namespace MinPDF.Setup;

internal static class Program
{
    public static SetupCliArgs ParsedArgs { get; private set; } = new();

    [STAThread]
    public static int Main(string[] args)
    {
        ParsedArgs = SetupCliArgs.Parse(args);

        // Headless --silent mode (for enterprise deployment & future Auto-Updater)
        if (ParsedArgs.Silent)
        {
            return RunSilentHeadlessAsync(ParsedArgs).GetAwaiter().GetResult();
        }

        BuildAvaloniaApp().StartWithClassicDesktopLifetime(args);
        return 0;
    }

    private static async Task<int> RunSilentHeadlessAsync(SetupCliArgs cli)
    {
        try
        {
            if (cli.Uninstall)
            {
                string target = cli.InstallDir ?? InstallEngineService.ResolveUninstallDirFromSelf();
                if (string.IsNullOrWhiteSpace(target)) return 1;
                var scope = cli.Scope ?? InstallEngineService.InferScopeFromPath(target);
                if (!cli.UninstallFromTemp &&
                    InstallEngineService.TrySpawnTempUninstallerIfNeeded(target, scope, cli.RemoveUserData, silent: true))
                {
                    return 0;
                }
                await InstallEngineService.RunUninstallAsync(target, scope, cli.RemoveUserData, null, default);
                InstallEngineService.ScheduleTempSelfCleanupIfTemp();
                return 0;
            }
            else
            {
                var scope = cli.Scope ?? InstallScope.CurrentUser;
                string target = !string.IsNullOrWhiteSpace(cli.InstallDir)
                    ? cli.InstallDir!
                    : InstallEngineService.GetDefaultInstallDir(scope);

                var opts = new InstallOptions
                {
                    PayloadDir = cli.PayloadDir ?? AppContext.BaseDirectory,
                    InstallDir = target,
                    Scope = scope,
                    CreateDesktopShortcut = !cli.NoShortcuts && (cli.CreateDesktopShortcut ?? true),
                    CreateStartMenuShortcut = !cli.NoShortcuts,
                    RegisterPdfAssociation = !cli.NoAssoc && (cli.RegisterPdfAssociation ?? true),
                    RegisterExplorerContextMenu = !cli.NoAssoc && (cli.RegisterExplorerContextMenu ?? true),
                    RegisterAppsAndFeatures = !cli.NoShortcuts
                };

                await InstallEngineService.RunInstallAsync(opts, null, default);
                return 0;
            }
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"MinPDF Setup silent error: {ex.Message}");
            return 1;
        }
    }

    public static AppBuilder BuildAvaloniaApp() =>
        AppBuilder.Configure<App>()
            .UsePlatformDetect()
            .WithInterFont()
            .With(new Win32PlatformOptions
            {
                RenderingMode = new[]
                {
                    Win32RenderingMode.AngleEgl,
                    Win32RenderingMode.Wgl,
                    Win32RenderingMode.Software
                },
                CompositionMode = new[]
                {
                    Win32CompositionMode.WinUIComposition,
                    Win32CompositionMode.DirectComposition,
                    Win32CompositionMode.RedirectionSurface
                },
                OverlayPopups = true
            })
            .LogToTrace();
}
