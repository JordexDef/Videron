# Cross-build on Windows. The archive is checked without running ARM64 code.
# -Sysroot is the optional Rust root containing lib\rustlib\aarch64-pc-windows-gnullvm.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$LlvmMingw,
    [string]$Sysroot,
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$triple = 'aarch64-pc-windows-gnullvm'
$bin = (Resolve-Path -LiteralPath (Join-Path $LlvmMingw 'bin')).Path
if ($Sysroot) {
    $Sysroot = (Resolve-Path -LiteralPath $Sysroot).Path
    if (!(Test-Path -LiteralPath "$Sysroot\lib\rustlib\$triple\lib" -PathType Container)) {
        throw "Rust standard library missing for $triple in $Sysroot"
    }
}

$changes = @{
    PATH = "$env:PATH;$bin"
    CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_LINKER = "$bin\aarch64-w64-mingw32-clang.exe"
    CC_aarch64_pc_windows_gnullvm = "$bin\aarch64-w64-mingw32-clang.exe"
    CXX_aarch64_pc_windows_gnullvm = "$bin\aarch64-w64-mingw32-clang++.exe"
    AR_aarch64_pc_windows_gnullvm = "$bin\llvm-ar.exe"
    CMAKE_GENERATOR_aarch64_pc_windows_gnullvm = 'Ninja'
}
foreach ($tool in 'aarch64-w64-mingw32-clang.exe', 'aarch64-w64-mingw32-clang++.exe', 'llvm-ar.exe', 'llvm-windres.exe', 'llvm-rc.exe') {
    if (!(Test-Path -LiteralPath "$bin\$tool" -PathType Leaf)) { throw "Missing $bin\$tool" }
}
if (Test-Path -LiteralPath "$root\.local\rust\bin\cargo.exe") {
    $changes.PATH = "$root\.local\rust\bin;$($changes.PATH)"
    $changes.CARGO_HOME = "$root\.local\cargo"
}
if ($Offline) { $changes.GOPROXY = 'off' }
if ($Sysroot -and $Sysroot -notmatch '\s' -and !$env:RUSTFLAGS -and !$env:CARGO_ENCODED_RUSTFLAGS) {
    $changes.CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_RUSTFLAGS =
        "$env:CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_RUSTFLAGS --sysroot=$Sysroot".Trim()
} elseif ($Sysroot) {
    # Cargo's unit separator keeps a sysroot with spaces a single argument.
    $flags = if ($env:CARGO_ENCODED_RUSTFLAGS) {
        $env:CARGO_ENCODED_RUSTFLAGS
    } elseif ($env:RUSTFLAGS) {
        $env:RUSTFLAGS.Trim() -split '\s+' -join [char]31
    } elseif ($env:CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_RUSTFLAGS) {
        $env:CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_RUSTFLAGS.Trim() -split '\s+' -join [char]31
    }
    $changes.CARGO_ENCODED_RUSTFLAGS = (@($flags) + @('--sysroot', $Sysroot) | Where-Object { $_ }) -join [char]31
}

$saved = @{}
# embed-resource probes "windres" by name, even for gnullvm. Put only its
# LLVM version first so native build scripts still use the host GCC linker.
$resourceDir = Join-Path ([IO.Path]::GetTempPath()) "videron-rc-$([guid]::NewGuid())"
$resourceTool = Join-Path $resourceDir 'windres.exe'
Push-Location -LiteralPath $root
try {
    New-Item -ItemType Directory -Path $resourceDir | Out-Null
    Copy-Item -LiteralPath "$bin\llvm-windres.exe" -Destination $resourceTool
    $changes.PATH = "$resourceDir;$($changes.PATH)"
    foreach ($key in $changes.Keys) {
        $saved[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $changes[$key], 'Process')
    }
    # The shader compiler runs on the build host, independent of the target.
    if (!$env:GPUI_FXC_PATH -and !(Get-Command fxc.exe -ErrorAction SilentlyContinue) -and
        (rustc -vV | Select-String 'host: x86_64-pc-windows-gnu')) {
        $saved.GPUI_FXC_PATH = $env:GPUI_FXC_PATH
        $env:GPUI_FXC_PATH = "$root\.local\gpui-shader.exe"
        New-Item -ItemType Directory -Force -Path .local | Out-Null
        if (!(Test-Path -LiteralPath $env:GPUI_FXC_PATH) -or
            (Get-Item tools\gpui-shader.c).LastWriteTimeUtc -gt (Get-Item $env:GPUI_FXC_PATH).LastWriteTimeUtc) {
            gcc -municode -O2 tools\gpui-shader.c -o $env:GPUI_FXC_PATH -ld3dcompiler_47
            if ($LASTEXITCODE) { throw 'Could not compile the GPUI shader helper.' }
        }
    }
    $options = @('--locked', '--release', '--target', $triple, '--bin', 'videron-map', '--message-format=json-render-diagnostics')
    if ($Offline) { $options += '--offline' }
    $loaderDirectory = $null
    $exe = $null
    # Cargo reports the actual paths, including a custom CARGO_TARGET_DIR.
    cargo build @options | ForEach-Object {
        if ($_ -match '"reason":"build-script-executed".*webview2-com-sys') {
            $loaderDirectory = ($_ | ConvertFrom-Json).linked_paths[0] -replace '^native=', ''
        } elseif ($_ -match '"reason":"compiler-artifact".*"name":"videron-map"') {
            $artifact = $_ | ConvertFrom-Json
            if ($artifact.target.name -eq 'videron-map' -and $artifact.executable) { $exe = $artifact.executable }
        }
    }
    if ($LASTEXITCODE -or !$exe -or !$loaderDirectory) { throw 'ARM64 build or artifact lookup failed.' }
    $loader = Join-Path $loaderDirectory 'WebView2Loader.dll'
    & "$PSScriptRoot\package-windows.ps1" -Arch arm64 -Exe $exe -Loader $loader
} finally {
    foreach ($key in $saved.Keys) {
        if ($null -eq $saved[$key]) {
            Remove-Item -LiteralPath "Env:\$key" -ErrorAction SilentlyContinue
        } else {
            [Environment]::SetEnvironmentVariable($key, $saved[$key], 'Process')
        }
    }
    Pop-Location
    if (Test-Path -LiteralPath $resourceTool) { Remove-Item -LiteralPath $resourceTool }
    if (Test-Path -LiteralPath $resourceDir) { [IO.Directory]::Delete($resourceDir) }
}
