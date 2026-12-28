$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'fl-rust-plugin-manager.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    $exe = Join-Path $root 'target\release\fl-rust-plugin-manager.exe'
}
$shortcutPath = Join-Path ([Environment]::GetFolderPath('Startup')) 'FL Rust Plugin Manager Bridge.lnk'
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
Write-Output 'FL Rust Plugin Manager bridge removed from startup and stopped.'
