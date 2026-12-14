using System;
using Avalonia;
using MinPDF.Native.Services;

namespace MinPDF.Native;

internal static class Program
{
    public static string[] StartupArgs { get; private set; } = Array.Empty<string>();
    internal static SingleInstanceIpcService? IpcService { get; private set; }

    [STAThread]
    public static void Main(string[] args)
    {
        StartupArgs = args;

        bool bypassSingleInstance = Array.IndexOf(args, "--capture-preview") >= 0
            || Array.IndexOf(args, "--new-instance") >= 0;

        if (!bypassSingleInstance)
        {
            var ipc = new SingleInstanceIpcService();
            if (!ipc.TryAcquirePrimary())
            {
                // Forward CLI PDF path(s) to the already-running instance and exit cleanly!
                if (SingleInstanceIpcService.TryForwardArgsToPrimary(args))
                {
                    ipc.Dispose();
                    return;
                }
                ipc.Dispose();
            }
            else
            {
                IpcService = ipc;
            }
        }

        try
        {
            BuildAvaloniaApp().StartWithClassicDesktopLifetime(args);
        }
        finally
        {
            IpcService?.Dispose();
            IpcService = null;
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
