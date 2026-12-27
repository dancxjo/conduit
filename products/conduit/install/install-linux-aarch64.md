# Hosted Linux ARM64 release installation (stopped)

Use an authenticated exact release from the regular hosted-linux producer, not a loose binary, an unverified archive, or a different board's manifest. The reviewed installer supports Raspberry Pi 3 Model B+ rev 1.3 and Raspberry Pi 5 Model B rev 1.1 8GB running native 64-bit Linux. The installed runtime must provide the actual loader and required libraries/version symbols. Python 3 is needed for preflight; no packages are installed automatically.

After independently verifying published release provenance, unpack the complete bundle into a private directory. To select the release without starting any service, as the ordinary unprivileged account that owns the Host:

```sh
sh ./install-linux-aarch64.sh --state-dir "$HOME/.local/state/conduit"
```

The script observes actual kernel board identity, verifies the selected sealed manifest and every exact file, compares the ABI and checked profile/image identity, and runs the native loader's `--verify` and `--list` preflight. The product repeats board/ABI and loader checks, acquires ordinary Host and Body ownership locks, stages an immutable release, and updates the stopped installation selector and private systemd unit. It does **not** stop or restart an active Host, run the unit, link/enable a service, Wake a Body, admit a member, select display equipment, or contact another Host. A concurrent owner causes refusal. If the previously installed release predates retained verified ARM64 manifest custody, this upgrade refuses; preserve that installation and arrange an explicitly reviewed migration rather than deleting its state.

For subsequent reviewed releases, the predecessor's original manifest, exact product, scripts, profile, image and ABI receipt are retained in the immutable `releases/<bundle-digest>` directory. To deliberately roll back a stopped Host, run its **retained predecessor** installer with the same absolute state path. Do not edit `installation.json`, delete ownership locks, or fabricate a manifest. Any interrupted selector/unit replacement fences ordinary startup; rerunning the exact verified predecessor is the explicit recovery route (the first interrupted installation instead accepts only its original reviewed bundle). If recovery refuses, leave the fence and retained files intact.

Service activation and display configuration are separate owner decisions. Before any explicit activation, ensure the previous service is stopped with no pending restart, and reload the service manager configuration (`systemctl --user daemon-reload` for a separately installed user unit). The installer does not perform these actions. A previously registered legacy executable predating this check cannot enforce the new selected-executable fence; legacy migration is a separate operator-reviewed prerequisite. The reviewed board manifests initially establish identity and basic profile construction, not physical scanout, equipment or Body membership acceptance. A successful build or loader preflight is not proof that a particular device is ready to start or that any existing Body should be Woken.

## Stopped migration of a legacy joined member

Use this only with a reviewed release that includes `host service migrate-arm64-member`. The first ARM64 installer did not include this command. The ordinary installer still requires a reviewed predecessor. This separate, one-way local operation changes the selected release in the **original member's state directory**. It cannot adopt a different installation's Host ID, turn an owner into a member, or authorize Return.

Before proceeding, independently verify the new release and the original single-executable ARM64 board manifest from trusted build custody. Obtain the original owner's confirmation of the admitted Body, Part, Host, exact credential and member continuity key fingerprint. A current attached Part can be checked against the owner's retained admission record. A public credential or member-supplied key alone cannot prove this. Keep all private keys and credentials in place. If the manifest, admitted key, reviewed scope or exact stopped predecessor is unavailable, stop. Never reconstruct missing evidence from the directory being migrated.

On a release that includes the review command, collect the member's public installed status with `conduit body status --state-dir "$ORIGINAL_STATE" --json`. Supply only that status document to the original Body owner. On its trusted Linux account, with the original service idle, run

```sh
conduit host service review-member --state-dir "$OWNER_STATE" --member-status "$STATUS_FILE"
```

Compare the reported Body, Part, Host, credential digest and member key fingerprint with the exact scope under review. The local control token authenticates the caller. The owner resolves the latest retained admission for a still-attached Part. A status with a current Boot must also match the admitted Boot and offer generation. An offline status selects only historical evidence and cannot confirm a running process. A withdrawn Part, missing key or superseded credential cannot be reviewed. Stop if custody changes or the owner cannot confirm the binding. This read-only projection is neither a signed transferable authorization nor proof that the member is live. It opens no route and grants no membership.

The service owner must stop and fence the old process, stale units, direct display and all restart paths, keep them fenced through review, and retain independent backups. The old executable predates the new startup guard. Local locks do not stop an external service manager from launching it. Use the original unprivileged installation account and the absolute physical state path. A runtime marker, missing key, conflicting owner, altered selection or unsupported equipment causes refusal.

Have the operator independently approve the exact SHA-256 of a private JSON review file, at most 16 KiB. The command checks equality to that pin. It cannot establish provenance of the pin or tell whether a reviewer followed this procedure. The review contains these fields and no others.

| Fields | Reviewed value |
| --- | --- |
| `schema` | `conduit.install/arm64-member-migration@1` |
| `target_id` | Exact target of both manifests and the physical board |
| `legacy_manifest_sha256`, `manifest_sha256` | Exact old and new board manifest files, respectively |
| `selector_sha256`, `unit_sha256` | Exact stopped installation.json and state-local conduit-host.service bytes |
| `host_id`, `body_id`, `part_id`, `credential_sha256` | Independently confirmed member and exact retained credential file identity |
| `member_key_sha256` | Owner-confirmed SHA-256 over the original 32-byte verifying key |

Use `sha256:` plus 64 lowercase hexadecimal digits for every digest. From the authenticated destination bundle on its native board, with the reviewed paths and pin already selected, run

```sh
./conduit-linux-aarch64 host service migrate-arm64-member "$NEW_MANIFEST" \
  --state-dir "$ORIGINAL_STATE" --legacy-manifest "$OLD_MANIFEST" \
  --review "$REVIEW_FILE" --review-sha256 "$APPROVED_DIGEST" \
  --authorize-stopped-migration
```

If interrupted, keep everything stopped. With the migration fence present, repeat that exact command with `--recover-interrupted`. Before the selector commit, recovery restores the exact legacy unit and retains the old, unreviewed selection. After the selector commit it can only confirm the exact reviewed pair. A conflicting pair stays fenced. Without a fence, independently inspect the selected release and unit before any further action. A missing acknowledgement does not mean no commit. Do not retry blindly or edit the selector. There is no automatic downgrade to an unreviewed executable after commit.

Reload and review the service manager separately before any explicit activation. The owner still has to authenticate the member's fresh Boot through the ordinary Return protocol. No invitation, new membership, owner key, execution right or proof of current presence is produced here.

## Clean stop before an installed Linux member handover

Use this only for a running, unconfigured joined service whose **own installed
executable** supports `host service stop-member`. An older service cannot gain
this operation from a new CLI. SIGTERM, a dead PID and an offline status do
not establish an idle retirement. If a previous stop left `runtime.json`, keep
the migration fenced. Never remove the marker by hand or boot another release
to clear it.

1. Keep the same Body and the member's original state. Upgrade the original
   owner first if necessary. After an owner restart, reattach the existing
   member by authorized signed Return before review. A changed Boot or
   credential invalidates the old evidence.
2. Fence supervisor restarts, other activation paths and new work. Confirm
   the exact supervised PID and current Boot. Collect a fresh current review
   as above and transfer only its public result to the member. Check it
   independently. The file selects expected identities. It cannot authenticate
   the owner to the service or grant permission. Stop on any intervening change.
3. On the trusted member account, while the original process is still running,
   request retirement through its authenticated local control socket.

```sh
conduit host service stop-member --state-dir "$ORIGINAL_STATE" \
  --owner-review "$CURRENT_OWNER_REVIEW" --process-id "$MEMBER_PID" \
  --confirm-restarts-fenced --authorize-stop
```

A successful reply means the request was accepted. The service refuses
a Body owner, a mismatched installation or admission, selected equipment,
active or uncertain resource custody and pending transitions. After acceptance
it takes no further requests. The service drops its runtime, rechecks the
marker, selector, unit and both ownership locks, then retires its own marker
and syncs the directory. It neither signals a PID nor manages your supervisor.

4. Confirm the original process exited successfully, no replacement is running
   or scheduled, the marker is absent, and the unchanged admitted member is
   offline. Confirm the original owner still recognizes that admission. If
   acknowledgement is lost or any outcome is uncertain, keep activation
   fenced and reconcile these facts before proceeding. Never retry blindly.
   A clean stop leaves membership intact. Installation, activation, withdrawal
   of the previous Boot and fresh signed Return remain separate decisions.
