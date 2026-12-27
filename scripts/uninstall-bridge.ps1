$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'plugin-catalog.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    $exe = Join-Path $root 'target\release\plugin-catalog.exe'
}
$shortcutPath = Join-Path ([Environment]::GetFolderPath('Startup')) 'PatchRadar FL Bridge.lnk'
if (Test-Path -LiteralPath $shortcutPath) {
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($shortcutPath)
    if ($shortcut.TargetPath -ne $exe) {
        throw "The shortcut at $shortcutPath points to a different executable."
    }
    Remove-Item -LiteralPath $shortcutPath
}
if (Test-Path -LiteralPath $exe -PathType Leaf) {
    Start-Process -FilePath $exe -ArgumentList '--stop-bridge' -WindowStyle Hidden -Wait
}
Write-Output 'PatchRadar FL bridge removed from startup and stopped.'
