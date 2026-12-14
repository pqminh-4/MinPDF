using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Text;
using System.Threading;
using Microsoft.Win32;
using MinPDF.Setup.Models;

namespace MinPDF.Setup.Services;

/// <summary>
/// Pure .NET + Win32 COM/Registry Windows OS integration service:
/// - STA-safe Start Menu &amp; Desktop .lnk shortcuts via IShellLinkW + IPersistFile
/// - Windows Apps &amp; Features Uninstall entry with explicit `--scope` preservation
/// - App Paths\MinPDF.exe registration &amp; .pdf File Association (ProgID, OpenWithProgids REG_NONE, DefaultIcon, Capabilities)
/// - Localized File Explorer right-click context menu &amp; legacy Tauri v1.x detection
/// </summary>
[SupportedOSPlatform("windows")]
public static class WindowsIntegrationService
{
    public const string ProductName = "MinPDF Studio";
    public static string ProductVersion { get; } = ResolveAssemblyVersion();
    public const string Publisher = "MinPDF Studio";
    public const string UninstallKeyName = "MinPDFNative";
    public const string ProgId = "MinPDF.Document";
    private const string UninstallSubKeyPath = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\" + UninstallKeyName;
    private const string AppPathsSubKey = @"Software\Microsoft\Windows\CurrentVersion\App Paths\MinPDF.exe";
    private const string ContextMenuSubKey = @"Software\Classes\SystemFileAssociations\.pdf\shell\OpenWithMinPDF";
    private const string CapabilitiesSubKey = @"Software\MinPDF\Capabilities";

    private static string ResolveAssemblyVersion()
    {
        var infoVer = Assembly.GetExecutingAssembly()
            .GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion;
        if (!string.IsNullOrWhiteSpace(infoVer))
        {
            int plus = infoVer.IndexOf('+');
            return plus > 0 ? infoVer[..plus] : infoVer;
        }
        var v = Assembly.GetExecutingAssembly().GetName().Version;
        return v != null ? $"{v.Major}.{v.Minor}.{Math.Max(0, v.Build)}" : "2.1.1";
    }

    public static ExistingInstallInfo? DetectExistingInstall()
    {
        if (!OperatingSystem.IsWindows()) return null;

        // Check Native 2.0 installs first (Per-User then Per-Machine)
        var userInfo = TryReadUninstallEntry(Registry.CurrentUser, InstallScope.CurrentUser);
        if (userInfo != null) return userInfo;
        var machineInfo = TryReadUninstallEntry(Registry.LocalMachine, InstallScope.AllUsers);
        if (machineInfo != null) return machineInfo;

        // Also detect legacy Tauri v1.x installations so upgrade banner warns/guides user cleanly
        var legacyUser = TryDetectLegacyTauriInstall(Registry.CurrentUser, InstallScope.CurrentUser);
        if (legacyUser != null) return legacyUser;
        return TryDetectLegacyTauriInstall(Registry.LocalMachine, InstallScope.AllUsers);
    }

    private static ExistingInstallInfo? TryReadUninstallEntry(RegistryKey root, InstallScope scope)
    {
        try
        {
            using var key = root.OpenSubKey(UninstallSubKeyPath);
            if (key == null) return null;
            string loc = key.GetValue("InstallLocation") as string ?? string.Empty;
            string ver = key.GetValue("DisplayVersion") as string ?? ProductVersion;
            if (string.IsNullOrWhiteSpace(loc)) return null;
            if (!File.Exists(Path.Combine(loc, "MinPDF.exe"))) return null;
            return new ExistingInstallInfo
            {
                Version = ver,
                InstallLocation = loc,
                Scope = scope,
                IsLegacyTauri = false
            };
        }
        catch
        {
            return null;
        }
    }

    private static ExistingInstallInfo? TryDetectLegacyTauriInstall(RegistryKey root, InstallScope scope)
    {
        try
        {
            using var uninstRoot = root.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Uninstall");
            if (uninstRoot == null) return null;
            foreach (var subName in uninstRoot.GetSubKeyNames())
            {
                if (subName.Equals(UninstallKeyName, StringComparison.OrdinalIgnoreCase)) continue;
                using var sub = uninstRoot.OpenSubKey(subName);
                if (sub == null) continue;
                string disp = sub.GetValue("DisplayName") as string ?? string.Empty;
                string pub = sub.GetValue("Publisher") as string ?? string.Empty;
                if (disp.StartsWith("MinPDF", StringComparison.OrdinalIgnoreCase) ||
                    pub.Equals(Publisher, StringComparison.OrdinalIgnoreCase))
                {
                    string loc = sub.GetValue("InstallLocation") as string ?? string.Empty;
                    string ver = sub.GetValue("DisplayVersion") as string ?? "1.2.0";
                    if (!string.IsNullOrWhiteSpace(loc) && Directory.Exists(loc))
                    {
                        return new ExistingInstallInfo
                        {
                            Version = ver,
                            InstallLocation = loc,
                            Scope = scope,
                            IsLegacyTauri = true
                        };
                    }
                }
            }
        }
        catch { }
        return null;
    }

    public static void RegisterInstallation(InstallOptions opts, long totalInstalledBytes)
    {
        if (!OperatingSystem.IsWindows()) return;

        string exePath = Path.Combine(opts.InstallDir, "MinPDF.exe");
        string uninstallExe = Path.Combine(opts.InstallDir, "MinPDF-Uninstall.exe");
        string scopeArg = opts.Scope == InstallScope.AllUsers ? "machine" : "user";
        var root = opts.Scope == InstallScope.AllUsers ? Registry.LocalMachine : Registry.CurrentUser;

        string shortcutDesc = opts.IsVietnamese
            ? "MinPDF Studio — Trình đọc & chỉnh sửa PDF Native"
            : "MinPDF Studio — Native PDF Reader & Pro Editor";
        string progFriendly = opts.IsVietnamese
            ? "Tài liệu PDF (MinPDF Studio)"
            : "PDF Document (MinPDF Studio)";
        string contextMenuLabel = opts.IsVietnamese
            ? "Mở bằng MinPDF"
            : "Open with MinPDF";

        // 1. Start Menu Shortcut (create or remove cleanly if unchecked on upgrade)
        string startDir = opts.Scope == InstallScope.AllUsers
            ? Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms)
            : Environment.GetFolderPath(Environment.SpecialFolder.Programs);
        string appFolder = Path.Combine(startDir, ProductName);
        if (opts.CreateStartMenuShortcut)
        {
            Directory.CreateDirectory(appFolder);
            CreateShortcutStaSafe(
                Path.Combine(appFolder, "MinPDF.lnk"),
                exePath,
                opts.InstallDir,
                shortcutDesc,
                exePath);
        }
        else
        {
            TryDeleteDir(appFolder);
        }

        // 2. Desktop Shortcut (create or remove cleanly if unchecked on upgrade)
        string desktopDir = opts.Scope == InstallScope.AllUsers
            ? Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory)
            : Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        string desktopLnk = Path.Combine(desktopDir, "MinPDF.lnk");
        if (opts.CreateDesktopShortcut)
        {
            CreateShortcutStaSafe(desktopLnk, exePath, opts.InstallDir, shortcutDesc, exePath);
        }
        else
        {
            TryDeleteFile(desktopLnk);
        }

        // 3. App Paths\MinPDF.exe (enables Win+R "MinPDF" and ShellExecute discovery)
        using (var appPathKey = root.CreateSubKey(AppPathsSubKey, writable: true))
        {
            appPathKey.SetValue(string.Empty, exePath);
            appPathKey.SetValue("Path", opts.InstallDir);
        }

        // 4. Windows Apps & Features Uninstall Registry Entry (explicitly embeds --scope!)
        if (opts.RegisterAppsAndFeatures)
        {
            using var key = root.CreateSubKey(UninstallSubKeyPath, writable: true);
            key.SetValue("DisplayName", ProductName);
            key.SetValue("DisplayVersion", ProductVersion);
            key.SetValue("Publisher", Publisher);
            key.SetValue("DisplayIcon", $"\"{exePath}\",0");
            key.SetValue("InstallLocation", opts.InstallDir);
            key.SetValue("InstallDate", DateTime.Now.ToString("yyyyMMdd"));
            key.SetValue("EstimatedSize", (int)Math.Max(1024, totalInstalledBytes / 1024), RegistryValueKind.DWord);
            key.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            key.SetValue("UninstallString", $"\"{uninstallExe}\" --uninstall --scope {scopeArg}");
            key.SetValue("QuietUninstallString", $"\"{uninstallExe}\" --uninstall --scope {scopeArg} --silent");
            key.SetValue("InstallScope", scopeArg);
        }

        // 5. .pdf File Association (ProgID, OpenWithProgids REG_NONE, Applications + DefaultIcon, Capabilities)
        if (opts.RegisterPdfAssociation)
        {
            using (var progKey = root.CreateSubKey($@"Software\Classes\{ProgId}", writable: true))
            {
                progKey.SetValue(string.Empty, progFriendly);
                progKey.SetValue("FriendlyTypeName", "MinPDF Studio PDF Document");
                using var iconKey = progKey.CreateSubKey("DefaultIcon", writable: true);
                iconKey.SetValue(string.Empty, $"\"{exePath}\",0");
                using var cmdKey = progKey.CreateSubKey(@"shell\open\command", writable: true);
                cmdKey.SetValue(string.Empty, $"\"{exePath}\" \"%1\"");
            }

            using (var openWithKey = root.CreateSubKey(@"Software\Classes\.pdf\OpenWithProgids", writable: true))
            {
                openWithKey.SetValue(ProgId, Array.Empty<byte>(), RegistryValueKind.None);
            }

            using (var appKey = root.CreateSubKey(@"Software\Classes\Applications\MinPDF.exe", writable: true))
            {
                appKey.SetValue("FriendlyAppName", ProductName);
                using var appIcon = appKey.CreateSubKey("DefaultIcon", writable: true);
                appIcon.SetValue(string.Empty, $"\"{exePath}\",0");
                using var supp = appKey.CreateSubKey("SupportedTypes", writable: true);
                supp.SetValue(".pdf", string.Empty);
                using var cmd = appKey.CreateSubKey(@"shell\open\command", writable: true);
                cmd.SetValue(string.Empty, $"\"{exePath}\" \"%1\"");
            }

            using (var capKey = root.CreateSubKey(CapabilitiesSubKey, writable: true))
            {
                capKey.SetValue("ApplicationName", ProductName);
                capKey.SetValue("ApplicationDescription", "MinPDF Studio — Native PDF Reader & Pro Editor");
                using var fa = capKey.CreateSubKey("FileAssociations", writable: true);
                fa.SetValue(".pdf", ProgId);
            }

            using (var regApps = root.CreateSubKey(@"Software\RegisteredApplications", writable: true))
            {
                regApps.SetValue(ProductName, CapabilitiesSubKey);
            }
        }
        else
        {
            UnregisterPdfAssociationKeys(root);
        }

        // 6. Explorer Right-Click Context Menu on .pdf files
        if (opts.RegisterExplorerContextMenu)
        {
            using var ctxKey = root.CreateSubKey(ContextMenuSubKey, writable: true);
            ctxKey.SetValue(string.Empty, contextMenuLabel);
            ctxKey.SetValue("Icon", $"\"{exePath}\",0");
            using var cmdKey = ctxKey.CreateSubKey("command", writable: true);
            cmdKey.SetValue(string.Empty, $"\"{exePath}\" \"%1\"");
        }
        else
        {
            TryDeleteSubKeyTree(root, ContextMenuSubKey);
        }

        NotifyShellAssociationsChanged();
    }

    private static void UnregisterPdfAssociationKeys(RegistryKey root)
    {
        TryDeleteSubKeyTree(root, $@"Software\Classes\{ProgId}");
        TryDeleteSubKeyTree(root, @"Software\Classes\Applications\MinPDF.exe");
        TryDeleteSubKeyTree(root, @"Software\MinPDF");

        try
        {
            using var openWith = root.OpenSubKey(@"Software\Classes\.pdf\OpenWithProgids", writable: true);
            openWith?.DeleteValue(ProgId, throwOnMissingValue: false);
        }
        catch { }

        try
        {
            using var regApps = root.OpenSubKey(@"Software\RegisteredApplications", writable: true);
            regApps?.DeleteValue(ProductName, throwOnMissingValue: false);
        }
        catch { }
    }

    public static void UnregisterInstallation(InstallScope scope)
    {
        if (!OperatingSystem.IsWindows()) return;

        var root = scope == InstallScope.AllUsers ? Registry.LocalMachine : Registry.CurrentUser;

        // 1. Remove Start Menu & Desktop Shortcuts
        TryDeleteFile(Path.Combine(
            scope == InstallScope.AllUsers
                ? Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory)
                : Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
            "MinPDF.lnk"));

        string startDir = scope == InstallScope.AllUsers
            ? Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms)
            : Environment.GetFolderPath(Environment.SpecialFolder.Programs);
        TryDeleteDir(Path.Combine(startDir, ProductName));

        // 2. Clean Registry keys safely
        TryDeleteSubKeyTree(root, UninstallSubKeyPath);
        TryDeleteSubKeyTree(root, AppPathsSubKey);
        TryDeleteSubKeyTree(root, ContextMenuSubKey);
        UnregisterPdfAssociationKeys(root);

        NotifyShellAssociationsChanged();
    }

    /// <summary>
    /// Ensures COM ShellLinkCoClass is invoked on an STA thread (safe even when called from Task.Run MTA threads).
    /// </summary>
    public static void CreateShortcutStaSafe(string shortcutPath, string targetExe, string workingDir, string description, string iconLocation)
    {
        if (Thread.CurrentThread.GetApartmentState() == ApartmentState.STA)
        {
            CreateShortcut(shortcutPath, targetExe, workingDir, description, iconLocation);
            return;
        }

        Exception? threadEx = null;
        var sta = new Thread(() =>
        {
            try
            {
                CreateShortcut(shortcutPath, targetExe, workingDir, description, iconLocation);
            }
            catch (Exception ex)
            {
                threadEx = ex;
            }
        });
        sta.SetApartmentState(ApartmentState.STA);
        sta.Start();
        sta.Join();
        if (threadEx != null)
            throw threadEx;
    }

    public static void CreateShortcut(string shortcutPath, string targetExe, string workingDir, string description, string iconLocation)
    {
        var link = (IShellLinkW)new ShellLinkCoClass();
        try
        {
            link.SetPath(targetExe);
            link.SetWorkingDirectory(workingDir);
            link.SetDescription(description);
            link.SetIconLocation(iconLocation, 0);
            var file = (IPersistFile)link;
            file.Save(shortcutPath, false);
        }
        finally
        {
            if (Marshal.IsComObject(link))
                Marshal.ReleaseComObject(link);
        }
    }

    private static void TryDeleteFile(string path)
    {
        try { if (File.Exists(path)) File.Delete(path); } catch { }
    }

    private static void TryDeleteDir(string path)
    {
        try { if (Directory.Exists(path)) Directory.Delete(path, recursive: true); } catch { }
    }

    private static void TryDeleteSubKeyTree(RegistryKey root, string subKey)
    {
        try { root.DeleteSubKeyTree(subKey, throwOnMissingSubKey: false); } catch { }
    }

    private static void NotifyShellAssociationsChanged()
    {
        try
        {
            SHChangeNotify(0x08000000, 0x0000, IntPtr.Zero, IntPtr.Zero);
        }
        catch { }
    }

    [DllImport("shell32.dll")]
    private static extern void SHChangeNotify(uint wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);

    [ComImport]
    [Guid("00021401-0000-0000-C000-000000000046")]
    private class ShellLinkCoClass { }

    [ComImport]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    [Guid("000214F9-0000-0000-C000-000000000046")]
    private interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszFile, int cchMaxPath, IntPtr pfd, uint fFlags);
        void GetIDList(out IntPtr ppidl);
        void SetIDList(IntPtr pidl);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszName, int cchMaxName);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string pszName);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszDir, int cchMaxPath);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string pszDir);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszArgs, int cchMaxPath);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string pszArgs);
        void GetHotkey(out ushort pwHotkey);
        void SetHotkey(ushort wHotkey);
        void GetShowCmd(out int piShowCmd);
        void SetShowCmd(int iShowCmd);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszIconPath, int cchIconPath, out int piIcon);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string pszIconPath, int iIcon);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string pszPathRel, uint dwReserved);
        void Resolve(IntPtr hwnd, uint fFlags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string pszFile);
    }

    [ComImport]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    [Guid("0000010b-0000-0000-C000-000000000046")]
    private interface IPersistFile
    {
        void GetClassID(out Guid pClassID);
        [PreserveSig] int IsDirty();
        void Load([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, uint dwMode);
        void Save([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, [MarshalAs(UnmanagedType.Bool)] bool fRemember);
        void SaveCompleted([MarshalAs(UnmanagedType.LPWStr)] string pszFileName);
        void GetCurFile([MarshalAs(UnmanagedType.LPWStr)] out string ppszFileName);
    }
}
