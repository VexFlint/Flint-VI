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

if not exist "%LARP_ROOT%\cache" mkdir "%LARP_ROOT%\cache"
if not exist "%LARP_ROOT%\data" mkdir "%LARP_ROOT%\data"
if not exist "%LARP_ROOT%\logs" mkdir "%LARP_ROOT%\logs"

rem Input, console and upscaler are left to larp (auto input; F10 menu and
rem settings.ini decide the rest). FSR and the D3D12 runtime are found in
rem bin\fsr and bin\D3D12 beside flint-vi.exe when they are there.
set "LARP_CACHE_DIR=%LARP_ROOT%\cache"
set "LARP_DATA_DIR=%LARP_ROOT%\data"
set "LARP_SHADER_REPLACE=%LARP_ROOT%\bin\shader-replace"
set "LARP_DISPLAY_MODE=borderless"
set "LARP_PRELOAD_THREADS=high"

rem Light mode (Play-Flint-VI-Light.bat passes "light"): the settings players
rem with 6-8 GB cards report as working (docs/recommended-settings.md). Only
rem what is still unset is filled in, so a value you set yourself wins.
set "LARP_EXTRA="
if /i not "%~1"=="light" goto :larp_light_done
if not defined LARP_RESOLUTION set "LARP_RESOLUTION=1080p"
if not defined LARP_UPSCALER_SCALE set "LARP_UPSCALER_SCALE=balanced"
if not defined LARP_TEXTURE_DETAIL set "LARP_TEXTURE_DETAIL=1 level down"
if not defined LARP_FRAME_RATE set "LARP_FRAME_RATE=30"
set "LARP_EXTRA=--console series-s"
title Flint-VI (Light)
echo Light mode: Series S, 1080p, balanced upscaling, textures 1 level down, 30 fps cap.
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
    echo Flint-VI closed with code %RC%. Zipping the logs for a report:
    "%LARP_ROOT%\bin\flint-vi.exe" zip-logs
    echo Send the zip named above. Check it for personal data first.
    pause
)
exit /b %RC%
