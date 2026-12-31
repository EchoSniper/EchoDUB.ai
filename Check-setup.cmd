@echo off
setlocal
cd /d "%~dp0"
echo Echo_DUB 2.0 - Japanese speech, GPU translation and CPU voice
echo This uses the included sample and can download missing AI files.
echo The test runs once. The selected devices appear in the ready message.
echo.
"native\EchoEngine.exe" --self-test --gpu
if errorlevel 1 echo Test failed. See the details above. For a voice-only check run Check-voice.cmd.
echo.
pause
