using System;
using System.Runtime.Versioning;
using System.Threading.Tasks;
using Avalonia;
using MinPDF.Setup.Models;
using MinPDF.Setup.Services;

[assembly: SupportedOSPlatform("windows")]

namespace MinPDF.Setup;

internal static class Program
{
    public static SetupCliArgs ParsedArgs { get; private set; } = new();
    public static int PendingExitCode { get; set; }

    [STAThread]
    public static int Main(string[] args)
    {
        ParsedArgs = SetupCliArgs.Parse(args);

        // Headless --silent mode (enterprise deployment / Winget / Auto-Updater)
        if (ParsedArgs.Silent)
        {
            return RunSilentHeadlessAsync(ParsedArgs).GetAwaiter().GetResult();
        }

        BuildAvaloniaApp().StartWithClassicDesktopLifetime(args);
        return PendingExitCode;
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
                if (!cli.UninstallFromTemp)
                {
                    var (handedOff, cancelled, exitCode) = InstallEngineService.TrySpawnTempUninstallerIfNeeded(
                        target,
                        scope,
                        cli.RemoveUserData,
                        silent: true,
                        isVietnamese: cli.IsVietnamese ?? true,
                        isDarkTheme: cli.IsDarkTheme ?? true);
                    if (cancelled) return 1223;
                    if (handedOff) return exitCode;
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
                    CreateStartMenuShortcut = !cli.NoShortcuts && (cli.CreateStartMenuShortcut ?? true),
                    RegisterPdfAssociation = !cli.NoAssoc && (cli.RegisterPdfAssociation ?? true),
                    RegisterExplorerContextMenu = !cli.NoAssoc && (cli.RegisterExplorerContextMenu ?? true),
                    RegisterAppsAndFeatures = cli.RegisterAppsAndFeatures ?? true,
                    IsVietnamese = cli.IsVietnamese ?? true
                };

                if (InstallEngineService.RequiresElevation(opts.Scope, opts.InstallDir))
                {
                    var (launched, exitCode) = InstallEngineService.TryRelaunchElevated(
                        opts,
                        isDarkTheme: cli.IsDarkTheme ?? true,
                        silent: true,
                        waitForExit: true);
                    return launched ? exitCode : 740; // ERROR_ELEVATION_REQUIRED
                }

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
