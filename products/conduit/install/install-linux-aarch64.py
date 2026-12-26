#!/usr/bin/env python3
"""Preflight a verified, already acquired ARM64 release; never start a Host."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

PRODUCT = "conduit-linux-aarch64"
RECEIPT = "linux-aarch64-build.json"
LOADER = "/lib/ld-linux-aarch64.so.1"
MAX_FILE = 72 * 1024 * 1024
MAX_METADATA = 256 * 1024
BOARDS = {
    0xA020D3: (b"raspberrypi,3-model-b-plus", b"brcm,bcm2837", "raspberry-pi-3-model-b-plus-rev-1.3"),
    0xD04171: (b"raspberrypi,5-model-b", b"brcm,bcm2712", "raspberry-pi-5-model-b-rev-1.1-8gb"),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_bounded(path, limit):
    with path.open("rb") as file:
        result = file.read(limit + 1)
    require(0 < len(result) <= limit, f"invalid bounded file: {path}")
    return result


def board(os_name, architecture, compatible, revision):
    require((os_name, architecture) == ("Linux", "aarch64"), "installer requires native Linux ARM64")
    require(len(revision) == 4 and compatible.endswith(b"\0"), "invalid kernel board facts")
    names = compatible[:-1].split(b"\0")
    selected = BOARDS.get(int.from_bytes(revision, "big") & 0xFFFFFF)
    require(selected is not None and all(names) and selected[0] in names and selected[1] in names,
            "no exact reviewed Raspberry Pi board profile")
    return selected[2]


def observed_board():
    uname = os.uname()
    device_tree = Path("/sys/firmware/devicetree/base")
    require((uname.sysname, uname.machine) == ("Linux", "aarch64"), "installer requires native Linux ARM64")
    return board(uname.sysname, uname.machine, read_bounded(device_tree / "compatible", 1024),
                 read_bounded(device_tree / "system/linux,revision", 4))


def unique_pairs(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate JSON field: {key}")
        result[key] = value
    return result


def metadata(path):
    require(not path.is_symlink() and stat.S_ISREG(path.stat().st_mode), f"nonregular bundle metadata: {path}")
    return json.loads(read_bounded(path, MAX_METADATA), object_pairs_hook=unique_pairs)


def sha256(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def exact_files(bundle, manifest):
    files = manifest["files"]
    require(isinstance(files, list) and 0 < len(files) <= 32, "invalid manifest file count")
    digest = hashlib.sha256(b"conduit.release/host-bundle-content@1\0")
    observed = {}
    for entry in files:
        name, size, expected = entry["path"], entry["bytes"], entry["sha256"]
        require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9._-]+", name)
                and name not in (".", "..") and name not in observed, "invalid bundle file name")
        require(type(size) is int and 0 < size <= MAX_FILE and isinstance(expected, str)
                and re.fullmatch(r"sha256:[0-9a-f]{64}", expected), "invalid bundle file metadata")
        path = bundle / name
        require(not path.is_symlink() and stat.S_ISREG(path.stat().st_mode), "nonregular bundle file")
        actual = hashlib.sha256()
        count = 0
        with path.open("rb") as file:
            while chunk := file.read(64 * 1024):
                count += len(chunk)
                require(count <= size, f"file extent changed: {name}")
                actual.update(chunk)
        require(count == size and "sha256:" + actual.hexdigest() == expected, f"file mismatch: {name}")
        digest.update(name.encode() + b"\0" + expected.encode() + b"\n")
        observed[name] = (size, expected)
    require("sha256:" + digest.hexdigest() == manifest["bundle_sha256"], "bundle digest mismatch")
    return observed


def verify(bundle, machine):
    target = "std/aarch64/" + machine
    manifest_path = bundle / f"linux-aarch64-{machine}.json"
    manifest = metadata(manifest_path)
    require(manifest["schema"] == "conduit.release/host-bundle@1" and manifest["target_id"] == target
            and manifest["make_package_id"] == "conduit-host-raspberry-pi@1"
            and manifest["output"] == "native-bundle"
            and manifest["builder_adapter"] == "conduit-host-raspberry-pi/build-raspios-native@1"
            and manifest["deployment_adapter"] == "conduit-host-raspberry-pi/install-raspios-package@1",
            "wrong reviewed board release manifest")
    require(isinstance(manifest["source_identity"], str) and re.fullmatch(r"[0-9a-f]{40}", manifest["source_identity"]), "wrong source identity")
    files = exact_files(bundle, manifest)
    require({PRODUCT, RECEIPT, "install-linux-aarch64.sh", "install-linux-aarch64.py"} <= files.keys(),
            "incomplete ARM64 installer bundle")
    receipt = metadata(bundle / RECEIPT)
    require(receipt["schema"] == "conduit.release/hosted-linux-aarch64-abi@1"
            and receipt["source_identity"] == manifest["source_identity"]
            and re.fullmatch(r"[0-9a-f]{40}", receipt["source_tree"])
            and receipt["target"] == "aarch64-unknown-linux-gnu"
            and type(receipt["native_display"]) is bool, "wrong ARM64 ABI source identity")
    artifact, abi = receipt["artifact"], receipt["abi"]
    require(artifact["path"] == PRODUCT and (artifact["bytes"], artifact["sha256"]) == files[PRODUCT]
            and abi["elf_class"] == 64 and abi["elf_machine"] == 183 and abi["interpreter"] == LOADER
            and abi["declared_maximum_imported_glibc"] == "2.39", "wrong ARM64 ABI artifact identity")
    version = abi["highest_imported_glibc"]
    require(isinstance(version, str) and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version)
            and (2, 17, 0) <= tuple(map(int, version.split("."))) <= (2, 39, 0), "unsupported imported GLIBC")
    profiles = [profile for profile in receipt["profiles"] if profile["target_id"] == target]
    require(len(profiles) == 1, "missing or ambiguous reviewed board profile")
    profile = profiles[0]
    for kind, expected_name in (("profile", f"{machine}-aarch64-linux.host.conduit"),
                                ("image", f"{machine}-aarch64-linux.image.json")):
        require(profile[f"{kind}_artifact"] == expected_name and expected_name in files
                and profile[f"{kind}_sha256"] == files[expected_name][1], "wrong checked board artifact identity")
    with (bundle / PRODUCT).open("rb") as file:
        header = file.read(64)
    require(len(header) == 64 and header[:7] == b"\x7fELF\x02\x01\x01"
            and int.from_bytes(header[16:18], "little") in (2, 3)
            and int.from_bytes(header[18:20], "little") == 183, "wrong product ELF architecture")
    needed = [dep["soname"] for dep in abi["direct_dependencies"]]
    require(len(needed) == len(set(needed)) and "libc.so.6" in needed
            and (not receipt["native_display"] or "libSDL2-2.0.so.0" in needed), "invalid direct dependency receipt")
    return manifest_path


def preflight_loader(product):
    # The verified loader performs actual target dependency/version resolution.
    # No application main, service, Body, or user program is invoked by --list.
    env = {"PATH": "/usr/bin:/bin", "LC_ALL": "C"}
    for option in ("--verify", "--list"):
        result = subprocess.run([LOADER, option, str(product)], env=env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30, check=False)
        require(result.returncode == 0 and b"not found" not in result.stdout and not result.stderr,
                "installed ARM64 loader/dependency/version preflight refused; review system runtime packages")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--state-dir", type=Path, default=Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "conduit")
    options = parser.parse_args()
    bundle = Path(__file__).resolve().parent
    manifest = verify(bundle, observed_board())
    product = bundle / PRODUCT
    preflight_loader(product)
    product.chmod(product.stat().st_mode | stat.S_IXUSR)
    # No arbitrary arguments or activation. Existing product owns identity,
    # immutable release custody, locking, and the stopped installation update.
    env = {key: value for key, value in os.environ.items() if not key.startswith("LD_") and key != "GLIBC_TUNABLES"}
    os.execve(str(product), [str(product), "host", "service", "install", str(manifest),
                             "--state-dir", str(options.state_dir), "--no-start"], env)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"ARM64 installer refused: {error}", file=sys.stderr)
        sys.exit(1)
