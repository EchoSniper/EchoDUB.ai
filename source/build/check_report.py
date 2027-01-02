"""Validate a checked export of the 68 s test scene. Uses Python 3, standard library only."""
import argparse
import csv
from pathlib import Path
import re


def check(ok, message):
    if not ok:
        raise SystemExit("Check failed: " + message)


def ms(t):
    h, m, s, f = map(int, re.split("[:,]", t))
    return ((h * 60 + m) * 60 + s) * 1000 + f


def read_srt(path):
    data = path.read_text(encoding="utf-8-sig").strip()
    for block in re.split(r"\n\s*\n", data):
        _, time, body = block.split("\n", 2)
        a, b = time.split(" --> ")
        yield a, b, body


def validate(directory, stress, coverage=False):
    with (directory / "Review.tsv").open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE))
    script = list(read_srt(directory / "Source-timing.srt"))
    primary = list(read_srt(directory / "English.srt"))
    timed = list(read_srt(directory / "Voice-timed.srt"))
    check(primary == timed, "embedded timing sidecar")
    with (directory / "Mix-check.tsv").open(encoding="utf-8-sig", newline="") as f:
        readings = list(csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE))
    count = 13 if stress else 12
    check(len(readings) == count, "mix reading count")
    check(len(rows) == len(script) == len(timed) == count, "cue count")
    if coverage:
        check([i+1 for i, row in enumerate(rows) if row["Unsubtitled speech"]=="true"] == [2,7,12], "coverage trials")
        check(rows[3]["Subtitle"] == "The weather is great today.", "lost dialogue next to music")
        check(rows[7]["Subtitle"] == "The weather is [unclear] today.", "lost unclear marker")
        check("00:00:33,080" in (directory / "Unclear.txt").read_text(), "missing marker timestamp")
    elif not stress:
        ref = Path(__file__).resolve().parents[2] / "samples" / "Checked-reference.srt"
        check(script == list(read_srt(ref)), "script differs from reference")
    else:
        check(rows[1]["Voice script"] == "It is a very nice day.", "changed short line")
        check(rows[3]["Subtitle"] == "It is a [unclear] nice day.", "lost marker")
        check(rows[6]["Unsubtitled speech"] == "true" and rows[6]["Status"] == "recovered"
              and 28500 <= ms(rows[6]["Start"]) <= 29100, "missing speech recovery")
        check(rows[-1]["Status"] == "unclear_only", "final marker")
    starts, ends = [], []
    for index, (row, sub, actual) in enumerate(zip(rows, script, timed), 1):
        where = " at cue " + str(index)
        a, b, text = sub
        mix = readings[index-1]
        check((mix["Start"], mix["End"]) == actual[:2], "mix clock" + where)
        check((row["Start"], row["End"], row["Subtitle"]) == sub, "report mismatch" + where)
        spoken = " ".join(text.replace("[unclear]", " ").split())
        check(spoken == row["Voice script"], "changed script" + where)
        if spoken:
            check(row["Word match"] == "yes", "word check" + where)
            on, off = row["Voice starts"], row["Voice ends"]
            check(actual == (on, off, text), "voice-timed caption" + where)
            check(ms(a) <= ms(on) < ms(off) <= ms(b), "outside slot" + where)
            starts.append(ms(on)-ms(a))
            ends.append(ms(b)-ms(off))
        else:
            check(not row["Voice starts"] and not row["Voice ends"] and actual == sub,
                  "unexpected voice on marker" + where)
    if not stress and not coverage:
        check(max(starts) <= 100 and max(ends) <= 150, "timing tolerance")
        check(all(r["Result"]=="match" for r in readings), "finished mix needs a listening review")
    print(f"PASS {len(rows)} cues, {len(starts)} checked voices, max start delay "
          f"{max(starts)} ms, max early finish {max(ends)} ms")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("job", type=Path)
    parser.add_argument("--stress", action="store_true")
    parser.add_argument("--coverage", action="store_true")
    args = parser.parse_args()
    validate(args.job, args.stress, args.coverage)
