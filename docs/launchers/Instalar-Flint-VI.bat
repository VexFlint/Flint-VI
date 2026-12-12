@echo off
setlocal
title Flint-VI - Instalador
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"

echo ====================================================================
echo  Flint-VI - Instalador
echo  Escolhe a pasta do jogo e cria o atalho na Area de Trabalho.
echo  Nao precisa rodar como Administrador.
echo ====================================================================
echo.

if not exist "%LARP_ROOT%\bin\flint-vi.exe" (
    echo ERRO: bin\flint-vi.exe nao encontrado ao lado deste instalador.
    echo Extraia o zip INTEIRO para uma pasta e rode o instalador de dentro dela.
    pause
    exit /b 1
)
if not exist "%LARP_ROOT%\Jogar-Flint-VI.bat" (
    echo ERRO: Jogar-Flint-VI.bat nao encontrado ao lado deste instalador.
    echo Extraia o zip INTEIRO para uma pasta e rode o instalador de dentro dela.
    pause
    exit /b 1
)

echo [1/4] Liberando os arquivos baixados da internet...
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "Get-ChildItem -LiteralPath $env:LARP_ROOT -Recurse -File | Unblock-File"
echo.

echo [2/4] Escolha a pasta do jogo (a que tem game_scarlett_master.exe)...
powershell.exe -NoProfile -ExecutionPolicy Bypass -STA -Command "Add-Type -AssemblyName System.Windows.Forms; $dlg = New-Object System.Windows.Forms.FolderBrowserDialog; $dlg.Description = 'Escolha a pasta do jogo (a que tem game_scarlett_master.exe)'; $dlg.ShowNewFolderButton = $false; if ($dlg.ShowDialog() -eq 'OK') { $sel = $dlg.SelectedPath.TrimEnd('\'); if (Test-Path -LiteralPath (Join-Path $sel 'game_scarlett_master.exe')) { [IO.File]::WriteAllText((Join-Path $env:LARP_ROOT 'game-dir.txt'), $sel + \"`r`n\", [Text.UTF8Encoding]::new($false)); Write-Host ('OK: pasta do jogo salva: ' + $sel) -ForegroundColor Green } else { Write-Host ('ERRO: game_scarlett_master.exe nao esta em: ' + $sel) -ForegroundColor Red; exit 1 } } else { Write-Host 'Cancelado.' -ForegroundColor Yellow; exit 2 }"
if errorlevel 1 (
    if not exist "%LARP_ROOT%\game-dir.txt" (
        echo.
        echo Sem a pasta do jogo nao da para continuar. Rode o instalador de novo.
        pause
        exit /b 1
    )
    echo Mantendo a pasta escolhida antes, de game-dir.txt.
)
echo.

echo [3/4] Conferindo o que o Windows precisa ter...
rem The release zip ships the VC++ runtime beside flint-vi.exe; a system-wide
rem install works too.
set "FALTA=0"
if not exist "%LARP_ROOT%\bin\vcruntime140_1.dll" if not exist "%SystemRoot%\System32\vcruntime140_1.dll" set "FALTA=1"
if not exist "%LARP_ROOT%\bin\msvcp140.dll" if not exist "%SystemRoot%\System32\msvcp140.dll" set "FALTA=1"
if "%FALTA%"=="1" (
    echo   FALTA: Microsoft Visual C++ Redistributable 2015-2022 x64.
    echo   Sem ele o flint-vi.exe nao abre. Vou abrir o link oficial da Microsoft:
    echo   https://aka.ms/vs/17/release/vc_redist.x64.exe
    echo   Instale e depois abra o atalho.
    start "" "https://aka.ms/vs/17/release/vc_redist.x64.exe"
) else (
    echo   OK: Visual C++ Redistributable.
)
if exist "%LARP_ROOT%\bin\D3D12\D3D12Core.dll" (
    echo   OK: bin\D3D12 ^(DirectX 12 Agility SDK^).
) else (
    echo   AVISO: bin\D3D12\D3D12Core.dll nao esta aqui. O jogo usa o DirectX do
    echo   proprio Windows, e algumas imagens podem sair erradas.
)
if exist "%LARP_ROOT%\bin\fsr\amd_fidelityfx_loader_dx12.dll" (
    echo   OK: bin\fsr ^(AMD FSR^).
) else (
    echo   AVISO: bin\fsr nao esta aqui. Sem FSR: o jogo roda, mas sem esse upscaler.
)
echo.

echo [4/4] Criando o atalho "Flint-VI" na Area de Trabalho...
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$desk = [Environment]::GetFolderPath('Desktop'); $lnk = Join-Path $desk 'Flint-VI.lnk'; $s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk); $s.TargetPath = Join-Path $env:LARP_ROOT 'Jogar-Flint-VI.bat'; $s.WorkingDirectory = $env:LARP_ROOT; $s.IconLocation = (Join-Path $env:LARP_ROOT 'bin\flint-vi.exe') + ',0'; $s.Description = 'Flint-VI'; $s.Save(); if (Test-Path -LiteralPath $lnk) { Write-Host ('OK: atalho criado em ' + $lnk) -ForegroundColor Green } else { exit 1 }"
if errorlevel 1 (
    echo ERRO: nao consegui criar o atalho. Voce ainda pode abrir Jogar-Flint-VI.bat direto.
)
echo.

choice /c SN /m "Abrir o Flint-VI agora"
if errorlevel 2 exit /b 0
start "Flint-VI" "%LARP_ROOT%\Jogar-Flint-VI.bat"
exit /b 0
