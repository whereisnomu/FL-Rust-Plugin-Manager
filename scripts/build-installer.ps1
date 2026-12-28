param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot 'build.ps1')
}
$localRustc = Join-Path $root '.tools\cargo\bin\rustc.exe'
if (Test-Path -LiteralPath $localRustc) {
    $env:RUSTUP_HOME = Join-Path $root '.tools\rustup'
    $env:CARGO_HOME = Join-Path $root '.tools\cargo'
    $rustc = $localRustc
} else {
    $rustc = (Get-Command rustc -ErrorAction Stop).Source
}
$manifest = Get-Content -Raw (Join-Path $root 'Cargo.toml')
if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'Version not found.' }
$env:FLRPM_VERSION = $Matches[1]
$env:FLRPM_CATALOG = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\fl-rust-plugin-manager.exe')).Path
$env:FLRPM_SCAN = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\plugin-scan.exe')).Path
$env:FLRPM_LICENSE = (Resolve-Path -LiteralPath (Join-Path $root 'LICENSE')).Path
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$buildDir = Join-Path $root 'target\installer-build'
New-Item -ItemType Directory -Force $buildDir | Out-Null
$output = Join-Path $buildDir 'FL-Rust-Plugin-Manager-Setup.exe'
& $rustc --edition 2021 --target x86_64-pc-windows-msvc -C opt-level=3 -C strip=symbols -C target-feature=+crt-static (Join-Path $root 'installer\setup.rs') -o $output
if ($LASTEXITCODE -ne 0) { throw "Installer compilation failed: $LASTEXITCODE" }
& (Join-Path $root 'installer\version-resource.ps1') -Executable $output -Version $env:FLRPM_VERSION
$destination = Join-Path $dist 'FL-Rust-Plugin-Manager-Setup.exe'
Copy-Item -LiteralPath $output -Destination $destination -Force
Write-Output "Built $destination"
