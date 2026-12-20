@echo off
rem 4 GB mode for laptops with a 4 GB graphics card (RTX 3050 4 GB and similar):
rem Series S + 720p + the smallest card heap, upscaler and frame generation left
rem free in F10.
call "%~dp0Play-Flint-VI.bat" 4gb
exit /b %ERRORLEVEL%
