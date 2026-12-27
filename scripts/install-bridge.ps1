$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'plugin-catalog.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    $exe = Join-Path $root 'target\release\plugin-catalog.exe'
}
$startup = [Environment]::GetFolderPath('Startup')
$shortcutPath = Join-Path $startup 'PatchRadar FL Bridge.lnk'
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
$shortcut.Description = 'PatchRadar FL integration bridge'
$shortcut.Save()
Start-Process -FilePath $exe -ArgumentList '--bridge' -WindowStyle Hidden
Write-Output "Installed $shortcutPath"
