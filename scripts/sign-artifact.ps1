param(
    [Parameter(Mandatory)][string[]]$Path,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$CertificateThumbprint,
    [string]$SignTool
)
$ErrorActionPreference = 'Stop'
$certificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$CertificateThumbprint"
$now = Get-Date
if (-not $certificate.HasPrivateKey -or $now -lt $certificate.NotBefore -or $now -gt $certificate.NotAfter) {
    throw 'The certificate needs a private key and must be within its validity period.'
}
$codeSigning = $certificate.EnhancedKeyUsageList | Where-Object { $_.ObjectId.ToString() -eq '1.3.6.1.5.5.7.3.3' }
if (-not $codeSigning) { throw 'The certificate does not permit code signing.' }
if (-not $SignTool) {
    $command = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($command) { $SignTool = $command.Source }
    else {
        $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
        $SignTool = Get-ChildItem -LiteralPath $sdk -Directory | Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
            Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    }
}
if (-not $SignTool -or -not (Test-Path -LiteralPath $SignTool -PathType Leaf)) { throw 'Windows SDK SignTool was not found.' }
foreach ($file in $Path) {
    $full = (Resolve-Path -LiteralPath $file).Path
    $existing = Get-AuthenticodeSignature -LiteralPath $full
    if ($existing.Status -ne 'NotSigned') {
        # A previous build may already have signed this exact binary.
        & (Join-Path $PSScriptRoot 'verify-signature.ps1') -Path $full -CertificateThumbprint $CertificateThumbprint -RequireWindowsTrust
        continue
    }
    & $SignTool sign /s My /sha1 $CertificateThumbprint /fd SHA256 /d 'FL Rust Plugin Manager' $full
    if ($LASTEXITCODE -ne 0) { throw "SignTool failed for $full ($LASTEXITCODE)." }
    & (Join-Path $PSScriptRoot 'verify-signature.ps1') -Path $full -CertificateThumbprint $CertificateThumbprint -RequireWindowsTrust
}
