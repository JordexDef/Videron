# Package the GNU Windows client together with the WebView2 extension loader.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('amd64', 'arm64')][string]$Arch,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Loader
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$exe = (Resolve-Path -LiteralPath $Exe).Path
$loader = (Resolve-Path -LiteralPath $Loader).Path
$machine = if ($Arch -eq 'arm64') { 0xaa64 } else { 0x8664 }

function Assert-VideronClientImage([string]$Path, [switch]$Dll) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw "Missing MZ header in $Path" }
        $reader.BaseStream.Position = 60
        $pe = $reader.ReadUInt32()
        if ($pe -lt 64 -or $pe + 94 -gt $reader.BaseStream.Length) { throw "Bad PE offset in $Path" }
        $reader.BaseStream.Position = $pe
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine -or !$reader.ReadUInt16()) {
            throw "Expected a Windows $Arch image in $Path"
        }
        $reader.BaseStream.Position = $pe + 20
        $size = $reader.ReadUInt16()
        $flags = $reader.ReadUInt16()
        if ($size -lt 70 -or $reader.ReadUInt16() -ne 0x20b -or !($flags -band 2) -or
            [bool]($flags -band 0x2000) -ne $Dll.IsPresent) {
            throw "Unexpected PE32+ image type in $Path"
        }
        $reader.BaseStream.Position = $pe + 24 + 68
        if (!$Dll -and $reader.ReadUInt16() -ne 2) { throw "Expected a GUI application in $Path" }
    } finally {
        $reader.Dispose()
    }
}

Assert-VideronClientImage $exe
Assert-VideronClientImage $loader -Dll

Add-Type -AssemblyName System.IO.Compression.FileSystem
$destination = Join-Path $root "output\windows-$Arch"
New-Item -ItemType Directory -Force -Path $destination | Out-Null
$package = Join-Path $destination 'Videron-Map.zip'
$pending = Join-Path $destination "$([guid]::NewGuid()).zip"
try {
    $zip = [IO.Compression.ZipFile]::Open($pending, 'Create')
    try {
        $files = [ordered]@{
            'Videron-Map.exe' = $exe
            'WebView2Loader.dll' = $loader
            'inter-LICENSE.txt' = "$root\assets\inter\LICENSE.txt"
            'excalifont-LICENSE.txt' = "$root\assets\excalifont\LICENSE.txt"
        }
        foreach ($name in $files.Keys) {
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $files[$name], $name) | Out-Null
        }
    } finally {
        $zip.Dispose()
    }
    Move-Item -LiteralPath $pending -Destination $package -Force
} finally {
    if (Test-Path -LiteralPath $pending) { Remove-Item -LiteralPath $pending }
}
Get-Item -LiteralPath $package | Select-Object FullName, Length
