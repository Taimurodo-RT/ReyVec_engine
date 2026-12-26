@echo off
rem Export models of an Unreal project to .glb. All options are passed on,
rem for example: unreal.bat -Project D:\Game\Game.uproject -NoAnims
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\unreal.ps1" %*
echo.
pause
