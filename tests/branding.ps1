$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$brand = 'FL Rust Plugin Manager'
foreach ($file in 'README.md','Cargo.toml','src/skin.rs','src/bin/scan.rs','docs/PORTABLE.md',
                  'docs/brand/logo.svg','docs/brand/promo.svg','scripts/generate-promo.py') {
    $content = Get-Content -LiteralPath (Join-Path $root $file) -Raw -Encoding UTF8
    if (!$content.Contains($brand)) { throw "$file missing $brand" }
    if ($file -eq 'src/skin.rs' -and $content -match 'FL Studio Plugin Manager v1\.8\.1\.5885') {
        throw 'Catalog still displays the native FL manager title'
    }
}

$files = Get-ChildItem -Path "$root/*" -File -Include *.md,Cargo.toml
$files += Get-ChildItem -Path "$root/src","$root/docs","$root/tests","$root/scripts" -Recurse -File -Include *.rs,*.svg,*.md,*.py,*.ps1
foreach ($file in $files) {
    $content = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8
    # Preserve the repository address and immutable v0.2.0 download URL.
    $content = $content -replace 'https://github\.com/whereisnomu/PatchRadar-FL(/releases/download/v0\.2\.0/PatchRadar-FL-v0\.2\.0-windows-x64\.zip)?',''
    # Session objects must interoperate with running bridges.
    if ($file.Name -eq 'bridge.rs') {
        $content = $content -replace 'Local\\\\PatchRadarFL\.(Bridge|Stop)\.v1',''
    }
    # Legacy distribution scripts are owned by the packaging task.
    if ($file.Name -in 'install-bridge.ps1','uninstall-bridge.ps1','package-release.ps1') {
        $content = $content -replace 'PatchRadar FL (Bridge\.lnk|integration bridge|bridge removed from startup and stopped\.)|PatchRadar-FL-v\$version-windows-x64\.zip',''
    }
    if ($file.FullName -ne $PSCommandPath -and $content -match 'PatchRadar') {
        throw "Obsolete branding in $file"
    }
}
Write-Output "Branding OK: $brand"
