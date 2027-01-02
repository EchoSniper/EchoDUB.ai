@echo off
setlocal
rem Run inside an x64 Native Tools Command Prompt with Rust and Cargo installed.
cd /d "%~dp0.." || exit /b 1
set "CARGO_TARGET_DIR=%CD%\target"
set "ECHO_RESOURCE=%CD%\target\app.res"
if not exist target mkdir target
pushd build
rc.exe /nologo /fo "%ECHO_RESOURCE%" app.rc || exit /b 1
cl.exe /nologo /O2 /LD /TC /std:c11 /MT /Fo"..\target\ort_bridge.obj" ort_bridge.c /link /out:"..\..\native\echo_ort.dll" /implib:"..\target\echo_ort.lib" dxgi.lib || exit /b 1
popd
cargo build --locked --release --target x86_64-pc-windows-msvc || exit /b 1
copy /y "target\x86_64-pc-windows-msvc\release\echo_engine.exe" "..\native\EchoEngine.exe" >nul || exit /b 1
copy /y "target\x86_64-pc-windows-msvc\release\echo_dub.exe" "..\Echo's Dub Lab.exe" >nul || exit /b 1
echo Built Echo's Dub Lab and its engine.
