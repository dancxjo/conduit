"""Pin the replay to a manifest-verified Linux candidate bundle."""
import hashlib
import json
import pathlib
import sys


bundle = pathlib.Path(sys.argv[1]).resolve()
source = sys.argv[2]
record = json.loads((bundle / "hosted-linux-x86_64.json").read_text())
assert record["schema"] == "conduit.release/host-bundle@1"
assert record["source_identity"] == source, "bundle came from a different revision"
files = {entry["path"]: entry for entry in record["files"]}
assert len(files) == len(record["files"]), "duplicate manifest paths"
required = {"conduit-linux-x86_64", "install-linux-x86_64.sh",
            "linux-ambient-photo.host.conduit", "linux-ambient-photo.image.json"}
assert required <= files.keys(), f"installer files missing: {required - files.keys()}"
for name, entry in files.items():
    assert pathlib.Path(name).name == name
    path = bundle / name
    assert path.is_file() and not path.is_symlink()
    assert path.stat().st_size == entry["bytes"], name
    with path.open("rb") as stream:
        actual = "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
    assert actual == entry["sha256"], name

image = json.loads((bundle / "linux-ambient-photo.image.json").read_text())
assert image["manifest"]["source_identity"] == source
needed = {"std/kernel-time-tick@2", "std/resident-ambient-home@1",
          "std/patchbay-accept-interaction@1"}
implementations = set(image["payload"]["implementations"])
assert needed <= implementations, f"alarm IMAGE missing {needed - implementations}"
print(f"verified candidate Linux installer {source}")
