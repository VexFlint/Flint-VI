@echo off
setlocal
title Larp - Step 2: Fix NVIDIA Shader Heap (Run as Administrator)
set "LARP_ROOT=%~dp0"
if "%LARP_ROOT:~-1%"=="\" set "LARP_ROOT=%LARP_ROOT:~0,-1%"

net session >nul 2>&1
if errorlevel 1 (
    echo ====================================================================
    echo  ERROR: Please right-click this file and choose:
    echo         "Run as administrator"
    echo ====================================================================
    echo.
    pause
    exit /b 1
)

echo ====================================================================
echo  STEP 2: Set NVIDIA Driver Shader Heap for flint-vi.exe (prevents 0x887A0005)
echo ====================================================================
echo.
echo Applying NVIDIA driver shader heap profile to "%LARP_ROOT%\bin\flint-vi.exe"...
"%LARP_ROOT%\bin\flint-vi.exe" nv-profile
set "NV_EXIT=%errorlevel%"
echo.
if "%NV_EXIT%"=="0" (
    echo Done! Now launch one of the Play .bat files normally ^(NOT as administrator^).
) else if "%NV_EXIT%"=="3" (
    echo No NVIDIA driver settings were found on this machine ^(non-NVIDIA GPU or missing driver^).
) else (
    echo ERROR: flint-vi.exe nv-profile exited with code %NV_EXIT%.
)
echo.
pause
exit /b %NV_EXIT%
