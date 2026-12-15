@echo off
rem Measure 2D frame times (task 10.1). Default GPU: integrated Radeon.
rem Examples: zamer.bat   zamer.bat -Gpu 5080   zamer.bat -Seconds 30
rem Demo levels: zamer.bat -Demo   zamer.bat -Demo -Gpu 5080
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\zamer.ps1" %*
echo.
pause
