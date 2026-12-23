@echo off
rem Launch the read-only live recording monitor in this CMD window.
rem Double-click this file or run: scripts\recording-monitor.cmd
title Tinsley - Live Recording Monitor
setlocal
set ROOT=%~dp0..
cd /d "%ROOT%"
mode con: cols=140 lines=42 >nul 2>&1
python "%ROOT%\tools\capture\recording_monitor.py" %*
exit /b %ERRORLEVEL%
