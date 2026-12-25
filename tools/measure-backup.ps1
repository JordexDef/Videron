# Windows. Run outside of compilation, recording or other performance tests.
# Each row group gets a fresh process, profile and disposable Go server.
[CmdletBinding()]
param(
    [ValidateSet('plain', 'encrypted', 'sealed')][string[]]$Modes = @('plain', 'encrypted', 'sealed'),
    [ValidateSet(2, 32)][int[]]$Sizes = @(2, 32)
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'The working set sampler requires Windows.' }
$root = (Get-Item (Join-Path $PSScriptRoot '..')).FullName
$savedPath, $savedHome = $env:PATH, $env:CARGO_HOME
$savedMode, $savedVersions = $env:VD_RESTORE_MODE, $env:VD_RESTORE_VERSIONS
Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.local\rust\bin\cargo.exe') {
        $env:PATH = "$root\.local\rust\bin;$savedPath"
        $env:CARGO_HOME = "$root\.local\cargo"
    }
    $targetArgs = @('--locked','--release','--no-default-features','--features','server','--test','backup_performance')
    $artifacts = cargo test @targetArgs --no-run --message-format json-render-diagnostics
    if ($LASTEXITCODE) { throw 'Could not build the backup benchmark.' }
    $binary = $artifacts | ForEach-Object { ConvertFrom-Json $_ } | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'backup_performance' -and $_.executable
    } | Select-Object -ExpandProperty executable -Last 1
    if (!$binary) { throw 'Missing backup_performance test binary.' }
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss-fff'
    $output = New-Item -ItemType Directory -Force -Path ".local\measure-backup\$stamp"
    (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash | Set-Content -LiteralPath (Join-Path $output.FullName 'sha256.txt') -Encoding ascii
    $csv = Join-Path $output.FullName 'backups.csv'
    'mode,versions,run,archive_bytes,restore_ms,baseline_bytes,peak_bytes,samples' | Set-Content -LiteralPath $csv -Encoding ascii
    foreach ($scenario in $Modes) {
        foreach ($size in $Sizes) {
            $env:VD_RESTORE_MODE = $scenario
            $env:VD_RESTORE_VERSIONS = $size
            $report = Join-Path $output.FullName "$scenario-$size.log"
            ./tools/server-test.ps1 -ManagedBackups -Run {
                & $binary --ignored --nocapture --test-threads=1 > $report
            }
            $rows = @(Get-Content -LiteralPath $report | ForEach-Object {
                if ($_ -match "restore,($scenario,$size,[0-3],\d+,\d+\.\d+,\d+,\d+,\d+)$") { $Matches[1] }
            })
            if ($rows.Count -ne 4) { throw "Incomplete benchmark in $report" }
            $rows | Add-Content -LiteralPath $csv -Encoding ascii
            $rows
        }
    }
    Write-Output $csv
} finally {
    $env:PATH, $env:CARGO_HOME = $savedPath, $savedHome
    $env:VD_RESTORE_MODE, $env:VD_RESTORE_VERSIONS = $savedMode, $savedVersions
    Pop-Location
}
