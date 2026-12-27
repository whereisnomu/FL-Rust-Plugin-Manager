param(
    [string[]] $Roots = @(),
    [ValidateRange(1, 100)] [int] $Runs = 5
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\release\plugin-scan.exe'
if (!(Test-Path $exe)) { throw 'Build the release binaries first.' }
$outputDir = Join-Path $root ('target\benchmarks\' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $outputDir | Out-Null
$rows = @()
$firstHash = $null
for ($i = 1; $i -le $Runs; $i++) {
    $start = [Diagnostics.ProcessStartInfo]::new($exe)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    foreach ($path in $Roots) { $start.ArgumentList.Add($path) }
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        $watch.Stop()
        $data = $stdout.GetAwaiter().GetResult()
        $diagnostics = $stderr.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw "Scan failed: $diagnostics" }
        $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($data)))
        if ($null -eq $firstHash) {
            $firstHash = $hash
            [IO.File]::WriteAllText((Join-Path $outputDir 'manifest.tsv'), $data, [Text.Encoding]::UTF8)
        } elseif ($hash -ne $firstHash) {
            throw 'The scan results changed between runs.'
        }
        $rows += [pscustomobject]@{
            Run = $i
            ProcessMs = [math]::Round($watch.Elapsed.TotalMilliseconds, 3)
            Scanner = $diagnostics.Trim()
            SHA256 = $hash
        }
    } finally { $process.Dispose() }
}
$rows | Export-Csv (Join-Path $outputDir 'runs.csv') -Encoding utf8
$times = @($rows.ProcessMs | Sort-Object)
$middle = [int][math]::Floor($Runs / 2)
$median = if ($Runs % 2) { $times[$middle] } else { ($times[$middle - 1] + $times[$middle]) / 2 }
$rows | Format-Table Run, ProcessMs, Scanner -AutoSize
Write-Output "Median process time: $median ms"
Write-Output "Results: $outputDir"
Write-Output 'Filesystem cache was not controlled.'
