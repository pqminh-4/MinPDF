using System;
using System.IO;
using System.Text.Json;
using MinPDF.Native.Models;

namespace MinPDF.Native.Services;

/// <summary>
/// Persists MinPDF Studio Native user preferences locally in `%LOCALAPPDATA%\MinPDF\settings_native.json`
/// with atomic temp-file replacement so settings are never corrupted on crash.
/// </summary>
public static class AppSettingsService
{
    public static string DataDirectory => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "MinPDF");

    public static string DefaultSettingsPath => Path.Combine(DataDirectory, "settings_native.json");

    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        WriteIndented = true,
        PropertyNameCaseInsensitive = true
    };

    public static AppSettingsDto Load(string? customPath = null)
    {
        string path = customPath ?? DefaultSettingsPath;
        try
        {
            if (!File.Exists(path)) return new AppSettingsDto();
            string json = File.ReadAllText(path);
            var dto = JsonSerializer.Deserialize<AppSettingsDto>(json, JsonOpts) ?? new AppSettingsDto();
            dto.DefaultZoom = Math.Clamp(dto.DefaultZoom, 0.4, 3.0);
            if (string.IsNullOrWhiteSpace(dto.DefaultAuthor)) dto.DefaultAuthor = Environment.UserName;
            return dto;
        }
        catch
        {
            return new AppSettingsDto();
        }
    }

    public static void Save(AppSettingsDto settings, string? customPath = null)
    {
        string path = customPath ?? DefaultSettingsPath;
        try
        {
            string? dir = Path.GetDirectoryName(path);
            if (!string.IsNullOrWhiteSpace(dir)) Directory.CreateDirectory(dir);
            string tmp = $"{path}.{Guid.NewGuid():N}.tmp";
            string json = JsonSerializer.Serialize(settings, JsonOpts);
            File.WriteAllText(tmp, json);
            File.Move(tmp, path, overwrite: true);
        }
        catch
        {
            // Non-fatal in read-only or restricted environments
        }
    }
}
