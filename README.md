# Echo’s Dub Lab 2.4.0

Offline Japanese and Korean to English dubbing for Windows 10 and 11 x64. Checked export scans the whole source for dialogue, checks each take and listens to the final stereo mix. The previous model downloads still work.

## Windows downloads

| Installation | Download | After extracting the GitHub ZIP |
| --- | --- | --- |
| Existing 2.2, 2.2.1 or 2.3.0 | **[Offline updater](https://github.com/EchoSniper/EchoDUB.ai/archive/refs/heads/update-v2.4.0.zip)** · 6.3 MB | Close the player. Run **Update Echo's Dub Lab.exe** from a separate folder. |
| New installation or another version | **[Full Windows x64 package](https://github.com/EchoSniper/EchoDUB.ai/archive/refs/heads/windows-v2.4.0.zip)** · 78.4 MB | Run **Unpack-Echo.cmd**. Open **Echos-Dub-Lab** and run **Setup.cmd** once online. |

The full download includes the player, native libraries, source and examples. Leave the **parts** folder intact. The unpacker joins 19 parts offline and checks the [reconstructed ZIP](Echos-Dub-Lab-2.4.0-Windows-x64.zip.sha256) before extracting it. The [updater checksum](Update-2.4.0.sha256) applies to the executable. Both Windows builds are unsigned.

For checked dubbing, choose **Review / render → Render / resume with word checks**. Open **English.srt** for voice-timed captions and **Check.txt** for issues to review. The engine checks each take and the finished mix. Automatic recognition can still miss a line or mishear a name, especially during overlapping speech.

[What changed in 2.4](What-changed-2.4.txt) · [Test results](Testing.md) · [Samples](samples/README.md) · [Build guide](source/BUILD.md) · [Pipeline](PIPELINE.md)

## Updating from 2.2, 2.2.1 or 2.3.0

Close the player and any open checks. Extract the Update ZIP, run **Update Echo's Dub Lab.exe**, and select the existing **Echo's Dub Lab.exe**. Confirm the displayed folder. The updater recognizes the official 2.2, 2.2.1 and 2.3.0 binary pairs. It stages the changed files locally and saves replaced files under **Echo-backup-…/Before**. Keep that directory until you are happy with the result. Your models, optional NVIDIA installation, settings, jobs and local media stay in place. The updater needs no internet connection. Customized source files with matching paths are backed up and replaced. A previous version’s incomplete render starts over on the next export.

If you have a different build, use the full package in its own folder. A full package contains the player, runtime and source. It does not include the downloaded models.

Select **Device → NVIDIA CUDA · automatic plan recovery**, then **System check**. If cuDNN cannot select a convolution plan, the worker retries the identical input with a different CUDA plan. If that fails in the same way, the affected graph switches to CPU for the session. Other models keep their own settings. CPU switches appear on the playback bar, in the check or export console and in logs/stages.jsonl.

To bypass Spleeter on the GPU, select **Device → NVIDIA CUDA · CPU separation** or run **Check-CUDA-safe.cmd**. Separation still runs and may increase buffering time. Translation and the rest of the supported models still request CUDA.

## Start here

1. After unpacking the full download, keep the player in a writable folder, for example `D:\Echos-Dub-Lab`. Keep the executable and `native` together. Copy just the old `models` folder from 2.1 if you already have it.
2. Run **Setup.cmd** once online. Answer **Y** for the optional NVIDIA CUDA package. Choose **N** for CPU or the existing Vulkan and DirectML options. On a new installation setup downloads about 1.79 GB of model data, plus about 1.73 GB of runtime archives if CUDA is selected. Allow 7 GB free for setup with CUDA, then additional space for exports.
3. Open **Echo's Dub Lab.exe**. Select **NVIDIA CUDA** under **Device** if it is installed, then choose **System check**. Keep the console open until the check reports success or an error. Settings are saved locally. CPU mode remains selectable.
4. Open or drop a video. Confirm the audio track and language. For a file called `Episode.mkv`, a subtitle file named `Episode.en.ass`, `Episode.en.srt` or `Episode.en.vtt` is an easy way to supply the words.
5. Check **English source**. The player looks first for an English file and then for an English text track in the video. You can select another embedded track, browse to a file, choose **Read on-screen English (OCR)** for visible captions, or select speech translation.
6. Leave **English first** selected and click **Start English dub**. The player buffers up to 30 seconds of finished dialogue at the start and after a seek or underrun. This is a duration of prepared media. Actual wait time varies with the hardware, speech density and model. For uninterrupted viewing, use export first.

**Try it without setup.** Open `samples\Demo-English.mkv` to hear a rendered example. Play it normally with the dub switched off. The picture is intentionally black. Compare with `samples\Dialogue-check.mkv`, the original two-speaker test. The updated demo uses `samples\Checked-reference.srt`. The isolated voice results are in `samples\Reference-report.tsv` and the final stereo readings are in `samples\Reference-mix.tsv`. The original 13-cue stress subtitles remain available for regression tests.

## Choosing better English

English captions supply the words and time slots directly. Audio supplies the voice reference, pitch, emphasis and timing evidence. Actor names in ASS, WebVTT voice tags and uppercase speaker labels in SRT help preserve character identity. Two different speakers may share a caption interval. Use one prefixed dialogue row per speaker. For example,

```text
1
00:00:01,000 --> 00:00:07,800
- AKI: Hello!
- MIN: What a nice day.
```

Japanese and Korean subtitle text supplies timing and a recognition hint. Without English text, Whisper translates the separated speech. For burned-in English, the first OCR scan reads the lower portion of the entire video and saves an editable `screen.en.srt` under `jobs`. Scanning can take time. Choose the corrected file through **English source** to use your changes. Stylized, moving, low-contrast or very brief text, graphical subtitle streams and signs can defeat OCR. The OCR model is English only.

**AI files** selects a speech model. Medium is recommended from the two short language tests. Small is faster. Setup installs both by default. You can run `Setup.cmd --small` for only the smaller translator, or `Setup.cmd --large` to add Large V3 and Small. Select Large V3 in the menu after installation. Larger models can require more time and VRAM. English subtitle jobs use the selected Whisper model to recover missed lines and check the voice. If it is unavailable, the player can still use English text and identifies unverified lines.

## Checked export

Choose **Review / render → Render / resume with word checks** for a full run. Echo reads the original soundtrack from start to finish and compares it with the subtitles. During generation it verifies the words of each isolated take. It then checks the saved file and transcribes the words audible in the final stereo mix. This takes longer than a preview, especially on CPU. You can cancel or resume from the same menu. The scan runs again on a mid-render resume.

| Result in the output folder | What to look for |
| --- | --- |
| English.mkv and English.srt | Captions follow the audible start and end of each generated voice. Protected and marker-only lines keep their scheduled time. |
| Check.txt | Open **Open finished audio checks** to see missing, recovered or uncertain lines, possible timing errors, speech without captions and final word mismatches. |
| Unclear.txt | Open **Open unclear timestamps** for a list of subtitle intervals containing [unclear]. Exact boundaries of an unknown word are unavailable. |
| Mix-check.tsv | Open **Open final mix transcript** to compare the expected English and the recognition of the finished mix. |
| Review.tsv | The scheduled interval, isolated voice script and reading, actual voice boundaries and status for every line. |
| Source-timing.srt and Voice-timed.srt | The planned English script before voice fitting and a second copy of the voice-synced captions. |
| Source-scan.json | Speech intervals and planned caption times for the checked render. |

## Accuracy controls

- English captions and edits keep their words during all timing retries. The marker **[unclear]** stays on screen. Only the words outside it go to the voice. A marker-only subtitle produces no English voice.
- A long caption can mask a second turn. With sufficient speech evidence Echo can split a multi-sentence English cue at pauses. A brief interjection followed by a long silence can release a later turn for recognition. English wording remains unchanged.
- For missing captions, checked export can reuse a matching English line when the same recording occurs elsewhere in the video. Otherwise Echo compares two translation passes. A conflict produces **[unclear]**. At default levels Echo preserves the source when it cannot verify a line. Every automatic recovery is flagged.
- A standalone music row no longer hides dialogue in the same caption. Simultaneous voices can still interfere. A recognizer may agree with a mistaken translation, confuse names or numbers, or hear both speakers together. Listen at flagged times before relying on a result.
- **English first → Live word checks** is on by default. Before mixing a take, Whisper listens without seeing the expected text. If the words disagree, the engine tries an American guide voice. A second mismatch keeps the original for review. Recognition can mishear names, numbers, deliberate repetitions and accents. A guide voice may sound less like the original character.
- Live checks add processing time. The voice menu can disable them for preview. **Quick render without word checks** still checks script handling, exported audio and subtitle integrity. Its report marks the word check as unchecked.

## Review and export

- **Review / render → Review flagged lines** opens a local text console for this video, audio track and subtitle source. Choose a number, then E to edit the English, R to request another take or S to keep the source. **Edit any English line** also shows successful lines for wording corrections.
- After editing, stop and restart the dub before the cue, or run **Render / resume with word checks**. Edits persist in `jobs\<id>\edits.json`. An edit or settings change starts a fresh render. Changes made while a render is running apply to the next one.
- Keep the player open during export. Choose **Cancel render** on the same source to stop. Launch render again with the same settings to continue from the last safe checkpoint. Work after that checkpoint may be repeated.
- **Open output folder** shows `English.mkv`, `English.srt` and the job data. **Voice-timed.srt** remains available for older workflows. The embedded captions and **English.srt** also follow the voice. The scheduled times remain in **Source-timing.srt**. **Open timing and word report** opens **Review.tsv** with the subtitle, voice request, recognized text, measured voice boundaries and any reason to review. The video stream is copied. English audio uses 48 kHz stereo FLAC. A new successful export replaces the prior result in that job folder. Copy a result elsewhere to keep multiple versions. The source video is left alone.
- Keep around 0.7 GB per hour available for the temporary stereo mix in addition to the final video. A final MKV can approach or exceed the source size. A failed mux keeps the intermediate audio for retry.

| Control | Default | Effect |
| --- | --- | --- |
| Master | 85% | Playback volume only |
| BG | 100% | Original soundtrack with estimated dubbed vocals removed |
| Original | 0% | Original vocal stem under the English |
| Dub | 100% | Generated English |

The background comes from the source. Vocal separation is an estimate. Music, shouts, songs and overlapping voices can bleed across stems. At default levels, a failed cue retains its original soundtrack. BG also controls retained audio. Overlapping speakers in a single mixed recording cannot always be isolated. The voice converter approximates timbre and energy. Accent, identity, age and performance can vary.

## Storage and troubleshooting

Everything managed by the app stays under the extracted folder. There is no API key, Python installation, account or subscription. The Windows runtime and GPU drivers are system prerequisites. If DLL loading fails, check the NVIDIA driver, the [Visual C++ x64 runtime](https://aka.ms/vc14/vc_redist.x64.exe), and whether the full ZIP was extracted. Run Setup again to verify the models. For an incomplete CUDA install, close the player, remove `native\cuda` and run Setup again with Y.

- **AI files** can remove known model downloads or incomplete model files. Incomplete model files older than seven days are pruned on launch. Models are retained for offline use. The small decoder graph is also embedded for offline repair.
- `native\cuda` contains optional NVIDIA runtime files. Setup removes each verified CUDA archive after extraction. Interrupted downloads can remain under `cache`.
- `jobs` contains exports, subtitle text, user edits and resumable work. `logs` can contain dialogue, file paths and diagnostic details. Avoid posting the folder publicly. Stop the player before removing caches, temporary files or completed jobs.
- To uninstall, move any exports you want to keep and delete the extracted folder. Windows may maintain its own system logs, runtime files or driver caches.
- **System check** uses the selected devices. `Check-setup.cmd` tests CUDA when installed. `Check-dialogue.cmd` runs the strict CPU subtitle test. `Check-voice.cmd` tests a short English subtitle path.
- Space pauses. Left and right seek. Up and down change volume. O opens a file, D toggles dubbing, C toggles captions, F toggles full screen and Escape leaves it.

## Build and contribute

The main branch contains the source. For a working player, use the full Windows download above. To build from a checkout, follow the [build guide](source/BUILD.md). Extract **samples/Dialogue-check.zip** into **samples** before running the dialogue fixture.

The Windows player and worker are Rust 2021. A small C bridge calls ONNX Runtime. The release was cross-compiled with Rust 1.85.1, Cargo, rust-lld and Zig 0.13 for x86_64 Windows GNU. Source and Cargo.lock are under `source`. On an x64 Visual Studio Native Tools command prompt with Rust and a Windows SDK, run `source\build\rebuild.cmd`. A Linux cross-build with the Windows GNU standard library and Zig uses `source/build/rebuild.sh`. Both expect the extracted distribution layout. Runtime dependencies and their source locations are in the manifests and `licenses/COMPONENTS.md`.

See [PIPELINE.md](PIPELINE.md) for interfaces, settings and limitations and [Testing.md](Testing.md) for repeatable checks. The application is GPL-3.0-only. Third-party models and libraries have their own licenses. Optional CUDA and cuDNN components use NVIDIA terms. Only use video and voices you have permission to process.

## Older versions

The [original Echo_DUB 2.0 Windows package](https://github.com/EchoSniper/EchoDUB.ai/archive/refs/heads/windows-v2.0.0.zip) and [its checksum](Echo_DUB-2.0-Rust-Windows-x64.zip.sha256) remain available. Use the full 2.4.0 package to upgrade from 2.0.
