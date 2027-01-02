@echo off
setlocal
cd /d "%~dp0"
echo Echo's Dub Lab 2.4.0 - Voice check using the included English subtitles
echo This uses local CPU inference. Run Setup.cmd first.
echo.
"native\EchoEngine.exe" --self-test --subs
if errorlevel 1 echo Voice check failed. See the last step above.
echo.
pause
