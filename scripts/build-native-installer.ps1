<#
.SYNOPSIS
    Builds the single-file 100% Pure Rust MinPDF Studio Installer (MinPDF-<version>-Setup.exe)
    using Rust Iced 0.14 (wgpu) + Google PDFium + Rust minpdf-core + Solid Zstd-19 SFX wrapper.
#>
param(
    [string]$Version = "",
    [int]$ZstdLevel = 19,
    [string]$CertPfxPath = "",
    [string]$CertPassword = "",
    [string]$NotesVi = "",
    [string]$NotesEn = "",
    [string]$Ed25519KeyEnv = "MINPDF_UPDATE_SIGNING_KEY",
    [string]$ExpectedPdfiumSha256 = "6cf559f7cfc9b780802a2416494b3b3043f67be8e09b08037a3b35e6a7002f8b"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$RootCargo = Get-Content -Raw (Join-Path $RepoRoot "Cargo.toml")
if ([string]::IsNullOrWhiteSpace($Version)) {
    if ($RootCargo -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') {
        throw "Failed to parse [workspace.package] version from Cargo.toml"
    }
    $Version = $Matches[1]
}
$Version = $Version.Trim().TrimStart("v", "V")

$DistRoot = Join-Path $RepoRoot "dist-native"
$StageDir = Join-Path $DistRoot "stage"
$OutputExe = Join-Path $DistRoot "MinPDF-$Version-Setup.exe"

Write-Host "==> [1/5] Building Unified Pure Rust Workspace (v$Version)..." -ForegroundColor Cyan
Push-Location $RepoRoot
cargo build --release --locked --workspace
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build --release --locked --workspace failed" }
Pop-Location

$TargetRel = Join-Path $RepoRoot "target\release"
$AppExe = Join-Path $TargetRel "MinPDF.exe"
$SetupExe = Join-Path $TargetRel "minpdf_setup.exe"
$StubExe = Join-Path $TargetRel "minpdf_sfx_stub.exe"
$PackExe = Join-Path $TargetRel "minpdf_sfx_pack.exe"

$PdfiumDll = Join-Path $RepoRoot "crates\vendor\win-x64\pdfium.dll"
if (-not (Test-Path $PdfiumDll)) {
    throw "Missing x64 pdfium.dll at $PdfiumDll. Download pinned chromium/8206 pdfium-win-x64.tgz first."
}
if (-not [string]::IsNullOrWhiteSpace($ExpectedPdfiumSha256)) {
    $actualPdfiumHash = (Get-FileHash -Algorithm SHA256 -Path $PdfiumDll).Hash.ToLowerInvariant()
    if ($actualPdfiumHash -ne $ExpectedPdfiumSha256.ToLowerInvariant()) {
        throw "SHA-256 mismatch for pdfium.dll! Expected $ExpectedPdfiumSha256, got $actualPdfiumHash"
    }
}

Write-Host "==> [2/5] Staging Pure Rust Binaries + Verified PDFium..." -ForegroundColor Cyan
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Path $StageDir -Force | Out-Null

$StagedApp = Join-Path $StageDir "MinPDF.exe"
$StagedSetup = Join-Path $StageDir "MinPDF.Setup.exe"
Copy-Item $AppExe $StagedApp -Force
Copy-Item $SetupExe $StagedSetup -Force
Copy-Item $PdfiumDll (Join-Path $StageDir "pdfium.dll") -Force

$DoSign = -not [string]::IsNullOrWhiteSpace($CertPfxPath)
$SignToolPath = ""
if ($DoSign) {
    if (-not (Test-Path $CertPfxPath)) {
        throw "Signing certificate not found at $CertPfxPath"
    }
    $signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if (-not $signtool) {
        throw "signtool.exe not found in PATH while -CertPfxPath was requested."
    }
    $SignToolPath = $signtool.Source
    $pwdToUse = if (-not [string]::IsNullOrWhiteSpace($CertPassword)) { $CertPassword } else { $env:SIGNTOOL_CERT_PASSWORD }

    Write-Host "==> [3/5] Signing staged inner binaries (MinPDF.exe, MinPDF.Setup.exe)..." -ForegroundColor Cyan
    foreach ($bin in @($StagedApp, $StagedSetup)) {
        & $SignToolPath sign /fd SHA256 /f $CertPfxPath /p $pwdToUse /tr http://timestamp.digicert.com /td SHA256 $bin
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $bin" }
    }
} else {
    Write-Host "==> [3/5] Skipping inner Authenticode signing (no -CertPfxPath specified)." -ForegroundColor DarkGray
}

Write-Host "==> [4/5] Packing Solid Zstd-$ZstdLevel Single-File Installer: $OutputExe" -ForegroundColor Cyan
& $PackExe $StubExe $StageDir $OutputExe $ZstdLevel
if ($LASTEXITCODE -ne 0) { throw "minpdf_sfx_pack failed" }

if ($DoSign) {
    Write-Host "==> [5/5] Signing outer SFX installer with signtool.exe..." -ForegroundColor Cyan
    $pwdToUse = if (-not [string]::IsNullOrWhiteSpace($CertPassword)) { $CertPassword } else { $env:SIGNTOOL_CERT_PASSWORD }
    & $SignToolPath sign /fd SHA256 /f $CertPfxPath /p $pwdToUse /tr http://timestamp.digicert.com /td SHA256 $OutputExe
    if ($LASTEXITCODE -ne 0) { throw "signtool failed for $OutputExe" }
} else {
    Write-Host "==> [5/5] Skipping outer Authenticode signing (no -CertPfxPath specified)." -ForegroundColor DarkGray
}

$hash = (Get-FileHash -Algorithm SHA256 -Path $OutputExe).Hash.ToLowerInvariant()
$shaFile = Join-Path $DistRoot "SHA256SUMS.txt"
$exeLeaf = Split-Path -Leaf $OutputExe
$sizeBytes = (Get-Item $OutputExe).Length
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($shaFile, "$hash  $exeLeaf`n", $utf8NoBom)

if ([string]::IsNullOrWhiteSpace($NotesVi)) {
    $NotesVi = "MinPDF Studio v$Version — 100% Pure Rust Iced + Google PDFium, bảo mật chuẩn ISO 32000 & tự động cập nhật xác thực."
}
if ([string]::IsNullOrWhiteSpace($NotesEn)) {
    $NotesEn = "MinPDF Studio v$Version — 100% Pure Rust Iced + Google PDFium, ISO 32000 security & verified auto-updater."
}

$manifestObj = [ordered]@{
    schemaVersion = 1
    version       = $Version
    publishedAt   = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    releaseUrl    = "https://github.com/pqminh-4/MinPDF/releases/tag/v$Version"
    notesVi       = $NotesVi
    notesEn       = $NotesEn
    installerUrl  = "https://github.com/pqminh-4/MinPDF/releases/download/v$Version/$exeLeaf"
    sha256        = $hash
    sizeBytes     = $sizeBytes
}
$latestJsonPath = Join-Path $DistRoot "latest.json"
[System.IO.File]::WriteAllText($latestJsonPath, (($manifestObj | ConvertTo-Json -Depth 4) + "`n"), $utf8NoBom)

if (-not [string]::IsNullOrWhiteSpace($Ed25519KeyEnv)) {
    $edKeyVal = [System.Environment]::GetEnvironmentVariable($Ed25519KeyEnv)
    if (-not [string]::IsNullOrWhiteSpace($edKeyVal)) {
        Write-Host "==> Signing latest.json with Ed25519 ($Ed25519KeyEnv)..." -ForegroundColor Cyan
        & $PackExe --sign-manifest $latestJsonPath "env:$Ed25519KeyEnv"
        if ($LASTEXITCODE -ne 0) { throw "minpdf_sfx_pack --sign-manifest failed" }
    }
}

Write-Host "==> Running SFX integrity & extraction smoke test..." -ForegroundColor Cyan
& $PackExe --verify-sfx $OutputExe
if ($LASTEXITCODE -ne 0) { throw "SFX verification smoke test failed for $OutputExe" }

$sizeMb = [Math]::Round($sizeBytes / 1MB, 2)
Write-Host ""
Write-Host "PURE RUST ICED BUILD COMPLETE!" -ForegroundColor Green
Write-Host "  Installer : $OutputExe"
Write-Host "  Size      : $sizeMb MB"
Write-Host "  SHA-256   : $hash"
Write-Host "  Checksums : $shaFile"
Write-Host "  Manifest  : $latestJsonPath"
