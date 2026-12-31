# Building Echo_DUB 2.0

For a Git checkout, create a native folder in the repository root and follow the Native files section below before rebuilding. The Windows release ZIP already contains those dependencies.

The ZIP contains the source tree and the native dependencies. Build in a spare extracted copy. The scripts replace both executables and the ONNX adapter in that copy. They do not edit videos or AI data.

## Application

Rust 1.85.1 and Cargo were used for this build. The Windows interface uses Win32, GDI and WaveOut via windows-sys. The console engine runs separately with redirected pipes. It handles model validation, voice detection, timing, Whisper, SentencePiece, MOSS inference and audio fitting. Native libraries provide the underlying neural network and codec implementations. The only custom C file is build/ort_bridge.c. There is no Python or Qt runtime.

On Windows, use an x64 Native Tools command prompt with Visual Studio C++ build tools, a Windows SDK, and Rust for x86_64-pc-windows-msvc. From the source directory run build\rebuild.cmd. This is an alternative build recipe. The packaged binaries were cross-compiled on Linux.

For the tested Linux build, use Rust 1.85.1 on x86-64, the x86_64-pc-windows-gnu Rust standard library and Zig 0.13.0. The component hashes are in build/rust-toolchain-linux.json. Set ZIG to the absolute path of the Zig executable if needed. Run the following in the source directory.

    bash build/rebuild.sh

The script compiles the icon and version resource, rebuilds the C adapter and uses rust-lld with self-contained MinGW support. Cargo.lock pins the Rust dependency graph. The source of the tokenizer is vendored with syntax changes for the 1.85 compiler. Cargo fetches missing public crates on first build.

## Native files

The files already in native are enough for the application build. To restore external dependencies from scratch, download the archives in build/dependencies.json and verify each SHA-256 first. Read them as ZIP archives.

| Kind | Archive member | Destination from the folder containing Echo_DUB.exe |
| --- | --- | --- |
| cpu, vulkan | All DLLs in build/win-x64 | native/cpu or native/vulkan |
| ort, dml | runtimes/win-x64/native/onnxruntime.dll | native/ort or native/dml |
| ffmpeg | Member named by the manifest | native/ffmpeg.exe |

Only the standalone FFmpeg executable is extracted from the wheel. No interpreter is involved. The two ONNX Runtime builds stay in distinct directories. The GPU voice path probes the DirectML library supplied by Windows and uses the Microsoft ONNX Runtime DirectML provider. The Whisper ABI in src/speech.rs expects native version 1.9.6. Keep the corresponding libraries together when rebuilding.

## Local tests

Run Check-voice.cmd and Check-setup.cmd from the extracted folder. For automated testing on Linux, set ECHO_NATIVE_ROOT to the directory containing samples, ECHO_DUB_MODELS to a cache matching models.json, and put ffmpeg on PATH. Use LD_LIBRARY_PATH for the matching Linux Whisper and GGML shared libraries. Set ECHO_DUB_ORT_LIBRARY to the absolute libonnxruntime.so path for 1.20.1. Compile build/ort_bridge.c with a C compiler using -O2 -shared -fPIC. Set ECHO_DUB_BRIDGE to the absolute path of that .so.

    cargo test --locked
    cargo build --release --locked --bin echo_engine
    target/release/echo_engine --self-test
    target/release/echo_engine --self-test --ko
    target/release/echo_engine --self-test --subs
    target/release/echo_engine --benchmark

The self-test checks timing and nonzero PCM from an isolated worker. It does not exercise a Windows sound device or measure speaker similarity. The benchmark uses a single fixed English sentence and the bundled synthetic Japanese sample. Use a verified model cache with the benchmark.
