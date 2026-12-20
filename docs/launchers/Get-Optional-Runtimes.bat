@echo off
setlocal
title Flint-VI - Optional downloads
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"

echo ====================================================================
echo  Flint-VI - Optional downloads from the publishers
echo.
echo  Some files are NOT inside the Flint-VI zip, because their licences
echo  do not allow us to hand them out. You can download them straight
echo  from the companies that own them. Nothing is downloaded until you
echo  say Y below, and nothing that is downloaded is ever run: the files
echo  are only checked (SHA-256 and the publisher's signature) and copied
echo  into the bin folder next to flint-vi.exe.
echo.
echo  Downloading means you accept the publisher's licence for that file.
echo  Flint-VI does not accept it for you. The full text of each licence
echo  comes with the download or at the link shown below.
echo ====================================================================
echo.

if not exist "%LARP_ROOT%\scripts\get-runtimes.ps1" (
    echo ERROR: scripts\get-runtimes.ps1 was not found in %LARP_ROOT%.
    echo Extract the WHOLE zip to a folder and run this file from there.
    pause
    exit /b 1
)
if not exist "%LARP_ROOT%\bin\flint-vi.exe" (
    echo ERROR: bin\flint-vi.exe was not found in %LARP_ROOT%.
    echo Extract the WHOLE zip to a folder and run this file from there.
    pause
    exit /b 1
)

set "GOT_ANY=0"

echo --------------------------------------------------------------------
echo  1. NVIDIA DLSS and NVIDIA Streamline
echo     For GeForce RTX cards only. AMD and Intel cards do not need it.
echo     Gives you DLSS upscaling and DLSS frame generation.
echo     Files:  bin\dlss\nvngx_dlss.dll and nvngx_dlssd.dll (about 107 MB)
echo             and bin\streamline\ (about 10 MB kept, includes nvngx_dlssg.dll).
echo     From:   https://github.com/NVIDIA/DLSS (2 files, about 107 MB)
echo             https://github.com/NVIDIA-RTX/Streamline/releases/tag/v2.14.16
echo             (one zip of about 276 MB, only the needed files are kept)
echo     Licence: NVIDIA RTX SDKs LICENSE, in bin\dlss\LICENSE.txt after the
echo             download, or https://github.com/NVIDIA/DLSS/blob/main/LICENSE.txt
echo --------------------------------------------------------------------
if exist "%LARP_ROOT%\bin\dlss\nvngx_dlss.dll" if exist "%LARP_ROOT%\bin\streamline\sl.interposer.dll" (
    echo  Already here. Skipping.
    echo.
    goto :larp_ms
)
choice /c YN /m "Download NVIDIA DLSS and Streamline from NVIDIA"
if errorlevel 2 goto :larp_ms
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%LARP_ROOT%\scripts\get-runtimes.ps1" -Destination "%LARP_ROOT%\bin" -Components DLSS,DLSSRR,Streamline
if errorlevel 1 (
    echo.
    echo The NVIDIA download did not finish. Nothing was half-installed that the game would use.
    echo Run this file again to retry, or play without DLSS.
) else (
    set "GOT_ANY=1"
)
echo.

:larp_ms
echo --------------------------------------------------------------------
echo  2. Microsoft DirectX 12 Agility SDK
echo     Recommended on Windows 10 and older Windows 11 builds. It is a newer
echo     copy of the DirectX 12 core. Without it the game uses Windows' own
echo     DirectX and some images may come out wrong.
echo     Files:  bin\D3D12\D3D12Core.dll (about 35 MB download)
echo     From:   https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2
echo     Licence: Microsoft DirectX software licence terms, in
echo             bin\D3D12\LICENSE.txt after the download.
echo --------------------------------------------------------------------
if exist "%LARP_ROOT%\bin\D3D12\D3D12Core.dll" (
    echo  Already here. Skipping.
    echo.
    goto :larp_done
)
choice /c YN /m "Download the DirectX 12 Agility SDK from Microsoft"
if errorlevel 2 goto :larp_done
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%LARP_ROOT%\scripts\get-runtimes.ps1" -Destination "%LARP_ROOT%\bin" -Components D3D12
if errorlevel 1 (
    echo.
    echo The Microsoft download did not finish. Run this file again to retry.
) else (
    set "GOT_ANY=1"
)
echo.

:larp_done
rem Marker at the package root (not in bin\, which the updater replaces):
rem the game launcher only asks once.
> "%LARP_ROOT%\runtimes-asked.txt" echo Flint-VI asked about the optional downloads on this PC. Delete this file to be asked again.
echo Done. You can run Get-Optional-Runtimes.bat again at any time.
echo Other optional files ^(DLSS ray reconstruction, INT8 accelerator, frame
echo generation unlocker, neural rendering^) are listed in README.md and are
echo installed with scripts\get-runtimes.ps1 by hand.
echo.
if /i not "%~1"=="nopause" pause
exit /b 0
