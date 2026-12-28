$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$brand = 'FL Rust Plugin Manager'
foreach ($file in 'README.md','Cargo.toml','src/skin.rs','src/bin/scan.rs','docs/PORTABLE.md',
                  'docs/brand/logo.svg','docs/brand/promo.svg','scripts/generate-promo.py') {
    $content = Get-Content -LiteralPath (Join-Path $root $file) -Raw -Encoding UTF8
    if (!$content.Contains($brand)) { throw "$file missing $brand" }
}
$files = @(Get-ChildItem -Path "$root/src","$root/docs","$root/scripts" -Recurse -File -Include *.rs,*.svg,*.md,*.py,*.ps1)
foreach ($file in $files) {
    $content = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8
    if ($file.FullName -eq (Join-Path $root 'src/bridge.rs')) {
        # Existing bridge instances use these object names for compatibility.
        $content = $content.Replace('Local\\PatchRadarFL.Bridge.v1','').Replace('Local\\PatchRadarFL.Stop.v1','')
    }
    if ($content -match 'PatchRadar') { throw "Obsolete branding in $file" }
}
Write-Output "Branding OK: $brand"