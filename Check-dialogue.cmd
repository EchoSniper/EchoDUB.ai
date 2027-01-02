@echo off
setlocal
cd /d "%~dp0" || exit /b 1
echo Echo's Dub Lab 2.4.0 - offline dialogue test, about one minute on a fast PC
echo Run Setup.cmd first. This test does not open a sound device.
echo Expect 13 lines from 2 speakers, including two at 33000 and 33100 ms.
echo.
"native\EchoEngine.exe" --self-test --fixture --file "samples\Dialogue-check.mkv" --external "samples\Dialogue-check.ass"
if errorlevel 1 (
 echo Check failed. See the first error above and logs\dialogue.jsonl if present.
 pause
 exit /b 1
)
echo To listen, open samples\Dialogue-check.mkv in Echo's Dub Lab and start the dub.
echo The picture is deliberately black. The English captions will appear with CC on.
pause
