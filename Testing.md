# Echo_DUB 2.0 test notes

The Windows x64 player and console engine were cross-compiled with Rust 1.85.1. Both binaries were inspected for their Windows subsystem and startup imports. Native dependencies were verified against pinned archives. Required entry points were checked in the Windows DLLs. The Windows desktop, audio device, GPU drivers and on-device performance still need a Windows test.

The Linux CPU test environment ran the same Rust processing code with Linux builds of the native libraries. Twelve automated tests passed, including actual video and audio decoding at two seek positions, malformed engine messages, cache cleanup, the rolling buffer limit, timeout handling and a child process exiting at the voice decoder stage. The failed session emitted one error and stayed stopped through 1,000 further calls.

Both synthetic clips produced time-aligned, non-silent English audio from translated speech and from English subtitles. A 51.25-second repeated sample delivered six subtitle-based utterances across successive requests. This test took about 104 seconds including initialization under the test workload. Speech accuracy and voice likeness were not independently scored. The Korean speech translation differed from the embedded English text.

## CPU voice benchmark

Each version ran three times in separate processes using the same 2.2-second reference, sentence, MOSS weights and sampling seed. Wall time includes starting the process, reading the sample, loading the voice graphs, producing a single line and exiting. Peak memory is the process maximum resident set size. These figures exclude the desktop player and Whisper.

| Version | Wall time in seconds | Median | Median peak memory |
| --- | --- | --- | --- |
| 1.2.1 | 6.317, 6.706, 8.558 | 6.706 s | 1,088 MiB |
| 2.0 Rust voice path | 8.779, 6.149, 5.740 | 6.149 s | 1,029 MiB |

Every run produced 80,640 mono samples, about 1.68 seconds at 48 kHz. The timing ranges overlap. The small sample does not establish a general speedup or guarantee real-time dubbing. No Windows or NVIDIA performance measurements were taken.
