@echo off
rem Light mode for weaker PCs (6-8 GB GPUs, 6-core CPUs): Series S + 1080p with
rem editable F10 light defaults (upscaler mode left free in F10).
call "%~dp0Play-Flint-VI.bat" light
exit /b %ERRORLEVEL%
