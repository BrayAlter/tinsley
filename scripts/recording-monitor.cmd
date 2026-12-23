@echo off
rem Launch the read-only live recording monitor in this CMD window.
rem Double-click this file or run: scripts\recording-monitor.cmd
title Tinsley - Live Recording Monitor
setlocal
set ROOT=%~dp0..
cd /d "%ROOT%"
python "%ROOT%\tools\capture\recording_monitor.py" %* < CON > CON 2>&1
exit /b %ERRORLEVEL%
