# Environmental history Face and shared quantity series

This application adapter began with [#6464](https://github.com/dancxjo/conduit/issues/6464),
continuing [#6461](https://github.com/dancxjo/conduit/issues/6461) and
[#6295](https://github.com/dancxjo/conduit/issues/6295)'s recording contract.
It creates no storage service, scheduler, sensor acquisition, Body birth or transport.

`PreparedHistoryFace` wraps the shared DHT domain's `PreparedRecordingHistory`.
It validates ordered chunks for one independently supplied producer
Host/Boot/Plan/Play and projects the latest loaded chunk into an ordinary Face
fragment. At most 64 samples are visible. Earlier recovered samples are counted
as outside the view; history before the first recovered sample remains unknown.
Available samples contain paired exact temperature/humidity quantities.
Sequence gaps, producer Boot times and failure reasons remain explicit;
unavailable samples contain no copied prior value or fabricated zero.

The inspecting Plot's contribution basis and the reported producer context remain
distinct. `series_contribution` adds shared quantity-series intent for both
channels. Ordinary Masks consume that intent through `PreparedQuantitySeries`;
this package no longer supplies its own HTML or native graph renderer.
The current-reading contribution can coexist in the same Face. The seven-segment
Mask continues to select only that current-reading subject.

A complete reading and its optional plot have different bounds. The complete
chunk can retain all 64 samples. Shared plots select up to 16 available points
and report omitted points, unavailable samples and gaps separately. Plot omission
does not turn retained readings into samples outside the selected history view.
Coordinates use actual producer Boot time, never source-index spacing, and
quantities preserve their exact units and precision.

`HistoryFaceWindow::prepare` instead selects an explicit tail before Face
construction, without changing the recording or advancing recovery. It counts
samples outside that view. Neither sample bound replaces admission of the full
composed Face against the selected Host byte limits.

## Supported proof entrances

```sh
cargo xtask prove environment history
cargo xtask prove environment history-commit
cargo xtask prove environment history-target
cargo xtask prove environment history-shared-native
cargo xtask prove environment history-native
```

These cover shared interpretation, complete/tail reading bounds, producer clock
separation, exact quantities, file-backed commit/refusal and ordinary native
scene composition. `history-native` retains CPU pixel, display-loss and
wrong-revision acknowledgement checks through the native Mask kernel and
compositor. `history-target` checks WASM compilation; it does not execute a browser.
CPU pixels do not establish physical scanout or installed-device acceptance.

The installed Std recording Source consumes the shared DHT reported-generation
contract directly. Its actual Owner and ordinary Mask proof entrances are:

```sh
cargo xtask prove environment recording-owner64
cargo xtask prove environment recording-owner64-abi
cargo xtask prove environment recording-owner64-browser HANDBOOK-PACKAGE
```

The browser command requires an existing, current-source Handbook package. Build
one in a new ignored output directory through the existing Make entrance:

```sh
cargo xtask make body static \
  --application targets/browser/handbook/handbook.application.template.json \
  --handbook --output target/handbook-history
cargo xtask prove environment recording-owner64-browser target/handbook-history
```

This route uses a fresh WASM Host, ordinary Join/control and the explicitly
selected Full Face profile, with pinned Chromium, one worker and zero retries.
It correlates the actual received Face, complete reading and returned Show;
a separate fresh native pair supplies only a typed-rendering comparison oracle.
Synthetic sealed producer inputs do not prove physical acquisition, authenticated
producer acceptance/retirement, or accepted-release delivery. The former standalone
HTML preview and its browser proof have been retired; their historical rendering
evidence was not ordinary Host membership or Show custody evidence.

The paired browser proof uses two signed Recorder acceptances retained by one
Body. It checks the four series on the same History Face, including measured
quantities from the first producer and unavailable samples from the second.
The browser returns to its original Part on a fresh Boot and the Owner accepts
a new Show for the current Play.

```sh
cargo xtask prove environment recording-paired-browser HANDBOOK-PACKAGE
```

## Local kernel-committed content

`PreparedCommittedHistoryFace` binds each selected immutable generation to the
actual `RecordingSnapshotBack` observer and its original content digest. A
successful storage service response does not advance the view: the matching
kernel output must commit first. Refusals preserve the previous visible chunk.
This process-local observation grants no storage or disclosure authority and is
not a portable commit receipt, producer acknowledgement or fresh-process observer.

`history-commit` includes Linux immutable-file publication, occupied-generation
refusal, stale authority and reopening with independently selected new-Boot
authority. These are explicit CPU routing/authority fixtures using the production
kernel, not an installed recorder or power-loss proof. Fragment preparation
allocates; integrating Hosts remain responsible for finite preparation admission.
