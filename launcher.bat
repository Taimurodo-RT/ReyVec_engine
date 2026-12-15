@echo off
rem ReyVec launcher: one window with update, run and measure buttons.
rem The old .bat files keep working; the launcher only opens them.
start "" powershell -NoProfile -ExecutionPolicy Bypass -STA -WindowStyle Hidden -File "%~dp0scripts\launcher.ps1" %*
