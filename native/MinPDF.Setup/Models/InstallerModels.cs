using System;

namespace MinPDF.Setup.Models;

public enum InstallScope
{
    CurrentUser,
    AllUsers
}

public enum SetupScreenState
{
    Express,
    Installing,
    Completed,
    UninstallConfirm,
    Uninstalling,
    UninstallCompleted,
    Error
}

public sealed class InstallOptions
{
    public string PayloadDir { get; set; } = AppContext.BaseDirectory;
    public string InstallDir { get; set; } = string.Empty;
    public InstallScope Scope { get; set; } = InstallScope.CurrentUser;
    public bool CreateDesktopShortcut { get; set; } = true;
    public bool CreateStartMenuShortcut { get; set; } = true;
    public bool RegisterPdfAssociation { get; set; } = true;
    public bool RegisterExplorerContextMenu { get; set; } = true;
    public bool RegisterAppsAndFeatures { get; set; } = true;
}

public sealed class ExistingInstallInfo
{
    public string Version { get; init; } = string.Empty;
    public string InstallLocation { get; init; } = string.Empty;
    public InstallScope Scope { get; init; } = InstallScope.CurrentUser;
}

public sealed record InstallProgressReport(
    int Percent,
    int StepIndex,
    string StatusKey,
    string? Detail = null);

public sealed class SetupCliArgs
{
    public string? PayloadDir { get; set; }
    public string? SourceExe { get; set; }
    public string? InstallDir { get; set; }
    public InstallScope? Scope { get; set; }
    public bool Silent { get; set; }
    public bool Elevated { get; set; }
    public bool Uninstall { get; set; }
    public bool UninstallFromTemp { get; set; }
    public bool RemoveUserData { get; set; }
    public bool NoShortcuts { get; set; }
    public bool NoAssoc { get; set; }
    public bool? CreateDesktopShortcut { get; set; }
    public bool? RegisterPdfAssociation { get; set; }
    public bool? RegisterExplorerContextMenu { get; set; }
    public string? CapturePreviewDir { get; set; }

    public static SetupCliArgs Parse(string[] args)
    {
        var result = new SetupCliArgs();
        for (int i = 0; i < args.Length; i++)
        {
            string a = args[i].Trim();
            string low = a.ToLowerInvariant();
            string? NextVal() => (i + 1 < args.Length) ? args[++i] : null;

            switch (low)
            {
                case "--payload-dir":
                    result.PayloadDir = NextVal();
                    break;
                case "--source-exe":
                    result.SourceExe = NextVal();
                    break;
                case "--install-dir":
                case "/d":
                    result.InstallDir = NextVal();
                    break;
                case "--scope":
                    var s = NextVal()?.Trim().ToLowerInvariant();
                    if (s is "machine" or "allusers" or "all") result.Scope = InstallScope.AllUsers;
                    else if (s is "user" or "currentuser") result.Scope = InstallScope.CurrentUser;
                    break;
                case "--silent":
                case "/s":
                case "-s":
                    result.Silent = true;
                    break;
                case "--elevated":
                    result.Elevated = true;
                    break;
                case "--uninstall":
                case "/uninstall":
                    result.Uninstall = true;
                    break;
                case "--uninstall-from-temp":
                    result.Uninstall = true;
                    result.UninstallFromTemp = true;
                    break;
                case "--remove-data":
                    result.RemoveUserData = true;
                    break;
                case "--no-shortcuts":
                    result.NoShortcuts = true;
                    break;
                case "--no-assoc":
                    result.NoAssoc = true;
                    break;
                case "--desktop":
                    result.CreateDesktopShortcut = ParseBool(NextVal(), true);
                    break;
                case "--assoc":
                    result.RegisterPdfAssociation = ParseBool(NextVal(), true);
                    break;
                case "--context-menu":
                    result.RegisterExplorerContextMenu = ParseBool(NextVal(), true);
                    break;
                case "--capture-preview":
                    result.CapturePreviewDir = NextVal();
                    break;
            }
        }
        return result;
    }

    private static bool ParseBool(string? v, bool fallback) =>
        v?.Trim().ToLowerInvariant() switch
        {
            "1" or "true" or "yes" or "on" => true,
            "0" or "false" or "no" or "off" => false,
            _ => fallback
        };
}
