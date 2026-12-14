<#
.SYNOPSIS
    Builds the single-file MinPDF Native 2.1 Smoked Liquid Glass Installer (MinPDF-2.1.1-Setup.exe)
    using Shared .NET 10 Runtime deduplication + Rust Solid Zstd-19 SFX wrapper.
#>
param(
    [string]$Version = "2.1.1",
    [ValidateRange(1, 22)]
    [int]$ZstdLevel = 19,
    [string]$CertPfxPath = "",
    [string]$CertPassword = "",
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$DistRoot = Join-Path $RepoRoot "dist-native"
$StageDir = Join-Path $DistRoot "stage"
$OutputExe = Join-Path $DistRoot "MinPDF-$Version-Setup.exe"

function Invoke-AuthenticodeSign([string[]]$Files) {
    if ([string]::IsNullOrWhiteSpace($CertPfxPath)) { return }
    if (-not (Test-Path $CertPfxPath)) {
        throw "Authenticode certificate file not found: $CertPfxPath"
    }
    $signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if (-not $signtool) {
        throw "CertPfxPath was provided but signtool.exe was not found in PATH."
    }
    foreach ($f in $Files) {
        if (-not (Test-Path $f)) { throw "File to sign not found: $f" }
        Write-Host "  Signing $(Split-Path -Leaf $f)..." -ForegroundColor DarkCyan
        $signArgs = @("sign", "/fd", "SHA256", "/f", $CertPfxPath, "/tr", "https://timestamp.digicert.com", "/td", "SHA256")
        if (-not [string]::IsNullOrWhiteSpace($CertPassword)) {
            $signArgs += @("/p", $CertPassword)
        }
        $signArgs += $f
        & $signtool.Source @signArgs
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $f (exit $LASTEXITCODE)" }
    }
}

Push-Location $RepoRoot
try {
    if (-not $SkipTests) {
        Write-Host "==> [0/5] Running Rust workspace tests..." -ForegroundColor Cyan
        cargo test --workspace
        if ($LASTEXITCODE -ne 0) { throw "cargo test --workspace failed" }
    }

    Write-Host "==> [1/5] Building Rust Core & Zstd-19 SFX Stub/Packager (workspace release)..." -ForegroundColor Cyan
    cargo build --workspace --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --workspace --release failed" }

    $StubExe = Join-Path $RepoRoot "target\release\minpdf_sfx_stub.exe"
    $PackExe = Join-Path $RepoRoot "target\release\minpdf_sfx_pack.exe"
    if (-not (Test-Path $StubExe)) { throw "Missing stub binary: $StubExe" }
    if (-not (Test-Path $PackExe)) { throw "Missing pack binary: $PackExe" }

    Write-Host "==> [2/5] Publishing Shared .NET 10 win-x64 Self-Contained Runtime (v$Version)..." -ForegroundColor Cyan
    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    New-Item -ItemType Directory -Path $StageDir -Force | Out-Null

    dotnet publish (Join-Path $RepoRoot "native\MinPDF.Native\MinPDF.Native.csproj") `
        -c Release -r win-x64 --self-contained true `
        -p:Version=$Version -p:PublishSingleFile=false `
        -p:DebugType=None -p:DebugSymbols=false `
        -o $StageDir --nologo
    if ($LASTEXITCODE -ne 0) { throw "dotnet publish MinPDF.Native failed" }

    dotnet publish (Join-Path $RepoRoot "native\MinPDF.Setup\MinPDF.Setup.csproj") `
        -c Release -r win-x64 --self-contained true `
        -p:Version=$Version -p:PublishSingleFile=false `
        -p:DebugType=None -p:DebugSymbols=false `
        -o $StageDir --nologo
    if ($LASTEXITCODE -ne 0) { throw "dotnet publish MinPDF.Setup failed" }

    Write-Host "==> [3/5] Pruning symbols, verifying required binaries & signing inner executables..." -ForegroundColor Cyan
    Get-ChildItem -Path $StageDir -Filter "*.pdb" -Recurse | Remove-Item -Force -ErrorAction SilentlyContinue

    $Required = @("MinPDF.exe", "MinPDF.Setup.exe", "pdfium.dll", "minpdf_core.dll")
    foreach ($req in $Required) {
        $p = Join-Path $StageDir $req
        if (-not (Test-Path $p)) { throw "Missing required staging artifact: $p" }
    }

    Invoke-AuthenticodeSign @(
        (Join-Path $StageDir "MinPDF.exe"),
        (Join-Path $StageDir "MinPDF.Setup.exe"),
        (Join-Path $StageDir "minpdf_core.dll")
    )

    Write-Host "==> [4/5] Packing Solid Zstd-$ZstdLevel Single-File Installer: $OutputExe" -ForegroundColor Cyan
    & $PackExe $StubExe $StageDir $OutputExe $ZstdLevel
    if ($LASTEXITCODE -ne 0) { throw "minpdf_sfx_pack failed" }

    Write-Host "==> [5/5] Finalizing Authenticode signature & SHA256SUMS.txt..." -ForegroundColor Cyan
    Invoke-AuthenticodeSign @($OutputExe)

    $hash = (Get-FileHash -Algorithm SHA256 -Path $OutputExe).Hash.ToLowerInvariant()
    $sizeMb = [Math]::Round((Get-Item $OutputExe).Length / 1MB, 2)
    $sumsFile = Join-Path $DistRoot "SHA256SUMS.txt"
    "$hash  $(Split-Path -Leaf $OutputExe)" | Set-Content -Path $sumsFile -Encoding UTF8

    Write-Host ""
    Write-Host "BUILD COMPLETE!" -ForegroundColor Green
    Write-Host "  Installer : $OutputExe"
    Write-Host "  Size      : $sizeMb MB"
    Write-Host "  SHA-256   : $hash"
    Write-Host "  Checksums : $sumsFile"
}
finally {
    Pop-Location
}
