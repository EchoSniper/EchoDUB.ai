# Echo's Dub Lab 2.2 components

The application code is licensed under GPL-3.0-only. The bundled components have their own terms. The source folder contains the Rust code, the ONNX C adapter, build files, Cargo.lock, and a dependency manifest with archive URLs and SHA-256 values. Model revisions are pinned in source/models.json. The small MOSS full decoder graph also ships in source/assets and in the engine. The English OCR data ships with the native reader.

| Component | Terms and source |
| --- | --- |
| Whisper.net native runtime 1.9.6 | MIT. [Runtime source](https://github.com/sandrohanea/whisper.net/tree/1.9.6), [whisper.cpp and GGML source](https://github.com/ggml-org/whisper.cpp/tree/96ec4d9823e9d0211944172da35f9f29134af990). The player calls the native libraries directly. |
| OpenAI Whisper Small Q5_1, Medium Q5_0 and optional Large V3 Q5_0 | MIT. [Whisper](https://github.com/openai/whisper) and [model conversion](https://huggingface.co/ggerganov/whisper.cpp) |
| OpenMOSS MOSS-TTS-Nano 100M and MOSS-Audio-Tokenizer-Nano | Apache 2.0. [Source](https://github.com/OpenMOSS/MOSS-TTS-Nano), [voice weights](https://huggingface.co/OpenMOSS-Team/MOSS-TTS-Nano-100M-ONNX), [audio codec weights](https://huggingface.co/OpenMOSS-Team/MOSS-Audio-Tokenizer-Nano-ONNX). |
| Silero VAD v5.1.2 | MIT. [Source and weights](https://github.com/snakers4/silero-vad/tree/v5.1.2) |
| Spleeter four-stem model | MIT. [Deezer](https://github.com/deezer/spleeter) and [fp16 ONNX conversion](https://huggingface.co/jenila-ai/spleeter-fast-onnx). See spleeter-LICENSE. |
| WeSpeaker VoxCeleb ResNet34 | Apache 2.0. [ONNX model](https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34) and [project](https://github.com/wenet-e2e/wespeaker). Only the checkpoint is downloaded. |
| KittenTTS Nano 0.8 FP32 and voices.npz | Apache 2.0. [Model and voices](https://huggingface.co/KittenML/kitten-tts-nano-0.8-fp32) and [reference implementation](https://github.com/KittenML/KittenTTS). Rust code provides a different text frontend using CMUdict and the compatible token alphabet. |
| CMU Pronouncing Dictionary | Carnegie Mellon University, BSD-style redistribution terms in CMUdict.txt. [Revision](https://github.com/cmusphinx/cmudict/tree/74790861f652b15e4ac49015a90074ad62a27690). The unmodified dictionary is included in source/assets and compiled into the worker. |
| OpenVoice V2 tone converter | MIT. [MyShell.ai](https://github.com/myshell-ai/OpenVoice) and [ONNX models](https://huggingface.co/Miyauel/openvoice-v2-onnx). See openvoice-LICENSE. |
| RustFFT 6.4.1 | MIT or Apache 2.0. [Source](https://github.com/ejmahler/RustFFT). Rust notices include its dependencies. |
| ONNX Runtime 1.20.1 and C API header | MIT. [Source](https://github.com/microsoft/onnxruntime/tree/v1.20.1). The CPU and DirectML provider builds come from the official NuGet packages. See ONNX-Runtime.txt and ONNX-Runtime-notices.txt. |
| FFmpeg 7.1 | GPL v3 build by [Gyan](https://www.gyan.dev/ffmpeg/builds/). [FFmpeg source](https://ffmpeg.org/releases/ffmpeg-7.1.tar.xz). The archive in source/build/dependencies.json supplies only the standalone ffmpeg-win-x86_64-v7.1.exe. Run native/ffmpeg.exe -buildconf for configuration details. |
| Rust 1.85.1 | [Compiler and standard library](https://github.com/rust-lang/rust/tree/1.85.1) with [MinGW-w64](https://www.mingw-w64.org/) support files. Rust notices are in licenses/Rust. |
| sentencepiece-rs 0.2.2 | Apache 2.0. [Upstream Rust tokenizer](https://github.com/Rayato159/sentencepiece-rs). The source in source/vendor-sp includes conditional syntax adjustments for Rust 1.85. |
| Tesseract 5.x and English fast data | Apache 2.0. [Tesseract](https://github.com/tesseract-ocr/tesseract), [Windows DLL distribution](https://www.nuget.org/packages/Tesseract/5.2.0), [English model revision](https://github.com/tesseract-ocr/tessdata_fast/tree/88169441a5a6de8aa40939d709b3db1ab4270774). See tess-license.txt. |
| Leptonica 1.82 | [Upstream](https://github.com/DanBloomberg/leptonica). See leptonica-license.txt. |
| Other Rust crates | See source/Cargo.lock for exact versions and checksums, licenses/Rust for notices, and [crates.io](https://crates.io/) for sources. |

Windows, the Microsoft Visual C++ runtime, the system copy of DirectML and installed graphics drivers have separate platform terms. Echo's Dub Lab does not ship a DirectML redistributable. The ONNX Runtime provider is included for systems that support it.

The two sample voices were generated with the local MOSS model from synthetic speech made with [Flite](https://github.com/festvox/flite). The samples contain original test sentences and no footage from a show. Titles and audio waveforms were rendered with FFmpeg.

The full Apache License 2.0 text is included as OpenMOSS-Apache-2.0.txt. The component terms apply to the specific named versions. Check upstream license changes before replacing a model. The player uses system-provided Windows components and optional proprietary graphics drivers. No hosted inference service is required.

The 68-second diagnostic combines the project's synthetic speech samples with a new instrumental bed and a synthetic wordless yell generated for this test. Its subtitles are authored test cues. The diagnostic is separate from the code and model weights. No source episode or user recording is included.

## Optional NVIDIA installation

The distributed ZIP contains no CUDA runtime DLLs. Choosing CUDA in Setup fetches the Whisper.net CUDA 12 Windows runtime 1.9.6, ONNX Runtime GPU Windows 1.20.1, NVIDIA cuBLAS 12.6.4.1, cuFFT 11.3.0.4, CUDA runtime 12.6.77, NVRTC 12.6.85 and cuDNN 9.6.0.74. Source URLs, versions, sizes and digests are in source/cuda.json. The GPU variant of ONNX Runtime uses the same MIT project license. Whisper.net runtime notices apply to the optional Whisper package. NVIDIA binaries are proprietary and governed by their own terms. See the [CUDA agreement](https://docs.nvidia.com/cuda/eula/index.html) and [cuDNN license](https://docs.nvidia.com/deeplearning/cudnn/backend/latest/reference/eula.html). Do not redistribute an installed runtime or a configured copy without checking the applicable licenses.

The prepared Demo-English.mkv is a local dub of the supplied Dialogue-check fixture, using the revised 12-cue English script in Checked-reference.srt. Reference-report.tsv contains the measured timings and isolated transcriptions. Reference-mix.tsv records what was recognized in the stereo mix. It is included for comparison.
