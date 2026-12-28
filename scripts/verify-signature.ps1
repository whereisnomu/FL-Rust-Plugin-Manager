param(
    [Parameter(Mandatory)][string[]]$Path,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$CertificateThumbprint,
    [switch]$RequireWindowsTrust
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
try { Add-Type -AssemblyName System.Security.Cryptography.Pkcs } catch { }

# Read a definite-length DER value. Reject indefinite or truncated encodings.
function Read-DerValue([byte[]]$Bytes, [int]$Offset) {
    if ($Offset -lt 0 -or $Offset + 2 -gt $Bytes.Length) { throw 'Truncated DER.' }
    $tag = $Bytes[$Offset++]
    $length = [int]$Bytes[$Offset++]
    if ($length -band 0x80) {
        $count = $length -band 0x7f
        if ($count -lt 1 -or $count -gt 4 -or $Offset + $count -gt $Bytes.Length) { throw 'Invalid DER length.' }
        $length = [long]0
        for ($i = 0; $i -lt $count; $i++) { $length = ($length * 256) + $Bytes[$Offset++] }
    }
    if ($length -lt 0 -or $length -gt $Bytes.Length - $Offset) { throw 'Truncated DER value.' }
    [pscustomobject]@{ Tag = $tag; Start = $Offset; Length = $length; End = $Offset + $length }
}

foreach ($file in $Path) {
    $full = (Resolve-Path -LiteralPath $file).Path
    $bytes = [IO.File]::ReadAllBytes($full)
    if ($bytes.Length -lt 256 -or [BitConverter]::ToUInt16($bytes, 0) -ne 0x5a4d) { throw "Invalid PE: $full" }
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    if ($pe -lt 64 -or $pe + 24 -gt $bytes.Length -or [BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550) { throw "Invalid PE header: $full" }
    $sections = [BitConverter]::ToUInt16($bytes, $pe + 6)
    $optionalSize = [BitConverter]::ToUInt16($bytes, $pe + 20)
    $optional = $pe + 24
    if ($optional + $optionalSize -gt $bytes.Length -or $optionalSize -lt 136) { throw 'Invalid optional header.' }
    $magic = [BitConverter]::ToUInt16($bytes, $optional)
    $directoryStart = switch ($magic) { 0x10b { 96 } 0x20b { 112 } default { throw 'Unsupported PE format.' } }
    $checksum = $optional + 64
    $security = $optional + $directoryStart + 32
    $headers = [BitConverter]::ToInt32($bytes, $optional + 60)
    $table = $optional + $optionalSize
    if ($security + 8 -gt $table -or $table + 40 * $sections -gt $headers -or $headers -gt $bytes.Length) { throw 'Invalid PE layout.' }
    $certOffset = [BitConverter]::ToInt32($bytes, $security)
    $certSize = [BitConverter]::ToInt32($bytes, $security + 4)
    if ($certOffset -lt $headers -or $certOffset % 8 -ne 0 -or $certSize -lt 8 -or [long]$certOffset + $certSize -ne $bytes.Length) { throw 'Invalid certificate table.' }
    $length = [BitConverter]::ToInt32($bytes, $certOffset)
    if ($length -lt 8 -or $length -gt $certSize -or [BitConverter]::ToUInt16($bytes, $certOffset + 6) -ne 2) { throw 'Invalid WIN_CERTIFICATE.' }
    $cms = [System.Security.Cryptography.Pkcs.SignedCms]::new()
    $cms.Decode([byte[]]$bytes[($certOffset + 8)..($certOffset + $length - 1)])
    if ($cms.ContentInfo.ContentType.Value -ne '1.3.6.1.4.1.311.2.1.4' -or $cms.SignerInfos.Count -ne 1) { throw 'Unsupported Authenticode content.' }
    $cms.CheckSignature($true)
    $signer = $cms.SignerInfos[0].Certificate
    if ($null -eq $signer -or $signer.Thumbprint -ne $CertificateThumbprint) { throw "Unexpected signer: $full" }
    $content = $cms.ContentInfo.Content
    $outer = Read-DerValue $content 0
    $attribute = Read-DerValue $content $outer.Start
    $digestInfo = Read-DerValue $content $attribute.End
    $algorithm = Read-DerValue $content $digestInfo.Start
    $digest = Read-DerValue $content $algorithm.End
    $sha256Algorithm = [byte[]](0x06,0x09,0x60,0x86,0x48,0x01,0x65,0x03,0x04,0x02,0x01)
    if ($outer.Tag -ne 0x30 -or $outer.End -ne $content.Length -or $attribute.Tag -ne 0x30 -or
        $digestInfo.Tag -ne 0x30 -or $algorithm.Tag -ne 0x30 -or $digest.Tag -ne 4 -or
        $digest.Length -ne 32 -or $digest.End -ne $digestInfo.End -or $digestInfo.End -ne $outer.End -or
        $algorithm.Length -lt 11 -or
        [Convert]::ToBase64String($content, [int]$algorithm.Start, 11) -ne [Convert]::ToBase64String($sha256Algorithm)) {
        throw 'Expected a SHA-256 Authenticode digest.'
    }
    # Accept the conventional contiguous PE layout produced by our build.
    # Fail closed for unusual layouts instead of guessing at hash coverage.
    $ranges = @()
    for ($i = 0; $i -lt $sections; $i++) {
        $s = $table + 40 * $i
        $size = [BitConverter]::ToInt32($bytes, $s + 16)
        $offset = [BitConverter]::ToInt32($bytes, $s + 20)
        if ($size -lt 0 -or $offset -lt 0) { throw 'Invalid PE section.' }
        if ($size -gt 0) { $ranges += [pscustomobject]@{ Offset = $offset; Size = $size } }
    }
    $position = $headers
    foreach ($range in ($ranges | Sort-Object Offset)) {
        if ($range.Offset -ne $position -or [long]$position + $range.Size -gt $certOffset) { throw 'Unsupported PE section layout.' }
        $position += $range.Size
    }
    if ($position -gt $certOffset) { throw 'Invalid PE overlay.' }
    $stream = [IO.MemoryStream]::new()
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $stream.Write($bytes, 0, $checksum)
        $stream.Write($bytes, $checksum + 4, $security - $checksum - 4)
        $stream.Write($bytes, $security + 8, $certOffset - $security - 8)
        $stream.Position = 0
        $actual = [Convert]::ToBase64String($sha.ComputeHash($stream))
        $expected = [Convert]::ToBase64String($content, [int]$digest.Start, 32)
        if ($actual -ne $expected) { throw "Authenticode image digest mismatch: $full" }
    } finally { $sha.Dispose(); $stream.Dispose() }
    $windows = Get-AuthenticodeSignature -LiteralPath $full
    if ($RequireWindowsTrust -and $windows.Status -ne 'Valid') { throw "Windows trust failed for ${full}: $($windows.Status) $($windows.StatusMessage)" }
    [pscustomobject]@{
        Path = $full
        ImageIntegrity = 'Verified'
        Signer = $signer.Subject
        Thumbprint = $signer.Thumbprint
        WindowsStatus = [string]$windows.Status
        WindowsMessage = $windows.StatusMessage
        TimestampPresent = ($null -ne $windows.TimeStamperCertificate)
        Revocation = 'Windows policy only; no independent online revocation check'
        SHA256 = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash
    }
}
