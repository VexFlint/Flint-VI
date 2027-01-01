<#
.SYNOPSIS
Makes the Windows zip of a beta that carries the native renderer.
.DESCRIPTION
.github/workflows/release.yml does not build the native renderer yet, so a beta is built
on a PC and this script packages it. It copies an explicit list of files, never a folder
someone has used, and refuses:
- a checkout that is not exactly -Commit;
- a launcher, core or flint_game.dll without the build ID of this commit, or two different ones;
- a runtime whose SHA-256 is not the one pinned in release.yml, or any other DLL;
- replacement shaders that differ from the ones the launcher expects.
It uploads nothing.
.PARAMETER Core
Folder with flint-vi.exe.
.PARAMETER Native
Folder with the five programs of native/, from one build. Only flint_game.dll names its
commit: delete the five before building, so that an older one cannot stay.
.PARAMETER Launcher
Folder with flint-launcher.exe.
.PARAMETER Runtimes
A bin folder with fsr, xess, SDL3.dll and their licences.
.PARAMETER Shaders
The built replacement shaders, without the retired ones.
.PARAMETER GitDir
The .git folder, for a worktree that git does not find by itself.
.PARAMETER Out
Where the zip, SHA256SUMS.txt and the staged folder go. Must not exist.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Core,
    [Parameter(Mandatory)][string]$Native,
    [Parameter(Mandatory)][string]$Launcher,
    [Parameter(Mandatory)][string]$Runtimes,
    [Parameter(Mandatory)][string]$Shaders,
    [Parameter(Mandatory)][string]$Commit,
    [string]$GitDir,
    [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if ($Commit -cnotmatch '^[0-9a-f]{40}$') { throw 'Pass the full commit the programs were built from.' }
# .NET resolves a relative path from the process folder, not from PowerShell's.
$Core, $Native, $Launcher, $Runtimes, $Shaders, $Out = foreach ($path in $Core, $Native, $Launcher, $Runtimes, $Shaders, $Out) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($path)
}
if (-not $GitDir) { $GitDir = "$repo\.git" }
$git = @('-c', 'safe.directory=*', '-c', 'core.fileMode=false', '-c', 'core.autocrlf=false', "--git-dir=$GitDir", "--work-tree=$repo")
Push-Location -LiteralPath $repo
try {
    $head = & git @git rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $head -cne $Commit) { throw "The checkout is at '$head', not $Commit." }
    $changes = & git @git status --porcelain --untracked-files=all
    if ($LASTEXITCODE -ne 0 -or $changes) { throw "The checkout has changes:`n$($changes -join "`n")" }
    $docs = @(& git @git ls-files docs)
    if ($LASTEXITCODE -ne 0 -or -not $docs) { throw 'Could not list docs.' }
} finally { Pop-Location }
if (Test-Path -LiteralPath $Out) { throw "'$Out' already exists." }

function Get-Sha([string]$Path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant() }
function Get-Text([string]$Path) { [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($Path)) }

$version = (Get-Content -Raw -LiteralPath "$repo\launcher\package.json" | ConvertFrom-Json).version
if ($version -cnotmatch '^\d+\.\d+\.\d+-beta\.\d+$') { throw "'$version' is not a beta." }
foreach ($manifest in 'apps\larp\Cargo.toml', 'launcher\src-tauri\Cargo.toml') {
    if ((Get-Content -Raw -LiteralPath "$repo\$manifest") -cnotmatch "(?m)^version = `"$([regex]::Escape($version))`"") { throw "$manifest is not at $version." }
}
$name = "Flint-VI-v$version-windows"
$stage = Join-Path $Out $name

# Where each file goes, and where it comes from.
$files = [ordered]@{
    'Flint-Launcher.exe' = "$Launcher\flint-launcher.exe"
    'bin/flint-vi.exe' = "$Core\flint-vi.exe"
    'scripts/get-runtimes.ps1' = "$repo\scripts\get-runtimes.ps1"
}
foreach ($file in 'LICENSE', 'README.md', 'THIRD-PARTY-NOTICES.md', 'ABOUT.md') { $files[$file] = "$repo\$file" }

# The native renderer: the same lists as native/package.py, which needs Python.
$package = Get-Content -Raw -LiteralPath "$repo\native\package.py"
$tools = [regex]::Match($package, '(?m)^TOOLS = \((.+)\)\r?$').Groups[1].Value
$tools = @([regex]::Matches($tools, '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
$notices = [regex]::Match($package, '(?ms)^NOTICES = \{(.+?)^\}').Groups[1].Value
$notices = @([regex]::Matches($notices, '"([^"]+)": "([^"]+)"'))
if ($tools.Count -ne 5 -or $notices.Count -lt 10) { throw 'Could not read the lists in native/package.py.' }
foreach ($tool in $tools) { $files["bin/native/$tool"] = "$Native\$tool" }
foreach ($notice in $notices) { $files["bin/native/$($notice.Groups[1].Value)"] = "$repo\native\$($notice.Groups[2].Value)" }

# The runtimes their publishers let us pass on, with the pins release.yml downloads them by.
$workflow = Get-Content -Raw -LiteralPath "$repo\.github\workflows\release.yml"
$pinned = @(
    'fsr/amd_fidelityfx_loader_dx12.dll', 'fsr/amd_fidelityfx_upscaler_dx12.dll', 'fsr/amd_fidelityfx_framegeneration_dx12.dll',
    'fsr/LICENSE.md', 'xess/libxess.dll', 'xess/libxess_fg.dll', 'xess/libxell.dll', 'xess/LICENSE.txt',
    'xess/third-party-programs.txt', 'SDL3.dll', 'sdl3-license.txt')
foreach ($file in $pinned) {
    $source = "$Runtimes\$file"
    # On a line that names the file, so that one file cannot pass for another.
    $leaf = [regex]::Escape($(if ($file -eq 'fsr/LICENSE.md') { 'license.md' } elseif ($file -eq 'sdl3-license.txt') { 'sdl3-license.txt' } else { Split-Path -Leaf $file }))
    if ($workflow -notmatch "(?mi)^.*$leaf.*$(Get-Sha $source).*$") { throw "$file is not the one release.yml pins." }
    $files["bin/$file"] = $source
}

$licenses = [ordered]@{
    'AMD-FidelityFX-LICENSE.md' = "$Runtimes\fsr\LICENSE.md"
    'Intel-XeSS-LICENSE.txt' = "$Runtimes\xess\LICENSE.txt"
    'Intel-XeSS-third-party-programs.txt' = "$Runtimes\xess\third-party-programs.txt"
    'SDL3-zlib-LICENSE.txt' = "$Runtimes\sdl3-license.txt"
    'Outfit-OFL.txt' = "$repo\launcher\src\fonts\OFL.txt"
    'D3D12MA-LICENSE.txt' = "$repo\crates\larp-gpu\d3d12ma\LICENSE.txt"
    'D3D12MA-NOTICES.txt' = "$repo\crates\larp-gpu\d3d12ma\NOTICES.txt"
    'NIS-LICENSE.txt' = "$repo\crates\larp-gpu\src\nis\LICENSE.txt"
    'VI-Ultrawide-CREDITS.txt' = "$repo\crates\larp-ultrawide\CREDITS.txt"
    'libdeflate-COPYING.txt' = "$repo\third-party\libdeflate-1.27\COPYING"
    'opus-COPYING.txt' = "$repo\third-party\opus-1.5.2\COPYING"
}
foreach ($file in $licenses.Keys) { $files["licenses/$file"] = $licenses[$file] }
foreach ($doc in $docs) { $files[$doc] = "$repo\$doc" }

# The shaders as the launcher checks them (SHADER_PACK_SHA256): name, NUL, SHA-256, in byte order.
$root = (Get-Item -LiteralPath $Shaders).FullName
$pack = @{}
foreach ($file in Get-ChildItem -LiteralPath $root -File -Recurse) {
    $pack[$file.FullName.Substring($root.Length + 1).Replace('\', '/')] = $file.FullName
}
$names = [string[]]@($pack.Keys)
[Array]::Sort($names, [StringComparer]::Ordinal)
$buffer = New-Object IO.MemoryStream
foreach ($file in $names) {
    $head = [Text.Encoding]::UTF8.GetBytes($file + [char]0)
    $sha = Get-Sha $pack[$file]
    $digest = [byte[]]@(for ($i = 0; $i -lt 64; $i += 2) { [Convert]::ToByte($sha.Substring($i, 2), 16) })
    $buffer.Write($head, 0, $head.Length)
    $buffer.Write($digest, 0, $digest.Length)
    $files["bin/shader-replace/$file"] = $pack[$file]
}
$hasher = [Security.Cryptography.SHA256]::Create()
$actual = ([BitConverter]::ToString($hasher.ComputeHash($buffer.ToArray())) -replace '-', '').ToLowerInvariant()
if ((Get-Content -Raw -LiteralPath "$repo\launcher\src-tauri\src\pcsetup.rs") -cnotmatch "const SHADER_PACK_SHA256: &str = `"$actual`";") {
    throw "The replacement shaders ($actual) are not the ones the launcher expects."
}

# Both programs from this commit and the same build, and the native renderer from this commit.
$ids = foreach ($file in 'Flint-Launcher.exe', 'bin/flint-vi.exe') {
    $found = @([regex]::Matches((Get-Text $files[$file]), 'VODKA-BUILD-ID:([0-9a-f]{12}-\d{14});') | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique)
    if ($found.Count -ne 1 -or -not $found[0].StartsWith($Commit.Substring(0, 12))) { throw "$file has build ID '$found', not one of $Commit." }
    $found[0]
}
if ($ids[0] -cne $ids[1]) { throw "Two builds: $ids" }
if (-not (Get-Text $files['bin/native/flint_game.dll']).Contains("git-$Commit")) { throw "flint_game.dll was not built from $Commit." }
# No folder of the PC that built them.
foreach ($file in $files.Keys | Where-Object { $_ -match '^(Flint-Launcher\.exe|bin/flint-vi\.exe|bin/native/.+\.(exe|dll))$' }) {
    $text = Get-Text $files[$file]
    foreach ($private in $env:USERPROFILE, $repo) {
        foreach ($form in $private, $private.Replace('\', '/')) {
            if ($text.IndexOf($form, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$file contains '$form'. Build with --remap-path-prefix." }
        }
    }
}

foreach ($file in $files.Keys) {
    $target = Join-Path $stage $file
    New-Item -ItemType Directory -Force (Split-Path -Parent $target) | Out-Null
    Copy-Item -LiteralPath $files[$file] -Destination $target
}
[IO.File]::WriteAllText("$stage\VERSION", "v$version`n")

# Nothing of the game and no DLL but the pinned ones and Flint's own.
$allowed = @($pinned | Where-Object { $_ -like '*.dll' } | ForEach-Object { "bin/$_" }) + 'bin/native/flint_game.dll'
foreach ($file in $files.Keys) {
    if ($file -match '\.(xvd|iso|rpf|pdb|log)$' -or ($file -like '*.dll' -and $file -notin $allowed)) { throw "$file may not be in the package." }
}

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = Join-Path $Out "$name.zip"
$archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($file in @($files.Keys) + 'VERSION') {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $stage $file), "$name/$file", [IO.Compression.CompressionLevel]::Optimal)
    }
} finally { $archive.Dispose() }
[IO.File]::WriteAllText("$Out\SHA256SUMS.txt", "$(Get-Sha $zip)  $name.zip`n")
Write-Host "Wrote $zip ($([math]::Round((Get-Item -LiteralPath $zip).Length / 1MB)) MB, $($files.Count + 1) files), build $($ids[0])."
