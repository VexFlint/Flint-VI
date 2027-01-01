@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0"
title Flint, native renderer test: play
if exist "game-folder.txt" if exist "dlss.txt" goto ready
echo Start "1 Prepare.cmd" first.
goto end
:ready
set "GAME="
set "DLSS="
set /p GAME=<"game-folder.txt"
set /p DLSS=<"dlss.txt"
echo Starting the game. Keep this window open.
echo The first start can restart the game once. That is normal.
"%~dp0flint-native.exe" play "%GAME%" %DLSS% --resolution auto --warmup-learned
if errorlevel 1 echo Native play failed. Check the error above.
echo.
echo Use only the play log named for this launch. If none is listed, skip the log.
echo Keep full logs private. Remove paths and personal details before sharing error text.
:end
echo.
pause
