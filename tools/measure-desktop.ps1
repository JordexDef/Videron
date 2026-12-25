#Requires -Version 7.4
# Windows. Run on an idle desktop with the two benchmark builds and a synthetic library.
# Example: ./tools/measure-desktop.ps1 -RustExe rust.exe -GoExe go.exe -Fixture library.json -OutDir .local/compare
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$RustExe,
    [Parameter(Mandatory)][string]$GoExe,
    [Parameter(Mandatory)][string]$Fixture,
    [Parameter(Mandatory)][string]$OutDir,
    [ValidateRange(1, 100)][int]$Repeat = 3
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Windows process performance counters are required.' }
$binary = @{ rust = (Resolve-Path -LiteralPath $RustExe).Path; go = (Resolve-Path -LiteralPath $GoExe).Path }
$Fixture = (Resolve-Path -LiteralPath $Fixture).Path
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
[void][IO.Directory]::CreateDirectory($OutDir)
if ([IO.Directory]::GetFileSystemEntries($OutDir).Length) { throw "Use an empty output directory: $OutDir" }
$csv = Join-Path $OutDir 'metrics.csv'
Get-FileHash -LiteralPath @($binary.rust, $binary.go, $Fixture) -Algorithm SHA256 |
    Select-Object Path, Hash | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $OutDir 'inputs.json')

function Wait-DesktopGate($Process, $Root, $File) {
    $path = Join-Path $Root $File
    $failure = Join-Path $Root 'error.json'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (![IO.File]::Exists($path)) {
        if ([IO.File]::Exists($failure)) { throw "Benchmark failed before $File. Check error.json." }
        if ($clock.Elapsed.TotalSeconds -gt 120) { throw "Timed out waiting for $File." }
        if ($Process.WaitForExit(20)) { throw "Process exited before $File (exit $($Process.ExitCode))." }
    }
}

# The raw WMI class exposes cumulative bytes and CPU ticks, despite the "Persec"
# and "Percent" names. ElapsedTime is the process start FILETIME, not its age.
function Get-DesktopTree($Process) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $rows = Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process -Property @(
        'IDProcess', 'CreatingProcessID', 'Name', 'ElapsedTime', 'Timestamp_Sys100NS',
        'PercentProcessorTime', 'IOReadBytesPersec', 'IOWriteBytesPersec',
        'WorkingSet', 'WorkingSetPrivate', 'PrivateBytes'
    )
    $queryMs = $clock.ElapsedMilliseconds
    $root = $rows | Where-Object IDProcess -EQ $Process.Id
    if (!$root -or $root.ElapsedTime -ne $Process.StartTime.ToFileTimeUtc()) {
        throw 'Benchmark process missing from Windows counters.'
    }
    # Keep only descendants of this exact process, including nested WebView2 helpers.
    $tree = @{ $root.IDProcess = $root }
    do {
        $count = $tree.Count
        foreach ($row in $rows) {
            $parent = $tree[$row.CreatingProcessID]
            if ($parent -and $row.ElapsedTime -ge $parent.ElapsedTime) { $tree[$row.IDProcess] = $row }
        }
    } until ($count -eq $tree.Count)
    $members = foreach ($row in $tree.Values) {
        [pscustomobject]@{
            Id = $row.IDProcess; Parent = $row.CreatingProcessID; Name = $row.Name
            Started = [string]$row.ElapsedTime
            CpuTicks = $row.PercentProcessorTime
            ReadBytes = $row.IOReadBytesPersec; WrittenBytes = $row.IOWriteBytesPersec
            WS = $row.WorkingSet; PrivateWS = $row.WorkingSetPrivate; PrivateBytes = $row.PrivateBytes
        }
    }
    [pscustomobject]@{ SampleTime = [string]$root.Timestamp_Sys100NS; QueryMs = $queryMs; Members = @($members) }
}

function Measure-DesktopPhase($App, $Round, $Order, $Phase, $Before, $After) {
    $elapsed = ([long]$After.SampleTime - [long]$Before.SampleTime) / 10000.0
    if ($elapsed -le 0) { throw 'Non-increasing process counter timestamp.' }
    $start = @{}
    foreach ($row in $Before.Members) { $start[$row.Id] = $row }
    $ticks = $read = $written = $joined = $matched = 0
    foreach ($row in $After.Members) {
        $old = $start[$row.Id]
        if ($old -and $old.Started -eq $row.Started) {
            $matched++
        } else {
            $joined++
            # Only count the lifetime totals of new processes born in this window.
            if ([long]$row.Started -lt [long]$Before.SampleTime) { continue }
            $old = $null
        }
        $ticks += [long]$row.CpuTicks - [long]$old.CpuTicks
        $read += [long]$row.ReadBytes - [long]$old.ReadBytes
        $written += [long]$row.WrittenBytes - [long]$old.WrittenBytes
    }
    $cpu = $ticks / 10000.0
    # Memory is sampled at phase end. Summed WS includes shared pages more than once.
    # Process I/O includes pipes and other non-disk transfers. Exited helpers can
    # leave their last increments unobserved between these two snapshots.
    [pscustomobject]@{
        App = $App; Repeat = $Round; Order = $Order; Phase = $Phase
        ElapsedMs = [math]::Round($elapsed, 3); CpuMs = [math]::Round($cpu, 3)
        CpuMsPerSecond = [math]::Round($cpu * 1000 / $elapsed, 3)
        CpuPercentOfCore = [math]::Round($cpu * 100 / $elapsed, 3)
        WorkingSetMiB = [math]::Round(($After.Members | Measure-Object WS -Sum).Sum / 1MB, 3)
        PrivateWSMiB = [math]::Round(($After.Members | Measure-Object PrivateWS -Sum).Sum / 1MB, 3)
        PrivateBytesMiB = [math]::Round(($After.Members | Measure-Object PrivateBytes -Sum).Sum / 1MB, 3)
        ReadBytes = $read; WrittenBytes = $written; Processes = $After.Members.Count
        WebView2 = @($After.Members | Where-Object Name -Like 'msedgewebview2*').Count
        Joined = $joined; Exited = $Before.Members.Count - $matched
    }
}

# Raw GPU engine counters count engine time, which can overlap across engines.
# Read while the app stays idle. Never request GPU counters in the action loop.
function Get-DesktopGpu($Tree) {
    $totals = @{}
    try {
        $rows = Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Property Name, UtilizationPercentage
        foreach ($row in $rows) {
            if ($row.Name -match '^pid_([0-9]+)_' -and $Tree.Members.Id -contains [int]$Matches[1]) {
                $totals[$row.Name] = [long]$row.UtilizationPercentage
            }
        }
    } catch { Write-Warning 'GPU counters unavailable' }
    return $totals
}

# Cross-check I/O counters with file metadata inside the disposable profile.
# This observes changes to files, not physical storage activity or short-lived files.
function Get-ProfileStamp($Root) {
    $stamp = @{}
    foreach ($file in Get-ChildItem -LiteralPath $Root -File -Recurse -Force -ErrorAction SilentlyContinue) {
        $stamp[[IO.Path]::GetRelativePath($Root, $file.FullName)] = "$($file.Length) $($file.LastWriteTimeUtc.Ticks)"
    }
    return $stamp
}

function Invoke-DesktopTrial($App, $Round, $Order) {
    $run = Join-Path $OutDir ('{0:00}-{1}' -f $Round, $App)
    [void][IO.Directory]::CreateDirectory($run)
    $temp = [IO.Directory]::CreateTempSubdirectory('vd-desktop-')
    $root = $temp.FullName
    $process = $null
    try {
        $paths = @{ VIDERON_BENCH_DIR = $root; USERPROFILE = $root; HOME = $root }
        foreach ($name in 'APPDATA', 'LOCALAPPDATA', 'WEBVIEW2_USER_DATA_FOLDER', 'TEMP') {
            $paths[$name] = [IO.Directory]::CreateDirectory((Join-Path $root $name)).FullName
        }
        $paths.TMP = $paths.TEMP
        $paths.HOMEDRIVE = [IO.Path]::GetPathRoot($root).TrimEnd('\')
        $paths.HOMEPATH = $root.Substring($paths.HOMEDRIVE.Length)
        Copy-Item -LiteralPath $Fixture -Destination (Join-Path $root 'library.json')
        $options = @{
            FilePath = $binary[$App]; ArgumentList = '--desktop-bench'; WorkingDirectory = $root
            WindowStyle = 'Hidden'; Environment = $paths; PassThru = $true
            RedirectStandardOutput = Join-Path $run 'stdout.log'
            RedirectStandardError = Join-Path $run 'stderr.log'
        }
        $process = Start-Process @options
        Wait-DesktopGate $process $root 'ready.json'
        Start-Sleep -Milliseconds 1500
        $warmup = Get-DesktopTree $process
        Start-Sleep -Seconds 4
        $profile = Get-ProfileStamp $root
        $gpuBefore = Get-DesktopGpu $warmup
        $initial = Get-DesktopTree $process
        Start-Sleep -Seconds 4
        $idle = Get-DesktopTree $process
        $gpuAfter = Get-DesktopGpu $idle
        $gpuTicks = 0L
        $matched = 0
        foreach ($engine in $gpuBefore.Keys) {
            if ($gpuAfter.ContainsKey($engine)) {
                $matched++
                $gpuTicks += $gpuAfter[$engine] - $gpuBefore[$engine]
            }
        }
        $gpuMs = if ($matched) { $gpuTicks / 10000.0 } else { $null }
        $after = Get-ProfileStamp $root
        $changed = @(($profile.Keys + $after.Keys) | Sort-Object -Unique | Where-Object { $profile[$_] -ne $after[$_] })
        # The app holds each state until released. Never poll WMI in the frame loop.
        $exercise = [Diagnostics.Stopwatch]::StartNew()
        [IO.File]::WriteAllText((Join-Path $root 'run.flag'), '')
        Wait-DesktopGate $process $root 'result.json'
        $exercise.Stop()
        $active = Get-DesktopTree $process
        [IO.File]::WriteAllText((Join-Path $root 'stop.flag'), '')
        if (!$process.WaitForExit(15000)) { throw 'Benchmark did not stop.' }
        if ($process.ExitCode) { throw "Benchmark exited with code $($process.ExitCode)." }
        foreach ($name in 'ready.json', 'result.json') {
            $json = Get-Content -LiteralPath (Join-Path $root $name) -Raw | ConvertFrom-Json -AsHashtable
            if (!$json -or $json.error) { throw "Invalid $name in $run" }
        }
        $summary = @(
            Measure-DesktopPhase $App $Round $Order startupTail $warmup $initial
            Measure-DesktopPhase $App $Round $Order idle $initial $idle
            Measure-DesktopPhase $App $Round $Order active $idle $active
        )
        @{
            GpuEngines = $matched; IdleGpuEngineMs = $gpuMs
            IdleProfileChanges = $changed; StartupTail = $warmup
            IdleStart = $initial; IdleEnd = $idle; ActiveEnd = $active
            ExerciseGateMs = $exercise.ElapsedMilliseconds; Summary = $summary
        } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $run 'metrics.json')
        if ($App -eq 'go' -and ($summary.WebView2 -contains 0)) { throw "WebView2 missing from $run." }
        # Use the same decimal separator in reports from English and Russian PCs.
        $culture = [cultureinfo]::CurrentCulture
        try {
            [cultureinfo]::CurrentCulture = [cultureinfo]::InvariantCulture
            $summary | Export-Csv -LiteralPath $csv -NoTypeInformation -Append
        } finally {
            [cultureinfo]::CurrentCulture = $culture
        }
        $summary
    } finally {
        if ($process) {
            if (!$process.HasExited) {
                [IO.File]::WriteAllText((Join-Path $root 'stop.flag'), '')
                if (!$process.WaitForExit(3000)) { $process.Kill($true); [void]$process.WaitForExit(3000) }
            }
            $process.Dispose()
        }
        foreach ($name in 'ready.json', 'result.json', 'error.json') {
            $path = Join-Path $root $name
            if ([IO.File]::Exists($path)) { Copy-Item -LiteralPath $path -Destination $run }
        }
        $resolved = (Resolve-Path -LiteralPath $root).Path
        if ($resolved -eq $root -and $temp.Parent.FullName -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
            $temp.Name -like 'vd-desktop-*' -and !(Get-Item -LiteralPath $resolved).LinkType) {
            # WebView2 can keep its profile open briefly after Wails exits.
            for ($attempt = 0; $attempt -lt 12; $attempt++) {
                if ($App -eq 'go' -or $attempt) { Start-Sleep -Milliseconds 400 }
                if (![IO.Directory]::Exists($resolved)) { break }
                try {
                    Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop
                    break
                } catch {
                    if ($attempt -eq 11) { Write-Warning "Could not remove $resolved. $($_.Exception.Message)" }
                }
            }
        }
    }
}

# Alternate launch order to spread cache and warm-up effects between both builds.
$order = 0
for ($round = 1; $round -le $Repeat; $round++) {
    $apps = if ($round % 2) { 'rust', 'go' } else { 'go', 'rust' }
    foreach ($app in $apps) {
        $order++
        Write-Host "[$order/$($Repeat * 2)] $app"
        Invoke-DesktopTrial $app $round $order
    }
}
Write-Host "Metrics: $csv"
