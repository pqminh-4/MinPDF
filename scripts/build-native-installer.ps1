<#
.SYNOPSIS
    Builds the single-file MinPDF Native 2.0 Smoked Liquid Glass Installer (MinPDF-2.0.0-Setup.exe)
    using Shared .NET 10 Runtime deduplication + Rust Solid Zstd-19 SFX wrapper.
.PARAMETER Version
    Product version string (default: 2.0.0)
.PARAMETER ZstdLevel
    Zstd compression level (1..22, default: 19 for ultra-compact solid archive)
.PARAMETER CertPfxPath
    Optional Authenticode .pfx signing certificate path for signtool.exe
.PARAMETER CertPassword
    Optional password for CertPfxPath
#>
param(
    [string]$Version = "2.0.0",
    [int]$ZstdLevel = 19,
    [string]$CertPfxPath = "",
    [string]$CertPassword = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$DistRoot = Join-Path $RepoRoot "dist-native"
$StageDir = Join-Path $DistRoot "stage"
$OutputExe = Join-Path $DistRoot "MinPDF-$Version-Setup.exe"

Write-Host "==> [1/5] Building Rust Core (minpdf_core.dll)..." -ForegroundColor Cyan
Push-Location (Join-Path $RepoRoot "crates\minpdf-core")
cargo build --release
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build minpdf-core failed" }
Pop-Location

Write-Host "==> [2/5] Building Rust Zstd-19 SFX Stub & Packager..." -ForegroundColor Cyan
Push-Location (Join-Path $RepoRoot "crates\minpdf-sfx")
cargo build --release
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build minpdf-sfx failed" }
Pop-Location

$StubExe = Join-Path $RepoRoot "crates\minpdf-sfx\target\release\minpdf_sfx_stub.exe"
$PackExe = Join-Path $RepoRoot "crates\minpdf-sfx\target\release\minpdf_sfx_pack.exe"

Write-Host "==> [3/5] Publishing Shared .NET 10 win-x64 Self-Contained Runtime (MinPDF.Native + MinPDF.Setup)..." -ForegroundColor Cyan
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Path $StageDir -Force | Out-Null

# Publish MinPDF.Native first (includes .NET 10 runtime, Avalonia, SkiaSharp, PDFium, minpdf_core.dll)
dotnet publish (Join-Path $RepoRoot "native\MinPDF.Native\MinPDF.Native.csproj") `
    -c Release -r win-x64 --self-contained true `
    -p:PublishSingleFile=false `
    -p:DebugType=None -p:DebugSymbols=false `
    -o $StageDir --nologo
if ($LASTEXITCODE -ne 0) { throw "dotnet publish MinPDF.Native failed" }

# Publish MinPDF.Setup into the EXACT same staging folder to share 100% of .NET 10 + Avalonia + Skia DLLs!
dotnet publish (Join-Path $RepoRoot "native\MinPDF.Setup\MinPDF.Setup.csproj") `
    -c Release -r win-x64 --self-contained true `
    -p:PublishSingleFile=false `
    -p:DebugType=None -p:DebugSymbols=false `
    -o $StageDir --nologo
if ($LASTEXITCODE -ne 0) { throw "dotnet publish MinPDF.Setup failed" }

Write-Host "==> [4/5] Pruning debug symbols and verifying required native binaries..." -ForegroundColor Cyan
Get-ChildItem -Path $StageDir -Filter "*.pdb" -Recurse | Remove-Item -Force -ErrorAction SilentlyContinue

# Ensure pdfium.dll & minpdf_core.dll are present at staging root
$Required = @("MinPDF.exe", "MinPDF.Setup.exe", "pdfium.dll", "minpdf_core.dll")
foreach ($req in $Required) {
    $p = Join-Path $StageDir $req
    if (-not (Test-Path $p)) {
        throw "Missing required staging artifact: $p"
    }
}

Write-Host "==> [5/5] Packing Solid Zstd-$ZstdLevel Single-File Installer: $OutputExe" -ForegroundColor Cyan
& $PackExe $StubExe $StageDir $OutputExe $ZstdLevel
if ($LASTEXITCODE -ne 0) { throw "minpdf_sfx_pack failed" }

# Optional Authenticode signing hook
if (-not [string]::IsNullOrWhiteSpace($CertPfxPath) -and (Test-Path $CertPfxPath)) {
    Write-Host "==> Signing installer with signtool.exe..." -ForegroundColor Cyan
    $signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($signtool) {
        & $signtool.Source sign /fd SHA256 /f $CertPfxPath /p $CertPassword /tr http://timestamp.digicert.com /td SHA256 $OutputExe
        if ($LASTEXITCODE -ne 0) { throw "signtool failed" }
    } else {
        Write-Warning "signtool.exe not found in PATH — skipped Authenticode signing."
    }
}

$hash = (Get-FileHash -Algorithm SHA256 -Path $OutputExe).Hash
$sizeMb = [Math]::Round((Get-Item $OutputExe).Length / 1MB, 2)
Write-Host ""
Write-Host "BUILD COMPLETE!" -ForegroundColor Green
Write-Host "  Installer : $OutputExe"
Write-Host "  Size      : $sizeMb MB"
Write-Host "  SHA-256   : $hash"
