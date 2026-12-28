$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$localRustc = Join-Path $root '.tools\cargo\bin\rustc.exe'
if (Test-Path -LiteralPath $localRustc) {
    $env:RUSTUP_HOME = Join-Path $root '.tools\rustup'
    $env:CARGO_HOME = Join-Path $root '.tools\cargo'
    $rustc = $localRustc
} else { $rustc = (Get-Command rustc -ErrorAction Stop).Source }
$env:FLRPM_CATALOG = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\fl-rust-plugin-manager.exe')).Path
$env:FLRPM_SCAN = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\plugin-scan.exe')).Path
$env:FLRPM_LICENSE = (Resolve-Path -LiteralPath (Join-Path $root 'LICENSE')).Path
$env:FLRPM_VERSION = 'test'
$test = Join-Path $root 'target\installer-tests.exe'
& $rustc --edition 2021 --target x86_64-pc-windows-msvc --test -A dead_code (Join-Path $root 'installer\setup.rs') -o $test
if ($LASTEXITCODE -ne 0) { throw 'Installer test compilation failed.' }
& $test
if ($LASTEXITCODE -ne 0) { throw 'Installer tests failed.' }
