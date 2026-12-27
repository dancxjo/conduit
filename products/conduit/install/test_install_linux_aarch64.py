"""Disposable fixture checks only; no target executable or service is run."""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("installer", Path(__file__).with_name("install-linux-aarch64.py"))
installer = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(installer)
MACHINE = "raspberry-pi-3-model-b-plus-rev-1.3"
TARGET = "std/aarch64/" + MACHINE


class InstallerChecks(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.product = bytearray(64)
        self.product[:7] = b"\x7fELF\x02\x01\x01"
        self.product[16:18] = (3).to_bytes(2, "little")
        self.product[18:20] = (183).to_bytes(2, "little")
        self.source = f"{MACHINE}-aarch64-linux.host.conduit"
        self.image = f"{MACHINE}-aarch64-linux.image.json"
        self.payloads = {installer.PRODUCT: bytes(self.product), self.source: b"fixture source", self.image: b"fixture image",
                         "install-linux-aarch64.sh": b"fixture shell", "install-linux-aarch64.py": b"fixture preflight"}
        self.receipt = {"schema": "conduit.release/hosted-linux-aarch64-abi@1", "source_identity": "a" * 40,
                        "source_tree": "b" * 40, "target": "aarch64-unknown-linux-gnu", "native_display": True,
                        "artifact": {"path": installer.PRODUCT, "bytes": len(self.product), "sha256": installer.sha256(self.product)},
                        "abi": {"elf_class": 64, "elf_machine": 183, "interpreter": installer.LOADER,
                                "declared_maximum_imported_glibc": "2.39", "highest_imported_glibc": "2.34.0",
                                "direct_dependencies": [{"soname": "libc.so.6"}, {"soname": "libSDL2-2.0.so.0"}]},
                        "profiles": [{"target_id": TARGET, "profile_artifact": self.source, "profile_sha256": installer.sha256(self.payloads[self.source]),
                                      "image_artifact": self.image, "image_sha256": installer.sha256(self.payloads[self.image])}]}
        self.manifest_path = self.root / f"linux-aarch64-{MACHINE}.json"
        self.seal()

    def seal(self):
        self.payloads[installer.RECEIPT] = json.dumps(self.receipt).encode()
        manifest = {"schema": "conduit.release/host-bundle@1", "target_id": TARGET,
                    "make_package_id": "conduit-host-raspberry-pi@1", "output": "native-bundle",
                    "builder_adapter": "conduit-host-raspberry-pi/build-raspios-native@1",
                    "deployment_adapter": "conduit-host-raspberry-pi/install-raspios-package@1", "source_identity": "a" * 40,
                    "files": []}
        digest = hashlib.sha256(b"conduit.release/host-bundle-content@1\0")
        for name, data in self.payloads.items():
            (self.root / name).write_bytes(data)
            sha = installer.sha256(data)
            manifest["files"].append({"path": name, "bytes": len(data), "sha256": sha})
            digest.update(name.encode() + b"\0" + sha.encode() + b"\n")
        manifest["bundle_sha256"] = "sha256:" + digest.hexdigest()
        self.manifest_path.write_text(json.dumps(manifest))

    def test_exact_fixture_and_refusals(self):
        self.assertEqual(installer.verify(self.root, MACHINE), self.manifest_path)
        original = copy.deepcopy(self.receipt)
        for modify in [lambda r: r.update(source_identity="c" * 40),
                       lambda r: r["abi"].update(highest_imported_glibc="2.43.0"),
                       lambda r: r["abi"].update(direct_dependencies=[{"soname": "libc.so.6"}]),
                       lambda r: r["profiles"][0].update(profile_sha256="sha256:" + "0" * 64),
                       lambda r: r["artifact"].update(sha256="sha256:" + "0" * 64)]:
            self.receipt = copy.deepcopy(original)
            modify(self.receipt)
            self.seal()
            with self.assertRaises(ValueError):
                installer.verify(self.root, MACHINE)
        self.receipt = original
        self.product[18:20] = (62).to_bytes(2, "little")
        self.payloads[installer.PRODUCT] = bytes(self.product)
        self.receipt["artifact"]["sha256"] = installer.sha256(self.product)
        self.seal()
        with self.assertRaisesRegex(ValueError, "ELF architecture"):
            installer.verify(self.root, MACHINE)

    def test_tamper_duplicate_and_symlink(self):
        (self.root / self.source).write_bytes(b"tamper")
        with self.assertRaises(ValueError):
            installer.verify(self.root, MACHINE)
        self.seal()
        (self.root / self.source).unlink()
        (self.root / self.source).symlink_to(self.root / self.image)
        with self.assertRaises(ValueError):
            installer.verify(self.root, MACHINE)
        with self.assertRaises(ValueError):
            json.loads('{"schema":"first","schema":"second"}', object_pairs_hook=installer.unique_pairs)

    def test_reviewed_kernel_facts_and_no_arch_substitution(self):
        good = b"raspberrypi,3-model-b-plus\0brcm,bcm2837\0"
        self.assertEqual(installer.board("Linux", "aarch64", good, (0xA020D3).to_bytes(4, "big")), MACHINE)
        for arch, compatible, rev in [("x86_64", good, 0xA020D3), ("aarch64", good, 0xD04171), ("aarch64", b"brcm,bcm2837\0", 0xA020D3)]:
            with self.assertRaises(ValueError):
                installer.board("Linux", arch, compatible, rev.to_bytes(4, "big"))
        self.assertEqual(installer.board("Linux", "aarch64", b"raspberrypi,5-model-b\0brcm,bcm2712\0", (0xD04171).to_bytes(4, "big")), "raspberry-pi-5-model-b-rev-1.1-8gb")

    def test_loader_failure_is_not_installed(self):
        good = subprocess.CompletedProcess([], 0, b"", b"")
        missing = subprocess.CompletedProcess([], 1, b"libSDL2-2.0.so.0 => not found", b"")
        with patch.object(installer.subprocess, "run", side_effect=[good, missing]) as run:
            with self.assertRaises(ValueError):
                installer.preflight_loader(self.root / installer.PRODUCT)
            self.assertEqual([call.args[0][1] for call in run.call_args_list], ["--verify", "--list"])
            self.assertEqual(run.call_args_list[0].kwargs["env"], {"PATH": "/usr/bin:/bin", "LC_ALL": "C"})


if __name__ == "__main__":
    unittest.main()
