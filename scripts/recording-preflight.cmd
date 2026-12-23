@echo off
rem Recording preflight / live capture verification.
rem
rem Usage:
rem   scripts\recording-preflight.cmd prestart
rem   scripts\recording-preflight.cmd live --require-login --sample-seconds 10
rem
rem Run prestart before launching the client, then live after the client has
rem logged in. Exits non-zero on failure.

setlocal
set ROOT=%~dp0..
python "%ROOT%\tools\capture\recording_preflight.py" --mode %*
exit /b %ERRORLEVEL%
