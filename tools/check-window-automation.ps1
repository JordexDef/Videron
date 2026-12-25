# Embedded in the Windows-only GPUI smoke check. This script never enumerates
# top-level windows. Only the allowlisted controls of the verified test window are invoked.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$handle = [IntPtr]([Int64]::Parse($env:VD_UIA_HWND))
$owner = [Int32]::Parse($env:VD_UIA_OWNER)
$mask = $env:VD_UIA_LABEL
if ($handle -eq [IntPtr]::Zero -or $owner -lt 1 -or !$mask) { throw 'Missing test window' }
$root = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
if ($null -eq $root -or $root.Current.ProcessId -ne $owner) { throw 'Wrong test window' }
$scope = [System.Windows.Automation.TreeScope]::Descendants
$any = [System.Windows.Automation.Condition]::TrueCondition
$watch = [Diagnostics.Stopwatch]::StartNew()
$phase = 'map'
$controls = @{}
while ($phase -ne 'blocks') {
    $target = switch ($phase) {
        'search' { 'search-notes' }
        'settings' { 'sidebar-settings' }
        'library' { 'spaces' }
        'manage' { 'manage' }
        'form' { 'manage-create' }
        'protected' { 'protect' }
    }
    if ($target) {
        $control = $controls[$target]
        if ($null -eq $control -or $root.Current.ProcessId -ne $owner -or
            $control.Current.ProcessId -notin @(0, $owner)) { throw ('Missing test control ' + $target) }
        if ($target -eq 'protect') {
            $toggle = $control.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
            $toggle.Toggle()
        } else {
            $invoke = $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
            $invoke.Invoke()
        }
    }
    $visible = if ($phase -eq 'hidden') { 0 } else { 1 }
    $stable = $stale = 0
    $phaseStart = $watch.Elapsed.TotalSeconds
    do {
        if ($watch.Elapsed.TotalSeconds -gt 36 -or ($watch.Elapsed.TotalSeconds - $phaseStart) -gt 7) {
            throw ('UIA timeout at {0}. Rows={1}, controls={2}, buttons={3}, edits={4}, passwords={5}, sections={6}' -f $phase, $rows, $nodes.Count, $buttons, $edits, $passwords, $sections)
        }
        $trees = $rows = $masks = $tabs = $buttons = $edits = $texts = 0
        try {
            $sections = $passwords = 0
            $active = ''
            $controls = @{}
            if ($root.Current.ProcessId -ne $owner) { throw 'Test window changed owner' }
            $nodes = $root.FindAll($scope, $any)
            foreach ($node in $nodes) {
                $info = $node.Current
                # A page switch can invalidate a child between FindAll and
                # reading its owner. Drop the WHOLE snapshot on mismatch,
                # before reading any name, help, type, ID or value.
                if ($info.ProcessId -notin @(0, $owner)) {
                    if ($root.Current.ProcessId -ne $owner) { throw 'Test window changed owner' }
                    throw [System.Windows.Automation.ElementNotAvailableException]::new()
                }
                $id = $info.AutomationId
                if ($id) { $controls[$id] = $node }
                if ($id -in @('settings-general', 'settings-space', 'settings-security', 'settings-sync', 'settings-voice', 'ext-open', 'agent-settings', 'settings-help') -and $info.ControlType -eq [System.Windows.Automation.ControlType]::TabItem) {
                    $sections++
                    if (!$info.Name) { throw 'Empty settings label' }
                    $selected = $node.GetCurrentPropertyValue([System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty)
                    if ($selected -eq $true) {
                        if ($active) { throw 'Two settings sections are selected' }
                        $active = $id
                    }
                }
                $value = $node.GetCurrentPropertyValue([System.Windows.Automation.ValuePattern]::ValueProperty, $true)
                if (@($info.Name, $info.HelpText, $info.AutomationId, $value) -match 'VD_PRIVATE_') {
                    throw 'A protected marker leaked through UI Automation'
                }
                if ($info.IsPassword) {
                    $passwords++
                    if (!$info.Name) { throw 'Unlabelled password field' }
                    if ($value -is [string] -and $value.Length -ne 0) { throw 'Exposed password value' }
                }
                if ($info.ControlType -eq [System.Windows.Automation.ControlType]::Tree) { $trees++ }
                if ($info.ControlType -eq [System.Windows.Automation.ControlType]::TreeItem) {
                    $rows++
                    if ($info.Name -ceq $mask) { $masks++ }
                }
                if ($info.ControlType -eq [System.Windows.Automation.ControlType]::TabItem -and $info.Name -ceq $mask) { $tabs++ }
                if ($info.ControlType -eq [System.Windows.Automation.ControlType]::Image -and $info.Name -ceq $mask) {
                    throw 'Unexpected duplicate accessibility label on the decorative mask'
                }
                if ($info.ControlType -eq [System.Windows.Automation.ControlType]::Button) { $buttons++ }
                if ($info.ControlType -eq [System.Windows.Automation.ControlType]::Edit) { $edits++ }
                if ($info.ControlType -eq [System.Windows.Automation.ControlType]::Text) { $texts++ }
            }
            $pane = if ($visible) { $trees -eq 1 -and $rows -gt 0 -and $masks -eq 1 } else { $trees -eq 0 -and $rows -eq 0 }
            $dialog = $controls.ContainsKey('settings-dialog') -and $sections -eq 8
            $catalog = $controls.ContainsKey('library-dialog')
            $ready = switch ($phase) {
                'search' { $edits -gt 0 }
                'settings' { $dialog -and $active -eq 'settings-general' }
                'space' { $dialog -and $active -eq 'settings-space' -and $controls.ContainsKey('settings-manage') }
                { $_ -in @('general','general-wrap') } { $dialog -and $active -eq 'settings-general' }
                'help' { $dialog -and $active -eq 'settings-help' -and $edits -gt 0 }
                'library' { $catalog -and $controls.ContainsKey('manage') }
                'manage' { $catalog -and $controls.ContainsKey('manage-create') }
                'form' { $catalog -and $controls.ContainsKey('catalog-name') -and $edits -gt 0 }
                'folder' { $catalog -and $controls.ContainsKey('protect') -and $passwords -eq 0 }
                { $_ -in @('protected','sensitive') } {
                    $catalog -and $passwords -eq 2 -and $controls.ContainsKey('catalog-password') -and $controls.ContainsKey('catalog-repeat') -and
                    $controls['catalog-password'].Current.Name -ceq $env:VD_UIA_FIRST -and $controls['catalog-repeat'].Current.Name -ceq $env:VD_UIA_SECOND
                }
                'back' { $catalog -and $controls.ContainsKey('manage') -and $passwords -eq 0 }
                default { $pane -and $tabs -eq 1 -and $buttons -gt 0 -and $controls.ContainsKey('search-notes') -and !$dialog -and !$catalog -and $edits -eq 0 }
            }
            if ($ready) { $stable++ } else { $stable = 0 }
        } catch [System.Windows.Automation.ElementNotAvailableException] {
            # AccessKit may have invalidated the previous tree during this read.
            $stale++
            $controls = @{}
            $stable = 0
        }
        Start-Sleep -Milliseconds 60
    } until ($stable -ge 2)
    # No node text leaves this process. Acknowledgement keeps the same UIA
    # client attached as the app removes and then restores the sidebar.
    [Console]::WriteLine(('phase={0} masked={1} total={2} buttons={3} edits={4} passwords={5} trees={6} rows={7} maskedTabs={8} sections={9} stale={10}' -f $phase, $masks, $nodes.Count, $buttons, $edits, $passwords, $trees, $rows, $tabs, $sections, $stale))
    $phase = [Console]::ReadLine()
    if (!$phase) { throw 'UIA test interrupted' }
}
# Windows calls UIA handlers on its own thread, which has no PowerShell
# runspace. Keep only the expected announcements, never arbitrary text.
Add-Type -ReferencedAssemblies UIAutomationClient,UIAutomationTypes,WindowsBase -TypeDefinition @"
using System;
using System.Windows.Automation;
public static class VideronMoves {
    static readonly int Owner = int.Parse(Environment.GetEnvironmentVariable("VD_UIA_OWNER"));
    public static volatile bool Down, Up, Open, Create, Relocate;
    public static readonly AutomationEventHandler Handler = Observe;
    static void Observe(object sender, AutomationEventArgs args) {
        try {
            var info = ((AutomationElement)sender).Current;
            if (info.ProcessId != 0 && info.ProcessId != Owner) return;
            if (info.AutomationId == "operation-status") {
                if (info.Name == Environment.GetEnvironmentVariable("VD_UIA_OPEN")) Open = true;
                if (info.Name == Environment.GetEnvironmentVariable("VD_UIA_CREATE")) Create = true;
                if (info.Name == Environment.GetEnvironmentVariable("VD_UIA_RELOCATE")) Relocate = true;
                return;
            }
            if (info.AutomationId != "editor-block-status") return;
            var name = info.Name;
            if (name == Environment.GetEnvironmentVariable("VD_UIA_DOWN")) Down = true;
            if (name == Environment.GetEnvironmentVariable("VD_UIA_UP")) Up = true;
        } catch (ElementNotAvailableException) { }
    }
}
"@
$liveEvent = [System.Windows.Automation.AutomationElementIdentifiers]::LiveRegionChangedEvent
$liveProperty = [System.Windows.Automation.AutomationElementIdentifiers]::LiveSettingProperty
$selector = [System.Windows.Automation.PropertyCondition]::new(
    [System.Windows.Automation.AutomationElement]::AutomationIdProperty, 'editor-block-status')
if ($root.Current.ProcessId -ne $owner) { throw 'Test window changed owner' }
[System.Windows.Automation.Automation]::AddAutomationEventHandler($liveEvent, $root, $scope, [VideronMoves]::Handler)
try {
    # The editor only moves once we acknowledge attaching the observer.
    [Console]::WriteLine('phase=blocks listening=1')
    foreach ($step in @('move-down', 'move-up', 'open', 'create', 'relocate')) {
        if ([Console]::ReadLine() -cne $step) { throw 'Unexpected block movement' }
        if ($step -eq 'open') {
            $selector = [System.Windows.Automation.PropertyCondition]::new(
                [System.Windows.Automation.AutomationElement]::AutomationIdProperty, 'operation-status')
        }
        $expected = switch ($step) {
            'move-down' { $env:VD_UIA_DOWN }
            'move-up' { $env:VD_UIA_UP }
            'open' { $env:VD_UIA_OPEN }
            'create' { $env:VD_UIA_CREATE }
            'relocate' { $env:VD_UIA_RELOCATE }
        }
        $phaseStart = $watch.Elapsed.TotalSeconds
        $ready = $received = $false
        do {
            if ($watch.Elapsed.TotalSeconds - $phaseStart -gt 5) {
                throw "UIA timeout at $step, status=$ready, live event=$received"
            }
            Start-Sleep -Milliseconds 55
            if ($root.Current.ProcessId -ne $owner) { throw 'Test window changed owner' }
            $received = switch ($step) {
                'move-down' { [VideronMoves]::Down }
                'move-up' { [VideronMoves]::Up }
                'open' { [VideronMoves]::Open }
                'create' { [VideronMoves]::Create }
                'relocate' { [VideronMoves]::Relocate }
            }
            $ready = $false
            try {
                $status = $root.FindFirst($scope, $selector)
                if (!$status -or $status.Current.ProcessId -notin @(0, $owner)) { continue }
                $ready = $status.Current.ControlType -eq [System.Windows.Automation.ControlType]::StatusBar -and
                    $status.Current.Name -ceq $expected
                # Some .NET Framework releases expose the identifier but omit
                # it from UIAutomationClient's managed property table.
                $live = [System.Windows.Automation.AutomationElement]::NotSupported
                try { $live = $status.GetCurrentPropertyValue($liveProperty, $true) }
                catch [System.ArgumentException] {}
                # Old UIA clients may return the unsupported property exception
                # as the value rather than throwing it. Still require the event.
                if ($live -isnot [System.ArgumentException] -and
                    $live -ne [System.Windows.Automation.AutomationElement]::NotSupported -and [int]$live -ne 1) {
                    throw 'Block status must be a polite live region'
                }
            } catch [System.Windows.Automation.ElementNotAvailableException] {
                $ready = $false
            }
        } until ($ready -and $received)
        [Console]::WriteLine("phase=$step status=1 liveEvent=1")
    }
    if ([Console]::ReadLine() -cne 'cleared') { throw 'Missing status cleanup' }
    $phaseStart = $watch.Elapsed.TotalSeconds
    while ($root.FindFirst($scope, $selector)) {
        if ($watch.Elapsed.TotalSeconds - $phaseStart -gt 5) { throw 'Stale operation status' }
        Start-Sleep -Milliseconds 55
    }
    [Console]::WriteLine('phase=cleared status=0')
    if ([Console]::ReadLine() -cne 'done') { throw 'Missing UIA completion' }
} finally {
    [System.Windows.Automation.Automation]::RemoveAutomationEventHandler($liveEvent, $root, [VideronMoves]::Handler)
}
exit 0
