@echo off
setlocal
cd /d "%~dp0"
echo Echo_DUB 2.0 - Voice check using the included English subtitles
echo This skips Whisper and both GPU paths. Missing AI files can download.
echo.
"native\EchoEngine.exe" --self-test --subs
if errorlevel 1 echo Voice check failed. See the last step above.
echo.
pause
