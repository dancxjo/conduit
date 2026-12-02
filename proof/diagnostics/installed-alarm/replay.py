"""Timed install replay following checked Birth on the isolated Linux speaker guest."""
import json
import pathlib
import subprocess
import sys
import time

import pexpect

product, state, coverage, engine, data, card, device, output, scenario = sys.argv[1:]
output = pathlib.Path(output)
output.mkdir(parents=True, exist_ok=True)


def face():
    return json.loads(subprocess.check_output(
        [product, "body", "face", "--state-dir", state, "--json"], timeout=10, stderr=subprocess.PIPE
    ))["face"]


def image(current):
    return next(subject for subject in current["subjects"]
                if subject["identity"].endswith("/wallpaper/image"))


def until_image():
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        try:
            current = face()
        except subprocess.CalledProcessError as error:
            if b"control-outcome-unknown" not in error.stderr:
                raise RuntimeError(error.stderr.decode().strip()) from error
            time.sleep(0.2)
            continue
        try:
            return current, image(current)
        except StopIteration:
            time.sleep(0.2)
    raise RuntimeError("no admitted Ambient image after Body start")


options = ["body", "screen-free", "--state-dir", state, "--speak",
           "--speaker-card", card, "--speaker-device", device,
           "--speech-executable", "/usr/bin/espeak-ng", "--speech-data", data,
           "--speech-engine", engine, "--speech-language-coverage", coverage]
def wake():
    started = time.monotonic()
    start = subprocess.check_output(
        [product, "body", "start", "--state-dir", state, "--maximum-millis", "240000"],
        timeout=10)
    (output / "start.json").write_bytes(start)
    return started


if scenario == "idle":
    with (output / "idle-reader.txt").open("w") as transcript, pexpect.spawn(
        product, options, encoding="utf-8", timeout=90
    ) as terminal:
        terminal.logfile_read = transcript
        terminal.expect_exact("body> ")
        wake()
        terminal.expect(r'(?m)^\{[^\r\n]*Timer elapsed[^\r\n]*\}')
        result = json.loads(terminal.match.group(0))
        assert result["schema"] == "conduit.body/spoken-face-playback@1", result
        assert result["outcome"] == "Completed", result
        assert result["speaker_frames_committed"] > 0, result
        assert not any('"outcome":"Cancelled"' in line for line in terminal.before.splitlines())
        terminal.sendline("quit")
        terminal.expect(pexpect.EOF)
    (output / "idle-alarm.json").write_text(json.dumps(result, indent=2))
    sys.exit(0)

assert scenario == "focused"
# Keep the interruption away from the known minute-driven Face revision.
# The later passive check deliberately crosses that boundary.
second = time.time() % 60
if not 2 <= second <= 7:
    time.sleep((62 - second) % 60)
started = wake()
_, focus = until_image()
with (output / "reader-session.txt").open("w") as transcript, pexpect.spawn(
    product, options, encoding="utf-8", timeout=90
) as terminal:
    terminal.logfile_read = transcript
    terminal.expect_exact("body> ")
    terminal.sendline("focus subject " + focus["identity"])
    terminal.expect_exact("body> ")
    assert focus["name"].lower() in terminal.before.lower(), terminal.before
    now = time.monotonic()
    # Wake acknowledgement precedes the selected kernel starting its Tick.
    # If reader setup took longer than the planned offset, begin immediately.
    time.sleep(max(0, started + 28 - now))
    # Read the focused Subject itself. Read All advances the ordinary cursor
    # as it emits clauses and would change the Subject before the alarm.
    terminal.sendline("repeat")
    terminal.expect_exact("repeat")
    terminal.expect_exact("body> ")
    (output / "interrupted.txt").write_text(terminal.before)
    baseline = face()
    deadline = time.monotonic() + 75
    while time.monotonic() < deadline:
        current = face()
        if current["revision"] != baseline["revision"]:
            break
        time.sleep(1)
    else:
        raise RuntimeError("no passive Ambient Face revision")
    assert image(current)["identity"] == focus["identity"]
    terminal.sendline("refresh")
    terminal.expect_exact("refresh")
    terminal.expect_exact("body> ")
    (output / "passive.txt").write_text(terminal.before)
    terminal.sendline("repeat")
    terminal.expect_exact("repeat")
    terminal.expect_exact("body> ")
    (output / "repeated.txt").write_text(terminal.before)
    terminal.sendline("quit")
    terminal.expect(pexpect.EOF)
(output / "focus-label.txt").write_text(image(current)["name"])
