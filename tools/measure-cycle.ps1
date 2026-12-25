# Windows, disposable fixtures. Run from an idle machine after each pair of steps.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+$')][string]$Step,
    [switch]$Built
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$savedPath, $savedHome, $savedFxc = $env:PATH, $env:CARGO_HOME, $env:GPUI_FXC_PATH

function Get-VideronCounters([int]$ProcessId) {
    Get-CimInstance -ClassName Win32_Process -Filter "ProcessId=$ProcessId" -Property @(
        'KernelModeTime', 'UserModeTime', 'WorkingSetSize', 'ReadTransferCount', 'WriteTransferCount'
    )
}

Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.local\rust\bin\cargo.exe') {
        $env:PATH = "$root\.local\rust\bin;$savedPath"
        $env:CARGO_HOME = "$root\.local\cargo"
    }
    if (!$env:GPUI_FXC_PATH -and (Test-Path -LiteralPath '.local\gpui-shader.exe')) {
        $env:GPUI_FXC_PATH = "$root\.local\gpui-shader.exe"
    }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    if (!$Built) {
        cargo build --locked --release --bin videron-map
        if ($LASTEXITCODE) { throw 'Desktop build failed.' }
    }
    $exe = (Resolve-Path -LiteralPath (Join-Path $target 'release\videron-map.exe')).Path
    $examples = 'measure_save', 'measure_reading', 'measure_routes', 'measure_metrics', 'measure_search', 'measure_quick', 'measure_data_buffer', 'measure_data_store', 'measure_data_ops', 'measure_delimited', 'measure_terminal', 'shared_perf'
    $exampleArgs = foreach ($name in $examples) { '--example'; $name }
    cargo build --locked --release --no-default-features @exampleArgs
    if ($LASTEXITCODE) { throw 'Fixture build failed.' }

    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss-fff'
    $out = New-Item -ItemType Directory -Force -Path ".local\measure-cycle\$Step-$stamp"
    Write-Output "Logs: $($out.FullName)"
    Get-FileHash -LiteralPath $exe | Select-Object -ExpandProperty Hash |
        Set-Content -LiteralPath (Join-Path $out 'binary.sha256')
    $frames = Join-Path $out 'frames.log'
    $errors = Join-Path $out 'errors.log'
    # Sample inside each 2 s pause. Never attribute a slow query crossing the
    # end of an idle period to the idle workload.
    $lastMarker = ''
    $idle = @()
    # Raw physical-disk traffic is system-wide. Keep it separate from process
    # transfer counters (which also include pipes and other non-disk I/O).
    $physical = @()
    $disk = $env:VD_PHYSICAL_DISK -eq '1'
    function Get-VideronDiskSnapshot {
        try {
            Get-CimInstance Win32_PerfRawData_PerfDisk_PhysicalDisk -Filter "Name='_Total'" -Property @(
                'DiskReadBytesPersec', 'DiskWriteBytesPersec', 'Timestamp_Sys100NS'
            ) -ErrorAction Stop
        } catch { return $null }
    }
    # Load both CIM providers before the first timed pause. Provider startup
    # can otherwise outlast the first sample on a cold machine.
    if ($disk) { $null = Get-VideronDiskSnapshot }
    try { $null = Get-VideronCounters $PID } catch { Write-Verbose 'Process counters unavailable.' }
    $app = Start-Process -FilePath $exe -WindowStyle Hidden -ArgumentList '--measure' -PassThru `
        -RedirectStandardOutput $frames -RedirectStandardError $errors

    $deadline = (Get-Date).AddMinutes(3)
    while (!$app.WaitForExit(100)) {
        if ((Get-Date) -gt $deadline) { throw 'GPUI measurement timed out.' }
        $marker = [string](Get-Content -LiteralPath $frames -Tail 1)
        if ($marker -eq $lastMarker -or $marker -notmatch '^idle begin (\d+)$') { continue }
        $lastMarker = $marker
        $scene = $Matches[1]
        try {
            if ($disk) { $diskA = Get-VideronDiskSnapshot }
            $a = Get-VideronCounters $app.Id
            $clock = [Diagnostics.Stopwatch]::StartNew()
            Start-Sleep -Milliseconds 1000
            $b = Get-VideronCounters $app.Id
            $clock.Stop()
            if ($disk) { $diskB = Get-VideronDiskSnapshot }
        } catch {
            Write-Warning "Process counters unavailable for scene $scene."
            continue
        }
        if (!$a -or !$b -or [string](Get-Content -LiteralPath $frames -Tail 1) -ne $marker) { continue }
        if ($disk -and $diskA -and $diskB -and
            $diskB.Timestamp_Sys100NS -gt $diskA.Timestamp_Sys100NS -and
            $diskB.DiskReadBytesPersec -ge $diskA.DiskReadBytesPersec -and
            $diskB.DiskWriteBytesPersec -ge $diskA.DiskWriteBytesPersec) {
            $physical += [pscustomobject]@{
                Scene = $scene
                ElapsedMs = [math]::Round(($diskB.Timestamp_Sys100NS - $diskA.Timestamp_Sys100NS)/10000, 3)
                SystemDiskReadBytes = $diskB.DiskReadBytesPersec - $diskA.DiskReadBytesPersec
                SystemDiskWrittenBytes = $diskB.DiskWriteBytesPersec - $diskA.DiskWriteBytesPersec
            }
        }
        $idle += [pscustomobject]@{
            Scene = $scene
            ElapsedMs = $clock.ElapsedMilliseconds
            CpuMs = [math]::Round((($b.UserModeTime - $a.UserModeTime) + ($b.KernelModeTime - $a.KernelModeTime)) / 10000, 3)
            WorkingSetMiB = [math]::Round($b.WorkingSetSize / 1MB, 2)
            ReadBytes = $b.ReadTransferCount - $a.ReadTransferCount
            WrittenBytes = $b.WriteTransferCount - $a.WriteTransferCount
        }
    }
    $app.WaitForExit()
    if ($app.ExitCode) {
        Get-Content -LiteralPath $errors
        throw "GPUI measurement failed ($($app.ExitCode))."
    }
    $lines = Get-Content -LiteralPath $frames
    $lines
    if (@($lines -match '^wheel to draw ms ').Count -ne 3) {
        throw 'Missing wheel timings. Rebuild the desktop binary without -Built.'
    }
    foreach ($phase in 'samples', 'level to draw') {
        if (@($lines -match "^voice $phase ms p50 ").Count -ne 1) {
            throw "Missing or duplicate voice $phase timings. Rebuild the desktop binary without -Built."
        }
    }
    if ([version]$Step -ge [version]'10.2') {
        foreach ($phase in 'switch en', 'switch ru', 'draw en', 'draw ru', 'check every name') {
            if (@($lines -match "^settings $phase ms p50 ").Count -ne 1) {
                throw "Missing or duplicate settings $phase timings. Rebuild the desktop binary without -Built."
            }
        }
    }
    if ([version]$Step -ge [version]'10.4') {
        foreach ($zoom in 100, 120) {
            if (@($lines -match "^transition scale to $zoom% ms p50 ").Count -ne 1) {
                throw "Missing UI zoom timings for $zoom%."
            }
            foreach ($mode in 'animated', 'reduced') {
                foreach ($phase in 'open', 'close') {
                    if (@($lines -match "^transition $zoom% $mode $phase ms p50 ").Count -ne 1) {
                        throw "Missing $zoom% $mode $phase timings."
                    }
                }
                if (@($lines -match "^display $zoom% $mode idle frames in 2s ").Count -ne 1) {
                    throw "Missing $zoom% $mode idle sample."
                }
            }
        }
    }
    if ([version]$Step -ge [version]'10.12') {
        foreach ($phase in 'all', 'pinned', 'map') {
            foreach ($suffix in '', ' to draw') {
                if (@($lines -match "^collection $phase${suffix} ms p50 ").Count -ne 1) {
                    throw "Missing or duplicate list measurement for $phase${suffix}."
                }
            }
        }
    }
    if ([version]$Step -ge [version]'10.14') {
        foreach ($phase in 'open', 'filter', 'map', 'return') {
            foreach ($suffix in '', ' to draw') {
                if (@($lines -match "^tasks $phase${suffix} ms p50 ").Count -ne 1) {
                    throw "Missing or duplicate task measurement for $phase${suffix}."
                }
            }
        }
    }
    if ([version]$Step -ge [version]'10.22') {
        foreach ($kind in 'text', 'canvas') {
            foreach ($phase in 'regex', 'replace', 'undo') {
                foreach ($suffix in '', ' to draw') {
                    if (@($lines -match "^note find $kind $phase${suffix} ms p50 ").Count -ne 1) {
                        throw "Missing or duplicate find measurement for $kind $phase${suffix}."
                    }
                }
            }
        }
    }
    foreach ($phase in 'open', 'close', 'map') {
        if (@($lines -match "^transition $phase ms p50 ").Count -ne 1) {
            throw "Missing or duplicate transition $phase timings. Rebuild the desktop binary without -Built."
        }
    }
    foreach ($phase in 'wheel marked', 'wheel plain', 'show', 'show to draw', 'escape', 'escape to draw', 'grid projection', 'grid offer', 'grid draw', 'grid last to draw') {
        if (@($lines -match "^search map $phase ms p50 ").Count -ne 1) {
            throw "Missing or duplicate search map $phase timings. Rebuild the desktop binary without -Built."
        }
    }
    if ($idle.Count -lt 3) { Write-Warning 'Some process counters are unavailable. Do not treat missing samples as zero.' }
    if ($idle.Count) {
        $idle | Export-Csv -NoTypeInformation -LiteralPath (Join-Path $out 'idle.csv')
        if ($physical.Count) {
            $physical | Export-Csv -NoTypeInformation -LiteralPath (Join-Path $out 'system-disk.csv')
        }
        $idle | Format-Table | Out-String
    }
    foreach ($name in $examples) {
        $program = Join-Path $target "release\examples\$name.exe"
        & $program | Tee-Object -FilePath (Join-Path $out "$name.log")
        if ($LASTEXITCODE) { throw "$name failed." }
    }
} finally {
    $env:PATH, $env:CARGO_HOME, $env:GPUI_FXC_PATH = $savedPath, $savedHome, $savedFxc
    Pop-Location
}
