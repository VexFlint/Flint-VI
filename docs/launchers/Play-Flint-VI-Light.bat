@echo off
rem Light mode for weaker PCs (6-8 GB graphics cards): Play-Flint-VI.bat with
rem Series S, 1080p, balanced upscaling, textures 1 level down and a 30 fps cap.
call "%~dp0Play-Flint-VI.bat" light
exit /b %ERRORLEVEL%
