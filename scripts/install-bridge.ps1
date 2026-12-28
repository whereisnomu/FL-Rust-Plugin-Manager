$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'fl-rust-plugin-manager.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    $exe = Join-Path $root 'target\release\fl-rust-plugin-manager.exe'
}
$startup = [Environment]::GetFolderPath('Startup')
$shortcutPath = Join-Path $startup 'FL Rust Plugin Manager Bridge.lnk'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw 'Build the release executable first with scripts\build.ps1.'
}
$shell = New-Object -ComObject WScript.Shell
if (Test-Path -LiteralPath $shortcutPath) {
    $existing = $shell.CreateShortcut($shortcutPath)
    if ($existing.TargetPath -ne $exe) {
        throw "A different shortcut already exists at $shortcutPath."
    }
}
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $exe
$shortcut.Arguments = '--bridge'
$shortcut.WorkingDirectory = Split-Path -Parent $exe
$shortcut.Description = 'FL Rust Plugin Manager integration bridge'
$shortcut.Save()
Start-Process -FilePath $exe -ArgumentList '--bridge' -WindowStyle Hidden
Write-Output "Installed $shortcutPath"
