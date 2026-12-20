@echo off
setlocal
title Flint-VI Updater
set "FLINT_ROOT=%~dp0"
if "%FLINT_ROOT:~-1%"=="\" set "FLINT_ROOT=%FLINT_ROOT:~0,-1%"

tasklist /FI "IMAGENAME eq flint-vi.exe" 2>nul | find /I "flint-vi.exe" >nul
if not errorlevel 1 (
    echo ERROR: flint-vi.exe is currently running.
    echo Close the game first, then run Update-Flint-VI.bat again.
    pause
    exit /b 1
)

set "FORCE_FLAG=0"
set "CHECK_ONLY=0"
:parse_args
if "%~1"=="" goto :run_ps
if /I "%~1"=="--force" set "FORCE_FLAG=1"
if /I "%~1"=="--check" set "CHECK_ONLY=1"
shift
goto :parse_args

:run_ps
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$ErrorActionPreference = 'Stop'; " ^
  "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; " ^
  "$root = $env:FLINT_ROOT; " ^
  "$force = ($env:FORCE_FLAG -eq '1'); " ^
  "$checkOnly = ($env:CHECK_ONLY -eq '1'); " ^
  "$repo = 'VexFlint/Flint-VI'; " ^
  "$current = if (Test-Path (Join-Path $root 'VERSION')) { (Get-Content (Join-Path $root 'VERSION') -Raw).Trim() } else { 'unknown' }; " ^
  "Write-Host ('Installed version: ' + $current); " ^
  "Write-Host 'Checking latest release on GitHub...'; " ^
  "$headers = @{ 'User-Agent' = 'Flint-VI-Updater'; 'Accept' = 'application/vnd.github+json' }; " ^
  "$rel = Invoke-RestMethod -Uri ('https://api.github.com/repos/' + $repo + '/releases/latest') -Headers $headers; " ^
  "$latest = $rel.tag_name.Trim(); " ^
  "Write-Host ('Latest release:    ' + $latest); " ^
  "if (-not $force -and $current -eq $latest) { Write-Host 'Flint-VI is already up to date.'; exit 0 }; " ^
  "if ($checkOnly) { Write-Host ('Update available: ' + $current + ' -> ' + $latest); exit 0 }; " ^
  "$zipName = 'Flint-VI-' + $latest + '-windows.zip'; " ^
  "$zipAsset = $rel.assets | Where-Object { $_.name -eq $zipName } | Select-Object -First 1; " ^
  "$sumAsset = $rel.assets | Where-Object { $_.name -eq 'SHA256SUMS.txt' } | Select-Object -First 1; " ^
  "if (-not $zipAsset -or -not $sumAsset) { throw ('Release ' + $latest + ' is missing ' + $zipName + ' or SHA256SUMS.txt') }; " ^
  "$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('flint-vi-update-' + [guid]::NewGuid().ToString('N')); " ^
  "New-Item -ItemType Directory -Force -Path $tmp | Out-Null; " ^
  "try { " ^
  "  $zipPath = Join-Path $tmp $zipName; " ^
  "  $sumPath = Join-Path $tmp 'SHA256SUMS.txt'; " ^
  "  Write-Host ('Downloading ' + $zipName + '...'); " ^
  "  Invoke-WebRequest -Uri $zipAsset.browser_download_url -OutFile $zipPath -Headers $headers; " ^
  "  Invoke-WebRequest -Uri $sumAsset.browser_download_url -OutFile $sumPath -Headers $headers; " ^
  "  $expected = $null; " ^
  "  foreach ($line in Get-Content $sumPath) { " ^
  "    if ($line -match '^([0-9a-fA-F]{64})\s+\*?(.+)$' -and $Matches[2].Trim() -eq $zipName) { $expected = $Matches[1].ToLowerInvariant(); break } " ^
  "  }; " ^
  "  if (-not $expected) { throw ('SHA-256 entry for ' + $zipName + ' not found in SHA256SUMS.txt') }; " ^
  "  $actual = (Get-FileHash -Algorithm SHA256 -Path $zipPath).Hash.ToLowerInvariant(); " ^
  "  if ($actual -ne $expected) { throw ('SHA-256 mismatch! Expected ' + $expected + ', got ' + $actual + '. Aborting with no changes.') }; " ^
  "  Write-Host 'SHA-256 verified OK. Extracting...'; " ^
  "  $extractDir = Join-Path $tmp 'extract'; " ^
  "  Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force; " ^
  "  $pkgRoot = Join-Path $extractDir ('Flint-VI-' + $latest + '-windows'); " ^
  "  if (-not (Test-Path (Join-Path $pkgRoot 'bin\\flint-vi.exe'))) { " ^
  "    $sub = Get-ChildItem -Path $extractDir -Directory | Select-Object -First 1; " ^
  "    if ($sub) { $pkgRoot = $sub.FullName } " ^
  "  }; " ^
  "  if (-not (Test-Path (Join-Path $pkgRoot 'bin\\flint-vi.exe'))) { throw 'Extracted archive is missing bin\\flint-vi.exe' }; " ^
  "  Write-Host 'Applying update (preserving data\\, cache\\, logs\\, game-dir.txt, and user configs)...'; " ^
  "  $keep = Join-Path $root '.runtimes-keep'; " ^
  "  if (Test-Path $keep) { Remove-Item -Recurse -Force $keep }; " ^
  "  foreach ($n in @('D3D12', 'dlss', 'dlss-int8', 'dlss-nr-compat', 'streamline', 'mfg')) { " ^
  "    $p = Join-Path $root ('bin\\' + $n); " ^
  "    if ((Test-Path $p) -and -not (Test-Path (Join-Path $pkgRoot ('bin\\' + $n)))) { " ^
  "      New-Item -ItemType Directory -Force -Path $keep | Out-Null; Move-Item -LiteralPath $p -Destination (Join-Path $keep $n) " ^
  "    } " ^
  "  }; " ^
  "  foreach ($dir in @('bin', 'docs', 'licenses', 'scripts')) { " ^
  "    $src = Join-Path $pkgRoot $dir; $dst = Join-Path $root $dir; " ^
  "    if (Test-Path $src) { " ^
  "      if (Test-Path $dst) { Remove-Item -Recurse -Force $dst }; " ^
  "      Copy-Item -Recurse -Force $src $dst " ^
  "    } " ^
  "  }; " ^
  "  if (Test-Path $keep) { " ^
  "    foreach ($n in Get-ChildItem -LiteralPath $keep -Directory) { Move-Item -LiteralPath $n.FullName -Destination (Join-Path (Join-Path $root 'bin') $n.Name) }; " ^
  "    Remove-Item -Recurse -Force $keep " ^
  "  }; " ^
  "  Get-ChildItem -LiteralPath $pkgRoot -File | Where-Object { $_.Name -ne 'game-dir.txt' } | ForEach-Object { " ^
  "    $name = $_.Name; if ($name -eq 'Update-Flint-VI.bat') { $name = 'Update-Flint-VI.bat.new' }; " ^
  "    Copy-Item -Force -LiteralPath $_.FullName -Destination (Join-Path $root $name) " ^
  "  }; " ^
  "  Write-Host ''; " ^
  "  Write-Host ('Updated Flint-VI: ' + $current + ' -> ' + $latest); " ^
  "  Write-Host 'Preserved: saves (data\\), shader/pipeline cache (cache\\), and game-dir.txt.'; " ^
  "  Write-Host 'Note: if shaders changed in this release, flint-vi will recompile only what changed on next launch.' " ^
  "} finally { " ^
  "  if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue } " ^
  "}"

set "RC=%ERRORLEVEL%"
if not "%RC%"=="0" (
    echo.
    echo Update failed with code %RC%. Your saves and cache were not touched.
)
echo.
pause
rem Every file at the package root is copied, so new launchers (such as
rem Play-Flint-VI-Light.bat) arrive too. This script's own new copy is
rem written beside it and swapped in on the last line: cmd.exe reads a batch
rem file while it runs, and that line is read whole before the move.
if exist "%FLINT_ROOT%\Update-Flint-VI.bat.new" (move /y "%FLINT_ROOT%\Update-Flint-VI.bat.new" "%FLINT_ROOT%\Update-Flint-VI.bat" >nul & exit /b %RC%) else exit /b %RC%
