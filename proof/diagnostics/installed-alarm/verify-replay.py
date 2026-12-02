"""Verify receipts from the installed speaker replay, in transcript order."""
import json
import pathlib
import sys


def receipts(path):
    for line in pathlib.Path(path).read_text().splitlines():
        if line.startswith("{"):
            value = json.loads(line)
            if value.get("schema", "").startswith("conduit.body/spoken-face-"):
                yield value


def text(receipt):
    return " ".join(segment["text"] for segment in receipt.get("spoken_segments", []))


def verify(interrupted, passive, repeated, focus_label):
    records = list(receipts(interrupted))
    alarm = [
        (index, record)
        for index, record in enumerate(records)
        if record["schema"] == "conduit.body/spoken-face-playback@1"
        and "timer elapsed" in text(record).lower()
    ]
    [(index, playback)] = alarm
    assert playback["outcome"] == "Completed", playback
    assert playback["speaker_frames_committed"] > 0, playback
    assert playback["play_id"] and playback["source_show_id"], playback
    cancelled = [
        record for record in records[:index]
        if record["schema"] == "conduit.body/spoken-face-turn@1"
        and record["outcome"] == "Cancelled"
    ]
    assert cancelled, "the reading never acknowledged cancellation before the alarm"
    assert cancelled[-1]["source_show_id"] != playback["source_show_id"]
    assert not list(receipts(passive)), "passive update produced a speech receipt"
    resumed = [
        record for record in receipts(repeated)
        if record.get("outcome") == "Completed"
        and focus_label.lower() in text(record).lower()
        and record.get("speaker_frames_committed", 0) > 0
    ]
    assert resumed, "Repeat did not speak the retained Subject"
    assert all(record["play_id"] != playback["play_id"] for record in resumed)
    return {"cancelled_show": cancelled[-1]["source_show_id"], "alarm": playback,
            "repeated_show": resumed[-1]["source_show_id"], "focus_label": focus_label}


if __name__ == "__main__":
    print(json.dumps(verify(*sys.argv[1:]), indent=2))
