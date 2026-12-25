[CmdletBinding()]
param(
    [ValidateSet('Verify', 'Generate', 'Rollback')][string]$Mode = 'Verify',
    [string]$Cases = 'fixtures/protected',
    [string]$RollbackClient,
    [switch]$Edited,
    [switch]$Standalone,
    [string]$GoRoot = (Join-Path $PSScriptRoot '../../Videron')
)
$ErrorActionPreference = 'Stop'
$root = (Get-Item (Join-Path $PSScriptRoot '..')).FullName
$GoRoot = (Get-Item -LiteralPath $GoRoot).FullName
$Cases = [IO.Path]::GetFullPath($Cases, $root)
if ($Mode -eq 'Rollback') {
    if ($Edited -or $Standalone) {throw 'Rollback uses only synthetic fixtures.'}
    if (!$RollbackClient) {
        $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
        $ext = if ($IsWindows) { '.exe' } else { '' }
        $RollbackClient = Join-Path ([IO.Path]::GetFullPath($target, $root)) "debug/examples/rollback$ext"
    }
    $RollbackClient = (Resolve-Path -LiteralPath $RollbackClient).Path
}
if ($Mode -eq 'Generate' -and ($Edited -or $Standalone)) {
    throw 'Generate accepts neither -Edited nor -Standalone'
}
$overlays = @{}
foreach ($name in 'interop', 'export', 'rollback') {
    $virtual = Join-Path $GoRoot "internal/workspacestore/interop_rust_$($name)_test.go"
    if (Test-Path -LiteralPath $virtual) { throw "Unexpected source file $virtual" }
    $overlays[$virtual] = Join-Path $PSScriptRoot "interop/$($name)_test.go"
}
$dir = New-Item -Path (Join-Path $root '.local/interop') -ItemType Directory -Force
$manifest = Join-Path $dir.FullName ([IO.Path]::GetRandomFileName())
@{Replace=$overlays} | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath $manifest -Encoding utf8NoBOM
Push-Location -LiteralPath $GoRoot
try {
    go test -mod=readonly -count=1 -overlay $manifest -run '^TestVideronRustInterop$' -v ./internal/workspacestore -args "-interopRoot=$root" "-interopCases=$Cases" "-interopMode=$Mode" "-rollbackClient=$RollbackClient" "-edited=$($Edited.IsPresent)" "-standalone=$($Standalone.IsPresent)"
    if ($LASTEXITCODE -ne 0) { throw 'Go interop check failed' }
} finally {
    Pop-Location
    Remove-Item -LiteralPath $manifest
}
