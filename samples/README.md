# Dialogue checks

The [Windows package](https://github.com/EchoSniper/EchoDUB.ai/archive/refs/heads/windows-v2.4.0.zip) includes **Dialogue-check.mkv** ready to use. With a source checkout, extract **Dialogue-check.zip** into this folder first. The archive contains the same 68-second synthetic Japanese and Korean test clip. Its picture is black.

| File | What to check |
| --- | --- |
| [Demo-English.mkv](Demo-English.mkv) and [Demo-English.srt](Demo-English.srt) | Listen to a completed export with captions. Turn live dubbing off. |
| [Checked-reference.srt](Checked-reference.srt) | Compare all 12 spoken lines and the finished audio. |
| [Coverage-check.srt](Coverage-check.srt) | Exercise missing turns, a long caption, a music row and unclear speech. |
| [Accuracy-check.srt](Accuracy-check.srt) | Check that difficult cues are flagged without stopping the job. |
| [Dialogue-check.ass](Dialogue-check.ass) | Test routing for two overlapping voices. This deliberately adds a scripted interjection. |

See [Testing.md](../Testing.md) for the settings and measured results. The reference reports here describe synthetic test material.
