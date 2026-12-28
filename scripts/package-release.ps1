param(
    [switch]$SkipBuild,
    [switch]$RequireSigning,
    [switch]$IncludePortable,
    [ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$CertificateThumbprint
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if ($RequireSigning -and -not $CertificateThumbprint) { throw 'Required signing needs a certificate thumbprint.' }
if ($CertificateThumbprint -and -not $RequireSigning) { throw 'Use -RequireSigning with a certificate thumbprint.' }
if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot 'build.ps1')
    if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
}
$bin = Join-Path $root 'target\release'
$catalog = Join-Path $bin 'fl-rust-plugin-manager.exe'
$scanner = Join-Path $bin 'plugin-scan.exe'
if ($RequireSigning) {
    & (Join-Path $PSScriptRoot 'sign-artifact.ps1') -Path @($catalog, $scanner) -CertificateThumbprint $CertificateThumbprint
}
& (Join-Path $PSScriptRoot 'build-installer.ps1') -SkipBuild
if ($RequireSigning) {
    $setup = Join-Path $root 'dist\FL-Rust-Plugin-Manager-Setup.exe'
    & (Join-Path $PSScriptRoot 'sign-artifact.ps1') -Path $setup -CertificateThumbprint $CertificateThumbprint
    $verification = @(& (Join-Path $PSScriptRoot 'verify-signature.ps1') -Path @($catalog, $scanner, $setup) -CertificateThumbprint $CertificateThumbprint -RequireWindowsTrust)
    $verification | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $root 'dist/signature-verification.json')
}
$manifest = Get-Content -Raw (Join-Path $root 'Cargo.toml')
if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'Version not found.' }
$version = $Matches[1]
$changelog = [IO.File]::ReadAllText((Join-Path $root 'CHANGELOG.md'))
$heading = '(?ms)^## ' + [regex]::Escape($version) + '\s*\r?\n(.*?)(?=^## |\z)'
if ($changelog -notmatch $heading) { throw "Changelog entry for $version not found." }
$notes = $Matches[1].Trim()
foreach ($file in @($catalog, $scanner)) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing $file" }
    $bytes = [IO.File]::ReadAllBytes($file)
    if ($bytes.Length -lt 64 -or [BitConverter]::ToUInt16($bytes, 0) -ne 0x5a4d) {
        throw "Invalid PE file $file"
    }
    $offset = [BitConverter]::ToInt32($bytes, 0x3c)
    if ($offset -lt 0 -or $offset + 6 -gt $bytes.Length -or
        [BitConverter]::ToUInt32($bytes, $offset) -ne 0x4550 -or
        [BitConverter]::ToUInt16($bytes, $offset + 4) -ne 0x8664) {
        throw "Expected an x64 PE file: $file"
    }
}
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$assets = @((Join-Path $dist 'FL-Rust-Plugin-Manager-Setup.exe'))
if ($IncludePortable) {
    $stage = Join-Path $dist ("stage-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $stage | Out-Null
    New-Item -ItemType Directory (Join-Path $stage 'scripts') | Out-Null
    Copy-Item -LiteralPath $catalog, $scanner -Destination $stage
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $stage
    Copy-Item -LiteralPath (Join-Path $root 'docs\PORTABLE.md') -Destination (Join-Path $stage 'README.md')
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'install-bridge.ps1'), (Join-Path $PSScriptRoot 'uninstall-bridge.ps1') -Destination (Join-Path $stage 'scripts')
    $zip = Join-Path $dist "FL-Rust-Plugin-Manager-v$version-windows-x64.zip"
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force
    $assets += $zip
}
$hashes = foreach ($file in $assets) {
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($file))"
}
[IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), ($hashes -join "`n") + "`n")
$assets += Join-Path $dist 'SHA256SUMS.txt'
# Upload only these files. Other builds and verification reports may remain in dist.
[IO.File]::WriteAllLines((Join-Path $dist 'release-assets.txt'), [string[]]($assets | ForEach-Object { [IO.Path]::GetFileName($_) }))
$releaseNotes = "# FL Rust Plugin Manager $version" + [Environment]::NewLine + [Environment]::NewLine +
    $notes + [Environment]::NewLine + [Environment]::NewLine +
    'Windows x64. Setup installs for the current user. See docs/RELEASE-REVIEW.md for verification limits.' + [Environment]::NewLine
[IO.File]::WriteAllText((Join-Path $dist "release-notes-v$version.md"), $releaseNotes)
Write-Output "Release files are in $dist"
