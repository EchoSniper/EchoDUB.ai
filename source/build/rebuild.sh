#!/usr/bin/env bash
# Run from the extracted source tree with x86_64-pc-windows-gnu Rust std and Zig 0.13.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$(cd .. && pwd)"
export ECHO_RESOURCE="$PWD/target/app.res"
mkdir -p target
zigbin="${ZIG:-zig}"
( cd build
  "$zigbin" rc /fo "$ECHO_RESOURCE" app.rc
  "$zigbin" cc -target x86_64-windows-gnu -O2 -s -shared ort_bridge.c -ldxgi -o "$out/native/echo_ort.dll"
)
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes"
cargo build --locked --release --target x86_64-pc-windows-gnu
bin="${CARGO_TARGET_DIR:-target}/x86_64-pc-windows-gnu/release"
cp "$bin/echo_engine.exe" "$out/native/EchoEngine.exe"
cp "$bin/echo_dub.exe" "$out/Echo's Dub Lab.exe"
