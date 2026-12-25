#Requires -Version 7.4
# Run on an interactive Windows desktop with a freshly built Rust desktop client.
# ./tools/test-client-launch.ps1 -Exe ./target/debug/videron-map.exe
# The disposable window is visible. No global input or title-based lookup.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows -or ![Environment]::UserInteractive) {
    throw 'An interactive Windows desktop is required.'
}
$binary = (Resolve-Path -LiteralPath $Exe).ProviderPath
if (![IO.File]::Exists($binary) -or [IO.Path]::GetFileName($binary) -ine 'videron-map.exe') {
    throw 'Specify a built Rust videron-map.exe.'
}

if (!('VideronLaunchCheck.Native' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace VideronLaunchCheck {
    public static class Native {
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
        [DllImport("user32.dll")] private static extern bool ShowWindowAsync(IntPtr window, int command);
        [DllImport("user32.dll", ExactSpelling=true)] private static extern bool PostMessageW(IntPtr window, uint message, IntPtr wp, IntPtr lp);
        [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
        public static bool Owned(IntPtr window, int expected) {
            uint owner;
            return window != IntPtr.Zero && expected > 0 &&
                GetWindowThreadProcessId(window, out owner) != 0 && owner == (uint)expected;
        }
        public static bool Minimize(IntPtr window, int expected) {
            return Owned(window, expected) && ShowWindowAsync(window, 6); // SW_MINIMIZE
        }
        public static bool Close(IntPtr window, int expected) {
            return Owned(window, expected) && PostMessageW(window, 0x0010, IntPtr.Zero, IntPtr.Zero); // WM_CLOSE
        }
    }
}
'@
}

function Start-VideronLaunchChild([string[]]$ClientArgs = @()) {
    $info = [Diagnostics.ProcessStartInfo]::new($binary)
    $info.UseShellExecute = $false
    $info.WorkingDirectory = $root
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    # Leave the parent environment intact. Never inherit server fixtures,
    # temporary agent credentials or pointers to a live profile.
    foreach ($name in @($info.Environment.Keys)) {
        if ($name -match '^(VD_|VIDERON_|WEBVIEW2_)') {
            [void]$info.Environment.Remove($name)
        }
    }
    foreach ($entry in $paths.GetEnumerator()) {
        $info.Environment[$entry.Key] = $entry.Value
    }
    foreach ($arg in $ClientArgs) { $info.ArgumentList.Add($arg) }
    $child = [Diagnostics.Process]::Start($info)
    if (!$child) { throw 'Client process was not created.' }
    $children.Add($child)
    $child.StandardInput.Close()
    return $child
}

function Wait-VideronLaunchExit($Child, [int]$Code, [string]$Phase) {
    if (!$Child.WaitForExit(15000)) { throw "$Phase timed out." }
    if ($Child.ExitCode -ne $Code) {
        throw "$Phase returned $($Child.ExitCode) instead of $Code."
    }
}

function Wait-VideronLaunchWindow($Child, [IntPtr]$Expected, [bool]$Minimized) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $previous = [IntPtr]::Zero
    $stable = 0
    do {
        $Child.Refresh()
        if ($Child.HasExited) { throw "The desktop client exited early ($($Child.ExitCode))." }
        $window = $Child.MainWindowHandle
        $ready = $false
        if ($window -ne [IntPtr]::Zero) {
            if (![VideronLaunchCheck.Native]::Owned($window, $Child.Id)) { throw 'Window owner changed.' }
            if ($Expected -ne [IntPtr]::Zero -and $window -ne $Expected) {
                throw 'The original window was replaced.'
            }
            if ([VideronLaunchCheck.Native]::IsWindowVisible($window) -and
                [VideronLaunchCheck.Native]::IsIconic($window) -eq $Minimized -and
                [IO.File]::Exists($library)) {
                $ready = $true
            }
        }
        # A first-frame placement or minimize animation can still be queued.
        if ($ready -and $window -eq $previous) { $stable++ } else { $stable = 0 }
        if ($stable -ge 3) { return $window }
        $previous = $window
        Start-Sleep -Milliseconds 40
    } while ($clock.Elapsed.TotalSeconds -lt 20)
    throw "Timed out waiting for the owned window and isolated library (minimized=$Minimized)."
}

function Close-VideronLaunchWindow($Child, [IntPtr]$Window) {
    if ($Child.HasExited -or ![VideronLaunchCheck.Native]::Close($Window, $Child.Id)) {
        throw 'Cannot close the verified test window.'
    }
    Wait-VideronLaunchExit $Child 0 'Window close'
}

$children = [Collections.Generic.List[Diagnostics.Process]]::new()
$temp = [IO.Directory]::CreateTempSubdirectory('vd-client-launch-')
$root = $temp.FullName
try {
    $paths = @{ USERPROFILE = $root; HOME = $root }
    foreach ($name in 'LOCALAPPDATA', 'APPDATA', 'WEBVIEW2_USER_DATA_FOLDER', 'TEMP') {
        $paths[$name] = [IO.Directory]::CreateDirectory((Join-Path $root $name)).FullName
    }
    $paths.TMP = $paths.TEMP
    $paths.HOMEDRIVE = [IO.Path]::GetPathRoot($root).TrimEnd('\')
    $paths.HOMEPATH = $root.Substring($paths.HOMEDRIVE.Length)
    # --smoke bypasses the instance claim. The ordinary client reads
    # LOCALAPPDATA\Videron-Rust, independently of VIDERON_LIBRARY_FIXTURE.
    $clientDir = Join-Path $paths.LOCALAPPDATA 'Videron-Rust'
    $library = Join-Path $clientDir 'library.json'
    $placement = Join-Path $clientDir 'window.json'
    $index = Join-Path $clientDir 'workspaces.json'
    $ignored = Join-Path $root 'ignored launch argument.json'
    [IO.File]::WriteAllText($ignored, '{"version":3,"active":"other","spaces":{"other":{"name":"Do not open","areas":[],"notes":[]}}}')
    $argumentHash = (Get-FileHash -LiteralPath $ignored).Hash

    $primary = Start-VideronLaunchChild
    $window = Wait-VideronLaunchWindow $primary ([IntPtr]::Zero) $false
    $created = Get-Content -LiteralPath $library -Raw | ConvertFrom-Json
    if ($created.active -ne 'personal' -or $created.version -ne 3) { throw 'Unexpected startup library.' }
    $initialHash = (Get-FileHash -LiteralPath $library).Hash
    $foreground = @()
    foreach ($round in 1, 2) {
        if ($primary.HasExited -or ![VideronLaunchCheck.Native]::Minimize($window, $primary.Id)) {
            throw 'Cannot minimize the verified test window.'
        }
        [void](Wait-VideronLaunchWindow $primary $window $true)
        if ($round -eq 1) {
            # Missing credentials and invalid helper invocations must fail
            # before touching the instance claim. No credentials or endpoint.
            foreach ($mode in '--agent-mcp', '--agent-mcp-paired') {
                Wait-VideronLaunchExit (Start-VideronLaunchChild -ClientArgs @($mode)) 1 $mode
                Wait-VideronLaunchExit (Start-VideronLaunchChild -ClientArgs @($mode, $ignored)) 1 "$mode with extra arguments"
            }
            if ($primary.HasExited -or ![VideronLaunchCheck.Native]::Owned($window, $primary.Id) -or
                ![VideronLaunchCheck.Native]::IsIconic($window)) {
                throw 'A helper invocation disturbed the minimized window.'
            }
            $secondary = Start-VideronLaunchChild -ClientArgs @($ignored, '--unknown')
        } else {
            $secondary = Start-VideronLaunchChild
        }
        Wait-VideronLaunchExit $secondary 0 "Repeat launch $round"
        [void](Wait-VideronLaunchWindow $primary $window $false)
        # Foreground focus is controlled by Windows. Restoration is mandatory.
        $foreground += ([VideronLaunchCheck.Native]::GetForegroundWindow() -eq $window)
        if ([IO.File]::Exists($placement)) { throw 'A window closed during the repeat launch.' }
    }
    Close-VideronLaunchWindow $primary $window
    $saved = Get-Content -LiteralPath $placement -Raw | ConvertFrom-Json
    if ($saved.width -le 0 -or $saved.height -le 0) { throw 'No saved placement on approved close.' }

    # The kernel claim must be released on exit. Reopen using the same profile.
    $reopened = Start-VideronLaunchChild
    $next = Wait-VideronLaunchWindow $reopened ([IntPtr]::Zero) $false
    Close-VideronLaunchWindow $reopened $next
    if ((Get-FileHash -LiteralPath $library).Hash -ne $initialHash -or
        (Get-FileHash -LiteralPath $ignored).Hash -ne $argumentHash) {
        throw 'A repeat launch or restart changed document contents.'
    }
    if ([IO.File]::Exists($index)) {
        $registry = Get-Content -LiteralPath $index -Raw | ConvertFrom-Json
        if ($registry.active -ne 0 -or $registry.external.Count -ne 0) {
            throw 'A command-line document was registered.'
        }
    }
    [pscustomobject]@{
        RestoredSameWindow = 2
        ForegroundAfterRestore = $foreground
        HelperFailuresVerified = 4
        CleanRestart = $true
        DocumentsUnchanged = $true
    }
} finally {
    $stopped = $true
    foreach ($child in $children) {
        try {
            if (!$child.HasExited) {
                $child.Refresh()
                [void][VideronLaunchCheck.Native]::Close($child.MainWindowHandle, $child.Id)
                if (!$child.WaitForExit(3000)) {
                    # Only the process object returned by our own Start call.
                    # Never terminate by name, by a fresh PID lookup or by tree.
                    $child.Kill()
                    if (!$child.WaitForExit(3000)) { $stopped = $false }
                }
            }
        } catch {
            $stopped = $false
            Write-Warning "Unable to clean up a disposable client. $($_.Exception.Message)"
        } finally {
            $child.Dispose()
        }
    }
    $resolved = (Resolve-Path -LiteralPath $root).ProviderPath
    if ($stopped -and $resolved -eq $root -and $temp.Name -like 'vd-client-launch-*' -and
        $temp.Parent.FullName -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        !(Get-Item -LiteralPath $resolved -Force).LinkType -and
        !(Get-ChildItem -LiteralPath $resolved -Force -Recurse -Attributes ReparsePoint)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    } else {
        Write-Warning "Temporary profile retained at $root."
    }
}
