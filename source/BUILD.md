# Building Echo's Dub Lab 2.4.0

For a Git checkout, create a native folder in the repository root and follow the Native files section below before rebuilding. The [full Windows package](https://github.com/EchoSniper/EchoDUB.ai/archive/refs/heads/windows-v2.4.0.zip) includes those dependencies. Run Unpack-Echo.cmd after extracting the GitHub archive. You can copy the resulting Echos-Dub-Lab/native directory to your checkout. For a source checkout, extract [Dialogue-check.zip](../samples/Dialogue-check.zip) into the samples directory before running dialogue tests.

The ZIP contains the source tree and the native dependencies. Build in a spare extracted copy. The scripts replace both executables and the ONNX adapter in that copy. They do not edit videos or AI data.

## Application

Rust 1.85.1 and Cargo were used for this build. The Windows interface uses Win32, GDI and WaveOut via windows-sys. The console engine runs separately with redirected pipes. It handles model validation, voice detection, timing, Whisper, SentencePiece, MOSS, KittenTTS, OpenVoice, Spleeter, WeSpeaker and audio fitting. Native libraries provide the underlying neural network and codec implementations. The only custom C file is build/ort_bridge.c. There is no Python or Qt runtime.

On Windows, use an x64 Native Tools command prompt with Visual Studio C++ build tools, a Windows SDK, and Rust for x86_64-pc-windows-msvc. From the source directory run build\rebuild.cmd. This is an alternative build recipe. The packaged binaries were cross-compiled on Linux.

For the tested Linux build, use Rust 1.85.1 on x86-64, the x86_64-pc-windows-gnu Rust standard library and Zig 0.13.0. The component hashes are in build/rust-toolchain-linux.json. Set ZIG to the absolute path of the Zig executable if needed. Run the following in the source directory.

    bash build/rebuild.sh

The script compiles the icon and version resource, rebuilds the C adapter and uses rust-lld with self-contained MinGW support. Cargo.lock pins the Rust dependency graph. The source of the tokenizer is vendored with syntax changes for the 1.85 compiler. Cargo fetches missing public crates on first build.

## Native files

The files already in native are enough for the application build. To restore external dependencies from scratch, download the archives in build/dependencies.json and verify each SHA-256 first. Read them as ZIP archives.

| Kind | Archive member | Destination from the folder containing Echo's Dub Lab.exe |
| --- | --- | --- |
| cpu, vulkan | All DLLs in build/win-x64 | native/cpu or native/vulkan |
| ort, dml | runtimes/win-x64/native/onnxruntime.dll | native/ort or native/dml |
| ffmpeg | Member named by the manifest | native/ffmpeg.exe |
| ocr | Both x64 DLLs from the Tesseract NuGet package | native/ocr |
| ocr | Raw eng.traineddata | native/ocr/eng.traineddata |

Only the standalone FFmpeg executable is extracted from the wheel. No interpreter is involved. Keep separate ONNX Runtime builds under native/ort, native/dml and optionally native/cuda. The DirectML path uses the system library. The CUDA provider and NVIDIA dependencies are fetched only by explicit setup. See cuda.json and src/cuda.rs. The native bridge in this release exports echo_profile. Rebuild the bridge and the engine together. The Whisper ABI in src/speech.rs expects native version 1.9.6. Keep the corresponding libraries together when rebuilding.

## Local tests

Run Setup.cmd once. Run Check-dialogue.cmd, Check-voice.cmd and Check-setup.cmd from the extracted folder. For automated testing on Linux, set ECHO_NATIVE_ROOT to the directory containing samples and the models subfolder, and put ffmpeg on PATH. Use LD_LIBRARY_PATH for the matching Linux Whisper and GGML shared libraries. Set ECHO_DUB_ORT_LIBRARY to the absolute libonnxruntime.so path for 1.20.1. Compile build/ort_bridge.c with a C compiler using -O2 -shared -fPIC. Set ECHO_DUB_BRIDGE to the absolute path of that .so.

    cargo test --locked
    cargo build --release --locked --bin echo_engine
    target/release/echo_engine --setup
    target/release/echo_engine --self-test
    target/release/echo_engine --self-test --ko
    target/release/echo_engine --self-test --subs
    target/release/echo_engine --benchmark

The self-test checks timing and nonzero PCM from an isolated worker. It does not exercise a Windows sound device or measure speaker similarity. The benchmark uses a single fixed English sentence and the bundled synthetic Japanese sample. Use a verified model cache with the benchmark.


## Assets and regression tests

Keep assets/cmudict.dict and assets/moss_audio_tokenizer_decode_full.onnx in the source directory. Rust includes both in EchoEngine at build time. The source dictionary is the unmodified cmudict.dict from revision 74790861f652b15e4ac49015a90074ad62a27690 of cmusphinx/cmudict. The model manifest is also compiled into the application. Always rebuild after a manifest change. Only the --setup command fetches weights.

To run the packaged stress test from the root of the Windows folder, use a command prompt.

    native\EchoEngine.exe --self-test --fixture --file samples\Dialogue-check.mkv --external samples\Dialogue-check.ass

Change the sidecar extension to srt or vtt to run the same reference list through another parser. For Linux use the built echo_engine executable with the corresponding forward-slash paths instead. The self-test verifies per-line metadata before summing, checks the final timeline and treats a missing reference cue or a clipped digital sample as a failure. See PIPELINE.md and Testing.md in the root folder.

## Additions in 2.2

The normal Windows setup command passes --medium. Direct calls to EchoEngine.exe --setup install only the base Small set unless you add --medium or --large. To test a different recognizer, pass the same flag to --self-test without --subs. The test host uses a local libtesseract.so.5 with the packaged English data for the optional --ocr path.

For a command-line export, use --render with a path to a render.json file produced by the player. The configuration is JSON. Use an absolute input path. An external caption path takes precedence over an embedded index except when subtitle is -2, which requests on-screen OCR.

    {"path":"D:/Video/episode.mkv","track":0,"language":"ja","subtitle":-1,"external":"D:/Video/episode.en.srt","quality":1,"cuda":true,"gpu":true,"voice_gpu":true,"direct":false,"levels":[1,0,1]}

Track and text indexes use zero-based FFmpeg stream ordinals. Language accepts auto, ja or ko. Quality values 0, 1 and 2 mean Small, Medium and Large V3. For CPU testing set all three accelerator flags to false. The worker derives duration from the probed file during export. CPU scripts remain available separately from System check so device problems can be isolated.

## 2.2.1 native bridge

Rebuild both executables and the C adapter. The worker verifies echo_bridge_version() == 221. In the C binding adapter -2 requests the usual CUDA plan, -3 requests alternate CUDA planning, -1 selects CPU and nonnegative values are DirectML adapter indices. The device menu's CPU separation option sets cpu_separation in the job configuration. Its command line equivalent is --cuda --cpu-separation. No changes are required to cuda.json or models.json.

## 2.4 accuracy and packaging

The checked render and live worker accept a boolean verify_words. Batch defaults to true. The player sets it explicitly for preview. The diagnostic CLI accepts --verify-words, --allow-gaps and --allow-original. The last two options are for deliberate recovery tests. Normal file tests report an unexpected recovered cue as an input coverage error.

The optional offline updater is a separate Rust crate under updater. The Python packaging utility is for maintainers only. From the source directory, pass a full 2.4 archive, all three known previous archives (2.2, 2.2.1, 2.3.0) and the output payload path to updater/payload.py. Set ECHO_BUNDLE to the absolute payload path and build updater/Cargo.toml in release mode with the Windows x64 target. The resulting echo_update.exe embeds the update ZIP. It checks the installed binary pair against the three release pairs before staging new files. Build in a new target directory when changing the payload. The Linux target takes a test directory as an argument for exercising the same file operations without a Windows interface.
