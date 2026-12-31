# Echo_DUB 2.0 components

The application code is licensed under GPL-3.0-only. The bundled components have their own terms. The source folder contains the Rust code, the ONNX C adapter, build files, Cargo.lock, and a dependency manifest with archive URLs and SHA-256 values. Model weights download separately from the revisions listed in source/models.json.

| Component | Terms and source |
| --- | --- |
| Whisper.net native runtime 1.9.6 | MIT. [Runtime source](https://github.com/sandrohanea/whisper.net/tree/1.9.6), [whisper.cpp and GGML source](https://github.com/ggml-org/whisper.cpp/tree/96ec4d9823e9d0211944172da35f9f29134af990). The player calls the native libraries directly. |
| OpenAI Whisper Small, GGML Q5_1 | MIT. [Whisper](https://github.com/openai/whisper) and [model conversion](https://huggingface.co/ggerganov/whisper.cpp) |
| OpenMOSS MOSS-TTS-Nano 100M and MOSS-Audio-Tokenizer-Nano | Apache 2.0. [Source](https://github.com/OpenMOSS/MOSS-TTS-Nano), [voice weights](https://huggingface.co/OpenMOSS-Team/MOSS-TTS-Nano-100M-ONNX), [audio codec weights](https://huggingface.co/OpenMOSS-Team/MOSS-Audio-Tokenizer-Nano-ONNX). |
| Silero VAD v5.1.2 | MIT. [Source and weights](https://github.com/snakers4/silero-vad/tree/v5.1.2) |
| ONNX Runtime 1.20.1 and C API header | MIT. [Source](https://github.com/microsoft/onnxruntime/tree/v1.20.1). The CPU and DirectML provider builds come from the official NuGet packages. See ONNX-Runtime.txt and ONNX-Runtime-notices.txt. |
| FFmpeg 7.1 | GPL v3 build by [Gyan](https://www.gyan.dev/ffmpeg/builds/). [FFmpeg source](https://ffmpeg.org/releases/ffmpeg-7.1.tar.xz). The archive in source/build/dependencies.json supplies only the standalone ffmpeg-win-x86_64-v7.1.exe. Run native/ffmpeg.exe -buildconf for configuration details. |
| Rust 1.85.1 | [Compiler and standard library](https://github.com/rust-lang/rust/tree/1.85.1) with [MinGW-w64](https://www.mingw-w64.org/) support files. Rust notices are in licenses/Rust. |
| sentencepiece-rs 0.2.2 | Apache 2.0. [Upstream Rust tokenizer](https://github.com/Rayato159/sentencepiece-rs). The source in source/vendor-sp includes conditional syntax adjustments for Rust 1.85. |
| Other Rust crates | See source/Cargo.lock for exact versions and checksums, licenses/Rust for notices, and [crates.io](https://crates.io/) for sources. |

Windows, the Microsoft Visual C++ runtime, the system copy of DirectML and installed graphics drivers have separate platform terms. Echo_DUB does not ship a DirectML redistributable. The ONNX Runtime provider is included for systems that support it.

The two sample voices were generated with the local MOSS model from synthetic speech made with [Flite](https://github.com/festvox/flite). The samples contain original test sentences and no footage from a show. Titles and audio waveforms were rendered with FFmpeg.
