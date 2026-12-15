@echo off
rem Build the game into a zip for another PC (task Dm.7): dist\igra\<name>.zip
rem Examples: sobrat-igru.bat   sobrat-igru.bat -Game games\demo -ExeName les-i-masterskaya
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\sobrat-igru.ps1" %*
echo.
pause
