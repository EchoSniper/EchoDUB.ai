@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "package=Echo_DUB-2.0-Rust-Windows-x64.zip"
if exist "Echo_DUB-2.0" goto exists
if exist "%package%" goto verify
set "tempfile=EchoDUB-%RANDOM%-%RANDOM%.tmp"
if exist "%tempfile%" goto failed
echo Rebuilding the Windows ZIP from the included parts...
copy /b parts\Echo_DUB-2.0-Rust-Windows-x64.zip.001+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.002+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.003+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.004+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.005+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.006+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.007+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.008+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.009+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.010+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.011+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.012+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.013+parts\Echo_DUB-2.0-Rust-Windows-x64.zip.014 "%tempfile%" >nul || goto failed
powershell.exe -NoProfile -NonInteractive -Command "if ((Get-FileHash -LiteralPath $env:tempfile -Algorithm SHA256 -ErrorAction Stop).Hash -ne '1e69cc6193331a818f964bc84d913b36118327b09c39442372ebb3f598d4c621') {exit 1}" || goto failed
ren "%tempfile%" "%package%" || goto failed
goto extract
:verify
powershell.exe -NoProfile -NonInteractive -Command "if ((Get-FileHash -LiteralPath $env:package -Algorithm SHA256 -ErrorAction Stop).Hash -ne '1e69cc6193331a818f964bc84d913b36118327b09c39442372ebb3f598d4c621') {exit 1}" || goto failed
:extract
echo Checksum verified. Extracting Echo_DUB...
powershell.exe -NoProfile -NonInteractive -Command "Expand-Archive -LiteralPath $env:package -DestinationPath . -ErrorAction Stop" || goto failed
if not exist "Echo_DUB-2.0\Echo_DUB.exe" goto failed
echo Ready. Open the Echo_DUB-2.0 folder and run Echo_DUB.exe.
pause
exit /b 0
:exists
echo The Echo_DUB-2.0 folder already exists. Use a fresh folder to unpack another copy.
pause
exit /b 1
:failed
echo Could not unpack the player. Extract all parts to a fresh folder and try again.
echo You can also open the .001 file with 7-Zip.
pause
exit /b 1
