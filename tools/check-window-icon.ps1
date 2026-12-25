#Requires -Version 7.4
# A normal launch in a private profile. No input simulation or shared desktop lookup.
# ./tools/check-window-icon.ps1 -Exe ./output/Videron-Map.exe
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows -or ![Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
$binary = (Resolve-Path -LiteralPath $Exe).ProviderPath
if (![IO.File]::Exists($binary) -or [IO.Path]::GetFileName($binary) -ine 'videron-map.exe') {
    throw 'Specify a built Rust videron-map.exe.'
}
$source = (Resolve-Path -LiteralPath "$PSScriptRoot\..\assets\windows\videron.ico").ProviderPath
Add-Type -AssemblyName System.Drawing.Common
if (!('VideronIconCheck' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class VideronIconCheck {
    [DllImport("user32.dll", ExactSpelling=true, CharSet=CharSet.Unicode)]
    static extern uint PrivateExtractIconsW(string file, int index, int width, int height,
        out IntPtr icon, IntPtr iconId, uint count, uint flags);
    [DllImport("user32.dll")] public static extern bool DestroyIcon(IntPtr icon);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", ExactSpelling=true)] static extern IntPtr GetClassLongPtrW(IntPtr window, int index);
    [DllImport("user32.dll", ExactSpelling=true)]
    static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wp, IntPtr lp,
        uint flags, uint timeout, out IntPtr result);

    public static IntPtr Extract(string file, int size) {
        IntPtr icon;
        if (PrivateExtractIconsW(file, 0, size, size, out icon, IntPtr.Zero, 1, 0) != 1 || icon == IntPtr.Zero)
            throw new Exception("Missing icon in " + file);
        return icon;
    }

    // A hidden startup window is absent from Process.MainWindowHandle.
    delegate bool Visit(IntPtr window, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint tid, Visit cb, IntPtr param);
    [DllImport("user32.dll", ExactSpelling=true, CharSet=CharSet.Unicode)]
    static extern int GetWindowTextW(IntPtr window, System.Text.StringBuilder text, int limit);
    [DllImport("user32.dll", ExactSpelling=true)]
    static extern bool PostMessageW(IntPtr window, uint message, IntPtr wp, IntPtr lp);
    public static IntPtr Find(int thread, int owner) {
        IntPtr found = IntPtr.Zero;
        EnumThreadWindows((uint)thread, (hwnd, param) => {
            uint pid;
            var text = new System.Text.StringBuilder(32);
            if (GetWindowThreadProcessId(hwnd, out pid) != 0 && pid == (uint)owner &&
                GetWindowTextW(hwnd, text, text.Capacity) > 0 && text.ToString() == "Videron")
                found = hwnd;
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        return found;
    }
    public static bool Close(IntPtr window, int owner) {
        uint pid;
        return window != IntPtr.Zero && GetWindowThreadProcessId(window, out pid) != 0 &&
            pid == (uint)owner && PostMessageW(window, 0x10, IntPtr.Zero, IntPtr.Zero);
    }
    public static IntPtr WindowIcon(IntPtr window, int owner, int kind) {
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) == 0 || pid != (uint)owner)
            throw new Exception("Test window owner changed");
        IntPtr icon;
        // WM_GETICON, SMTO_ABORTIFHUNG. Class fallback for ICON_SMALL and ICON_BIG.
        if (SendMessageTimeoutW(window, 0x7f, (IntPtr)kind, IntPtr.Zero, 2, 2000, out icon) == IntPtr.Zero)
            throw new Exception("WM_GETICON timed out");
        if (icon == IntPtr.Zero) icon = GetClassLongPtrW(window, kind == 0 ? -34 : -14);
        if (icon == IntPtr.Zero) throw new Exception("Missing window icon " + kind);
        return icon;
    }
}
"@
}

function Get-VideronIconPixels([IntPtr]$Handle) {
    $icon = [Drawing.Icon]::FromHandle($Handle)
    $stream = [IO.MemoryStream]::new()
    try {
        $bitmap = $icon.ToBitmap()
        try {
            $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
            [Convert]::ToBase64String($stream.ToArray())
        } finally { $bitmap.Dispose() }
    } finally { $stream.Dispose(); $icon.Dispose() }
}

function Assert-VideronIcon([IntPtr]$Handle, [string]$Label) {
    # Query the real size rather than assuming a specific Windows display scale.
    $icon = [Drawing.Icon]::FromHandle($Handle)
    try { $size = $icon.Width } finally { $icon.Dispose() }
    $expected = [VideronIconCheck]::Extract($source, $size)
    try {
        if ((Get-VideronIconPixels $Handle) -cne (Get-VideronIconPixels $expected)) {
            throw "$Label does not match the Videron icon."
        }
        "$Label matches Videron at $size px"
    } finally { [void][VideronIconCheck]::DestroyIcon($expected) }
}

foreach ($size in 16, 32) {
    $resource = [VideronIconCheck]::Extract($binary, $size)
    try { Assert-VideronIcon $resource 'EXE' } finally { [void][VideronIconCheck]::DestroyIcon($resource) }
}

$temp = [IO.Directory]::CreateTempSubdirectory('vd-icon-')
$root = $temp.FullName
$child = $null
$window = [IntPtr]::Zero
try {
    $info = [Diagnostics.ProcessStartInfo]::new($binary)
    $info.UseShellExecute = $false
    $info.WindowStyle = 'Hidden'
    $info.WorkingDirectory = $root
    foreach ($key in @($info.Environment.Keys)) {
        if ($key -match '^(VD_|VIDERON_|WEBVIEW2_)') { [void]$info.Environment.Remove($key) }
    }
    # LOCALAPPDATA controls both the profile path and the single-instance event.
    foreach ($key in 'LOCALAPPDATA', 'APPDATA', 'HOME', 'USERPROFILE', 'XDG_CONFIG_HOME',
                     'WEBVIEW2_USER_DATA_FOLDER', 'TMP', 'TEMP') {
        $info.Environment[$key] = $root
    }
    $info.Environment['HOMEDRIVE'] = [IO.Path]::GetPathRoot($root).TrimEnd('\')
    $info.Environment['HOMEPATH'] = $root.Substring($info.Environment['HOMEDRIVE'].Length)
    $child = [Diagnostics.Process]::Start($info)
    if (!$child) { throw 'Could not start desktop client.' }
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 80
        $child.Refresh()
        if ($child.HasExited) { throw "Desktop client exited early ($($child.ExitCode))." }
        if ($watch.Elapsed.TotalSeconds -gt 25) { throw 'Timed out waiting for isolated client.' }
        if ([IO.File]::Exists("$root\Videron-Rust\library.json")) {
            foreach ($thread in $child.Threads) {
                $window = [VideronIconCheck]::Find($thread.Id, $child.Id)
                if ($window -ne [IntPtr]::Zero) { break }
            }
        }
    } until ($window -ne [IntPtr]::Zero)
    # Window handles are borrowed. Only destroy icons extracted from files.
    Assert-VideronIcon ([VideronIconCheck]::WindowIcon($window, $child.Id, 0)) 'Small window icon'
    Assert-VideronIcon ([VideronIconCheck]::WindowIcon($window, $child.Id, 1)) 'Large window icon'
    if (![VideronIconCheck]::Close($window, $child.Id) -or !$child.WaitForExit(15000) -or $child.ExitCode -ne 0) {
        throw 'Test window failed to close normally.'
    }
} finally {
    if ($child) {
        if (!$child.HasExited) {
            $child.Refresh()
            [void][VideronIconCheck]::Close($window, $child.Id)
            if (!$child.WaitForExit(5000)) { $child.Kill(); $child.WaitForExit() }
        }
        $child.Dispose()
    }
    if ((Resolve-Path -LiteralPath $root).ProviderPath -eq $root -and $temp.Name -like 'vd-icon-*' -and
        $temp.Parent.FullName -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        !(Get-Item -LiteralPath $root -Force).LinkType -and
        !(Get-ChildItem -LiteralPath $root -Force -Recurse -Attributes ReparsePoint)) {
        Remove-Item -LiteralPath $root -Recurse -Force
    } else { Write-Warning "Temporary directory retained at $root" }
}
