@echo off
rem Decode recorded sessions into readable timelines.
rem
rem Usage: scripts\analyze-recording.cmd [log file...]
rem        scripts\analyze-recording.cmd            (every session in data\logs)
rem
rem Writes captures\<session>.timeline.txt (reading copy) and .timeline.json.

setlocal
set ROOT=%~dp0..
if "%TINSLEY_DATA_DIR%"=="" set TINSLEY_DATA_DIR=%ROOT%\data
if "%TINSLEY_PROTOS_DIR%"=="" if exist "%ROOT%\recon\project_extract\SilverPalace\Content\Proto" set TINSLEY_PROTOS_DIR=%ROOT%\recon\project_extract\SilverPalace\Content\Proto
if "%TINSLEY_MSGID_FILE%"=="" if exist "%ROOT%\recon\scripts_src\ProtoMsgId.lua" set TINSLEY_MSGID_FILE=%ROOT%\recon\scripts_src\ProtoMsgId.lua

if "%~1"=="" (
  python "%ROOT%\tools\capture\analyze_capture.py" --dir "%TINSLEY_DATA_DIR%\logs"
) else (
  python "%ROOT%\tools\capture\analyze_capture.py" %*
)
exit /b %ERRORLEVEL%