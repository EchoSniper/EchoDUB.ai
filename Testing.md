# Echo's Dub Lab 2.4.0 verification

## What failed in 2.3.0

The original whole-file study found twelve spoken passages in the 68-second project fixture. It is a synthetic Japanese and Korean scene with two voices, music, a wordless yell over speech and a very quiet final greeting. There was no personal episode attached for this release.

Coverage-check.srt deliberately holds the first greeting across the next turn, omits the second, seventh and last entries, puts a music row above a valid spoken sentence and marks part of a later line as unclear. The old player exported 11 cues. Its window comparison missed the turn near five seconds and its parser discarded the spoken row at 13.925 seconds. The attempted audio-only replacement at that time disagreed, so the source was retained. It also took the wrong timing from the overlong first entry. The new parser filters the music row separately, and the full-track scan treats the later burst after the greeting as a distinct event.

## Reproducing the results

The full Windows package includes the test video. In a Git checkout, extract [samples/Dialogue-check.zip](samples/Dialogue-check.zip) into the samples directory first.

Choose the original samples/Dialogue-check.mkv, Small, CPU, English first, default mix and an external subtitle. The reference for the actual words is samples/Checked-reference.srt. Select **Render / resume with word checks**. Check.txt is the human-readable result and Mix-check.tsv contains each full-mix transcription. The paired English.srt in the output is voice-timed. Source-timing.srt contains the planned timings. The bundled demo is already rendered and can be played without running inference.

For contributors, from the source folder, use the Python standard library to compare reports. Python is unnecessary for normal playback or export.

    python build/check_report.py "path/to/reference-job"
    python build/check_report.py --coverage "path/to/coverage-job"
    python build/check_report.py --stress "path/to/accuracy-job"

The second command expects Coverage-check.srt and the third expects Accuracy-check.srt. Keep the earlier Dialogue-check.ass fixture for a different purpose. Its authored thirteenth interjection tests overlapping speaker routing. The acoustic reference has no verifiable word for that yell and does not narrate it.

## Interpretation

Word checks use unprompted English recognition. They ignore case and punctuation and compare ordered tokens, including repeated words and apostrophes. A match does not certify a translation, voice identity or perceived quality. A mix mismatch can also be a false alarm when voices overlap. The marker list gives a review interval, not an inferred timestamp for an individual word. A marker alone intentionally has no generated speech.

Tests run with production Rust code and a Linux CPU bridge using the local models. Windows x64 executables are cross-compiled. Target Windows playback, physical audio output, NVIDIA hardware, the user's own episode and an hour of continuous dialogue were unavailable. The application and updater are unsigned.

## Measured results


- 43 Rust tests passed. Tests include mixed subtitle rows, adjacent WebVTT speakers, checking conflicting captions on repeated audio, numeric time conversion, splitting cues, trimming and playback.
- The complete 68-second reference export supplied twelve lines containing sixty English words. Every isolated take and every reading of the finished mix matched the ordered words. No scheduled cue was missing and no uncovered speech warning remained. The two one-word greetings used the guide voice. The corrected second line began 10 ms after the scheduled start, improved from 165 ms in an intermediate build.
- The completed dub began 10–15 ms after the source timings and ended 15–35 ms early. All twelve embedded captions matched the audible speech times on the 5 ms measurement grid. The measured voice boundaries are distinct from the original source intervals.
- The export decoded and verified all 3,264,000 stereo frames and all twelve captions. The wordless shout at 33.16–33.50 s was left out of the script while the main sentence remained audible. There were no unclear markers on this controlled reference.

- For the separate Echo-2.4-Synced.mp4 preview, the visual check decoded all 2,040 frames. It compared the shape of the caption text against the expected glyphs on each frame and checked the gaps. The largest discrepancy between a visible cue edge and its SRT clock was 16.67 ms at 30 fps. Correlation between each decoded AAC cue and the verified stereo mix peaked at zero sample lag. The actual application export keeps the source picture, with selectable subtitles. The preview shows a waveform for this black-picture fixture.
- The 496 ms regression at 29.196 seconds retained the source and continued past the failure to the last line at 65.500 seconds. The test accounted for all 13 entries, including protected audio.
- One-hour sparse fixture with three short dialogue scenes. Cancelled after 34.5 seconds, resumed and verified all 172,800,000 stereo frames. The input had five subtitle rows. The scan recovered a sixth line under a long opening cue by matching the same recording at 30:04.025. The test intentionally set a marker-only subtitle at 30:00.000 and a partial marker at 59:55.000. Both were listed in Unclear.txt. The marker-only cue stayed silent in English. The finished mix matched 5 of the five spoken scripts. See samples/Long-test-check.txt for the actual flags. This is a duration and recovery test, not an hour of continuous conversation.
- The offline updater tests compare the Linux build of the Rust file replacement code against clean official 2.2, 2.2.1 and 2.3.0 folders. They check backup content, Unicode paths, saved jobs and settings, optional CUDA files, model retention, version checks and a byte-for-byte comparison with the full 2.4 release. The Windows picker and file locks require Windows.

---

# Echo's Dub Lab 2.3.0 verification

The checked samples use the actual Rust worker, local CPU inference with Whisper Small Q5_1, 48 kHz stereo and the default mix. The Windows x64 binaries were cross-compiled. Windows desktop playback, physical audio output, NVIDIA execution and the original failing episode were unavailable. The tests exercise the same Rust code with a Linux CPU bridge.

## What changed in the results

| Test | Observation |
| --- | --- |
| Rust suite | 38 tests passed. The suite covers playback packets, caption parsing, speech coverage, protected words, pause splitting, output timing, resume and fault handling. |
| 68-second checked reference | 12 of 12 scripted lines were voiced. All 12 isolated takes passed ordered English word comparison. The first and last greetings used the guide voice. In the bundled demo, measured starts were 35–45 ms after the cue and ends were 50–135 ms early. Three runs matched every spoken line, with maximum early finishes of 95, 120 and 135 ms. Results can vary across takes. The decoder verified 3,264,000 stereo frames and all 12 embedded captions. |
| Missing line and unclear words | Accuracy-check.srt omits a line. Echo added it at 28.790 s and flagged the translation. All 12 spoken lines passed the word comparison. The inline marker remained visible at 13.900 s and the final marker-only cue at 65.500 s had no generated voice. Four of 13 rows needed review. The first greeting finished 390 ms early. The inline-marker line finished 395–590 ms early across two runs. |
| Impossible time slot | Timing-regression.srt forces six words into 496 ms at 29.196 s. Source audio was retained there. The other 12 lines were generated. Multiple-failures.srt kept seven originals and still generated the final six lines. The fixture checks that retained intervals have no dub samples and zero subtraction. |
| Speaker and format coverage | The 13-line ASS and WebVTT control runs passed. The scene includes two named speakers, a shout, speech over music, a sign, nearby onsets and a line near a block boundary. These tests check routing and timing. They cannot prove that a generated voice sounds like a particular person. |
| One-hour sparse video | Cancelled and resumed at 34.500 seconds. Finished with all 172,800,000 stereo frames verified. Three repetitions of a two-line scene near the beginning, middle and end produced six matching readings. The three greetings were flagged for early finishes. Most of the hour was silent. |
| No captions | The Japanese sample produced three cues. A preliminary pause splitter incorrectly repeated part of a short Japanese sentence. Keeping short sentences intact restored three. A Korean passage that previously produced a single cue now has three. The two recognition passes disagreed on 00:00:00,966–00:00:01,796, so Echo kept the source there and marked [unclear]. It produced two English lines after that. |
| Offline update | The shared Rust installer logic was exercised on extracted 2.2 and 2.2.1 releases under paths containing Japanese and Korean characters. The check compares each installed file with the full package, verifies backups and retained user files, and rejects mismatched or already updated players. The Windows file picker and Windows file locks still need testing on Windows. |

The scripts have different purposes. Checked-reference.srt has 12 spoken lines and leaves the wordless shout uncaptioned. The historical Dialogue-check tracks deliberately assign a thirteenth line to that sound to test speaker handling. Accuracy-check.srt is an edited stress case. Its wording is deliberately different from the reference.

## Reproduce the comparison

Use the bundled Dialogue-check.mkv with the external Checked-reference.srt track. Select Small, CPU, English first, default levels and **Render / resume with word checks**. Use **Open output folder** to find the result. The prepared Demo-English.mkv and Reference-report.tsv contain a reference run. Repeat with Accuracy-check.srt for the omission test. Contributors can check both output folders using the Python standard library from the source directory.

    python build/check_report.py "path/to/reference-job"
    python build/check_report.py --stress "path/to/stress-job"

The checker verifies the cue count, script, spoken text, recognition status, two subtitle clocks and presence of the injected test cases. Each checked MKV also receives a separate lossless audio and subtitle integrity check in the worker. Recognition tolerates case and punctuation differences. Matching the expected words cannot establish the accuracy of a translation. Names, numbers, very quiet speech, crowded dialogue, timing and acting still need a listener. The clean Japanese test produced awkward phrasing in the weather sentence. Providing an edited English track is the most reliable way to control exact wording.

---


# Echo's Dub Lab 2.2.1 verification

## CUDA repair checks

The RTX 3070 error named spleeter_fast.fp16.onnx, drums/node_conv2d_2 and HEURISTIC_QUERY_FAILED. The failure was in convolution planning at the start of separation. The underlying driver, library or plan incompatibility cannot be determined from a screenshot alone.

A separate Linux test harness injected the plan error at the ONNX boundary. It used CPU inference to exercise the control flow and is excluded from the release. In 2.2 the first injected failure stopped the read stage.

| Scenario | Result in 2.2.1 |
| --- | --- |
| First plan fails | The alternate route completed the short subtitle sample. |
| Both GPU plans fail | The CPU route completed the sample. A notice identified Separation on CPU. |
| 68-second multiple-speaker fixture with both failures | All 13 English cues passed. The first three attempts had identical input pointers, byte lengths and checksums. Subsequent tiles used the successful backend. |
| Explicit CPU separation | The first separator call went directly to CPU. |
| Three consecutive failures | Returned the terminal error with no further retry. |
| Unrelated dimension error | One call only. |
| Production build | 29 Rust tests passed. The clean CPU engine passed the 68-second fixture, the short subtitle test, the Japanese system check and the Korean speech sample. The Windows x64 binaries were cross-compiled. |

Actual CUDA execution, cuDNN planning and Windows playback require a target PC. Use Check-setup.cmd for automatic recovery and Check-CUDA-safe.cmd for CPU separation. Inspect logs/stages.jsonl for cuda_loader, cuda_retry and device rows. The earlier tests below describe the 2.2 baseline.

## 2.2 verification

This is a Windows x64 test build. It extends the uploaded patched 2.1 archive. Executable tests used the same Rust engine built for Linux x64 with CPU inference. The Windows binaries were cross-compiled and checked statically. This was not a Windows desktop, WaveOut or NVIDIA hardware test.

## What happened at 29.196 seconds

The original episode and its dialogue.jsonl were absent. The reported 3.39× error means the fitting routine calculated a rate outside its allowed range. The calculation includes a guard for the final word. It cannot reveal the missing source sentence, exact slot or raw generation length. The supplied patch already retained some failed lines but could stop after repeated failures. Its original self-test could count a retained line as successful English.

To reproduce the failure class I changed one cue of the supplied synthetic clip. The ordinary slot had been 28.800–31.250 seconds. The diagnostic version uses 29.196–29.692 seconds. The following values came from the test, not an episode.

| Field | Measured value |
| --- | --- |
| Source subtitle and initial English | Shall we go for a walk? |
| Slot and permitted extra time | 496 ms and 0 ms |
| First complete take | 82,072 samples, about 1,710 ms |
| Alternate take | 75,486 samples, about 1,573 ms |
| Fit after edge trim | 74,945 samples for 23,808 available, 3.33× including guard |
| Result before editing | Retained original at that slot, 12 English takes, all 13 cues accounted for |
| Review test | Edited wording to “Go?” as a short timing probe. The new take used 20,892 samples, about 435 ms. All 13 cues passed strict mode. |

The test confirmed that a too-long take can be handled without cutting the last word or stopping later lines. A different stress file forced seven consecutive retained cues including failed reference enrollment. The last six cues played through the synthesis pipeline. Separate review tests saved edit, retry and skip actions. The selected skip retained the original when the same source was reopened.

## Other checks

| Check | Result |
| --- | --- |
| Rust unit and integration suite | 26 passed. Includes packet order and sizes, seek and playback decoding, bounded timeline, timing, overlaps, repeated frames, cleanup, model selection, worker exit and restart prevention. |
| 68-second Dialogue-check | Strict CPU runs for ASS, SRT and WebVTT each produced 13 English cues with two distinct named profiles. The test includes a shout, music, a sign, a boundary-crossing cue and starts at 33.000 and 33.100 seconds. No fully saturated English sample was detected. |
| Embedded ASS | Remuxed the same reference track as English in an MKV. All 13 cues passed with the embedded text source. |
| Two speakers in a single subtitle | A 12-second diagnostic had two labeled rows in a shared 1.000–7.800 second slot. The second voice window began at 4.936 seconds. All three test lines passed and the returning speaker retained the first ID. |
| Burned-in English | Two simple lines in 5 seconds were read with their intended timing. A separate 12.13-second clip with speech and three burned-in white captions was scanned and exported. Three complete English takes, no source retentions, and cue-edge errors up to 100 ms. This is a clean lower-screen test. |
| Offline recovery | Removed the MOSS full decoder graph from an isolated model set and left Silero as a complete .part. Offline verification restored the exact files and the English subtitle sample passed. |
| CUDA setup | Checked nine pinned archives, assembled the two Whisper fragments, extracted 25 DLLs and checked dependencies and exported entry points. A CUDA request on the CPU host returned a device error with no automatic CPU retry. CUDA inference and memory usage on Windows remain unverified. |
| Short MKV export | 68-second H.264 video, FLAC stereo and SRT output. All 13 lines dubbed. Demo-English.mkv is included for listening. Decoded PCM in the 49–52 second gap matched the original byte for byte. The overlapping speech at 33–35.5 seconds changed. |
| One-hour test | Built a 3,600-second synthetic video at 1 fps with audio from the short fixture in three short scenes. Six authored lines appear near the beginning, middle and end. Cancelled after a checkpoint and resumed from 54.5 seconds. A second run resumed at 34.5 seconds. Both profiles were restored and all six lines were dubbed. FFprobe reported 3,600 seconds of audio and video. Decoding the audio yielded 691,200,000 bytes of signed 16-bit stereo at 48 kHz, exactly 172,800,000 stereo frames. |

## Translation comparison

Each time below is a single CPU self-test, including model loading, separation and voice generation. The clips are very short. These timings do not predict Windows GPU throughput.

| Whisper model | Japanese clip | Korean clip | Observed translation |
| --- | --- | --- | --- |
| Small Q5_1 | 9.58 s | 8.85 s | “It's a very nice weather today.” The Korean weather sentence was also awkward. |
| Medium Q5_0 | 19.54 s | 10.84 s | “The weather is very nice today.” Korean also gave natural wording in this test. |
| Large V3 Q5_0 | 26.93 s | 13.69 s | “The weather is very good today.” The Korean result matched Medium. |

Medium gave a useful improvement for these two phrases with less delay than Large V3. A reliable English subtitle still gives stronger control over the actual wording. There was no broad bilingual quality evaluation or speaker-similarity listening panel.

## Repeat on Windows

1. Run Setup.cmd, then System check on the selected device and inspect logs/stages.jsonl. Verify actual provider names and memory on your PC. Test the two language samples with English subtitles and with speech translation.
2. Run Check-dialogue.cmd for the strict baseline. Run Check-recovery.cmd to exercise both edited timing fixtures. Only the recovery checks permit retained originals. The self-test checks each outcome and verifies zero subtraction through a retained audio window.
3. Open Dialogue-check.mkv and choose Timing-regression.srt explicitly. Stop after the flagged line, use Review / render, and try shorter English. Restart before the cue or export. Listen at 13.9, 29.196 and 33 seconds.
4. For an hour-long episode, cancel once, resume the same job, then compare its final minute and the first scene after the checkpoint with the original. Check English.srt, voice consistency and the flagged count.

## Still unverified

The actual failing episode, a dense hour of nonstop speech, real Windows GPU throughput and physical audio playback were unavailable. Objective tests cannot prove that every word sounds natural or that a difficult character keeps exactly the same timbre. Hard overlaps, songs, quiet dialogue, fast cuts and OCR on illustrated backgrounds need listening and correction. Windows executables are unsigned. This ZIP does not update any remote repository.
