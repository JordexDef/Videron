# Run after packaging the Windows ZIP. The release key is never used in CI.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('amd64', 'arm64')][string]$Arch,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Join-Path $PSScriptRoot '..')
try {
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'Cannot determine desktop version.'}
    $version = ($metadata.packages | Where-Object name -eq 'videron-map').version
    & "$PSScriptRoot\build-installer.ps1" -Arch $Arch -Version $version -TestInstall:$TestInstall
    $dir = "output/windows-$Arch"
    $sums = foreach ($file in 'Videron-Map.zip', "Videron-Setup-$Arch.exe") {
        $hash = (Get-FileHash -LiteralPath "$dir/$file" -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $file"
    }
    $sums | Set-Content -LiteralPath "$dir/SHA256SUMS.txt" -Encoding ascii
} finally {
    Pop-Location
}
