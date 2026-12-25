@echo off
setlocal
set HERE=%~dp0
set ROOT=%HERE%..\..
set OUT=%ROOT%\TinsleyGameplayRecorder.exe
set CSC=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe
if not exist "%CSC%" set CSC=%WINDIR%\Microsoft.NET\Framework\v4.0.30319\csc.exe
if not exist "%CSC%" (
  echo csc.exe from .NET Framework 4.x was not found.
  exit /b 1
)
"%CSC%" /nologo /target:winexe /platform:anycpu /optimize+ /debug- ^
  /win32manifest:"%HERE%app.manifest" ^
  /r:System.dll /r:System.Core.dll /r:System.Windows.Forms.dll /r:System.Drawing.dll ^
  /r:System.IO.Compression.dll /r:System.IO.Compression.FileSystem.dll ^
  /out:"%OUT%" ^
  "%HERE%Program.cs" "%HERE%Theme.cs" "%HERE%Json.cs" "%HERE%Compatibility.cs" "%HERE%Session.cs" "%HERE%Monitor.cs" "%HERE%Engine.cs" "%HERE%Dialogs.cs" "%HERE%MainForm.cs" "%HERE%Tests.cs"
if errorlevel 1 exit /b 1
echo Built %OUT%
