@echo off
setlocal
cd /d "%~dp0" || exit /b 1
title Echo's Dub Lab - System check
set "QUALITY="
if exist "models\ggml-medium-q5_0.bin" set "QUALITY=--medium"
if exist "native\cuda\installed.json" (
 echo Testing the installed NVIDIA CUDA package
 "native\EchoEngine.exe" --system-check %QUALITY% --cuda
) else (
 echo Testing CPU mode. Use System check in the player to test other devices.
 "native\EchoEngine.exe" --system-check %QUALITY%
)
if errorlevel 1 (
 echo Check failed. Inspect logs\last-error.txt, logs\errors.jsonl and logs\native.log.
 pause
 exit /b 1
)
pause
