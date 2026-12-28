$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$fixture = Join-Path $tempRoot ('flrpm-package-test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($fixture) | Out-Null
try {
    foreach ($dir in @('scripts', 'target/release', 'docs', 'dist')) {
        [IO.Directory]::CreateDirectory((Join-Path $fixture $dir)) | Out-Null
    }
    Copy-Item -LiteralPath (Join-Path $root 'scripts/package-release.ps1') -Destination (Join-Path $fixture 'scripts')
    foreach ($file in @('scripts/install-bridge.ps1', 'scripts/uninstall-bridge.ps1', 'LICENSE', 'docs/PORTABLE.md', 'Cargo.toml', 'CHANGELOG.md')) {
        Copy-Item -LiteralPath (Join-Path $root $file) -Destination (Join-Path $fixture $file)
    }
    $pe = [byte[]]::new(256)
    [BitConverter]::GetBytes([uint16]0x5a4d).CopyTo($pe, 0)
    [BitConverter]::GetBytes([int]128).CopyTo($pe, 0x3c)
    [BitConverter]::GetBytes([uint32]0x4550).CopyTo($pe, 128)
    [BitConverter]::GetBytes([uint16]0x8664).CopyTo($pe, 132)
    foreach ($name in @('fl-rust-plugin-manager.exe', 'plugin-scan.exe')) {
        [IO.File]::WriteAllBytes((Join-Path $fixture "target/release/$name"), $pe)
    }
    $stub = @'
param([switch]$SkipBuild)
$fixture = Split-Path -Parent $PSScriptRoot
Copy-Item -LiteralPath (Join-Path $fixture 'target/release/fl-rust-plugin-manager.exe') -Destination (Join-Path $fixture 'dist/FL-Rust-Plugin-Manager-Setup.exe') -Force
'@
    [IO.File]::WriteAllText((Join-Path $fixture 'scripts/build-installer.ps1'), $stub)
    [IO.File]::WriteAllText((Join-Path $fixture 'dist/stale.exe'), 'stale')
    $package = Join-Path $fixture 'scripts/package-release.ps1'
    function Assert-Assets([string[]]$Expected) {
        $actual = @(Get-Content (Join-Path $fixture 'dist/release-assets.txt'))
        if (($actual -join ',') -ne ($Expected -join ',')) { throw "Unexpected asset list: $actual" }
        $sums = @(Get-Content (Join-Path $fixture 'dist/SHA256SUMS.txt'))
        if ($sums.Count -ne ($Expected.Count - 1)) { throw 'Unexpected checksum count' }
        foreach ($name in $Expected | Where-Object { $_ -ne 'SHA256SUMS.txt' }) {
            $hash = (Get-FileHash -LiteralPath (Join-Path $fixture "dist/$name") -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($sums -notcontains "$hash  $name") { throw "Missing or incorrect checksum: $name" }
        }
    }
    & $package -SkipBuild
    Assert-Assets @('FL-Rust-Plugin-Manager-Setup.exe', 'SHA256SUMS.txt')
    & $package -SkipBuild -IncludePortable
    $version = [regex]::Match((Get-Content -Raw (Join-Path $fixture 'Cargo.toml')), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    Assert-Assets @('FL-Rust-Plugin-Manager-Setup.exe', "FL-Rust-Plugin-Manager-v$version-windows-x64.zip", 'SHA256SUMS.txt')
    Write-Output 'Release asset contract passed: default, portable, checksums and stale files.'
} finally {
    $resolved = [IO.Path]::GetFullPath($fixture)
    if (-not $resolved.StartsWith($tempRoot, [StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFileName($resolved) -notmatch '^flrpm-package-test-[0-9a-f]{32}$') {
        throw 'Refusing to remove unexpected test path.'
    }
    [IO.Directory]::Delete($resolved, $true)
}
