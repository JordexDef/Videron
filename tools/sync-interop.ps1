# Run the real Go store and the Rust example on disposable directories.
[CmdletBinding()]
param(
    [string]$GoRoot = (Join-Path $PSScriptRoot '../../Videron'),
    [switch]$Release,
    [switch]$Built
)
$ErrorActionPreference = 'Stop'
$root = (Get-Item (Join-Path $PSScriptRoot '..')).FullName
$GoRoot = (Get-Item -LiteralPath $GoRoot).FullName
$virtual = Join-Path $GoRoot 'internal/workspacestore/videron_rust_shared_test.go'
if (Test-Path -LiteralPath $virtual) { throw "Unexpected source file $virtual" }
$savedPath, $savedHome = $env:PATH, $env:CARGO_HOME
Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.local\rust\bin\cargo.exe') {
        $env:PATH = "$root\.local\rust\bin;$savedPath"
        $env:CARGO_HOME = "$root\.local\cargo"
    }
    if (!$Built) {
        $buildArgs = @('build', '--locked', '--offline', '--no-default-features', '--example', 'shared_interop')
        if ($Release) { $buildArgs += '--release' }
        cargo @buildArgs
        if ($LASTEXITCODE) { throw 'Rust shared-folder client build failed.' }
    }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    $profileDir = if ($Release) { 'release' } else { 'debug' }
    $ext = if ($IsLinux -or $IsMacOS) { '' } else { '.exe' }
    $client = (Resolve-Path -LiteralPath (Join-Path $target "$profileDir/examples/shared_interop$ext")).Path
    $dir = New-Item -Path (Join-Path $root '.local/interop') -ItemType Directory -Force
    $manifest = Join-Path $dir.FullName ([IO.Path]::GetRandomFileName())
    $replace = @{}
    $replace[$virtual] = Join-Path $PSScriptRoot 'sync_interop_test.go'
    $json = @{Replace=$replace} | ConvertTo-Json -Depth 3
    [IO.File]::WriteAllText($manifest, $json, [Text.UTF8Encoding]::new($false))
    try {
        Set-Location -LiteralPath $GoRoot
        go test -mod=readonly -count=1 -overlay $manifest -run '^TestVideronRustSharedFolder$' -v ./internal/workspacestore -args "-rustSharedClient=$client"
        if ($LASTEXITCODE) { throw 'Shared-folder interop failed.' }
    } finally {
        Remove-Item -LiteralPath $manifest
    }
} finally {
    $env:PATH, $env:CARGO_HOME = $savedPath, $savedHome
    Pop-Location
}
