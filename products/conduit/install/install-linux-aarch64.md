# Hosted Linux ARM64 release installation (stopped)

Use an authenticated exact release from the regular hosted-linux producer, not a loose binary, an unverified archive, or a different board's manifest. The reviewed installer supports Raspberry Pi 3 Model B+ rev 1.3 and Raspberry Pi 5 Model B rev 1.1 8GB running native 64-bit Linux. The installed runtime must provide the actual loader and required libraries/version symbols. Python 3 is needed for preflight; no packages are installed automatically.

After independently verifying published release provenance, unpack the complete bundle into a private directory. To select the release without starting any service, as the ordinary unprivileged account that owns the Host:

```sh
sh ./install-linux-aarch64.sh --state-dir "$HOME/.local/state/conduit"
```

The script observes actual kernel board identity, verifies the selected sealed manifest and every exact file, compares the ABI and checked profile/image identity, and runs the native loader's `--verify` and `--list` preflight. The product repeats board/ABI and loader checks, acquires ordinary Host and Body ownership locks, stages an immutable release, and updates the stopped installation selector and private systemd unit. It does **not** stop or restart an active Host, run the unit, link/enable a service, Wake a Body, admit a member, select display equipment, or contact another Host. A concurrent owner causes refusal. If the previously installed release predates retained verified ARM64 manifest custody, this upgrade refuses; preserve that installation and arrange an explicitly reviewed migration rather than deleting its state.

For subsequent reviewed releases, the predecessor's original manifest, exact product, scripts, profile, image and ABI receipt are retained in the immutable `releases/<bundle-digest>` directory. To deliberately roll back a stopped Host, run its **retained predecessor** installer with the same absolute state path. Do not edit `installation.json`, delete ownership locks, or fabricate a manifest. Any interrupted selector/unit replacement fences ordinary startup; rerunning the exact verified predecessor is the explicit recovery route (the first interrupted installation instead accepts only its original reviewed bundle). If recovery refuses, leave the fence and retained files intact.

Service activation and display configuration are separate owner decisions. The reviewed board manifests initially establish identity and basic profile construction, not physical scanout, equipment or Body membership acceptance. A successful build or loader preflight is not proof that a particular device is ready to start or that any existing Body should be Woken.
