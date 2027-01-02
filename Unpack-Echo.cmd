@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
set "package=Echos-Dub-Lab-2.4.0-Windows-x64.zip"
if exist "Echos-Dub-Lab" goto exists
if exist "%package%" goto verify
set "tempfile=EchoDUB-%RANDOM%-%RANDOM%.tmp"
if exist "%tempfile%" goto failed
echo Rebuilding the Windows ZIP from the included parts...
copy /b parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.001+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.002+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.003+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.004+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.005+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.006+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.007+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.008+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.009+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.010+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.011+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.012+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.013+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.014+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.015+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.016+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.017+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.018+parts\Echos-Dub-Lab-2.4.0-Windows-x64.zip.019 "%tempfile%" >nul || goto failed
powershell.exe -NoProfile -NonInteractive -Command "if ((Get-FileHash -LiteralPath $env:tempfile -Algorithm SHA256 -ErrorAction Stop).Hash -ne 'dc9466eca737542b5a72c8c774737c129e1df118cf567cc9945484573771109c') {exit 1}" || goto failed
ren "%tempfile%" "%package%" || goto failed
goto extract
:verify
powershell.exe -NoProfile -NonInteractive -Command "if ((Get-FileHash -LiteralPath $env:package -Algorithm SHA256 -ErrorAction Stop).Hash -ne 'dc9466eca737542b5a72c8c774737c129e1df118cf567cc9945484573771109c') {exit 1}" || goto failed
:extract
echo Checksum verified. Extracting Echo's Dub Lab...
powershell.exe -NoProfile -NonInteractive -Command "Expand-Archive -LiteralPath $env:package -DestinationPath . -ErrorAction Stop" || goto failed
if not exist "Echos-Dub-Lab\Echo's Dub Lab.exe" goto failed
echo Ready. Open the Echos-Dub-Lab folder and run Setup.cmd, then Echo's Dub Lab.exe.
pause
exit /b 0
:exists
echo The Echos-Dub-Lab folder already exists. Use a fresh folder to unpack another copy.
pause
exit /b 1
:failed
echo Could not verify or unpack the player. Extract all parts to a fresh folder and try again.
echo Do not run a partially extracted copy.
pause
exit /b 1
