<#
.SYNOPSIS
Installs DXC 1.9.2602.17 for the seven shaders apps/larp/build.rs names in DXC_1_9,
from Microsoft's NuGet package, pinned by SHA-256. Prints the path of dxc.exe.
#>
param([Parameter(Mandatory)][string]$Dir)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$zip = Join-Path $Dir 'dxc-1.9.2602.17.zip'
$out = Join-Path $Dir 'dxc-1.9.2602.17'
& curl.exe --location --fail --silent --show-error --retry 3 --proto '=https' --proto-redir '=https' --output $zip `
    'https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.dxc/1.9.2602.17/microsoft.direct3d.dxc.1.9.2602.17.nupkg'
if ($LASTEXITCODE -ne 0) { throw 'Failed to download DXC 1.9.2602.17' }
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
if ($hash -ne '95703ca504f1c42b8fc3f0d1c4a7fed56bae16299cf253d432bc90c24a86ae9a') { throw "DXC 1.9 SHA-256 mismatch: got $hash" }
Expand-Archive -LiteralPath $zip -DestinationPath $out -Force
Remove-Item -LiteralPath $zip
$exe = Get-ChildItem -LiteralPath $out -Recurse -Filter dxc.exe | Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1
if (-not $exe) { throw 'No x64 dxc.exe in the package' }
$exe.FullName
