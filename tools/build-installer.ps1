# Windows x64 host, PowerShell 7. Use after build-local.ps1 -Package or build-windows-arm64.ps1.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('amd64', 'arm64')][string]$Arch,
    [Parameter(Mandatory)][string]$Version,
    [string]$Compiler,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
if ($Version -cnotmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$') {
    throw 'Expected a semantic version without a tag prefix.'
}
$numeric = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"
if ($TestInstall -and $Arch -ne 'amd64') { throw 'Only run installation tests on the native x64 build.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$output = Join-Path $root "output\windows-$Arch"
$zip = (Resolve-Path -LiteralPath (Join-Path $output 'Videron-Map.zip')).Path

function Get-InnoCompiler {
    # Install only within the ignored build cache, with no system registration.
    $dir = Join-Path $root '.local\inno-7.1.1'
    $setup = Join-Path $dir 'innosetup-7.1.1-x64.exe'
    $iscc = Join-Path $dir 'compiler\ISCC.exe'
    $digest = '8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0'
    $url = 'https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe'
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    if (!(Test-Path -LiteralPath $setup) -or (Get-FileHash -LiteralPath $setup).Hash -ne $digest) {
        curl.exe --fail --location --retry 3 --silent --show-error --output $setup $url
        if ($LASTEXITCODE) { throw 'Inno Setup download failed.' }
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $setup
    if ((Get-FileHash -LiteralPath $setup).Hash -ne $digest -or $signature.Status -ne 'Valid' -or
        $signature.SignerCertificate.Subject -notmatch '^CN=Pyrsys B\.V\.,') {
        throw 'Could not verify Inno Setup.'
    }
    $argsInno = '/SP-', '/PORTABLE=1', '/CURRENTUSER', '/VERYSILENT', '/SUPPRESSMSGBOXES',
        '/NORESTART', '/NOICONS', "/DIR=""$dir\compiler"""
    $p = Start-Process -FilePath $setup -PassThru -WindowStyle Hidden -Wait -ArgumentList $argsInno
    if ($p.ExitCode -or !(Test-Path -LiteralPath $iscc)) { throw 'Inno Setup portable extraction failed.' }
    return $iscc
}

function Build-Installer([string]$Suffix) {
    $defines = @("/DReleaseVersion=$Version", "/DNumericVersion=$numeric", "/DArch=$Arch",
        "/DPayload=$payload", "/O$work")
    if ($Suffix) { $defines += "/DTestSuffix=$Suffix" }
    & $compiler /Q @defines "$PSScriptRoot\videron.iss"
    if ($LASTEXITCODE -or !(Test-Path -LiteralPath $installer)) { throw 'Installer compilation failed.' }
}

$arch = $Arch.ToLowerInvariant()
$compiler = if ($Compiler) { (Resolve-Path -LiteralPath $Compiler).Path } else { Get-InnoCompiler }
$local = (New-Item -ItemType Directory -Force -Path (Join-Path $root '.local')).FullName
# Keep the temporary AppId within Inno's 57-character registry-key limit.
$id = [guid]::NewGuid().ToString('N').Substring(0, 24)
$work = (New-Item -ItemType Directory -Path (Join-Path $local "installer-$id")).FullName
$payload = Join-Path $work 'files'
$installer = Join-Path $work "Videron-Setup-$Arch.exe"
try {
    # Validate exactly the bytes to be packaged, even if another build replaces its ZIP.
    Copy-Item -LiteralPath $zip -Destination "$work\client.zip"
    python -c "import sys; sys.path.insert(0,sys.argv[1]); from check_delivery import check_windows_bundle; check_windows_bundle(*sys.argv[2:])" $PSScriptRoot "$work\client.zip" $Arch
    if ($LASTEXITCODE) { throw 'Windows client ZIP verification failed.' }
    [IO.Compression.ZipFile]::ExtractToDirectory("$work\client.zip", $payload)
    [IO.File]::WriteAllText("$payload\videron-installed.txt", $Version)
    if ($TestInstall) {
        $suffix = "-qa-$id"
        # The isolated edition restarts a marker program, never the user's real app.
        $csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
        & $csc /nologo /target:winexe "/out:$payload\probe.exe" "$PSScriptRoot\test-installer-probe.cs"
        if ($LASTEXITCODE) { throw 'Could not build the installer test probe.' }
        Build-Installer $suffix
        & "$PSScriptRoot\test-installer.ps1" -Installer $installer -Suffix $suffix -Version $Version
    }
    Build-Installer ''
    Move-Item -LiteralPath $installer -Destination $output -Force
    Get-Item -LiteralPath "$output\Videron-Setup-$Arch.exe" | Select-Object FullName, Length
} finally {
    # Leave failed test installations available for inspecting their isolated uninstaller.
    if (!(Test-Path -LiteralPath "$work\Test App") -and
        (Resolve-Path -LiteralPath $work).Path -ceq (Join-Path $local "installer-$id")) {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
