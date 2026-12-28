param([string]$Setup = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Setup) { $Setup = Join-Path $root 'dist\FL-Rust-Plugin-Manager-Setup.exe' }
$Setup = (Resolve-Path -LiteralPath $Setup).Path
$catalog = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\fl-rust-plugin-manager.exe')).Path
$scanner = (Resolve-Path -LiteralPath (Join-Path $root 'target\release\plugin-scan.exe')).Path
$license = (Resolve-Path -LiteralPath (Join-Path $root 'LICENSE')).Path
$manifest = Get-Content -Raw (Join-Path $root 'Cargo.toml')
if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'Version not found.' }
$version = $Matches[1]
$bytes = [IO.File]::ReadAllBytes($Setup)
if ($bytes.Length -lt 256 -or [BitConverter]::ToUInt16($bytes, 0) -ne 0x5a4d) { throw 'Invalid DOS header.' }
$pe = [BitConverter]::ToInt32($bytes, 0x3c)
if ($pe -lt 0 -or $pe + 94 -gt $bytes.Length -or [BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550 -or
    [BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664 -or
    [BitConverter]::ToUInt16($bytes, $pe + 24 + 68) -ne 2) { throw 'Expected an x64 Windows GUI executable.' }
$info = (Get-Item -LiteralPath $Setup).VersionInfo
if ($info.ProductName -ne 'FL Rust Plugin Manager' -or $info.FileDescription -ne 'FL Rust Plugin Manager Setup' -or
    $info.ProductVersion -ne $version) { throw 'Unexpected installer version metadata.' }
function Test-Payload([string]$LicensePath) {
    $arguments = @('--verify-payload', ('"{0}"' -f $catalog), ('"{0}"' -f $scanner), ('"{0}"' -f $LicensePath))
    $p = Start-Process -FilePath $Setup -ArgumentList $arguments -Wait -PassThru
    return $p.ExitCode
}
if ((Test-Payload $license) -ne 0) { throw 'Embedded payload differs from release files.' }
$temp = [IO.Path]::GetTempFileName()
try {
    [IO.File]::WriteAllText($temp, 'corrupted payload')
    if ((Test-Payload $temp) -eq 0) { throw 'Corrupted payload was accepted.' }
} finally { Remove-Item -LiteralPath $temp -Force }
Write-Output 'Installer PE, metadata and embedded payload checks passed.'
