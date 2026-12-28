param(
    [Parameter(Mandatory)][string]$SignedFile,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$CertificateThumbprint
)
$ErrorActionPreference = 'Stop'
$verify = Join-Path (Split-Path -Parent $PSScriptRoot) 'scripts/verify-signature.ps1'
function Assert-Rejected([scriptblock]$Action, [string]$Name) {
    $rejected = $false
    try { & $Action | Out-Null } catch { $rejected = $true }
    if (-not $rejected) { throw "Expected rejection: $Name" }
}
$result = & $verify -Path $SignedFile -CertificateThumbprint $CertificateThumbprint -RequireWindowsTrust
if ($result.ImageIntegrity -ne 'Verified' -or $result.WindowsStatus -ne 'Valid') { throw 'Valid signature rejected.' }
Assert-Rejected { & $verify -Path $SignedFile -CertificateThumbprint ('0' * 40) } 'wrong signer'
$dir = Join-Path ([IO.Path]::GetTempPath()) ('flrpm-signature-test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($dir) | Out-Null
$tampered = Join-Path $dir 'tampered.exe'
try {
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $SignedFile).Path)
    # Alter the DOS stub, which is covered by the Authenticode image digest.
    $bytes[0x40] = $bytes[0x40] -bxor 1
    [IO.File]::WriteAllBytes($tampered, $bytes)
    Assert-Rejected { & $verify -Path $tampered -CertificateThumbprint $CertificateThumbprint } 'modified image'
} finally {
    if ([IO.File]::Exists($tampered)) { [IO.File]::Delete($tampered) }
    [IO.Directory]::Delete($dir)
}
Write-Output 'Signature contract passed: valid image, wrong signer, modified image.'
