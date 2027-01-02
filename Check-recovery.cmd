@echo off
setlocal
cd /d "%~dp0" || exit /b 1
title Echo's Dub Lab - Timing recovery
echo Deliberate timing failure at 29.196 seconds. Check for 13 outcomes.
echo On a fresh job the short slot should keep the original, then continue.
"native\EchoEngine.exe" --self-test --fixture --allow-original --file "%CD%\samples\Dialogue-check.mkv" --external "%CD%\samples\Timing-regression.srt"
if errorlevel 1 goto :failed
echo.
echo Several consecutive lines have impossibly short slots in the next test.
"native\EchoEngine.exe" --self-test --fixture --allow-original --file "%CD%\samples\Dialogue-check.mkv" --external "%CD%\samples\Multiple-failures.srt"
if errorlevel 1 goto :failed
echo.
echo Both recovery runs finished. See logs\dialogue.jsonl for measurements.
pause
exit /b 0
:failed
echo Test failed. See the first error above and logs\last-error.txt if present.
pause
exit /b 1
