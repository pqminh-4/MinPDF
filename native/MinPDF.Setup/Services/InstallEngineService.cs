using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.Versioning;
using System.Security.Principal;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using MinPDF.Setup.Models;

namespace MinPDF.Setup.Services;

/// <summary>
/// Hardened transactional installation, upgrade, UAC elevation, rollback, and manifest-safe uninstaller engine.
/// </summary>
[SupportedOSPlatform("windows")]
public static class InstallEngineService
{
    public const int EstimatedInstallSizeMb = 115;
    public const int ExitElevationHandoff = 99;
    public const string ManifestFileName = ".minpdf-install-manifest.json";

    private sealed class InstallManifest
    {
        public string Version { get; set; } = WindowsIntegrationService.ProductVersion;
        public string Scope { get; set; } = "user";
        public DateTime InstalledAtUtc { get; set; } = DateTime.UtcNow;
        public List<string> Files { get; set; } = new();
    }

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
        if (string.IsNullOrWhiteSpace(path)) return InstallScope.CurrentUser;
        string progFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
        string progFilesX86 = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86);
        if ((!string.IsNullOrEmpty(progFiles) && path.StartsWith(progFiles, StringComparison.OrdinalIgnoreCase)) ||
            (!string.IsNullOrEmpty(progFilesX86) && path.StartsWith(progFilesX86, StringComparison.OrdinalIgnoreCase)))
        {
            return InstallScope.AllUsers;
        }
        return InstallScope.CurrentUser;
    }

    /// <summary>
    /// Validates that a target install or uninstall directory is safe (never a drive root,
    /// system folder, user profile/Desktop/Documents folder, or equal to the payload folder).
    /// </summary>
    public static (bool IsValid, string? Error) ValidateTargetDirectory(string? targetDir, string? payloadDir = null)
    {
        if (string.IsNullOrWhiteSpace(targetDir))
            return (false, "Install directory path cannot be empty.");

        if (targetDir.IndexOfAny(Path.GetInvalidPathChars()) >= 0)
            return (false, "Install directory contains invalid path characters.");

        string full;
        try
        {
            full = Path.GetFullPath(targetDir.Trim()).TrimEnd('\\', '/');
        }
        catch (Exception ex)
        {
            return (false, $"Invalid install directory path: {ex.Message}");
        }

        string? root = Path.GetPathRoot(full)?.TrimEnd('\\', '/');
        if (string.IsNullOrEmpty(root) || string.Equals(full, root, StringComparison.OrdinalIgnoreCase))
            return (false, "Cannot install or uninstall directly in a drive root folder.");

        var forbidden = new[]
        {
            Environment.GetFolderPath(Environment.SpecialFolder.Windows),
            Environment.GetFolderPath(Environment.SpecialFolder.System),
            Environment.GetFolderPath(Environment.SpecialFolder.SystemX86),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
            Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
            Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
            Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory),
            Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            Path.GetTempPath()
        };

        foreach (var bad in forbidden)
        {
            if (string.IsNullOrWhiteSpace(bad)) continue;
            string normBad = Path.GetFullPath(bad).TrimEnd('\\', '/');
            if (string.Equals(full, normBad, StringComparison.OrdinalIgnoreCase))
                return (false, $"Refusing unsafe system or user root directory: '{full}'.");
        }

        string winDir = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
        if (!string.IsNullOrWhiteSpace(winDir))
        {
            string normWin = Path.GetFullPath(winDir).TrimEnd('\\', '/') + Path.DirectorySeparatorChar;
            if ((full + Path.DirectorySeparatorChar).StartsWith(normWin, StringComparison.OrdinalIgnoreCase))
                return (false, $"Refusing to install inside Windows directory: '{full}'.");
        }

        if (!string.IsNullOrWhiteSpace(payloadDir))
        {
            string normPayload = Path.GetFullPath(payloadDir.Trim()).TrimEnd('\\', '/');
            if (string.Equals(full, normPayload, StringComparison.OrdinalIgnoreCase) ||
                (full + Path.DirectorySeparatorChar).StartsWith(normPayload + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
            {
                return (false, "Install directory cannot be the same as or inside the temporary payload folder.");
            }
        }

        return (true, null);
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

        string? testFile = null;
        try
        {
            string probeDir = Path.GetFullPath(installDir);
            while (!Directory.Exists(probeDir))
            {
                var parent = Path.GetDirectoryName(probeDir);
                if (string.IsNullOrEmpty(parent) || parent == probeDir) break;
                probeDir = parent;
            }
            if (Directory.Exists(probeDir))
            {
                testFile = Path.Combine(probeDir, $".minpdf_probe_{Guid.NewGuid():N}");
                File.WriteAllText(testFile, "ok");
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
        finally
        {
            if (testFile != null)
            {
                try { if (File.Exists(testFile)) File.Delete(testFile); } catch { }
            }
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

    /// <summary>
    /// Relaunches Setup elevated via UAC and optionally waits for the elevated child process to complete.
    /// Waiting keeps the SFX stub alive so the extracted `%TEMP%\MinPDF-Setup-*` payload is NEVER
    /// deleted prematurely while the elevated child is copying files!
    /// </summary>
    public static (bool Launched, int ExitCode) TryRelaunchElevated(
        InstallOptions opts,
        bool isDarkTheme = true,
        bool silent = false,
        bool waitForExit = true)
    {
        string selfExe = Environment.ProcessPath ?? Path.Combine(AppContext.BaseDirectory, "MinPDF.Setup.exe");
        var effectiveScope = opts.Scope == InstallScope.AllUsers || InferScopeFromPath(opts.InstallDir) == InstallScope.AllUsers
            ? InstallScope.AllUsers
            : opts.Scope;

        var args = new List<string>
        {
            "--elevated",
            "--payload-dir", Quote(opts.PayloadDir),
            "--install-dir", Quote(opts.InstallDir),
            "--scope", effectiveScope == InstallScope.AllUsers ? "machine" : "user",
            "--desktop", opts.CreateDesktopShortcut ? "true" : "false",
            "--start-menu", opts.CreateStartMenuShortcut ? "true" : "false",
            "--assoc", opts.RegisterPdfAssociation ? "true" : "false",
            "--context-menu", opts.RegisterExplorerContextMenu ? "true" : "false",
            "--arp", opts.RegisterAppsAndFeatures ? "true" : "false",
            "--lang", opts.IsVietnamese ? "vi" : "en",
            "--dark", isDarkTheme ? "true" : "false"
        };
        if (silent) args.Add("--silent");

        var psi = new ProcessStartInfo
        {
            FileName = selfExe,
            Arguments = string.Join(" ", args),
            UseShellExecute = true,
            Verb = "runas"
        };

        try
        {
            using var proc = Process.Start(psi);
            if (proc == null) return (false, 1);
            if (waitForExit)
            {
                proc.WaitForExit();
                return (true, proc.ExitCode);
            }
            return (true, ExitElevationHandoff);
        }
        catch (Win32Exception ex) when (ex.NativeErrorCode == 1223) // ERROR_CANCELLED
        {
            return (false, 1223);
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
    /// `--uninstall-from-temp` so the installed directory has ZERO locked files!
    /// Handles UAC cancellation cleanly without crashing or leaking the temp folder.
    /// </summary>
    public static (bool HandedOff, bool Cancelled, int ExitCode) TrySpawnTempUninstallerIfNeeded(
        string targetInstallDir,
        InstallScope scope,
        bool removeData,
        bool silent,
        bool isVietnamese = true,
        bool isDarkTheme = true)
    {
        string selfDir = Path.GetFullPath(AppContext.BaseDirectory).TrimEnd('\\', '/');
        string normTarget = Path.GetFullPath(targetInstallDir).TrimEnd('\\', '/');

        if (!string.Equals(selfDir, normTarget, StringComparison.OrdinalIgnoreCase))
            return (false, false, 0);

        string tempUninst = Path.Combine(Path.GetTempPath(), $"MinPDF-Uninstall-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempUninst);

        try
        {
            foreach (var file in Directory.EnumerateFiles(selfDir, "*", SearchOption.AllDirectories))
            {
                string rel = Path.GetRelativePath(selfDir, file);
                string name = Path.GetFileName(file);
                if (name.Equals("pdfium.dll", StringComparison.OrdinalIgnoreCase) ||
                    name.Equals("minpdf_core.dll", StringComparison.OrdinalIgnoreCase) ||
                    name.Equals("MinPDF.exe", StringComparison.OrdinalIgnoreCase) ||
                    name.Equals("MinPDF.dll", StringComparison.OrdinalIgnoreCase) ||
                    name.Equals(ManifestFileName, StringComparison.OrdinalIgnoreCase))
                {
                    continue;
                }
                string dst = Path.Combine(tempUninst, rel);
                string? dstParent = Path.GetDirectoryName(dst);
                if (!string.IsNullOrEmpty(dstParent))
                    Directory.CreateDirectory(dstParent);
                File.Copy(file, dst, overwrite: true);
            }

            string tempExe = Path.Combine(tempUninst, "MinPDF-Uninstall.exe");
            if (!File.Exists(tempExe))
                tempExe = Path.Combine(tempUninst, "MinPDF.Setup.exe");

            bool needsAdmin = RequiresElevation(scope, targetInstallDir);
            var args = new List<string>
            {
                "--uninstall-from-temp",
                "--install-dir", Quote(targetInstallDir),
                "--scope", scope == InstallScope.AllUsers ? "machine" : "user",
                "--lang", isVietnamese ? "vi" : "en",
                "--dark", isDarkTheme ? "true" : "false"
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

            using var proc = Process.Start(psi);
            if (proc == null)
            {
                TryDeleteDirectoryQuiet(tempUninst);
                return (false, false, 1);
            }
            if (silent)
            {
                proc.WaitForExit();
                return (true, false, proc.ExitCode);
            }
            return (true, false, 0);
        }
        catch (Win32Exception ex) when (ex.NativeErrorCode == 1223)
        {
            TryDeleteDirectoryQuiet(tempUninst);
            return (false, true, 1223);
        }
        catch
        {
            TryDeleteDirectoryQuiet(tempUninst);
            throw;
        }
    }

    public static async Task<long> RunInstallAsync(
        InstallOptions opts,
        IProgress<InstallProgressReport>? progress,
        CancellationToken ct)
    {
        var (valid, err) = ValidateTargetDirectory(opts.InstallDir, opts.PayloadDir);
        if (!valid)
            throw new ArgumentException(err);

        var (freeBytes, _, isLow) = QueryDriveSpace(opts.InstallDir);
        if (freeBytes > 0 && freeBytes < EstimatedInstallSizeMb * 1024L * 1024L)
            throw new IOException($"Insufficient disk space on target drive (need at least {EstimatedInstallSizeMb} MB).");
        _ = isLow;

        using var mutex = new Mutex(false, @"Local\MinPDF_Studio_Setup_Lock");
        bool lockHeld = false;
        try
        {
            try { lockHeld = mutex.WaitOne(TimeSpan.FromSeconds(5)); }
            catch (AbandonedMutexException) { lockHeld = true; }
            if (!lockHeld)
                throw new InvalidOperationException("Another MinPDF Studio installation is already in progress.");

            string payloadDir = Path.GetFullPath(opts.PayloadDir);
            string destDir = Path.GetFullPath(opts.InstallDir);

            // Step 1: Close running MinPDF instances cleanly
            progress?.Report(new InstallProgressReport(8, 0, "StepCheck"));
            await CloseRunningMinPdfAsync(destDir, ct);
            await Task.Delay(120, ct);

            // Step 2: Prepare destination & backup existing install for atomic rollback on failure
            progress?.Report(new InstallProgressReport(16, 1, "StepPrepare"));
            Directory.CreateDirectory(destDir);

            InstallManifest? prevManifest = TryReadManifest(destDir);
            string backupDir = Path.Combine(Path.GetTempPath(), $"MinPDF-Rollback-{Guid.NewGuid():N}");
            bool hasBackup = false;
            var writtenFiles = new List<string>();

            var sourceFiles = Directory.EnumerateFiles(payloadDir, "*", SearchOption.AllDirectories)
                .Where(f => !Path.GetFileName(f).Equals(".ready", StringComparison.OrdinalIgnoreCase) &&
                            !f.EndsWith(".pdb", StringComparison.OrdinalIgnoreCase))
                .ToList();

            if (sourceFiles.Count == 0)
                throw new InvalidOperationException($"Payload directory contains no installable files: {payloadDir}");

            var newRelSet = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

            try
            {
                // Backup existing files that will be overwritten
                foreach (var src in sourceFiles)
                {
                    string rel = Path.GetRelativePath(payloadDir, src);
                    if (rel.Equals("MinPDF.Setup.exe", StringComparison.OrdinalIgnoreCase))
                        rel = "MinPDF-Uninstall.exe";
                    newRelSet.Add(rel);
                    string existingDst = Path.Combine(destDir, rel);
                    if (File.Exists(existingDst))
                    {
                        string bakPath = Path.Combine(backupDir, rel);
                        string? bakParent = Path.GetDirectoryName(bakPath);
                        if (!string.IsNullOrEmpty(bakParent)) Directory.CreateDirectory(bakParent);
                        File.Copy(existingDst, bakPath, overwrite: true);
                        hasBackup = true;
                    }
                }

                // Step 3: Copy files smoothly with real percentage progress (20% -> 82%)
                long totalBytes = 0;
                for (int i = 0; i < sourceFiles.Count; i++)
                {
                    ct.ThrowIfCancellationRequested();
                    string src = sourceFiles[i];
                    string rel = Path.GetRelativePath(payloadDir, src);
                    if (rel.Equals("MinPDF.Setup.exe", StringComparison.OrdinalIgnoreCase))
                        rel = "MinPDF-Uninstall.exe";

                    string dst = Path.Combine(destDir, rel);
                    string? dstParent = Path.GetDirectoryName(dst);
                    if (!string.IsNullOrEmpty(dstParent))
                        Directory.CreateDirectory(dstParent);

                    await CopyFileWithRetryAsync(src, dst, ct);
                    writtenFiles.Add(rel);
                    totalBytes += new FileInfo(dst).Length;

                    int pct = 20 + (int)Math.Round((i + 1) * 62.0 / sourceFiles.Count);
                    if (i % 4 == 0 || i == sourceFiles.Count - 1)
                    {
                        progress?.Report(new InstallProgressReport(pct, 2, "StepCopy", Path.GetFileName(dst)));
                    }
                }

                // Remove obsolete files from prior version manifest on upgrade
                if (prevManifest != null)
                {
                    foreach (var oldRel in prevManifest.Files)
                    {
                        if (!newRelSet.Contains(oldRel))
                        {
                            string oldPath = Path.Combine(destDir, oldRel);
                            try { if (File.Exists(oldPath)) File.Delete(oldPath); } catch { }
                        }
                    }
                }

                // Persist install manifest so Uninstall removes ONLY MinPDF files!
                var manifest = new InstallManifest
                {
                    Version = WindowsIntegrationService.ProductVersion,
                    Scope = opts.Scope == InstallScope.AllUsers ? "machine" : "user",
                    InstalledAtUtc = DateTime.UtcNow,
                    Files = writtenFiles
                };
                string manifestPath = Path.Combine(destDir, ManifestFileName);
                await File.WriteAllTextAsync(manifestPath, JsonSerializer.Serialize(manifest, new JsonSerializerOptions { WriteIndented = true }), ct);

                // Step 4: Register Windows shortcuts, Apps & Features, .pdf association & Explorer menu
                progress?.Report(new InstallProgressReport(88, 3, "StepIntegrate"));
                if (OperatingSystem.IsWindows())
                {
                    WindowsIntegrationService.RegisterInstallation(opts, totalBytes);
                }
                await Task.Delay(100, ct);

                // Step 5: Verify critical binaries exist
                progress?.Report(new InstallProgressReport(96, 4, "StepVerify"));
                string mainExe = Path.Combine(destDir, "MinPDF.exe");
                if (!File.Exists(mainExe))
                    throw new FileNotFoundException("Verification failed: MinPDF.exe was not found after installation.", mainExe);

                progress?.Report(new InstallProgressReport(100, 4, "StepVerify"));
                return totalBytes;
            }
            catch
            {
                // Transactional Rollback: remove newly added files and restore previous version backup!
                foreach (var rel in writtenFiles)
                {
                    string p = Path.Combine(destDir, rel);
                    try { if (File.Exists(p)) File.Delete(p); } catch { }
                }
                if (hasBackup && Directory.Exists(backupDir))
                {
                    foreach (var bak in Directory.EnumerateFiles(backupDir, "*", SearchOption.AllDirectories))
                    {
                        string rel = Path.GetRelativePath(backupDir, bak);
                        string dst = Path.Combine(destDir, rel);
                        try
                        {
                            string? dp = Path.GetDirectoryName(dst);
                            if (!string.IsNullOrEmpty(dp)) Directory.CreateDirectory(dp);
                            File.Copy(bak, dst, overwrite: true);
                        }
                        catch { }
                    }
                }
                throw;
            }
            finally
            {
                TryDeleteDirectoryQuiet(backupDir);
            }
        }
        finally
        {
            if (lockHeld)
            {
                try { mutex.ReleaseMutex(); } catch { }
            }
        }
    }

    public static async Task RunUninstallAsync(
        string installDir,
        InstallScope scope,
        bool removeUserData,
        IProgress<InstallProgressReport>? progress,
        CancellationToken ct)
    {
        var (valid, err) = ValidateTargetDirectory(installDir);
        if (!valid)
            throw new InvalidOperationException($"Unsafe uninstall path blocked: {err}");

        string fullDir = Path.GetFullPath(installDir);

        // Step 1: Close running MinPDF instances
        progress?.Report(new InstallProgressReport(15, 0, "StepUninstallClose"));
        await CloseRunningMinPdfAsync(fullDir, ct);
        await Task.Delay(120, ct);

        // Step 2: Unregister Windows shortcuts & Registry
        progress?.Report(new InstallProgressReport(45, 1, "StepUninstallReg"));
        if (OperatingSystem.IsWindows())
        {
            WindowsIntegrationService.UnregisterInstallation(scope);
        }
        await Task.Delay(100, ct);

        // Step 3: Manifest-safe file cleanup (NEVER blind recursive delete of unrelated user folders!)
        progress?.Report(new InstallProgressReport(75, 2, "StepUninstallFiles"));
        var lockedFiles = new List<string>();
        if (Directory.Exists(fullDir))
        {
            var manifest = TryReadManifest(fullDir);
            if (manifest != null && manifest.Files.Count > 0)
            {
                var toRemove = new List<string>(manifest.Files) { ManifestFileName };
                foreach (var rel in toRemove)
                {
                    ct.ThrowIfCancellationRequested();
                    string path = Path.Combine(fullDir, rel);
                    if (!File.Exists(path)) continue;
                    if (!await TryDeleteFileWithRetryAsync(path, ct))
                        lockedFiles.Add(rel);
                }
                RemoveEmptySubdirectories(fullDir);
                if (Directory.Exists(fullDir) && !Directory.EnumerateFileSystemEntries(fullDir).Any())
                {
                    await TryDeleteEmptyDirWithRetryAsync(fullDir, ct);
                }
            }
            else
            {
                // Pre-manifest legacy fallback: only allow removal if directory clearly holds MinPDF binaries
                bool looksLikeMinPdf = File.Exists(Path.Combine(fullDir, "MinPDF.exe")) ||
                                       File.Exists(Path.Combine(fullDir, "MinPDF-Uninstall.exe"));
                if (!looksLikeMinPdf)
                    throw new InvalidOperationException($"Refusing to delete directory without MinPDF binaries or install manifest: '{fullDir}'.");

                Exception? deleteErr = null;
                for (int attempt = 0; attempt < 6; attempt++)
                {
                    try
                    {
                        Directory.Delete(fullDir, recursive: true);
                        deleteErr = null;
                        break;
                    }
                    catch (Exception ex)
                    {
                        deleteErr = ex;
                        await Task.Delay(250, ct);
                    }
                }
                if (deleteErr != null)
                    throw new IOException($"Could not completely remove '{fullDir}' (some files may be locked): {deleteErr.Message}", deleteErr);
            }
        }

        if (lockedFiles.Count > 0)
        {
            throw new IOException(
                $"Some application files remain locked and could not be deleted ({string.Join(", ", lockedFiles.Take(5))}). Please close any apps using them and retry.");
        }

        if (removeUserData)
        {
            // Native 2.0 stores recent files & settings under %LOCALAPPDATA%\MinPDF (also clean legacy %APPDATA%\MinPDF if present)
            string localData = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "MinPDF");
            string roamingData = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "MinPDF");
            TryDeleteDirectoryQuiet(localData);
            TryDeleteDirectoryQuiet(roamingData);
        }

        progress?.Report(new InstallProgressReport(100, 2, "StepUninstallFiles"));
    }

    /// <summary>
    /// Schedules robust background deletion of the temporary uninstaller or elevated SFX folder after exit.
    /// Retries up to 15 seconds to survive slow .NET teardown or antivirus scans.
    /// </summary>
    public static void ScheduleTempSelfCleanupIfTemp()
    {
        try
        {
            string dir = Path.GetFullPath(AppContext.BaseDirectory).TrimEnd('\\', '/');
            string tempRoot = Path.GetFullPath(Path.GetTempPath()).TrimEnd('\\', '/');
            if (!dir.StartsWith(tempRoot + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) return;

            string leaf = Path.GetFileName(dir);
            bool isMinPdfTemp = leaf.StartsWith("MinPDF-Uninstall-", StringComparison.OrdinalIgnoreCase) ||
                                leaf.StartsWith("MinPDF-Setup-", StringComparison.OrdinalIgnoreCase);
            if (!isMinPdfTemp) return;

            string safeDir = dir.Replace("\"", string.Empty);
            Process.Start(new ProcessStartInfo
            {
                FileName = "cmd.exe",
                Arguments = $"/c for /L %i in (1,1,15) do (if not exist \"{safeDir}\" exit /b 0 & rmdir /s /q \"{safeDir}\" 2>nul & ping 127.0.0.1 -n 2 > nul)",
                CreateNoWindow = true,
                UseShellExecute = false
            });
        }
        catch { }
    }

    private static InstallManifest? TryReadManifest(string dir)
    {
        try
        {
            string p = Path.Combine(dir, ManifestFileName);
            if (!File.Exists(p)) return null;
            return JsonSerializer.Deserialize<InstallManifest>(File.ReadAllText(p));
        }
        catch
        {
            return null;
        }
    }

    private static async Task<bool> TryDeleteFileWithRetryAsync(string path, CancellationToken ct)
    {
        for (int attempt = 0; attempt < 6; attempt++)
        {
            ct.ThrowIfCancellationRequested();
            try
            {
                if (!File.Exists(path)) return true;
                File.SetAttributes(path, FileAttributes.Normal);
                File.Delete(path);
                return true;
            }
            catch
            {
                await Task.Delay(200 * (attempt + 1), ct);
            }
        }
        return !File.Exists(path);
    }

    private static async Task TryDeleteEmptyDirWithRetryAsync(string dir, CancellationToken ct)
    {
        for (int attempt = 0; attempt < 5; attempt++)
        {
            try
            {
                if (Directory.Exists(dir) && !Directory.EnumerateFileSystemEntries(dir).Any())
                    Directory.Delete(dir, recursive: false);
                return;
            }
            catch
            {
                await Task.Delay(200, ct);
            }
        }
    }

    private static void RemoveEmptySubdirectories(string root)
    {
        try
        {
            foreach (var sub in Directory.EnumerateDirectories(root))
            {
                RemoveEmptySubdirectories(sub);
                if (!Directory.EnumerateFileSystemEntries(sub).Any())
                {
                    try { Directory.Delete(sub, recursive: false); } catch { }
                }
            }
        }
        catch { }
    }

    private static void TryDeleteDirectoryQuiet(string dir)
    {
        try
        {
            if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true);
        }
        catch { }
    }

    private static async Task CloseRunningMinPdfAsync(string targetDir, CancellationToken ct)
    {
        string normPrefix = Path.GetFullPath(targetDir).TrimEnd('\\', '/') + Path.DirectorySeparatorChar;
        try
        {
            var procs = Process.GetProcessesByName("MinPDF");
            foreach (var p in procs)
            {
                try
                {
                    string? path = null;
                    try { path = p.MainModule?.FileName; } catch { }

                    bool sameDir = path == null ||
                                   path.StartsWith(normPrefix, StringComparison.OrdinalIgnoreCase);
                    if (!sameDir) continue;

                    p.CloseMainWindow();
                    for (int i = 0; i < 30 && !p.HasExited; i++)
                    {
                        await Task.Delay(100, ct);
                    }
                    if (!p.HasExited)
                    {
                        p.Kill(entireProcessTree: true);
                        for (int i = 0; i < 20 && !p.HasExited; i++)
                        {
                            await Task.Delay(100, ct);
                        }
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

    /// <summary>
    /// Windows-safe command-line quoting that escapes trailing backslashes before the closing quote.
    /// </summary>
    public static string Quote(string s)
    {
        if (string.IsNullOrEmpty(s)) return "\"\"";
        string escaped = s.Replace("\"", "\\\"");
        int trailingBackslashes = 0;
        for (int i = escaped.Length - 1; i >= 0 && escaped[i] == '\\'; i--)
            trailingBackslashes++;
        if (trailingBackslashes > 0)
            escaped += new string('\\', trailingBackslashes);
        return $"\"{escaped}\"";
    }
}
