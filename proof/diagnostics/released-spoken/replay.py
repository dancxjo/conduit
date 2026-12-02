import json
import pathlib
import subprocess
import sys
import time

import pexpect

product, state, coverage, engine, data, card, device, out = sys.argv[1:]
state = pathlib.Path(state)
out = pathlib.Path(out)


def face():
    command = [product, "body", "face", "--state-dir", str(state), "--json"]
    return json.loads(subprocess.check_output(command, timeout=10))["face"]


def subject(current, suffix):
    return next(item for item in current["subjects"] if item["identity"].endswith(suffix))


def minute(current):
    clock = subject(current, "/clock")
    value = next(item["text"] for item in current["text"] if item["subject"] == clock["identity"])
    parts = value.split(" · ")
    return parts[0], parts[1][:5]


def photo(current):
    return subject(current, "/wallpaper/image")["name"]


def wavs():
    return {str(path.relative_to(state)): path.stat().st_size
            for path in (state / "screen-free-spoken-artifacts").rglob("*.wav")}


def observe(term, suffix, value, marker, timeout):
    initial = face()
    identity = subject(initial, suffix)["identity"]
    for _ in range(4):
        response = term.exchange("focus subject " + identity)
        if marker.lower() in response.lower() and "Refused the pending command" not in response:
            break
    else:
        raise RuntimeError("Could not focus " + identity)

    baseline = face()
    before = wavs()
    assert before and all(size > 44 for size in before.values())
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        time.sleep(2)
        current = face()
        if value(current) != value(baseline):
            break
    else:
        raise RuntimeError("No live update for " + identity)

    assert subject(current, suffix)["identity"] == identity
    refresh = term.exchange("refresh")
    assert "Face revision" in refresh
    assert wavs() == before, "Passive refresh produced a WAV"
    repeated = term.exchange("repeat")
    assert marker.lower() in repeated.lower(), repeated
    assert len(wavs()) > len(before), "Explicit Repeat did not produce WAV output"
    return {"subject": identity, "before": value(baseline), "after": value(current),
            "before_revision": baseline["revision"], "after_revision": current["revision"],
            "before_wavs": len(before), "after_repeat_wavs": len(wavs())}


def completed_reading(term, command):
    before = face()
    response = term.exchange(command)
    if "Refused the pending command because it named an older Face." in response:
        # The owner has presented the replacement Face and refused the old input.
        # An explicit read may now name that current Face.
        before = face()
        response = term.exchange(command)
    after = face()
    receipts = []
    outcomes = []
    for line in response.splitlines():
        if not line.startswith("{"):
            continue
        receipt = json.loads(line)
        if receipt.get("schema") == "conduit.body/spoken-face-playback@1":
            receipts.append(receipt)
        elif receipt.get("schema") == "conduit.body/spoken-face-turn@1":
            outcomes.append(receipt["outcome"])
    assert outcomes == ["Completed"], (command, outcomes, response)
    assert receipts and all(receipt["outcome"] == "Completed" for receipt in receipts)
    revisions = {receipt["face_revision"] for receipt in receipts}
    assert len(revisions) == 1, revisions
    current = next(item for item in (before, after) if item["revision"] in revisions)
    speech = " ".join("".join(segment["text"] for segment in receipt["spoken_segments"])
                      for receipt in receipts)
    return current, " ".join(speech.split()), [receipt["source_show_id"] for receipt in receipts]


def verify_current_details(term):
    current, normalized, summary_shows = completed_reading(term, "summary")
    clock = subject(current, "/clock")
    image = subject(current, "/wallpaper/image")
    clock_text = next(item["text"] for item in current["text"] if item["subject"] == clock["identity"])
    attribution = next(item["text"] for item in current["text"]
                       if item["subject"] == image["identity"] and item["text"].startswith("Photograph:"))
    for expected in (clock_text, attribution):
        assert " ".join(expected.split()) in normalized, (expected, normalized)
    focused_face, focused, focus_shows = completed_reading(term, "focus subject " + image["identity"])
    current_image = subject(focused_face, "/wallpaper/image")
    assert current_image["identity"] == image["identity"]
    assert " ".join(current_image["name"].split()) in focused, focused
    (out / "spoken-details.json").write_text(json.dumps({
        "summary_revision": current["revision"], "focus_revision": focused_face["revision"],
        "clock": clock_text, "wallpaper": current_image["name"],
        "attribution": attribution, "summary_shows": summary_shows, "focus_shows": focus_shows,
    }, indent=2))


class Terminal(pexpect.spawn):
    def exchange(self, line):
        self.sendline(line)
        self.expect_exact("body> ")
        return self.before


options = ["body", "screen-free", "--state-dir", str(state), "--speak",
           "--speaker-card", card, "--speaker-device", device,
           "--speech-executable", "/usr/bin/espeak-ng", "--speech-data", data,
           "--speech-engine", engine, "--speech-language-coverage", coverage]
with (out / "transcript.txt").open("w") as log:
    with Terminal(product, options, encoding="utf-8", timeout=90) as terminal:
        terminal.logfile_read = log
        terminal.expect_exact("body> ")
        clock = observe(terminal, "/clock", minute, "Date and time", 75)
        (out / "clock.json").write_text(json.dumps(clock, indent=2))
        wallpaper = observe(terminal, "/wallpaper", photo, "Wallpaper", 330)
        (out / "wallpaper.json").write_text(json.dumps(wallpaper, indent=2))
        verify_current_details(terminal)
        terminal.sendline("quit")
        terminal.expect(pexpect.EOF)
