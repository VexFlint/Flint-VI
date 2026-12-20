@echo off
setlocal
title Flint-VI - Installer
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"

echo ====================================================================
echo  Flint-VI - Installer
echo  Picks the game folder and puts a shortcut on the desktop.
echo  No need to run it as Administrator.
echo ====================================================================
echo.

if not exist "%LARP_ROOT%\bin\flint-vi.exe" (
    echo ERROR: bin\flint-vi.exe was not found next to this installer.
    echo Extract the WHOLE zip to a folder and run the installer from there.
    pause
    exit /b 1
)
if not exist "%LARP_ROOT%\Play-Flint-VI.bat" (
    echo ERROR: Play-Flint-VI.bat was not found next to this installer.
    echo Extract the WHOLE zip to a folder and run the installer from there.
    pause
    exit /b 1
)

echo [1/4] Unblocking the files downloaded from the internet...
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "Get-ChildItem -LiteralPath $env:LARP_ROOT -Recurse -File | Unblock-File"
echo.

echo [2/4] Pick the game folder (the one with game_scarlett_master.exe)...
powershell.exe -NoProfile -ExecutionPolicy Bypass -STA -Command "Add-Type -AssemblyName System.Windows.Forms; $dlg = New-Object System.Windows.Forms.FolderBrowserDialog; $dlg.Description = 'Pick the game folder (the one with game_scarlett_master.exe)'; $dlg.ShowNewFolderButton = $false; if ($dlg.ShowDialog() -eq 'OK') { $sel = $dlg.SelectedPath.TrimEnd('\'); if (Test-Path -LiteralPath (Join-Path $sel 'game_scarlett_master.exe')) { [IO.File]::WriteAllText((Join-Path $env:LARP_ROOT 'game-dir.txt'), $sel + \"`r`n\", [Text.UTF8Encoding]::new($false)); Write-Host ('OK: game folder saved: ' + $sel) -ForegroundColor Green } else { Write-Host ('ERROR: game_scarlett_master.exe is not in: ' + $sel) -ForegroundColor Red; exit 1 } } else { Write-Host 'Cancelled.' -ForegroundColor Yellow; exit 2 }"
if errorlevel 1 (
    if not exist "%LARP_ROOT%\game-dir.txt" (
        echo.
        echo The installer cannot go on without the game folder. Run it again.
        pause
        exit /b 1
    )
    echo Keeping the folder picked before, from game-dir.txt.
)
echo.

echo [3/4] Checking what Windows needs...
rem The zip does not carry Microsoft's VC++ runtime (its licence is not ours to
rem hand out): it must be installed on Windows, from Microsoft.
set "FALTA=0"
if not exist "%LARP_ROOT%\bin\vcruntime140_1.dll" if not exist "%SystemRoot%\System32\vcruntime140_1.dll" set "FALTA=1"
if not exist "%LARP_ROOT%\bin\msvcp140.dll" if not exist "%SystemRoot%\System32\msvcp140.dll" set "FALTA=1"
if "%FALTA%"=="1" (
    echo   MISSING: Microsoft Visual C++ Redistributable 2015-2022 x64.
    echo   flint-vi.exe does not start without it. Opening Microsoft's official link:
    echo   https://aka.ms/vs/17/release/vc_redist.x64.exe
    echo   Install it, then open the shortcut.
    start "" "https://aka.ms/vs/17/release/vc_redist.x64.exe"
) else (
    echo   OK: Visual C++ Redistributable.
)
if exist "%LARP_ROOT%\bin\D3D12\D3D12Core.dll" (
    echo   OK: bin\D3D12 ^(DirectX 12 Agility SDK^).
) else (
    echo   NOT INSTALLED: bin\D3D12 ^(Microsoft DirectX 12 Agility SDK, optional download^).
)
if exist "%LARP_ROOT%\bin\fsr\amd_fidelityfx_loader_dx12.dll" (
    echo   OK: bin\fsr ^(AMD FSR^).
) else (
    echo   WARNING: bin\fsr is not here. The game runs, but without the FSR upscaler.
)
if exist "%LARP_ROOT%\bin\dlss\nvngx_dlss.dll" (
    echo   OK: bin\dlss ^(NVIDIA DLSS, used on GeForce RTX cards^).
) else (
    echo   NOT INSTALLED: bin\dlss ^(NVIDIA DLSS, optional download for GeForce RTX cards^).
)
echo.
echo   Some files are not in the zip because of their licences: NVIDIA DLSS and
echo   Streamline, and the Microsoft DirectX 12 Agility SDK. They download from the
echo   publishers, only if you say yes, and are checked before use.
choice /c YN /m "Look at the optional downloads now"
if errorlevel 2 goto :larp_no_runtimes
call "%LARP_ROOT%\Get-Optional-Runtimes.bat" nopause
:larp_no_runtimes
echo.

echo [4/4] Creating the "Flint-VI" desktop shortcut...
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$desk = [Environment]::GetFolderPath('Desktop'); $lnk = Join-Path $desk 'Flint-VI.lnk'; $s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk); $s.TargetPath = Join-Path $env:LARP_ROOT 'Play-Flint-VI.bat'; $s.WorkingDirectory = $env:LARP_ROOT; $s.IconLocation = (Join-Path $env:LARP_ROOT 'bin\flint-vi.exe') + ',0'; $s.Description = 'Flint-VI'; $s.Save(); if (Test-Path -LiteralPath $lnk) { Write-Host ('OK: shortcut created at ' + $lnk) -ForegroundColor Green } else { exit 1 }"
if errorlevel 1 (
    echo ERROR: could not create the shortcut. You can still open Play-Flint-VI.bat directly.
)
echo.

echo A second shortcut, "Flint-VI (Light)", starts the game with lighter settings
echo (Series S, 1080p, 30 fps cap) for weaker PCs and 6-8 GB graphics cards.
choice /c YN /m "Create the Light shortcut too"
if errorlevel 2 goto :larp_no_light
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$desk = [Environment]::GetFolderPath('Desktop'); $lnk = Join-Path $desk 'Flint-VI (Light).lnk'; $s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk); $s.TargetPath = Join-Path $env:LARP_ROOT 'Play-Flint-VI-Light.bat'; $s.WorkingDirectory = $env:LARP_ROOT; $s.IconLocation = (Join-Path $env:LARP_ROOT 'bin\flint-vi.exe') + ',0'; $s.Description = 'Flint-VI (Light)'; $s.Save(); if (Test-Path -LiteralPath $lnk) { Write-Host ('OK: shortcut created at ' + $lnk) -ForegroundColor Green } else { exit 1 }"
if errorlevel 1 echo ERROR: could not create the shortcut. You can still open Play-Flint-VI-Light.bat directly.
:larp_no_light
echo For 4 GB laptop GPUs ^(RTX 3050 4 GB^), you can also run Play-Flint-VI-4GB.bat
echo directly from this folder ^(Series S, 720p, smallest card heap^).
echo.

choice /c YN /m "Open Flint-VI now"
if errorlevel 2 exit /b 0
start "Flint-VI" "%LARP_ROOT%\Play-Flint-VI.bat"
exit /b 0
