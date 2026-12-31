# Echo_DUB 2.0

Echo_DUB plays local video on Windows 10 or 11 x64. It translates Japanese and Korean dialogue to English using Whisper or reads an English text subtitle track. The speaker reference comes from the current line of the original audio. Speech detection, translation and voice generation run on your PC. No microphone, subscription, API key or sign-in is required.

## [Download Echo_DUB 2.0 for Windows x64](https://github.com/EchoSniper/EchoDUB.ai/archive/refs/heads/windows-v2.0.0.zip)

For Windows 10 and 11. The download is about 58 MB. It includes the player, native libraries and two synthetic video samples. No Python installation is needed.

1. Use the **Download Echo_DUB** link above and extract the GitHub ZIP to a new folder.
2. Open the extracted folder and double-click **Unpack-Echo_DUB.cmd**. It joins the 14 bundled parts offline, verifies the [SHA-256 checksum](Echo_DUB-2.0-Rust-Windows-x64.zip.sha256) and extracts the original Windows ZIP. Alternatively, use 7-Zip to open the first .001 file in the parts folder.
3. Open **Echo_DUB-2.0** and run **Echo_DUB.exe**. Keep the native folder beside it.

The [Windows package branch](https://github.com/EchoSniper/EchoDUB.ai/tree/windows-v2.0.0) contains the download. The main branch contains the Rust source. To compile from a clone, see the [build guide](source/BUILD.md). The Windows interface and GPU paths still need on-device testing. See [test notes](Testing.md) for measured CPU performance and limitations.

## First run

The player is unsigned. A modern AVX2-capable processor, working audio output, current graphics driver and about 2 GB of free disk space are recommended. Allow room for the ZIP, the extracted player and the models. The native engines need the Microsoft Visual C++ x64 runtime. If the player reports a DLL load failure, check the extracted files and use [Microsoft’s x64 redistributable](https://aka.ms/vc14/vc_redist.x64.exe) to install or repair that runtime.

1. Open a local video, drag it onto the window or choose one of the two synthetic samples.
2. Choose the desired original audio track. The player looks for Japanese or Korean track tags. Set the language manually if the track is unlabelled.
3. Under **English source**, use **Translate speech** or choose English subtitles. Embedded text tracks and external SRT, WebVTT, SSA and ASS files are supported. Image subtitles are unsupported. Select an English dialogue track, since subtitle mode reads the text as English.
4. Click **Start English dub**. The first run checks the existing model cache and downloads missing data. With the files in place the player can work offline. Click **Stop dub** to release the engine, return to original playback or change the device or track.

## Performance

The default **GPU translation** setting requests Vulkan for Whisper and uses the CPU for voice matching. Compatible NVIDIA devices are preferred. **GPU both** also requests DirectML for the voice graphs. **GPU voice** runs speech translation on CPU. **CPU only** avoids both acceleration paths. Device names appear once initialization succeeds. Unsupported devices and some graphs can fall back to CPU. A driver crash or failed inference ends that session. Only a deliberate new start opens another engine.

This is buffered dubbing. The engine works on short sections, returns completed lines during longer sections and prepares later dialogue while you watch. The filled seek bar shows the playhead and the lighter extension shows prepared audio. Playback can pause while the next line is generated. Leave the video paused with the dub active to build a buffer of up to five minutes. Seeking outside the buffer can require more processing. A Vulkan translation GPU cannot speed up CPU voice matching. Short English subtitles can help reduce the translation workload.

The model approximates the current voice. A line shared by multiple speakers, music, shouting and very short references can hurt accuracy. Whisper can omit or misinterpret dialogue. The mixer lowers the original soundtrack during the English speech. It does not isolate background sounds from the original voices. Adjust **Mix** to change how much of the original remains. Use voice matching with permission and disclose synthetic speech when sharing.

Video is decoded with FFmpeg and displayed at up to 1920 × 1080 and 60 fps, scaled to fit the window. The player uses a fixed output frame rate and stereo 48 kHz audio. Some variable-frame-rate, anamorphic, HDR and rotated videos may display differently. Files must have an audio track and a known duration. There is no online video player or dubbed-file export.

## Controls

| Control | Action |
| --- | --- |
| O or drag and drop | Open a local file |
| Space | Play or pause |
| Left and Right | Seek ten seconds |
| Up and Down | Change volume |
| D | Start or stop English dubbing |
| C or CC | Show or hide generated English captions |
| F or F11 | Toggle full screen |
| Esc | Exit full screen |

## Files and privacy

The default location is %LOCALAPPDATA%\Echo_DUB\models. A more complete legacy LumaDub cache is reused. An existing models folder beside the player takes priority over these defaults. ECHO_DUB_MODELS or LUMADUB_MODELS can point to a custom directory. When upgrading from a portable copy, move just the models folder beside the new EXE. Do not merge the application folders.

AI files are pinned by size and SHA-256. First use can download roughly 955 MB for speech translation or 765 MB for subtitle-based dubbing from the public URLs in source/models.json. Windows curl handles HTTPS transfers. Failed transfers can leave a .part file for resuming. Completed models remain for later sessions. Only unfinished downloads older than seven days in the active default cache are pruned at startup. Use **AI files** to inspect storage, delete unfinished downloads or confirm removal of known AI files. Removal also affects older copies sharing that cache. The original video is unaffected.

The dub is held in memory. The rolling audio buffer has a 64 MiB limit, separate from model and video memory. Closing a dub discards its generated audio, captions and voice references. Device, volume, mix and caption preferences are kept in %LOCALAPPDATA%\Echo_DUB\rust-player.json. Echo_DUB does not upload your video or dialogue.

## Troubleshooting

**Check-voice.cmd** uses the bundled Japanese sample, its English text and CPU voice matching. **Check-setup.cmd** requests GPU translation with CPU voice. Both print stage timings and run once. They can download missing AI files. They check for timed, non-silent output without playing it. You can also run native\EchoEngine.exe --self-test --ko for Korean, with --gpu for Vulkan or --voice-gpu for DirectML.

Click **Details** after a failure. It shows the most recent stage and, when available, the worker exit code. A memory allocation line in a Whisper log alone cannot identify a voice-model crash. Startup allows 60 seconds for GPU speech loading, 90 seconds for CPU speech loading and 150 seconds per voice graph. Translation and generation have separate five- and six-minute limits. These are failure cutoffs. A large first download can take longer while data is still arriving.

If a failure repeats, try **CPU only** and run the voice check. If voice succeeds but translation fails, try an English text subtitle track. To report an issue, share the failed step, exit code and GPU model. Remove private file paths from messages first.

## Source

The Rust application, lockfile and build instructions are in source. See source/BUILD.md and licenses/COMPONENTS.md for upstream software and model licenses. The application uses native open-source engines and a small C adapter for ONNX Runtime. Windows and drivers have their own licenses.
