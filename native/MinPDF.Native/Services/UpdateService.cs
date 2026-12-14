using System;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Reflection;
using System.Security.Cryptography;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using MinPDF.Native.Models;

namespace MinPDF.Native.Services;

/// <summary>
/// Secure GitHub Releases updater for MinPDF Studio Native:
/// - Strict opt-in / manual-first network calls (respects 100% Offline guarantee by default)
/// - Queries GitHub Releases API (`pqminh-4/MinPDF/releases/latest`)
/// - Downloads `MinPDF-X.Y.Z-Setup.exe` + `SHA256SUMS.txt` strictly over HTTPS from GitHub hosts
/// - Verifies cryptographic SHA-256 digest before executing any downloaded installer.
/// </summary>
public static class UpdateService
{
    public const string GitHubRepo = "pqminh-4/MinPDF";
    public const string ReleasesPageUrl = "https://github.com/pqminh-4/MinPDF/releases";
    public const string LatestApiUrl = "https://api.github.com/repos/pqminh-4/MinPDF/releases/latest";

    private static readonly HttpClient Http = CreateClient();

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromSeconds(25) };
        client.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("MinPDF-Studio-Native", GetCurrentVersion()));
        client.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/vnd.github+json"));
        return client;
    }

    public static string GetCurrentVersion()
    {
        var asm = Assembly.GetEntryAssembly() ?? typeof(UpdateService).Assembly;
        var infoVer = asm.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion;
        if (!string.IsNullOrWhiteSpace(infoVer))
        {
            string clean = infoVer.Split('+')[0].Trim();
            if (!string.IsNullOrWhiteSpace(clean)) return clean;
        }
        var v = asm.GetName().Version;
        return v != null ? $"{v.Major}.{v.Minor}.{Math.Max(0, v.Build)}" : "2.1.1";
    }

    /// <summary>
    /// Compares two SemVer strings (e.g. "2.1.0" vs "v2.2.0").
    /// Returns -1 if a &lt; b, 0 if equal, 1 if a &gt; b.
    /// </summary>
    public static int CompareSemver(string a, string b)
    {
        static int[] Parse(string s)
        {
            string clean = (s ?? string.Empty).Trim().TrimStart('v', 'V').Split('-', '+')[0];
            var parts = clean.Split('.', StringSplitOptions.RemoveEmptyEntries);
            int[] nums = new int[Math.Max(3, parts.Length)];
            for (int i = 0; i < parts.Length; i++)
                int.TryParse(parts[i], out nums[i]);
            return nums;
        }

        int[] pa = Parse(a);
        int[] pb = Parse(b);
        int len = Math.Max(pa.Length, pb.Length);
        for (int i = 0; i < len; i++)
        {
            int va = i < pa.Length ? pa[i] : 0;
            int vb = i < pb.Length ? pb[i] : 0;
            if (va < vb) return -1;
            if (va > vb) return 1;
        }
        return 0;
    }

    public static bool IsAllowedGitHubDownloadUrl(string? url)
    {
        if (string.IsNullOrWhiteSpace(url) || !Uri.TryCreate(url, UriKind.Absolute, out var uri))
            return false;
        if (!string.Equals(uri.Scheme, Uri.UriSchemeHttps, StringComparison.OrdinalIgnoreCase))
            return false;
        string host = uri.Host.ToLowerInvariant();
        return host == "github.com"
            || host == "api.github.com"
            || host.EndsWith(".githubusercontent.com", StringComparison.Ordinal);
    }

    public static string? ParseSha256Sums(string sumsContent, string targetFileName)
    {
        if (string.IsNullOrWhiteSpace(sumsContent) || string.IsNullOrWhiteSpace(targetFileName))
            return null;

        string cleanContent = sumsContent.TrimStart('\uFEFF');
        foreach (var rawLine in cleanContent.Replace("\r", "").Split('\n', StringSplitOptions.RemoveEmptyEntries))
        {
            string line = rawLine.Trim();
            if (string.IsNullOrEmpty(line) || line.StartsWith('#')) continue;
            var parts = line.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length < 2) continue;

            string hash = parts[0].Trim().ToLowerInvariant();
            string name = parts[^1].Trim().TrimStart('*');
            if (hash.Length == 64 && IsHex(hash) &&
                string.Equals(Path.GetFileName(name), Path.GetFileName(targetFileName), StringComparison.OrdinalIgnoreCase))
            {
                return hash;
            }
        }
        return null;
    }

    private static bool IsHex(string s)
    {
        foreach (char c in s)
        {
            bool ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
            if (!ok) return false;
        }
        return true;
    }

    public static bool VerifyFileSha256(string filePath, string expectedSha256Hex)
    {
        if (!File.Exists(filePath) || string.IsNullOrWhiteSpace(expectedSha256Hex))
            return false;
        using var fs = File.OpenRead(filePath);
        byte[] actual = SHA256.HashData(fs);
        byte[] expected;
        try { expected = Convert.FromHexString(expectedSha256Hex.Trim()); }
        catch { return false; }
        return actual.Length == expected.Length && CryptographicOperations.FixedTimeEquals(actual, expected);
    }

    public static async Task<UpdateCheckResult> CheckForUpdateAsync(CancellationToken ct = default)
    {
        string current = GetCurrentVersion();
        using var resp = await Http.GetAsync(LatestApiUrl, ct);
        resp.EnsureSuccessStatusCode();
        using var stream = await resp.Content.ReadAsStreamAsync(ct);
        using var doc = await JsonDocument.ParseAsync(stream, cancellationToken: ct);
        var root = doc.RootElement;

        string tagName = root.TryGetProperty("tag_name", out var tn) ? (tn.GetString() ?? current) : current;
        string latest = tagName.TrimStart('v', 'V');
        string title = root.TryGetProperty("name", out var nm) ? (nm.GetString() ?? $"MinPDF Studio v{latest}") : $"MinPDF Studio v{latest}";
        string body = root.TryGetProperty("body", out var bd) ? (bd.GetString() ?? string.Empty) : string.Empty;
        string htmlUrl = root.TryGetProperty("html_url", out var hu) ? (hu.GetString() ?? ReleasesPageUrl) : ReleasesPageUrl;
        DateTimeOffset? published = root.TryGetProperty("published_at", out var pa) && DateTimeOffset.TryParse(pa.GetString(), out var dt) ? dt : null;

        string? installerUrl = null;
        string? installerName = null;
        long installerSize = 0;
        string? checksumsUrl = null;

        if (root.TryGetProperty("assets", out var assets) && assets.ValueKind == JsonValueKind.Array)
        {
            foreach (var asset in assets.EnumerateArray())
            {
                string name = asset.TryGetProperty("name", out var an) ? (an.GetString() ?? string.Empty) : string.Empty;
                string dl = asset.TryGetProperty("browser_download_url", out var au) ? (au.GetString() ?? string.Empty) : string.Empty;
                long sz = asset.TryGetProperty("size", out var asz) && asz.TryGetInt64(out var s) ? s : 0;

                if (name.EndsWith("Setup.exe", StringComparison.OrdinalIgnoreCase) && IsAllowedGitHubDownloadUrl(dl))
                {
                    installerUrl = dl;
                    installerName = name;
                    installerSize = sz;
                }
                else if (name.Equals("SHA256SUMS.txt", StringComparison.OrdinalIgnoreCase) && IsAllowedGitHubDownloadUrl(dl))
                {
                    checksumsUrl = dl;
                }
            }
        }

        return new UpdateCheckResult
        {
            IsUpdateAvailable = CompareSemver(current, latest) < 0,
            CurrentVersion = current,
            LatestVersion = latest,
            ReleaseTitle = title,
            ReleaseNotes = body,
            PublishedAt = published,
            ReleaseUrl = htmlUrl,
            InstallerDownloadUrl = installerUrl,
            InstallerFileName = installerName,
            InstallerSizeBytes = installerSize,
            ChecksumsDownloadUrl = checksumsUrl
        };
    }

    public static async Task<string> DownloadAndVerifyInstallerAsync(
        UpdateCheckResult info,
        IProgress<UpdateDownloadProgress>? progress = null,
        CancellationToken ct = default)
    {
        if (!IsAllowedGitHubDownloadUrl(info.InstallerDownloadUrl) || string.IsNullOrWhiteSpace(info.InstallerFileName))
            throw new InvalidOperationException("No valid GitHub Setup.exe asset found in this release.");
        if (!IsAllowedGitHubDownloadUrl(info.ChecksumsDownloadUrl))
            throw new InvalidOperationException("SHA256SUMS.txt is missing from this release; refusing unverified download.");

        // 1. Fetch official SHA256SUMS.txt first
        string sumsText = await Http.GetStringAsync(info.ChecksumsDownloadUrl, ct);
        string? expectedHash = ParseSha256Sums(sumsText, info.InstallerFileName);
        if (string.IsNullOrWhiteSpace(expectedHash))
            throw new InvalidOperationException($"SHA256SUMS.txt does not contain a checksum for {info.InstallerFileName}.");

        // 2. Stream download Setup.exe to isolated temp folder
        string updateDir = Path.Combine(Path.GetTempPath(), "MinPDF-Updates");
        Directory.CreateDirectory(updateDir);
        string safeName = Path.GetFileName(info.InstallerFileName);
        string targetPath = Path.Combine(updateDir, safeName);
        string tempPart = targetPath + ".download";

        try
        {
            using var dlClient = new HttpClient { Timeout = TimeSpan.FromMinutes(10) };
            dlClient.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("MinPDF-Studio-Native", GetCurrentVersion()));
            using var resp = await dlClient.GetAsync(info.InstallerDownloadUrl, HttpCompletionOption.ResponseHeadersRead, ct);
            resp.EnsureSuccessStatusCode();

            long totalBytes = resp.Content.Headers.ContentLength ?? info.InstallerSizeBytes;
            await using var src = await resp.Content.ReadAsStreamAsync(ct);
            await using (var dst = new FileStream(tempPart, FileMode.Create, FileAccess.Write, FileShare.None, 81920, useAsync: true))
            {
                byte[] buffer = new byte[81920];
                long received = 0;
                int read;
                while ((read = await src.ReadAsync(buffer, ct)) > 0)
                {
                    await dst.WriteAsync(buffer.AsMemory(0, read), ct);
                    received += read;
                    double pct = totalBytes > 0 ? Math.Clamp(received * 100.0 / totalBytes, 0, 100) : 0;
                    progress?.Report(new UpdateDownloadProgress(received, totalBytes, pct));
                }
            }

            // 3. Mandatory cryptographic SHA-256 verification before moving to final path!
            if (!VerifyFileSha256(tempPart, expectedHash))
            {
                try { File.Delete(tempPart); } catch { }
                throw new InvalidOperationException("SHA-256 checksum mismatch! Downloaded installer was rejected and deleted.");
            }

            File.Move(tempPart, targetPath, overwrite: true);
            return targetPath;
        }
        catch
        {
            try { if (File.Exists(tempPart)) File.Delete(tempPart); } catch { }
            throw;
        }
    }

    public static void LaunchInstallerForUpgrade(string verifiedInstallerPath)
    {
        if (!File.Exists(verifiedInstallerPath))
            throw new FileNotFoundException("Verified update installer not found.", verifiedInstallerPath);
        Process.Start(new ProcessStartInfo
        {
            FileName = verifiedInstallerPath,
            UseShellExecute = true
        });
    }

    public static void OpenUrlInBrowser(string url)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || uri.Scheme != Uri.UriSchemeHttps) return;
        Process.Start(new ProcessStartInfo { FileName = url, UseShellExecute = true });
    }
}
