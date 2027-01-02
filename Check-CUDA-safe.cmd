@echo off
setlocal
cd /d "%~dp0" || exit /b 1
title Echo's Dub Lab 2.4.0 - CUDA with CPU separation
echo This local test keeps Spleeter on CPU. Other supported models request CUDA.
set "QUALITY="
if exist "models\ggml-medium-q5_0.bin" set "QUALITY=--medium"
"native\EchoEngine.exe" --system-check %QUALITY% --cuda --cpu-separation
if errorlevel 1 (
 echo Check failed. See logs\last-error.txt, logs\errors.jsonl and logs\native.log.
 pause
 exit /b 1
)
echo Select Device, then NVIDIA CUDA with CPU separation for this mode in the player.
pause
