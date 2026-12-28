$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$localCargo = Join-Path $root '.tools\cargo\bin\cargo.exe'
if (Test-Path $localCargo) {
    $env:RUSTUP_HOME = Join-Path $root '.tools\rustup'
    $env:CARGO_HOME = Join-Path $root '.tools\cargo'
    $cargo = $localCargo
} else {
    $cargo = (Get-Command cargo -ErrorAction Stop).Source
}
Push-Location $root
try {
    foreach ($arguments in @(
        @('test', '--locked'),
        @('clippy', '--locked', '--all-targets', '--', '-D', 'warnings'),
        @('build', '--locked', '--release')
    )) {
        & $cargo @arguments
        if ($LASTEXITCODE -ne 0) { throw "Cargo failed with exit code $LASTEXITCODE" }
    }
    Write-Output (Join-Path $root 'target\release\fl-rust-plugin-manager.exe')
} finally {
    Pop-Location
}
