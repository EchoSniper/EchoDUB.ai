@echo off
setlocal
cd /d "%~dp0" || exit /b 1
title Echo's Dub Lab - Setup
echo Echo's Dub Lab 2.4.0 - one-time online setup
echo.
echo Default models take 1.8 GB. With CUDA allow at least 7 GB free.
set "QUALITY=--medium"
if /I "%~1"=="--large" set "QUALITY=--large"
if /I "%~1"=="--small" set "QUALITY=--small"
echo Translation choice %QUALITY%. The Small model is included for speed.
echo Valid existing model files will be reused.
if not exist "%SystemRoot%\System32\MSVCP140_1.dll" (
 echo Microsoft Visual C++ x64 runtime may be missing.
 echo If you see a DLL error, install or repair https://aka.ms/vc14/vc_redist.x64.exe
)
echo.
echo NVIDIA CUDA is optional. It installs local vendor runtime DLLs
echo including CUDA and cuDNN under their own terms. See licenses\COMPONENTS.md
echo It requires an NVIDIA graphics card and a compatible driver.
echo Choose N to use CPU, Vulkan or DirectML without the CUDA download.
choice /C YN /M "Install NVIDIA CUDA acceleration for translation and voice"
if errorlevel 2 (set "USE_GPU=no") else (set "USE_GPU=yes")
"native\EchoEngine.exe" --setup %QUALITY%
if errorlevel 1 goto :failed
if "%USE_GPU%"=="no" goto :done
"native\EchoEngine.exe" --install-cuda
if errorlevel 1 goto :failed
:done
echo.
echo Open Echo's Dub Lab.exe and select System check.
echo If you have saved device preferences, select the desired device first.
pause
exit /b 0
:failed
echo.
echo Setup stopped. Check the message above, network, disk and logs\errors.jsonl.
echo Run Setup.cmd again to resume incomplete files.
pause
exit /b 1
