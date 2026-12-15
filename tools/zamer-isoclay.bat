@echo off
rem IsoClay stage S.0: measure the model test stand (docs/roadmap/isoclay.md).
rem Default GPU: RTX 5080. Examples: zamer-isoclay.bat   zamer-isoclay.bat -Gpu radeon
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\scripts\zamer-isoclay.ps1" %*
echo.
pause
