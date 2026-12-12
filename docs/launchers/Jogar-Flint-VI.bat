@echo off
setlocal
title Flint-VI
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"

if not exist "%LARP_ROOT%\game-dir.txt" (
    echo ERRO: game-dir.txt nao encontrado.
    echo Rode Instalar-Flint-VI.bat primeiro para escolher a pasta do jogo.
    pause
    exit /b 1
)

rem game-dir.txt is UTF-8 (written by 1-Select-Game-Folder.bat): read it with code page 65001, then restore.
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
    echo ERRO: game_scarlett_master.exe nao encontrado em:
    echo   %LARP_GAME_EXE%
    echo Rode Instalar-Flint-VI.bat de novo e escolha a pasta certa.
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

echo Iniciando o Flint-VI...
echo Jogo:     %LARP_GAME_DIR%
echo Dados:    %LARP_DATA_DIR%
echo No jogo:  F10 = Configuracoes, F9 = Overlay, Alt+Enter = Tela cheia
echo A primeira vez demora: ele compila os shaders (barra no topo da tela).
echo.

pushd "%LARP_ROOT%"
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$log = Join-Path (Join-Path $env:LARP_ROOT 'logs') ('flint-vi-{0:yyyyMMdd-HHmmss}.log' -f (Get-Date)); Write-Host ('Log: ' + $log); & (Join-Path $env:LARP_ROOT 'bin\flint-vi.exe') run $env:LARP_GAME_EXE --execute 2>&1 | ForEach-Object { $_.ToString() } | Tee-Object -LiteralPath $log; exit $LASTEXITCODE"
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" (
    echo.
    echo O Flint-VI fechou com o codigo %RC%. Juntando os logs para o relatorio:
    "%LARP_ROOT%\bin\flint-vi.exe" zip-logs
    echo Mande o zip indicado acima. Confira antes se nao tem dado pessoal.
    pause
)
exit /b %RC%
