# Windows developer build. No changes to the system profile or the Videron checkout.
[CmdletBinding()]
param([switch]$Screenshots, [switch]$Package, [switch]$Headless)

$ErrorActionPreference = 'Stop'
if ($Headless -and $Screenshots) { throw 'Screenshots require a desktop session.' }
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$oldPath = $env:PATH
$oldHome = $env:CARGO_HOME
$oldFxc = $env:GPUI_FXC_PATH
Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.local\rust\bin\cargo.exe') {
        $env:PATH = "$root\.local\rust\bin;$oldPath"
        $env:CARGO_HOME = "$root\.local\cargo"
    }
    if (!$env:GPUI_FXC_PATH -and !(Get-Command fxc.exe -ErrorAction SilentlyContinue) -and
        (rustc -vV | Select-String 'host: x86_64-pc-windows-gnu')) {
        New-Item -ItemType Directory -Force -Path .local | Out-Null
        $env:GPUI_FXC_PATH = "$root\.local\gpui-shader.exe"
        if (!(Test-Path -LiteralPath $env:GPUI_FXC_PATH) -or
            (Get-Item tools\gpui-shader.c).LastWriteTimeUtc -gt (Get-Item $env:GPUI_FXC_PATH).LastWriteTimeUtc) {
            gcc -municode -O2 tools\gpui-shader.c -o $env:GPUI_FXC_PATH -ld3dcompiler_47
            if ($LASTEXITCODE) {throw 'Could not compile the GPUI shader helper.'}
        }
    }
    if ($Headless) {
        # CI has no interactive desktop. Reuse the release dependencies for packaging.
        cargo test --locked --release --lib --test profile --test legacy_history
        if ($LASTEXITCODE) {throw 'Library or profile tests failed.'}
        # Exercise the shared UI and rendering code without creating a desktop window.
        $uiTests = @(
            'editor::bar::layout_tests', 'editor::input::motion_tests', 'ink_text::tests',
            'library_panel::help::tests', 'shortcuts::tests', 'editor::bar::color_tests',
            'workspace_tasks::sources::tests', 'draw::palette::tests', 'draw::note::tests',
            'display::tests', 'display::global_search', 'session_panel::motion::tests',
            'editor_host::header::tests', 'autosave::tests', 'activity::tests', 'ink_paint::tests',
            'library_tools::tests', 'protected_title::tests', 'map_transition::tests',
            'lines::tests', 'updater::tests', 'update_ui::tests', 'client_launch::'
        )
        cargo test --locked --release --bin videron-map -- @uiTests
    } else {
        cargo test --locked
    }
    if ($LASTEXITCODE) {throw 'Tests failed.'}
    New-Item -ItemType Directory -Force -Path output | Out-Null
    $target = if ($env:CARGO_TARGET_DIR) {$env:CARGO_TARGET_DIR} else {'target'}
    $exe = Join-Path $target 'debug\videron-map.exe'
    # MSVC links WebView2 statically. GNU loads the matching SDK loader only
    # when opening an extension. Use Cargo's selected target architecture.
    $gnu = rustc -vV | Select-String 'host: .*windows-gnu'
    function Build-VideronDesktop {
        $loaderDirectory = $null
        cargo build --locked --message-format=json-render-diagnostics @args | ForEach-Object {
            if ($_ -match '"reason":"build-script-executed".*webview2-com-sys') {
                $loaderDirectory = ($_ | ConvertFrom-Json).linked_paths[0] -replace '^native=', ''
            }
        }
        if ($LASTEXITCODE) {throw 'Build failed.'}
        if ($gnu) {
            $loader = Join-Path $loaderDirectory 'WebView2Loader.dll'
            Copy-Item -LiteralPath $loader -Destination (Split-Path -Parent $exe) -Force
        }
    }
    function Test-VideronMapWindow {
        $process = Start-Process -FilePath (Resolve-Path -LiteralPath $exe).Path -WindowStyle Hidden -ArgumentList '--smoke' -PassThru
        if (!$process.WaitForExit(120000)) {throw 'GPUI smoke test timed out.'}
        if ($process.ExitCode -ne 0) {throw "GPUI smoke test failed ($($process.ExitCode))."}
    }
    if ($Screenshots) {
        Build-VideronDesktop --features screenshots
        Test-VideronMapWindow
        cargo test --locked --features screenshots --test autosave_restart --test library_restart
        if ($LASTEXITCODE) {throw 'GPUI recovery test failed.'}
    }
    $exe = Join-Path $target 'release\videron-map.exe'
    Build-VideronDesktop --release
    if (!$Headless) { Test-VideronMapWindow }
    if ($gnu) {
        Copy-Item -LiteralPath (Join-Path $target 'release\WebView2Loader.dll') -Destination output -Force
    }
    foreach ($family in 'inter', 'excalifont') {
        Copy-Item -LiteralPath "assets\$family\LICENSE.txt" -Destination "output\$family-LICENSE.txt" -Force
    }
    Copy-Item -LiteralPath $exe -Destination 'output\Videron-Map.exe' -Force
    if ($Package) {
        if (!$gnu) { throw 'The ZIP option requires the GNU toolchain.' }
        $arch = if ($gnu.Line -match 'aarch64-') { 'arm64' } else { 'amd64' }
        & "$PSScriptRoot\package-windows.ps1" -Arch $arch -Exe $exe -Loader 'output\WebView2Loader.dll'
    }
    Get-Item -LiteralPath 'output\Videron-Map.exe' | Select-Object FullName, Length
} finally {
    $env:PATH = $oldPath
    $env:CARGO_HOME = $oldHome
    $env:GPUI_FXC_PATH = $oldFxc
    Pop-Location
}
