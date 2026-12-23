<#
.SYNOPSIS
    Verifies version parity across root Cargo.toml and all workspace crates, and optionally against a Git release tag.
#>
param(
    [string]$Tag = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$RootCargo = Get-Content -Raw (Join-Path $RepoRoot "Cargo.toml")

if ($RootCargo -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') {
    throw "Could not parse [workspace.package] version in root Cargo.toml"
}
$WorkspaceVersion = $Matches[1]

if ($WorkspaceVersion -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
    throw "Invalid SemVer in [workspace.package]: '$WorkspaceVersion'"
}

$Crates = @(
    "crates/minpdf-core/Cargo.toml",
    "crates/minpdf-ui/Cargo.toml",
    "crates/minpdf-iced/Cargo.toml",
    "crates/minpdf-setup-iced/Cargo.toml",
    "crates/minpdf-sfx/Cargo.toml"
)

foreach ($rel in $Crates) {
    $full = Join-Path $RepoRoot $rel
    $raw = Get-Content -Raw $full
    $usesWorkspace = $raw -match '(?m)^version\.workspace\s*=\s*true\s*$'
    $matchesExact = $raw -match ('(?m)^version\s*=\s*"' + [regex]::Escape($WorkspaceVersion) + '"\s*$')
    if (-not $usesWorkspace -and -not $matchesExact) {
        throw "Version mismatch in $rel (expected version.workspace = true or $WorkspaceVersion)"
    }
}

if (-not [string]::IsNullOrWhiteSpace($Tag)) {
    if (-not $Tag.StartsWith("v")) {
        throw "Release tag '$Tag' must start with 'v' (e.g. v$WorkspaceVersion)"
    }
    $tagVer = $Tag.Substring(1)
    if ($tagVer -ne $WorkspaceVersion) {
        throw "Release tag '$Tag' does not match [workspace.package] version '$WorkspaceVersion'"
    }
}

Write-Host "Version parity verified: v$WorkspaceVersion across all 5 MinPDF crates." -ForegroundColor Green
