param([Parameter(Mandatory)][string]$Executable, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)$') { throw 'Expected a three-part version.' }
$parts = @([int]$Matches[1], [int]$Matches[2], [int]$Matches[3], 0)
if ($parts | Where-Object { $_ -gt 65535 }) { throw 'Version component exceeds 65535.' }
if (-not ('FlrpmResource' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FlrpmResource {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    public static extern IntPtr BeginUpdateResource(string file, bool deleteExisting);
    [DllImport("kernel32.dll", SetLastError=true)]
    public static extern bool UpdateResource(IntPtr handle, IntPtr type, IntPtr name, ushort language, byte[] data, uint length);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    public static extern bool EndUpdateResource(IntPtr handle, bool discard);
}
'@
}
$stream = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($stream, [Text.Encoding]::Unicode, $true)
function Align-Resource {
    while (($stream.Position % 4) -ne 0) { $writer.Write([byte]0) }
}
function Write-ResourceString([string]$Text) {
    $writer.Write([Text.Encoding]::Unicode.GetBytes($Text + [char]0))
}
function Write-ResourceBlock([string]$Key, [uint16]$ValueLength, [uint16]$Kind, [scriptblock]$Body) {
    Align-Resource
    $start = $stream.Position
    $writer.Write([uint16]0); $writer.Write($ValueLength); $writer.Write($Kind)
    Write-ResourceString $Key
    Align-Resource
    & $Body
    $end = $stream.Position
    $stream.Position = $start
    $writer.Write([uint16]($end - $start))
    $stream.Position = $end
}
Write-ResourceBlock 'VS_VERSION_INFO' 52 0 {
    foreach ($number in @([Convert]::ToUInt32('FEEF04BD', 16), [uint32]0x10000,
        [uint32](($parts[0] -shl 16) -bor $parts[1]), [uint32](($parts[2] -shl 16) -bor $parts[3]),
        [uint32](($parts[0] -shl 16) -bor $parts[1]), [uint32](($parts[2] -shl 16) -bor $parts[3]),
        [uint32]0x3f, [uint32]0, [uint32]0x40004, [uint32]1, [uint32]0, [uint32]0, [uint32]0)) {
        $writer.Write([uint32]$number)
    }
    Write-ResourceBlock 'StringFileInfo' 0 1 {
        Write-ResourceBlock '040904B0' 0 1 {
            $strings = [ordered]@{
                CompanyName = 'FL Rust Plugin Manager'
                FileDescription = 'FL Rust Plugin Manager Setup'
                FileVersion = $Version
                ProductName = 'FL Rust Plugin Manager'
                ProductVersion = $Version
                OriginalFilename = 'FL-Rust-Plugin-Manager-Setup.exe'
            }
            foreach ($key in $strings.Keys) {
                $value = [string]$strings[$key]
                Write-ResourceBlock $key ([uint16]($value.Length + 1)) 1 { Write-ResourceString $value }
            }
        }
    }
    Write-ResourceBlock 'VarFileInfo' 0 1 {
        Write-ResourceBlock 'Translation' 4 0 { $writer.Write([uint32]0x04B00409) }
    }
}
$writer.Flush()
$data = $stream.ToArray()
$writer.Dispose(); $stream.Dispose()
$handle = [FlrpmResource]::BeginUpdateResource((Resolve-Path -LiteralPath $Executable).Path, $false)
if ($handle -eq [IntPtr]::Zero) { throw "BeginUpdateResource failed: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
if (-not [FlrpmResource]::UpdateResource($handle, [IntPtr]16, [IntPtr]1, 0x409, $data, $data.Length)) {
    $errorCode = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
    [FlrpmResource]::EndUpdateResource($handle, $true) | Out-Null
    throw "UpdateResource failed: $errorCode"
}
if (-not [FlrpmResource]::EndUpdateResource($handle, $false)) { throw 'EndUpdateResource failed.' }
