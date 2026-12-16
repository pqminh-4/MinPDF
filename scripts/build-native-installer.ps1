<#
.SYNOPSIS
    Builds the single-file 100% Pure Rust MinPDF Studio 3.0 Installer (MinPDF-3.0.0-Setup.exe)
    using Rust iced 0.14 (wgpu) + Google PDFium + Rust minpdf-core + Solid Zstd-19 SFX wrapper.
    Zero .NET runtime, zero WebView2 (~10-14 MB single standalone EXE!).
#>
param(
    [string]$Version = "3.0.0",
    [int]$ZstdLevel = 19,
    [string]$CertPfxPath = "",
    [string]$CertPassword = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$CratesRoot = Join-Path $RepoRoot "crates"
$DistRoot = Join-Path $RepoRoot "dist-native"
$StageDir = Join-Path $DistRoot "stage"
$OutputExe = Join-Path $DistRoot "MinPDF-$Version-Setup.exe"

Write-Host "==> [1/4] Building Pure Rust Workspace (MinPDF, MinPDF.Setup, minpdf_sfx)..." -ForegroundColor Cyan
Push-Location $CratesRoot
cargo build --release --workspace
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build --release --workspace failed" }
Pop-Location

$TargetRel = Join-Path $CratesRoot "target\release"
$AppExe = Join-Path $TargetRel "MinPDF.exe"
$SetupExe = Join-Path $TargetRel "minpdf_setup.exe"
$StubExe = Join-Path $TargetRel "minpdf_sfx_stub.exe"
$PackExe = Join-Path $TargetRel "minpdf_sfx_pack.exe"

# Locate x64 pdfium.dll from vendor cache or NuGet cache
$PdfiumDll = Join-Path $CratesRoot "vendor\win-x64\pdfium.dll"
if (-not (Test-Path $PdfiumDll)) {
    $nugetHit = Get-ChildItem "$env:USERPROFILE\.nuget\packages\bblanchon.pdfium.win32" -Recurse -Filter "pdfium.dll" -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match "win-x64" } | Select-Object -First 1
    if ($nugetHit) {
        New-Item -ItemType Directory -Path (Split-Path $PdfiumDll) -Force | Out-Null
        Copy-Item $nugetHit.FullName $PdfiumDll -Force
    }
}
if (-not (Test-Path $PdfiumDll)) {
    throw "Missing x64 pdfium.dll at $PdfiumDll"
}

Write-Host "==> [2/4] Staging Pure Rust Binaries + PDFium (Zero .NET Runtime)..." -ForegroundColor Cyan
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Path $StageDir -Force | Out-Null

Copy-Item $AppExe (Join-Path $StageDir "MinPDF.exe") -Force
Copy-Item $SetupExe (Join-Path $StageDir "MinPDF.Setup.exe") -Force
Copy-Item $PdfiumDll (Join-Path $StageDir "pdfium.dll") -Force

Write-Host "==> [3/4] Packing Solid Zstd-$ZstdLevel Single-File Installer: $OutputExe" -ForegroundColor Cyan
& $PackExe $StubExe $StageDir $OutputExe $ZstdLevel
if ($LASTEXITCODE -ne 0) { throw "minpdf_sfx_pack failed" }

# Optional Authenticode signing hook
if (-not [string]::IsNullOrWhiteSpace($CertPfxPath) -and (Test-Path $CertPfxPath)) {
    Write-Host "==> [4/4] Signing installer with signtool.exe..." -ForegroundColor Cyan
    $signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($signtool) {
        & $signtool.Source sign /fd SHA256 /f $CertPfxPath /p $CertPassword /tr http://timestamp.digicert.com /td SHA256 $OutputExe
        if ($LASTEXITCODE -ne 0) { throw "signtool failed" }
    } else {
        Write-Warning "signtool.exe not found in PATH — skipped Authenticode signing."
    }
} else {
    Write-Host "==> [4/4] Skipping Authenticode signing (no -CertPfxPath specified)." -ForegroundColor DarkGray
}

$hash = (Get-FileHash -Algorithm SHA256 -Path $OutputExe).Hash.ToLowerInvariant()
$shaFile = Join-Path $DistRoot "SHA256SUMS.txt"
$exeLeaf = Split-Path -Leaf $OutputExe
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($shaFile, "$hash  $exeLeaf`n", $utf8NoBom)

$sizeMb = [Math]::Round((Get-Item $OutputExe).Length / 1MB, 2)
Write-Host ""
Write-Host "PURE RUST ICED BUILD COMPLETE!" -ForegroundColor Green
Write-Host "  Installer : $OutputExe"
Write-Host "  Size      : $sizeMb MB"
Write-Host "  SHA-256   : $hash"
Write-Host "  Checksums : $shaFile"
