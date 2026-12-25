# Windows. Build the release example first and stop other tests and builds.
# Each process runs one dataset on a disposable vault, including all assertions.
[CmdletBinding()]
param([string]$CompareBefore)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'The process memory measurement requires Windows.' }
$root = (Get-Item (Join-Path $PSScriptRoot '..')).FullName
$binary = Join-Path $root 'target\release\examples\import_cycle.exe'
if (!(Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw 'Build the example first with cargo build --locked --release --example import_cycle'
}
$checksum = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
$culture = [Globalization.CultureInfo]::InvariantCulture

function Measure-VideronImport([string]$Mode, [int]$Notes, [int]$Run, [string]$Source = 'folder', [string]$Program = $binary) {
    $proc = [Diagnostics.Process]::new()
    $proc.StartInfo.FileName = $Program
    $proc.StartInfo.WorkingDirectory = $root
    $proc.StartInfo.Arguments = if ($Mode -eq 'shared') { "$Notes --shared" } else { "$Notes" }
    if ($Source -eq "zip") { $proc.StartInfo.Arguments += " --zip" }
    $proc.StartInfo.UseShellExecute = $false
    $proc.StartInfo.CreateNoWindow = $true
    $proc.StartInfo.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $proc.StartInfo.RedirectStandardOutput = $true
    $proc.StartInfo.RedirectStandardError = $true
    $peak = 0L
    try {
        if (!$proc.Start()) { throw "Cannot start $binary" }
        $stdout = $proc.StandardOutput.ReadToEndAsync()
        $stderr = $proc.StandardError.ReadToEndAsync()
        # Read the kernel high-water mark, including fixture setup and checks.
        # This is deliberately separate from the Rust operation timers.
        do {
            try {
                $proc.Refresh()
                $peak = [Math]::Max($peak, $proc.PeakWorkingSet64)
            } catch {
                if (!$proc.HasExited) { throw }
            }
        } while (!$proc.WaitForExit(2))
        $out = $stdout.GetAwaiter().GetResult().Trim()
        $err = $stderr.GetAwaiter().GetResult()
        if ($proc.ExitCode -ne 0) { throw "$Mode $Notes run $Run failed. $err" }
        if ($peak -le 0) { throw "Missing working set for $Mode $Notes run $Run" }
    } finally {
        $proc.Dispose()
    }

    $fields = @{}
    foreach ($token in ($out -split '\s+')) {
        if ($token -match '^([a-z_]+)=(\S+)$') { $fields[$Matches[1]] = $Matches[2] }
    }
    $folders = if ($Notes -eq 50) { 15 } else { 150 }
    if ($fields.source -ne $Source -or ($Source -eq "zip" -and [long]$fields.zip_bytes -le 0) -or
        $fields.mode -ne $Mode -or $fields.notes -ne "$Notes" -or $fields.folders -ne "$folders" -or
        $fields.links -ne "$Notes" -or $fields.images -ne '5' -or
        [long]$fields.input_bytes -le 0 -or [long]$fields.main_bytes -le 0) {
        throw "Unexpected dataset in run $Run. $out"
    }
    foreach ($metric in 'prepare_ms','commit_ms','reopen_ms','undo_ms') {
        if ($fields[$metric] -notmatch '^\d+\.\d+$' -or !$fields[$metric]) { throw "Missing $metric. $out" }
    }
    $total = [decimal]::Parse($fields.prepare_ms, $culture) + [decimal]::Parse($fields.commit_ms, $culture)
    [pscustomobject][ordered]@{
        mode = $Mode
        source = $Source
        notes = $Notes
        run = $Run
        folders = $fields.folders
        links = $fields.links
        images = $fields.images
        input_bytes = $fields.input_bytes
        zip_bytes = $fields.zip_bytes
        main_bytes = $fields.main_bytes
        prepare_ms = $fields.prepare_ms
        commit_ms = $fields.commit_ms
        import_ms = $total.ToString('0.000', $culture)
        reopen_ms = $fields.reopen_ms
        undo_ms = $fields.undo_ms
        peak_working_set_bytes = $peak
        sha256 = (Get-FileHash -LiteralPath $Program -Algorithm SHA256).Hash
    }
}

$before = @()
if ($CompareBefore) { $CompareBefore = (Get-Item -LiteralPath $CompareBefore).FullName }
$rows = foreach ($scenario in 'library', 'shared') {
    foreach ($size in 50, 5000) {
        foreach ($repeat in 1..3) {
            Write-Host "Import $scenario $size ($repeat/3)"
            $pair = $CompareBefore -and $size -eq 5000 -and $scenario -eq 'library'
            if ($pair -and $repeat -ne 2) { $before += Measure-VideronImport library 5000 $repeat folder $CompareBefore }
            Measure-VideronImport $scenario $size $repeat
            if ($pair -and $repeat -eq 2) { $before += Measure-VideronImport library 5000 $repeat folder $CompareBefore }
        }
    }
}
$rows += foreach ($repeat in 1..3) {
    Write-Host "Import library ZIP 5000 ($repeat/3)"
    Measure-VideronImport library 5000 $repeat zip
}
if ($rows.Count -ne 15 -or (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -ne $checksum) {
    throw 'Incomplete dataset or changed executable. No results written.'
}
$directory = New-Item -ItemType Directory -Force -Path (Join-Path $root 'output')
$csv = Join-Path $directory.FullName 'performance-import-8.1.csv'
$rows | Export-Csv -NoTypeInformation -Encoding ascii -LiteralPath $csv
if ($before.Count -eq 3) {
    $before | Export-Csv -NoTypeInformation -Encoding ascii -LiteralPath (Join-Path $directory.FullName 'performance-import-before-8.1.csv')
}
Write-Output $csv
