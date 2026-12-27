# Called with an installer compiled under a fresh AppId and URL scheme only.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][ValidatePattern('^-qa-[a-f0-9]{24}$')][string]$Suffix,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$work = Join-Path $root ('.local\installer-' + $Suffix.Substring(4))
if ((Resolve-Path -LiteralPath $Installer).Path -cne "$work\Videron-Setup-amd64.exe" -or
    (Get-Item -LiteralPath $Installer).VersionInfo.ProductName.Trim() -ne "Videron$Suffix") {
    throw 'Only the temporary test edition may run under automation.'
}
$dir = Join-Path $work 'Test App'
$scheme = "HKCU:\Software\Classes\videron$Suffix"
$uninstall = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\JordexDef.Videron.Rust$($Suffix)_is1"
if ((Test-Path -LiteralPath $dir) -or (Test-Path -LiteralPath $scheme) -or (Test-Path -LiteralPath $uninstall)) {
    throw 'Test installation is not isolated.'
}
function Invoke-Setup([string]$Path, [string[]]$Extra, [switch]$ExpectFailure) {
    $options = @('/SP-', '/NOICONS', '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART',
        '/NOCLOSEAPPLICATIONS', '/NORESTARTAPPLICATIONS') + $Extra
    $p = Start-Process -FilePath $Path -WindowStyle Hidden -PassThru -Wait -ArgumentList $options
    if ([bool]$p.ExitCode -ne $ExpectFailure.IsPresent) {
        throw "Unexpected setup exit code $($p.ExitCode)."
    }
}
function Assert-Payload {
    foreach ($name in 'Videron-Map.exe','WebView2Loader.dll','inter-LICENSE.txt','excalifont-LICENSE.txt','videron-installed.txt') {
        if ((Get-FileHash -LiteralPath "$dir\$name").Hash -ne (Get-FileHash -LiteralPath "$work\files\$name").Hash) {
            throw "Unexpected installed file $name."
        }
    }
    $app = Get-ItemProperty -LiteralPath $uninstall
    if ($app.DisplayVersion -ne $Version -or $app.InstallLocation.TrimEnd('\') -ne $dir) {
        throw 'Unexpected installation metadata.'
    }
    $command = (Get-Item -LiteralPath "$scheme\shell\open\command").GetValue('')
    if ($command -cne """$dir\Videron-Map.exe"" --open-note-uri ""%1""") { throw 'Incorrect protocol registration.' }
}
$target = "/DIR=""$dir"""
$uninstaller = "$dir\unins000.exe"
try {
    New-Item -ItemType Directory -Path $dir | Out-Null
    [IO.File]::WriteAllText("$dir\videron-portable.txt", '')
    Invoke-Setup $Installer @($target) -ExpectFailure
    Remove-Item -LiteralPath "$dir\videron-portable.txt"
    [IO.File]::WriteAllText("$dir\Videron-Map.exe", 'ZIP client')
    Invoke-Setup $Installer @($target) -ExpectFailure
    if ([IO.File]::ReadAllText("$dir\Videron-Map.exe") -cne 'ZIP client') { throw 'ZIP was overwritten.' }
    Remove-Item -LiteralPath "$dir\Videron-Map.exe"
    Invoke-Setup $Installer @($target, '/LANG=russian')
    Assert-Payload
    [IO.File]::WriteAllText("$dir\notes.keep", 'keep')
    [IO.File]::WriteAllText("$dir\videron-installed.txt", '0.0.1')
    [IO.File]::WriteAllText("$dir\Videron-Map.exe", 'older client')
    Invoke-Setup $Installer @("/DIR=""$work\Invalid""", '/WAITPID=123') -ExpectFailure
    if (Test-Path -LiteralPath "$work\Invalid\Videron-Map.exe") { throw 'Upgrade wrote to another folder.' }
    $dummyArgs = '-NoProfile', '-NonInteractive', '-Command', 'Start-Sleep -Seconds 4'
    $wait = Start-Process -FilePath "$PSHOME\pwsh.exe" -WindowStyle Hidden -PassThru -ArgumentList $dummyArgs
    Invoke-Setup $Installer @($target, "/WAITPID=$($wait.Id)", '/LANG=english')
    if (!$wait.HasExited -or $wait.ExitCode) { throw 'Setup did not wait for a normal exit.' }
    Assert-Payload
    if (Test-Path -LiteralPath "$dir\restarted.txt") { throw 'Silent setup started the app without consent.' }
    Invoke-Setup $Installer @($target, '/WAITPID=2147483647', '/RESTARTVIDERON=1')
    if ([IO.File]::ReadAllText("$dir\restarted.txt") -cne 'ok') { throw 'Update did not restart exactly once.' }
    Remove-Item -LiteralPath "$dir\restarted.txt"
} finally {
    if (Test-Path -LiteralPath $uninstaller) { Invoke-Setup $uninstaller }
}
if ((Test-Path -LiteralPath $uninstall) -or (Test-Path -LiteralPath $scheme) -or
    (Test-Path -LiteralPath "$dir\Videron-Map.exe") -or (Test-Path -LiteralPath "$dir\videron-installed.txt") -or
    [IO.File]::ReadAllText("$dir\notes.keep") -cne 'keep') {
    throw 'Uninstall left a registration behind or removed user content.'
}
Remove-Item -LiteralPath "$dir\notes.keep"
if (!(Get-ChildItem -LiteralPath $dir -Force)) { Remove-Item -LiteralPath $dir }
Write-Host 'Per-user installation, ZIP protection, protocol, wait, upgrade, restart and removal checks passed.'
