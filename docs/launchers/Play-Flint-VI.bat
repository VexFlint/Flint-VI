@echo off
setlocal
title Flint-VI
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"

if not exist "%LARP_ROOT%\game-dir.txt" (
    echo ERROR: game-dir.txt was not found.
    echo Run Install-Flint-VI.bat first to pick the game folder.
    pause
    exit /b 1
)

rem game-dir.txt is UTF-8 (written by Install-Flint-VI.bat or 1-Select-Game-Folder.bat): read it with code page 65001, then restore.
set "LARP_OLD_CP="
for /f "tokens=2 delims=:." %%c in ('chcp') do set /a "LARP_OLD_CP=%%c"
chcp 65001 >nul
set /p "LARP_GAME_DIR="<"%LARP_ROOT%\game-dir.txt"
if defined LARP_OLD_CP chcp %LARP_OLD_CP% >nul
set "LARP_GAME_DIR=%LARP_GAME_DIR:"=%"
if "%LARP_GAME_DIR:~-1%"=="\" set "LARP_GAME_DIR=%LARP_GAME_DIR:~0,-1%"
set "LARP_GAME_EXE=%LARP_GAME_DIR%\game_scarlett_master.exe"
if exist "%LARP_GAME_EXE%" goto :larp_dir_ok
rem A hand-made game-dir.txt is written in the system code page, not UTF-8: re-read it there.
for /f "tokens=3" %%a in ('reg query "HKLM\SYSTEM\CurrentControlSet\Control\Nls\CodePage" /v ACP 2^>nul') do set "LARP_ANSI_CP=%%a"
set "LARP_GAME_DIR="
if defined LARP_ANSI_CP chcp %LARP_ANSI_CP% >nul
set /p "LARP_GAME_DIR="<"%LARP_ROOT%\game-dir.txt"
if defined LARP_OLD_CP chcp %LARP_OLD_CP% >nul
set "LARP_GAME_DIR=%LARP_GAME_DIR:"=%"
if "%LARP_GAME_DIR:~-1%"=="\" set "LARP_GAME_DIR=%LARP_GAME_DIR:~0,-1%"
set "LARP_GAME_EXE=%LARP_GAME_DIR%\game_scarlett_master.exe"
:larp_dir_ok


if not exist "%LARP_GAME_EXE%" (
    echo ERROR: game_scarlett_master.exe was not found in:
    echo   %LARP_GAME_EXE%
    echo Run Install-Flint-VI.bat again and pick the right folder.
    pause
    exit /b 1
)

rem First start only: some runtimes are not in the zip (licences). Offer the
rem download once. The answer is remembered in runtimes-asked.txt at the package
rem root (not in bin\, which Update-Flint-VI.bat replaces). Nothing downloads
rem unless the player says yes in Get-Optional-Runtimes.bat.
if exist "%LARP_ROOT%\runtimes-asked.txt" goto :larp_runtimes_done
if not exist "%LARP_ROOT%\Get-Optional-Runtimes.bat" goto :larp_runtimes_done
if exist "%LARP_ROOT%\bin\D3D12\D3D12Core.dll" if exist "%LARP_ROOT%\bin\dlss\nvngx_dlss.dll" goto :larp_runtimes_done
echo Some optional files are not in the Flint-VI zip (NVIDIA DLSS, Microsoft DirectX 12 Agility SDK).
echo You can download them from their publishers now. This question is asked once.
echo.
call "%LARP_ROOT%\Get-Optional-Runtimes.bat" nopause
:larp_runtimes_done

if not exist "%LARP_ROOT%\cache" mkdir "%LARP_ROOT%\cache"
if not exist "%LARP_ROOT%\data" mkdir "%LARP_ROOT%\data"
if not exist "%LARP_ROOT%\logs" mkdir "%LARP_ROOT%\logs"

rem Input, console and upscaler are left to larp (auto input; F10 menu and
rem settings.ini decide the rest). FSR and the D3D12 runtime are found in
rem bin\fsr and bin\D3D12 beside flint-vi.exe when they are there (the D3D12
rem runtime is an optional download, see Get-Optional-Runtimes.bat).
set "LARP_CACHE_DIR=%LARP_ROOT%\cache"
set "LARP_DATA_DIR=%LARP_ROOT%\data"
set "LARP_SHADER_REPLACE=%LARP_ROOT%\bin\shader-replace"
set "LARP_DISPLAY_MODE=borderless"
if not defined LARP_FSR_PATH if exist "%LARP_ROOT%\bin\fsr\amd_fidelityfx_loader_dx12.dll" set "LARP_FSR_PATH=%LARP_ROOT%\bin\fsr"
if not defined LARP_DLSS_PATH if exist "%LARP_ROOT%\bin\dlss\nvngx_dlss.dll" set "LARP_DLSS_PATH=%LARP_ROOT%\bin\dlss"

rem Light mode (Play-Flint-VI-Light.bat passes "light"): pin Series S + 1080p
rem (unless overridden by the environment) and enable LARP_LIGHT_MODE=1 soft
rem defaults inside larp so textures 1 level down and 30 fps cap stay editable
rem in F10 while Series S handles the native low profile (upscaler mode stays
rem free in F10). Also leave LARP_PRELOAD_THREADS unset in light mode so 6-core
rem / 16 GB PCs use larp's RAM/core-aware worker count instead of forcing high.
rem 4 GB mode (Play-Flint-VI-4GB.bat passes "4gb"): the same, at 720p with the
rem smallest card heap (LARP_CARD_HEAP_MB=32), for 4 GB laptop GPUs. Upscaler
rem and frame generation stay free in F10. Anything set in the environment wins.
set "LARP_EXTRA="
set "FLINT_MODE="
if /i "%~1"=="light" set "FLINT_MODE=light"
if /i "%~1"=="4gb" set "FLINT_MODE=4gb"
if defined FLINT_MODE goto :larp_mode_chosen
if not defined LARP_PRELOAD_THREADS set "LARP_PRELOAD_THREADS=high"
goto :larp_light_done
:larp_mode_chosen
if not defined LARP_LIGHT_MODE set "LARP_LIGHT_MODE=1"
set "LARP_EXTRA=--console series-s"
if /i "%FLINT_MODE%"=="4gb" goto :larp_mode_4gb
if not defined LARP_RESOLUTION set "LARP_RESOLUTION=1920x1080"
title Flint-VI (Light)
echo Light mode: Series S + 1080p, editable F10 light defaults (upscaler mode free in F10).
goto :larp_light_done
:larp_mode_4gb
if not defined LARP_RESOLUTION set "LARP_RESOLUTION=1280x720"
if not defined LARP_CARD_HEAP_MB set "LARP_CARD_HEAP_MB=32"
title Flint-VI (4 GB)
echo 4 GB mode: Series S + 720p, smallest card heap; upscaler and frame generation free in F10.
:larp_light_done

echo Starting Flint-VI...
echo Game:     %LARP_GAME_DIR%
echo Data:     %LARP_DATA_DIR%
echo In game:  F10 = Settings, F9 = Overlay, Alt+Enter = Fullscreen
echo The first start takes a while: it compiles shaders (bar at the top of the screen).
echo.

pushd "%LARP_ROOT%"
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$log = Join-Path (Join-Path $env:LARP_ROOT 'logs') ('flint-vi-{0:yyyyMMdd-HHmmss}.log' -f (Get-Date)); Write-Host ('Log: ' + $log); & (Join-Path $env:LARP_ROOT 'bin\flint-vi.exe') run $env:LARP_GAME_EXE --execute @(if ($env:LARP_EXTRA) { $env:LARP_EXTRA -split ' ' }) 2>&1 | ForEach-Object { $_.ToString() } | Tee-Object -LiteralPath $log; exit $LASTEXITCODE"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" (
    echo.
    echo Flint-VI closed with code %RC%.
    echo Attach the latest log file in "%LARP_ROOT%\logs\" to your report. Check it for personal data first.
    pause
)
exit /b %RC%
