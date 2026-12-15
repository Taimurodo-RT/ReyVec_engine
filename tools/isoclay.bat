@echo off
rem Run the built IsoClay model editor. All options are passed to it,
rem for example: isoclay.bat scenes\3d\models\kuznica\vedro.rshape
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\isoclay.ps1" %*
echo.
pause
