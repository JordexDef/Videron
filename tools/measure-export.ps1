# Windows. Run after cargo build --release --locked --example export_cycle.
# Keep process peak (including fixtures and assertions) separate from timings.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = (Get-Item (Join-Path $PSScriptRoot '..')).FullName
$binary = Join-Path $root 'target\release\examples\export_cycle.exe'
$hash = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash

function Measure-VideronExport([string]$Dataset, [int]$Run) {
    $proc = [Diagnostics.Process]::new()
    $proc.StartInfo.FileName = $binary
    $proc.StartInfo.WorkingDirectory = $root
    $proc.StartInfo.Arguments = $Dataset
    $proc.StartInfo.UseShellExecute = $false
    $proc.StartInfo.CreateNoWindow = $true
    $proc.StartInfo.WindowStyle = 'Hidden'
    $proc.StartInfo.RedirectStandardOutput = $true
    $proc.StartInfo.RedirectStandardError = $true
    $peak = 0L
    try {
        if (!$proc.Start()) { throw "Cannot start $binary" }
        $stdout = $proc.StandardOutput.ReadToEndAsync()
        $stderr = $proc.StandardError.ReadToEndAsync()
        do {
            try {
                $proc.Refresh()
                $peak = [Math]::Max($peak, $proc.PeakWorkingSet64)
            } catch {
                if (!$proc.HasExited) { throw }
            }
        } while (!$proc.WaitForExit(5))
        $rows = $stdout.GetAwaiter().GetResult().Trim() -split '\r?\n'
        $err = $stderr.GetAwaiter().GetResult()
        if ($proc.ExitCode -ne 0) { throw "$Dataset run $Run failed. $err" }
        $expected = if ($Dataset -eq 'ai') { 4 } else { 1 }
        if ($peak -le 0 -or $rows.Count -ne $expected) { throw "Incomplete run $Dataset $Run" }
        foreach ($line in $rows) {
            $rec = $line | ConvertFrom-Json
            $rec | Add-Member -NotePropertyName run -NotePropertyValue $Run
            $rec | ConvertTo-Json -Compress
        }
        [pscustomobject]@{
            run = $Run
            operation = 'full_process'
            dataset = $Dataset
            peak_mib = [math]::Round($peak/1MB, 2)
            sha256 = $hash
        } | ConvertTo-Json -Compress
    } finally {
        $proc.Dispose()
    }
}

$trials = foreach ($run in 1..3) {
    foreach ($dataset in '50', '5000', 'ai') {
        Measure-VideronExport $dataset $run
    }
}
$dir = New-Item -ItemType Directory -Force -Path (Join-Path $root 'output')
$trials | Set-Content -LiteralPath (Join-Path $dir.FullName 'performance-8.3-export.jsonl') -Encoding utf8
$trials
