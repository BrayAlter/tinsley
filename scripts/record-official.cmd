@echo off
rem Record a live gate session.
rem
rem Usage: scripts\record-official.cmd <gate-host:port>
rem
rem The patched client connects to the local gate port; this server terminates
rem its handshake, opens its own session to the live gate and re-seals every
rem frame, so every application message is written to a log in cleartext.
rem
rem Leave this window open while playing, and close it when done.

setlocal
if "%~1"=="" goto usage
set TINSLEY_GATE_FORWARD=%~1
if "%TINSLEY_DATA_DIR%"=="" set TINSLEY_DATA_DIR=%~dp0..\data
if "%TINSLEY_GATE_PORT%"=="" set TINSLEY_GATE_PORT=40000
set SERVER=%~dp0..\target\release\tinsley-server.exe
if not exist "%SERVER%" (
  echo server binary not found: %SERVER%
  echo build it first: cargo build --release
  exit /b 1
)
if not exist "%TINSLEY_DATA_DIR%\logs" mkdir "%TINSLEY_DATA_DIR%\logs"

echo Recording %TINSLEY_GATE_FORWARD% on 127.0.0.1:%TINSLEY_GATE_PORT%
echo Logs: %TINSLEY_DATA_DIR%\logs\mitm-*.log
echo Start the client now and log in to the live server.
echo.
"%SERVER%"
exit /b 0

:usage
echo usage: record-official.cmd ^<gate-host:port^>
echo example: record-official.cmd gatesvr01.example.net:30033
exit /b 2