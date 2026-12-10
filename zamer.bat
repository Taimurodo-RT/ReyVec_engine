@echo off
rem Measure 2D frame times (task 10.1). Default GPU: integrated Radeon.
rem Examples: zamer.bat   zamer.bat -Gpu 5080   zamer.bat -Seconds 30
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\zamer.ps1" %*
echo.
pause
