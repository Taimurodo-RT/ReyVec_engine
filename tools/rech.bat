@echo off
rem Talk to NPCs of the dialogue system (task Rch.1) in a console window.
rem Examples: rech.bat   rech.bat -Lang en
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\rech.ps1" %*
echo.
pause
