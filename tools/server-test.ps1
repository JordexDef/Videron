# Disposable loopback server backed by the Go release, including a named project.
# ./tools/server-test.ps1                              # Go client smoke test
# ./tools/server-test.ps1 -Tunnel -Run { cargo test --lib sync_server }
# -Tunnel also sets VIDERON_SERVER_TUNNEL_URL and VIDERON_SERVER_TUNNEL_DER
# (path to a temporary CA for tests only). No system trust changes are needed.
# -ManagedBackups enables disposable rolling and maintenance backups plus
# the protection retry checks in tests/server_protection.rs.
# Tests can switch the listener off/on via VIDERON_SERVER_CONTROL and wait
# for the matching value in <control>.state. The identity survives each switch.
[CmdletBinding()]
param(
    [scriptblock]$Run,
    [switch]$Classic,
    [switch]$NoEvents,
    [switch]$ManagedBackups,
    [switch]$Tunnel,
    [string]$GoRoot = (Join-Path $PSScriptRoot '../../Videron')
)
$ErrorActionPreference = 'Stop'
$root = (Get-Item (Join-Path $PSScriptRoot '..')).FullName
$GoRoot = (Get-Item -LiteralPath $GoRoot).FullName
$virtual = Join-Path $GoRoot 'internal/syncserver/videron_rust_fixture_test.go'
if (Test-Path -LiteralPath $virtual) { throw "Unexpected source file $virtual" }
$base = (New-Item -ItemType Directory -Force -Path (Join-Path $root '.local/server-test')).FullName
$dir = (New-Item -ItemType Directory -Path (Join-Path $base ([guid]::NewGuid().ToString('N')))).FullName
$control = Join-Path $dir 'command'
$log = Join-Path $dir 'fixture.log'
$proc = $null
$saved = @{}
foreach ($key in 'URL','PIN','PAIR','PASSWORD','CONTROL','SELF_CHECK','CLASSIC','NO_EVENTS','MANAGED_BACKUPS','TUNNEL','TUNNEL_URL','TUNNEL_DER') {
    $name = "VIDERON_SERVER_$key"
    $saved[$name] = [Environment]::GetEnvironmentVariable($name)
}
function Wait-VideronFixture([string]$Expected) {
    $until = [DateTime]::UtcNow.AddSeconds(20)
    while ([DateTime]::UtcNow -lt $until) {
        if ($proc.HasExited) { throw "Server exited early. $(Get-Content -LiteralPath $log -Raw)" }
        if ((Get-Content -LiteralPath "$control.state" -Raw -ErrorAction SilentlyContinue) -eq $Expected) { return }
        Start-Sleep -Milliseconds 50
    }
    throw "Timeout waiting for fixture state $Expected"
}
Push-Location -LiteralPath $GoRoot
try {
    $overlay = Join-Path $dir 'overlay.json'
    $replace = @{}
    $replace[$virtual] = Join-Path $PSScriptRoot 'server_fixture.go'
    $protection = Join-Path $GoRoot 'internal/syncserver/videron_rust_protection_test.go'
    if (Test-Path -LiteralPath $protection) { throw "Unexpected source file $protection" }
    $replace[$protection] = Join-Path $PSScriptRoot 'server_protection_fixture.go'
    [IO.File]::WriteAllText($overlay, (@{Replace=$replace} | ConvertTo-Json -Depth 3))
    $exe = Join-Path $dir 'fixture.exe'
    go test -mod=readonly -overlay $overlay -c -o $exe ./internal/syncserver
    if ($LASTEXITCODE) { throw 'Fixture build failed.' }
    Set-Location -LiteralPath $root
    $env:VIDERON_SERVER_CONTROL = $control
    $env:VIDERON_SERVER_PASSWORD = [guid]::NewGuid().ToString('N')
    $env:VIDERON_SERVER_SELF_CHECK = if ($Run) { '0' } else { '1' }
    $env:VIDERON_SERVER_CLASSIC = if ($Classic) { '1' } else { '0' }
    $env:VIDERON_SERVER_NO_EVENTS = if ($NoEvents) { '1' } else { '0' }
    $env:VIDERON_SERVER_MANAGED_BACKUPS = if ($ManagedBackups) { '1' } else { '0' }
    $env:VIDERON_SERVER_TUNNEL = if ($Tunnel) { '1' } else { '0' }
    $env:VIDERON_SERVER_TUNNEL_URL = $null
    $env:VIDERON_SERVER_TUNNEL_DER = $null
    [IO.File]::WriteAllText($control, 'on')
    $options = @{FilePath=$exe; ArgumentList='-test.run=^TestRustSyncServerFixture$','-test.timeout=15m'
                 WorkingDirectory=$dir; RedirectStandardOutput=$log; PassThru=$true}
    if ($env:OS -eq 'Windows_NT') { $options.WindowStyle = 'Hidden' }
    $proc = Start-Process @options
    Wait-VideronFixture 'on'
    $pair = [IO.File]::ReadAllText("$control.pair")
    if ($pair -notmatch '^videron-sync://(127\.0\.0\.1:[0-9]+)#([a-f0-9]{64})\.[a-f0-9]{64}$') {
        throw 'Unexpected loopback address or fingerprint'
    }
    $env:VIDERON_SERVER_URL = 'https://' + $Matches[1]
    $env:VIDERON_SERVER_PIN = $Matches[2]
    $env:VIDERON_SERVER_PAIR = $pair
    if ($Tunnel) {
        $edge = [IO.File]::ReadAllText("$control.tunnel")
        if ($edge -notmatch '^https://127\.0\.0\.1:[0-9]+$') { throw 'Unexpected relay endpoint' }
        $env:VIDERON_SERVER_TUNNEL_URL = $edge
        $env:VIDERON_SERVER_TUNNEL_DER = "$control.der"
    }
    if ($Run) {
        & $Run
        if ($LASTEXITCODE) { throw "Client check failed with exit code $LASTEXITCODE" }
    } else {
        foreach ($mode in 'off','on') {
            [IO.File]::WriteAllText($control, $mode)
            Wait-VideronFixture $mode
        }
        Write-Output 'Loopback Go server login, catalog, offline and reconnect checks passed.'
    }
} finally {
    Pop-Location
    foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name, $saved[$name]) }
    try {
        if ($proc) {
            [IO.File]::WriteAllText($control, 'stop')
            if (!$proc.WaitForExit(10000)) { $proc.Kill(); $proc.WaitForExit(); throw 'Fixture did not stop in time' }
            if ($proc.ExitCode) { throw "Fixture failed. $(Get-Content -LiteralPath $log -Raw)" }
        }
    } finally {
        $resolved = (Resolve-Path -LiteralPath $dir).Path
        if ((Split-Path -Parent $resolved) -eq $base -and (Split-Path -Leaf $resolved) -match '^[a-f0-9]{32}$') {
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
