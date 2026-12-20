@echo off
rem Run every scenario of the editor and the game on both GPUs, report in dist\proverki.
rem Examples: proverit.bat   proverit.bat -Gpu radeon   proverit.bat -Only nachalo
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\proverit.ps1" %*
echo.
pause
