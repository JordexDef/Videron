param(
    [Parameter(Mandatory)][ValidateSet('choose','observe')][string]$Mode,
    [Parameter(Mandatory)][string]$Folder,
    [int]$OwnerPid,
    [string]$Sentinel
)
$ErrorActionPreference = 'Stop'
$until = [DateTime]::UtcNow.AddSeconds(30)
if ($Mode -eq 'choose') {
    Add-Type @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
public static class FolderDialogControls {
    private delegate bool Visit(IntPtr hwnd, IntPtr unused);
    [DllImport("user32.dll")] private static extern bool EnumThreadWindows(uint thread, Visit visit, IntPtr unused);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr unused);
    [DllImport("user32.dll")] private static extern int GetDlgCtrlID(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern IntPtr GetParent(IntPtr hwnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder name, int count);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr wParam, string text);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam);

    private static string WindowClass(IntPtr hwnd) {
        var name = new StringBuilder(64);
        GetClassName(hwnd, name, name.Capacity);
        return name.ToString();
    }

    public static bool Choose(int pid, string folder) {
        // UI Automation can omit the native picker when its Wails owner is hidden.
        // Enumerating only the fixture's threads also excludes other apps' dialogs.
        using (var owner = Process.GetProcessById(pid)) {
            foreach (ProcessThread thread in owner.Threads) {
                bool chosen = false;
                EnumThreadWindows((uint)thread.Id, (dialog, unused) => {
                    if (WindowClass(dialog) != "#32770" || !IsWindowVisible(dialog)) return true;
                    IntPtr edit = IntPtr.Zero, ok = IntPtr.Zero;
                    EnumChildWindows(dialog, (child, ignored) => {
                        int id = GetDlgCtrlID(child);
                        if (WindowClass(child) == "Edit" && IsWindowVisible(child)) {
                            var parent = GetParent(child);
                            // The modern Save As picker hosts its filename edit in a
                            // DirectUI combo. The Explorer address and search boxes
                            // have different parents; leave those fields alone.
                            bool fileNameCombo = id == 1001 && WindowClass(parent) == "ComboBox"
                                && WindowClass(GetParent(parent)) == "FloatNotifySink";
                            if (id == 1152 || GetDlgCtrlID(parent) == 1148 || fileNameCombo) edit = child;
                        }
                        if (id == 1 && WindowClass(child) == "Button") ok = child;
                        return true;
                    }, IntPtr.Zero);
                    if (edit == IntPtr.Zero || ok == IntPtr.Zero) return true;
                    if (SendMessage(edit, 0x000C, IntPtr.Zero, folder) == IntPtr.Zero)
                        throw new InvalidOperationException("Folder field rejected WM_SETTEXT");
                    chosen = PostMessage(ok, 0x00F5, IntPtr.Zero, IntPtr.Zero);
                    return !chosen;
                }, IntPtr.Zero);
                if (chosen) return true;
            }
        }
        return false;
    }
}
'@
    while ([DateTime]::UtcNow -lt $until) {
        if ([FolderDialogControls]::Choose($OwnerPid, $Folder)) { return }
        Start-Sleep -Milliseconds 120
    }
    throw "Could not locate the path and confirmation controls in the test application's folder picker"
}

# Windows can reuse an existing Explorer window. Only close a window the test opened.
$shell = New-Object -ComObject Shell.Application
$prior = @{}
foreach ($view in $shell.Windows()) { $prior[[long]$view.HWND] = $true }
[Console]::WriteLine('READY')
while ([DateTime]::UtcNow -lt $until) {
    foreach ($view in $shell.Windows()) {
        try {
            if ([IO.Path]::GetFileName([string]$view.FullName) -ine 'explorer.exe') { continue }
            $directory = $view.Document.Folder
            if ($directory.Self.Path -ine $Folder -or $null -eq $directory.ParseName($Sentinel)) { continue }
            if (!$prior.ContainsKey([long]$view.HWND)) {
                $view.Quit()
                [Console]::WriteLine('CLOSED')
            } else { [Console]::WriteLine('REUSED') }
            return
        } catch [System.Runtime.InteropServices.COMException] {
            # A view may still be navigating or have been closed between polls.
        }
    }
    Start-Sleep -Milliseconds 120
}
throw 'Explorer did not display the selected test directory and its marker file'
