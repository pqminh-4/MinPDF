using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Security.Principal;
using System.Threading;
using System.Threading.Tasks;
using MinPDF.Setup.Models;

namespace MinPDF.Setup.Services;

/// <summary>
/// Core transactional installation, upgrade, UAC elevation, and self-removing uninstaller engine.
/// Copies the shared .NET 10 + Avalonia + Skia + PDFium + Rust payload cleanly and registers
/// MinPDF.Setup.exe as MinPDF-Uninstall.exe inside the target folder (~450 KB incremental footprint).
/// </summary>
public static class InstallEngineService
{
    public const int EstimatedInstallSizeMb = 115;

    public static string GetDefaultInstallDir(InstallScope scope)
    {
        if (scope == InstallScope.AllUsers)
        {
            string progFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
            return Path.Combine(progFiles, "MinPDF");
        }
        string localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        return Path.Combine(localAppData, "Programs", "MinPDF");
    }

    public static InstallScope InferScopeFromPath(string path)
    {
        string progFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
        string progFilesX86 = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86);
        if ((!string.IsNullOrEmpty(progFiles) && path.StartsWith(progFiles, StringComparison.OrdinalIgnoreCase)) ||
            (!string.IsNullOrEmpty(progFilesX86) && path.StartsWith(progFilesX86, StringComparison.OrdinalIgnoreCase)))
        {
            return InstallScope.AllUsers;
        }
        return InstallScope.CurrentUser;
    }

    public static bool IsRunningAsAdministrator()
    {
        if (!OperatingSystem.IsWindows()) return false;
        try
        {
            using var identity = WindowsIdentity.GetCurrent();
            var principal = new WindowsPrincipal(identity);
            return principal.IsInRole(WindowsBuiltInRole.Administrator);
        }
        catch
        {
            return false;
        }
    }

    public static bool RequiresElevation(InstallScope scope, string installDir)
    {
        if (IsRunningAsAdministrator()) return false;
        if (scope == InstallScope.AllUsers) return true;
        if (InferScopeFromPath(installDir) == InstallScope.AllUsers) return true;

        // Probe writability safely if target parent exists
        try
        {
            string probeDir = installDir;
            while (!Directory.Exists(probeDir))
            {
                var parent = Path.GetDirectoryName(probeDir);
                if (string.IsNullOrEmpty(parent) || parent == probeDir) break;
                probeDir = parent;
            }
            if (Directory.Exists(probeDir))
            {
                string testFile = Path.Combine(probeDir, $".minpdf_probe_{Guid.NewGuid():N}");
                File.WriteAllText(testFile, "ok");
                File.Delete(testFile);
            }
            return false;
        }
        catch (UnauthorizedAccessException)
        {
            return true;
        }
        catch
        {
            return false;
        }
    }

    public static (long FreeBytes, string Formatted, bool IsLow) QueryDriveSpace(string targetPath)
    {
        try
        {
            string? root = Path.GetPathRoot(Path.GetFullPath(targetPath));
            if (!string.IsNullOrEmpty(root))
            {
                var di = new DriveInfo(root);
                if (di.IsReady)
                {
                    long free = di.AvailableFreeSpace;
                    string label = free >= 1024L * 1024 * 1024
                        ? $"{free / (1024.0 * 1024.0 * 1024.0):0.0} GB"
                        : $"{free / (1024.0 * 1024.0):0} MB";
                    bool low = free < (EstimatedInstallSizeMb + 150) * 1024L * 1024L;
                    return (free, label, low);
                }
            }
        }
        catch { }
        return (0, "—", false);
    }

    public static bool TryRelaunchElevated(InstallOptions opts)
    {
        string selfExe = Environment.ProcessPath ?? Path.Combine(AppContext.BaseDirectory, "MinPDF.Setup.exe");
        var args = new List<string>
        {
            "--elevated",
            "--payload-dir", Quote(opts.PayloadDir),
            "--install-dir", Quote(opts.InstallDir),
            "--scope", opts.Scope == InstallScope.AllUsers ? "machine" : "user",
            "--desktop", opts.CreateDesktopShortcut ? "true" : "false",
            "--assoc", opts.RegisterPdfAssociation ? "true" : "false",
            "--context-menu", opts.RegisterExplorerContextMenu ? "true" : "false"
        };

        var psi = new ProcessStartInfo
        {
            FileName = selfExe,
            Arguments = string.Join(" ", args),
            UseShellExecute = true,
            Verb = "runas"
        };

        try
        {
            Process.Start(psi);
            return true;
        }
        catch (System.ComponentModel.Win32Exception ex) when (ex.NativeErrorCode == 1223) // ERROR_CANCELLED
        {
            return false;
        }
    }

    public static string ResolveUninstallDirFromSelf()
    {
        string? exe = Environment.ProcessPath;
        if (!string.IsNullOrEmpty(exe))
            return Path.GetDirectoryName(exe) ?? AppContext.BaseDirectory;
        return AppContext.BaseDirectory;
    }

    /// <summary>
    /// If MinPDF-Uninstall.exe is launched directly from inside the installed folder,
    /// copies the shared runtime subset into a temporary folder and relaunches itself with
    /// `--uninstall-from-temp --install-dir "<dir>"` so the installed directory has ZERO locked files!
    /// </summary>
    public static bool TrySpawnTempUninstallerIfNeeded(string targetInstallDir, InstallScope scope, bool removeData, bool silent)
    {
        string selfDir = Path.GetFullPath(AppContext.BaseDirectory).TrimEnd('\\', '/');
        string normTarget = Path.GetFullPath(targetInstallDir).TrimEnd('\\', '/');

        if (!string.Equals(selfDir, normTarget, StringComparison.OrdinalIgnoreCase))
            return false;

        string tempUninst = Path.Combine(Path.GetTempPath(), $"MinPDF-Uninstall-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempUninst);

        foreach (var file in Directory.EnumerateFiles(selfDir, "*", SearchOption.TopDirectoryOnly))
        {
            string name = Path.GetFileName(file);
            // Skip large non-UI native engines not needed for Uninstall UI (pdfium.dll, minpdf_core.dll)
            if (name.Equals("pdfium.dll", StringComparison.OrdinalIgnoreCase) ||
                name.Equals("minpdf_core.dll", StringComparison.OrdinalIgnoreCase) ||
                name.Equals("MinPDF.exe", StringComparison.OrdinalIgnoreCase) ||
                name.Equals("MinPDF.dll", StringComparison.OrdinalIgnoreCase))
            {
                continue;
            }
            File.Copy(file, Path.Combine(tempUninst, name), overwrite: true);
        }

        string tempExe = Path.Combine(tempUninst, "MinPDF-Uninstall.exe");
        if (!File.Exists(tempExe))
            tempExe = Path.Combine(tempUninst, "MinPDF.Setup.exe");

        bool needsAdmin = RequiresElevation(scope, targetInstallDir);
        var args = new List<string>
        {
            "--uninstall-from-temp",
            "--install-dir", Quote(targetInstallDir),
            "--scope", scope == InstallScope.AllUsers ? "machine" : "user"
        };
        if (removeData) args.Add("--remove-data");
        if (silent) args.Add("--silent");

        var psi = new ProcessStartInfo
        {
            FileName = tempExe,
            Arguments = string.Join(" ", args),
            UseShellExecute = needsAdmin,
            Verb = needsAdmin ? "runas" : string.Empty
        };

        Process.Start(psi);
        return true;
    }

    public static async Task<long> RunInstallAsync(
        InstallOptions opts,
        IProgress<InstallProgressReport>? progress,
        CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(opts.InstallDir))
            throw new ArgumentException("InstallDir cannot be empty.");

        string payloadDir = Path.GetFullPath(opts.PayloadDir);
        string destDir = Path.GetFullPath(opts.InstallDir);

        // Step 1: Close running MinPDF instances cleanly
        progress?.Report(new InstallProgressReport(8, 0, "StepCheck"));
        await CloseRunningMinPdfAsync(destDir, ct);
        await Task.Delay(120, ct);

        // Step 2: Prepare destination directory
        progress?.Report(new InstallProgressReport(18, 1, "StepPrepare"));
        Directory.CreateDirectory(destDir);

        // Collect payload files (exclude temp marker `.ready`)
        var sourceFiles = Directory.EnumerateFiles(payloadDir, "*", SearchOption.AllDirectories)
            .Where(f => !Path.GetFileName(f).Equals(".ready", StringComparison.OrdinalIgnoreCase) &&
                        !f.EndsWith(".pdb", StringComparison.OrdinalIgnoreCase))
            .ToList();

        if (sourceFiles.Count == 0)
            throw new InvalidOperationException($"Payload directory contains no installable files: {payloadDir}");

        // Step 3: Copy files smoothly with real percentage progress (20% -> 82%)
        long totalBytes = 0;
        for (int i = 0; i < sourceFiles.Count; i++)
        {
            ct.ThrowIfCancellationRequested();
            string src = sourceFiles[i];
            string rel = Path.GetRelativePath(payloadDir, src);

            // Install MinPDF.Setup.exe under its dedicated Uninstaller name inside target dir!
            if (rel.Equals("MinPDF.Setup.exe", StringComparison.OrdinalIgnoreCase))
                rel = "MinPDF-Uninstall.exe";

            string dst = Path.Combine(destDir, rel);
            string? dstParent = Path.GetDirectoryName(dst);
            if (!string.IsNullOrEmpty(dstParent))
                Directory.CreateDirectory(dstParent);

            await CopyFileWithRetryAsync(src, dst, ct);
            totalBytes += new FileInfo(dst).Length;

            int pct = 20 + (int)Math.Round((i + 1) * 62.0 / sourceFiles.Count);
            if (i % 4 == 0 || i == sourceFiles.Count - 1)
            {
                progress?.Report(new InstallProgressReport(pct, 2, "StepCopy", Path.GetFileName(dst)));
            }
        }

        // Step 4: Register Windows shortcuts, Apps & Features, .pdf file association & Explorer context menu
        progress?.Report(new InstallProgressReport(88, 3, "StepIntegrate"));
        if (OperatingSystem.IsWindows())
        {
            WindowsIntegrationService.RegisterInstallation(opts, totalBytes);
        }
        await Task.Delay(140, ct);

        // Step 5: Verify critical binaries exist
        progress?.Report(new InstallProgressReport(96, 4, "StepVerify"));
        string mainExe = Path.Combine(destDir, "MinPDF.exe");
        if (!File.Exists(mainExe))
        {
            throw new FileNotFoundException("Verification failed: MinPDF.exe was not found after installation.", mainExe);
        }

        progress?.Report(new InstallProgressReport(100, 4, "StepVerify"));
        return totalBytes;
    }

    public static async Task RunUninstallAsync(
        string installDir,
        InstallScope scope,
        bool removeUserData,
        IProgress<InstallProgressReport>? progress,
        CancellationToken ct)
    {
        // Step 1: Close running MinPDF instances
        progress?.Report(new InstallProgressReport(15, 0, "StepUninstallClose"));
        await CloseRunningMinPdfAsync(installDir, ct);
        await Task.Delay(120, ct);

        // Step 2: Unregister Windows shortcuts & Registry
        progress?.Report(new InstallProgressReport(45, 1, "StepUninstallReg"));
        if (OperatingSystem.IsWindows())
        {
            WindowsIntegrationService.UnregisterInstallation(scope);
        }
        await Task.Delay(120, ct);

        // Step 3: Remove installed files cleanly
        progress?.Report(new InstallProgressReport(75, 2, "StepUninstallFiles"));
        if (Directory.Exists(installDir))
        {
            for (int attempt = 0; attempt < 5; attempt++)
            {
                try
                {
                    Directory.Delete(installDir, recursive: true);
                    break;
                }
                catch
                {
                    await Task.Delay(250, ct);
                }
            }
        }

        if (removeUserData)
        {
            string appData = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "MinPDF");
            try
            {
                if (Directory.Exists(appData)) Directory.Delete(appData, recursive: true);
            }
            catch { }
        }

        progress?.Report(new InstallProgressReport(100, 2, "StepUninstallFiles"));
    }

    /// <summary>
    /// Schedules clean background deletion of the temporary uninstaller folder right after this process exits.
    /// </summary>
    public static void ScheduleTempSelfCleanupIfTemp()
    {
        try
        {
            string dir = Path.GetFullPath(AppContext.BaseDirectory).TrimEnd('\\', '/');
            string tempRoot = Path.GetFullPath(Path.GetTempPath()).TrimEnd('\\', '/');
            if (!dir.StartsWith(tempRoot, StringComparison.OrdinalIgnoreCase)) return;
            if (!Path.GetFileName(dir).StartsWith("MinPDF-Uninstall-", StringComparison.OrdinalIgnoreCase)) return;

            Process.Start(new ProcessStartInfo
            {
                FileName = "cmd.exe",
                Arguments = $"/c ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{dir}\"",
                CreateNoWindow = true,
                UseShellExecute = false
            });
        }
        catch { }
    }

    private static async Task CloseRunningMinPdfAsync(string targetDir, CancellationToken ct)
    {
        try
        {
            var procs = Process.GetProcessesByName("MinPDF");
            foreach (var p in procs)
            {
                try
                {
                    string? path = p.MainModule?.FileName;
                    bool sameDir = string.IsNullOrEmpty(path) ||
                                   path.StartsWith(targetDir, StringComparison.OrdinalIgnoreCase);
                    if (!sameDir) continue;

                    p.CloseMainWindow();
                    if (!p.WaitForExit(3000))
                    {
                        p.Kill(entireProcessTree: true);
                        p.WaitForExit(2000);
                    }
                }
                catch { }
                finally
                {
                    p.Dispose();
                }
            }
        }
        catch { }
        await Task.CompletedTask;
    }

    private static async Task CopyFileWithRetryAsync(string src, string dst, CancellationToken ct)
    {
        Exception? last = null;
        for (int attempt = 0; attempt < 5; attempt++)
        {
            ct.ThrowIfCancellationRequested();
            try
            {
                File.Copy(src, dst, overwrite: true);
                return;
            }
            catch (IOException ex)
            {
                last = ex;
                await Task.Delay(180 * (attempt + 1), ct);
            }
        }
        throw last ?? new IOException($"Failed to copy {src} to {dst}");
    }

    private static string Quote(string s) => $"\"{s.Replace("\"", "\\\"")}\"";
}
