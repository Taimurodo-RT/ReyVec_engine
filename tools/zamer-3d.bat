@echo off
rem Measure 3D frame times: rays vs triangles mode, camera still and flying (task Tr.0).
rem Default GPU: RTX 5080. Examples: zamer-3d.bat   zamer-3d.bat -Gpu radeon
rem Some scenes only: zamer-3d.bat -Scenes fabrika,houses -Seconds 5
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\zamer-3d.ps1" %*
echo.
pause
