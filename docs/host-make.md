# host make contract

**Status:** canonical vocabulary and identity boundary for issue #1137
**Execution status:** see [STATUS.md](../STATUS.md)

Conduit has two orthogonal construction paths:

```text
PLOT WORKSET ── BIRTH ──> BODY
PROFILE ── BUILD ──> IMAGE
```

The words name different kinds of truth. They are not parallel aliases.

## Meaning becomes living

- **PLOT** is dormant semantic material that can be opened and inspected.
- **BIRTH** is the explicit human-authorized action that creates a body.
- the **birth sign/event** is the bounded evidence that the action succeeded.
- **BODY** is the resulting living semantic identity, potentially realized by
  several parts and hosts.

`OPEN PLOT` is inert. It does not admit membership, issue authority, start a
play, or cause platform effects. `BIRTH` is explicit, attributable operator
authority; it admits the exact bounded selection of checked plots, creates a durable body
identity and originating part, and leaves the body LULLED. BIRTH does not
implicitly wake, plan, or play. Public Conduit UI, command, schema, and action
labels use **BIRTH**. Conventional past-tense prose and internal event fields
may use `born`, `birthed`, or `birth_sequence`; those name resulting state or
evidence, not a competing action.

## Machinery becomes concrete

- **PROFILE** is a finite declarative description of one host to construct.
- **BUILD** is deterministic resolution, validation, and make of that
  PROFILE under exact source and toolchain inputs.
- **IMAGE** is the exact BUILD output plus its bound machine-readable manifest.

An IMAGE is machinery, not meaning. After BUILD it may be **FLASHed**,
**LOADed**, **LAUNCHed**, or **BOOTed**, according to its target. Conduit does
not introduce a generic installed-IMAGE state.

`OPEN PROFILE` is also inert: reading or validating construction intent creates
no host, boot, offer, body, plan, play, membership, or authority. BUILD emits a
build receipt and IMAGE evidence; it never emits a Born sign.

Every target descriptor declares its reviewed ordinary make strategy:

```text
bind-reviewed-superset           bind an exact PROFILE to reviewed prebuilt bytes
compose-sealed-providers         compose separately sealed base/provider artifacts
deterministic-specialized-build  invoke an explicit builder for selected machinery
reviewed-hybrid                  use a reviewed combination of those routes
```

The resolved strategy is recorded in the BUILD manifest. It is catalog truth,
not an instruction to compile on the initiating body or destination host.
Today the browser package binds its reviewed superset distribution; the
current hosted, ConduitOS, and embedded packages use explicit specialized
builders. A future builder host must advertise and be selected for that
capability explicitly. Produced hosts do not inherit build authority or a
toolchain, and Conduit does not require a binary for every base combination or
an ambient plugin/DLL manager.

## Authored host configurations

```text
one canonical Conduit language
  ├─ plot  -> portable meaning
  ├─ host  -> configuration -> PROFILE -> BUILD -> IMAGE
  ├─ body  -> BODY BUILD -> SPORES
  └─ implementation need templates
                 -> live OFFER + OBSERVE -> ADMIT -> PLAN -> PLAY
```

The final line is a truth sequence, not a source-language shortcut: authored
appetite is not a live offer, observation, admission, binding, assignment, or
execution fact.

A versioned `*.host.conduit` document is the small structural recipe from
which the checked PROFILE is derived. It names one target, a finite set of
bases, an explicit implementation (or finite ordered preferences) for each
base, authorable finite `need` templates, and complete finite host limits.
Resource capacity and bases remain explicit in the source. It contains no plot,
application pin meaning, current presence, or authority truth.

The identifier in `host Yellow { ... }` is the declared Host name. Checked
configuration, image metadata, runtime descriptions and complete admission
receipts preserve it as optional bounded presentation metadata (at most 160
UTF-8 bytes, nonblank, with no control characters). Older unnamed descriptions
omit the field and display their exact Host identity. Equal names never imply
equal Hosts, membership, reachability or authority. A checked startup name
change advances the ordinary offer generation; active reservations refuse a
name change. Exact receipt validation still refuses altered or dropped metadata.

An Owner that has authenticated the actual measuring Host and execution can use
`FaceFragment::with_host_attribution` to label selected observation subjects,
retain their execution basis, and add a `conduit.face/measured-by@1` relationship
to a Host subject containing Host, Boot and offer-generation provenance. This
bounded projection grants no authority or freshness and rejects reattribution.
A USB or network relay must not replace the measuring Host as the source. These
are development contracts; live environmental projection requires adoption by
the authoritative Body owner.

For Linux microphone equipment, `audio/microphone` can explicitly select
`std/alsa-microphone-clip@1` for direct ALSA hardware or
`std/alsa-plug-microphone-clip@1` for ALSA channel/rate conversion. Both produce
bounded mono signed-16-bit little-endian PCM at 16 kHz. They have distinct
implementation, execution-profile, artifact and capability identities; neither
silently falls back to the other. Both reserve the same physical endpoint pool
and require the existing capture authority.

Each requires an `initialization` object with `executable`,
`executable_sha256`, `card_id`, `device`, `base_identity`,
`capture_milliseconds` and `timeout_milliseconds`. These package-owned fields
are checked without capture. Installed startup verifies provider and endpoint
identity before advertising the selected implementation; it does not record
audio. An admitted capture can still refuse unsupported hardware, provider
loss or an inexact negotiated sample rate. Changing the implementation changes
the checked construction identity and takes effect through a fresh Boot.
Existing direct selections retain their explicit direct behavior.

Linux speaker initialization can select `audio/speaker` with
`std/kernel-audio-play-alsa-hw@1`. Its explicit `initialization` fields are
`executable_sha256`, `card_id`, `device`, and `base_identity`. This implementation
owns the fixed `/usr/bin/aplay` provider path and the existing 48 kHz stereo
signed-16-bit direct-hardware profile. Checking source opens no PCM stream.
Startup verifies the executable and exact observed endpoint before attaching
one playback resource and non-authorizing Ready Base-provider provenance through
the existing Core registry. Playback rechecks the retained executable digest
before opening a stream. Metadata discovery has a five-second deadline and
finite output limits. Initialization grants no playback authority.

Existing retained speech settings are preserved. A checked speaker and retained
physical speech playback are explicitly contradictory selections and refuse;
remove one through its stopped equipment-change entrance before selecting the
other. Artifact-only speech does not reserve the speaker and may coexist. This
is checked initialization, not body admission or proof of physical sound.

Linux recognition equipment can select `speech/recognizer` with
`std/hosted-whisper-clip-speech@2`. Its required initialization fields are
`executable`, `executable_sha256`, `model`, `model_sha256`, `model_bytes`,
`language_coverage`, `language_coverage_sha256`, `threads` (1–32), and
`timeout_milliseconds` (1–120000). Paths are absolute, digests are lowercase
SHA-256, and the declared model size is at most 256 MiB. The Language declaration
is an exact native `LanguageCoverage` value bound to that executable/model
provider identity; a model filename does not imply Language coverage.

Checking retains intent without opening provider files. Installed Boot checks
those exact files and prepares the existing clip adapter without starting a
recognition process or recording audio. Only a successful initialization
publishes its existing recognition Back, one finite process slot and cooperative
Ready Base provenance. Attachment refuses active reservations and advances the
current offer generation while preserving other selected equipment. The timeout
bounds the recognition process; file byte bounds and one process slot do not
establish hard operating-system memory or whole-operation timing containment.
This does not supply capture authority, live PCM acquisition, Body membership,
or shared Face delivery. The explicit finite recognition Plot Back can adapt
this clip provider to committed streaming events after its window closes.
Recognition calls use a private disposable directory and bounded transcript
reads. A prior unretired call directory refuses reuse; old text or receipts
cannot become a new result. Temporary artifacts are distinct from explicitly
authorized recording, and this is not a claim of secure storage erasure.

The bounded repository proof entrance is
`cargo xtask make host prove-microphone-whisper`; its optional `--alsa-plug`
explicitly selects conversion. That repository proof does not admit an installed
Host to a body or establish shared-face execution.

host construction uses the same lossless tokenizer, declaration syntax,
structured values, source spans, and diagnostic model as ordinary plot source.
`host` selects the document role; it does not introduce another language or an
embedded TOML section. A Need remains construction appetite. It does not create
a current OFFER, OBSERVE, ADMIT, binding, assignment, plan, or play.

The repository entrances are:

```text
cargo xtask make host                         # launch the default std host
cargo xtask make host std                     # explicit spelling of the default
cargo xtask make host browser                 # launch an independent browser host
cargo xtask make host rpi [--board <board>]   # build an exact Raspberry Pi SD IMAGE
cargo xtask make host configure [path]
cargo xtask make host config check path/to/config.host.conduit
cargo xtask make host config show path/to/config.host.conduit
cargo xtask make host catalog                  # portable checked target/base choices
cargo xtask make host build path/to/config.host.conduit
```

The lifecycle targets delegate to the existing authoritative implementations.
For currently supported Raspberry Pi boards, `host rpi flash` retains the exact
whole-device confirmation and removable-media checks, while `host rpi
physical-proof` retains the bounded UART verifier. Image make never
implies that an IMAGE was flashed, booted, or physically proven. Pi 4 and Pi 5
remain unsupported until their exact machine backends exist.

The configurator creates or edits canonical Conduit source itself. Its target and base
choices come from the same descriptors and `MakeCatalog` metadata used
by validation and BUILD; it owns no private catalog. `check` and interactive
validation write nothing. Canonicalization sorts declaration order before
deriving the configuration identity, so equivalent structural meaning lowers
to the same existing `HostProfile` identity.

`cargo xtask make host catalog` emits the same composed package truth as bounded,
portable JSON for product choosers. Each target retains its exact strategy,
artifact kinds, adapters, finite maxima, and compatible base implementation
and package revisions. The projection has a deterministic catalog identity so
saved selections can refuse stale catalog truth. Product code may render that projection but must not
copy or extend it as a second catalog. The projection explicitly records that
selection creates no host/boot identity, base readiness, current offer, body
membership, authority, plan, or play.

Checked examples live in `targets/std/profiles/`,
`targets/rp2040/profiles/`, and `targets/browser/profiles/` for hosted Linux,
Pico W, and browser pages. BUILD manifests and IMAGE payloads retain the exact
source-configuration identity together with the resolved target, base/driver
selections, resource budgets, and limits.

Canonical `*.host.conduit` documents are the only host construction source.
Repository loaders do not infer or import a second format. The checked semantic
model and the stable configuration/Profile identities established during the
earlier migration remain unchanged.

An installed Linux Host can offer Ambient Home in Crib when its selected
configuration and matching IMAGE initialize the timer, observation worker, and
Face implementations. While the service is stopped, retain that selection
with the installed executable.

```text
conduit host service configure ambient.host.conduit --image image.json --state-dir PATH
```

The local configuration names the civil time zone, the exact weather endpoint,
and the provider access the operator admits. Photo acquisition is an explicit
selection. The checked settings take effect on the next Boot.

### Ambient Home and Patchbay on installed Linux

The Linux x86-64 download includes a checked Ambient Home and Patchbay
configuration and its matching IMAGE. For a new installation, run these
commands from the extracted release directory. Use a fresh state directory.

```sh
sh ./install-linux-x86_64.sh --state-dir "$PWD/host-state" --no-start
./conduit-linux-x86_64 host service configure linux-ambient.host.conduit \
  --image linux-ambient.image.json --state-dir "$PWD/host-state"
./conduit-linux-x86_64 host service run --state-dir "$PWD/host-state"
```

In another terminal, run `./conduit-linux-x86_64 body birth --screen-free
--state-dir "$PWD/host-state"` and select Ambient Home and Patchbay. This
packaged profile uses Pacific civil time and admits only the loopback weather
provider. If that provider is absent, the clock continues and weather is
unavailable. Photo acquisition is disabled in this profile.

To opt in to live NASA Astronomy Picture of the Day photographs, substitute
`linux-ambient-photo.host.conduit` and `linux-ambient-photo.image.json` in
the configure command. Select the same Ambient Home and Patchbay Plots. If
the photo provider is unavailable, the clock and Patchbay remain usable.

To reproduce the installed journey in pinned Chromium from a checkout, pass
the exact installer bundle and the extracted browser product's
`site/handbook` directory. The proof retains a fresh Body, restarts its
service, exercises the Patchbay graph and returns with the same browser Part.

```sh
cargo xtask make body prove-installed-patchbay --bundle /path/to/install-bundle \
  --handbook /path/to/site/handbook --output target/installed-patchbay-proof
```

### Recover execution receipt capacity on installed Linux

Before a maintenance Lull that must leave room for a subsequent Wake, run
`conduit body lull --state-dir "$STATE" --reserve-next-play`. The owner
checks capacity for the running Play's outcome and the next Play before
requesting the stop. If capacity is insufficient, the current Play continues.
An ordinary Lull can still stop it when only its outcome fits.

When the retained owner's execution receipt inventory is full, stop the Host
service and archive a prefix of the live receipts. Keep the same installed
state directory.

```sh
conduit body archive-execution --state-dir "$STATE" --receipts 64
conduit body archive-execution --state-dir "$STATE" --receipts 64 \
  --expected-index "$INDEX_SHA256"
```

Choose a count smaller than the live receipt count. Set `INDEX_SHA256` to
the first command’s `index_sha256` output. The second command checks that
the live custody index still matches the preview. The transfer preserves
the receipt used by the current execution readback. It prints the committed
archive digest and record count. Archive files remain in the installed Body
state alongside its execution index. Keep them with the state when backing up
the installation.

Start the Host again and use the normal Body Start command. An interrupted
transfer is recovered from the journal when the installed owner reopens its
state.

### Ambient Home and Patchbay on installed macOS ARM64

When the macOS release includes `macos-ambient.host.conduit` and its matching
IMAGE, use a fresh state directory from the extracted bundle.

```sh
sh ./install-macos-aarch64.sh --state-dir "$PWD/host-state" --no-start
./conduit-macos-aarch64 host service configure macos-ambient.host.conduit \
  --image macos-ambient.image.json --state-dir "$PWD/host-state"
./conduit-macos-aarch64 host service run --state-dir "$PWD/host-state"
```

In another terminal, run `./conduit-macos-aarch64 body birth --screen-free
--state-dir "$PWD/host-state"` and select Ambient Home and Patchbay. This profile
uses Pacific civil time, admits a loopback weather provider, and disables photo
acquisition. Absent weather is shown as unavailable.

The same `prove-installed-patchbay` command accepts this bundle on macOS ARM64.
It restarts the installed foreground service process and checks Body, Host and
Boot identities. LaunchAgent activation and restart require separate proof.

### Ambient Home and Patchbay on installed Windows x86-64

Use the Windows bundle that includes `windows-ambient.host.conduit` and its
matching IMAGE. Run these commands from the extracted bundle in PowerShell.
The state directory must have an existing parent under `LocalAppData`.

```powershell
$state = Join-Path $env:LOCALAPPDATA 'ConduitAmbient'
.\conduit-windows-x86_64.exe host service install hosted-windows-x86_64.json --state-dir $state --no-start
.\conduit-windows-x86_64.exe host service configure windows-ambient.host.conduit --image windows-ambient.image.json --state-dir $state
.\conduit-windows-x86_64.exe host service install hosted-windows-x86_64.json --state-dir $state
.\conduit-windows-x86_64.exe body birth --screen-free --state-dir $state
```

The second install starts the verified executable through a per-user scheduled
task. Select Ambient Home and Patchbay at Birth. The profile uses Pacific
civil time, admits loopback weather, and disables photo acquisition. When the
weather provider is absent, the clock continues and weather is unavailable.

## Exact identities

The following identities never substitute for one another:

```text
checked plot identity  ProfileId
source plot identity   BuildId
BodyId                 ImageId / ArtifactId
birth sign             build receipt
                       HostId
                       BootId
                       OfferGeneration
```

A rebuild creates fresh BUILD and IMAGE truth. A launch or boot creates fresh
boot and offer-generation truth. A durable HostId may remain the same only
under the existing host identity contract. None of those changes rewrites an
old immutable plan or changes a body identity.

Compiled capability is possibility, not current availability. A running host
may offer only the subset of its IMAGE whose exact runtime prerequisites are
currently satisfied and authorized.

## Bootable target identity

For a target whose final load unit is a packaged artifact, the resolved
`HostImage` JSON is a BUILD description, not a second final IMAGE. The checked
PROFILE and its resolved dependency closure enter the target lowerer, which
compiles the freestanding kernel and packages that description with the pinned
boot assets. The resulting target receipt keeps these identities distinct:

```text
ProfileId
  -> BuildId
  -> resolved-description binding
  -> kernel artifact digest
  -> pinned boot-asset provenance
  -> final ImageId = digest(final bootable bytes)
```

The final digest is recorded outside the bytes it hashes, so the relationship
is non-circular. `resolved_description_binding` is deliberately not named an
`ImageId`: it proves which finite resolved BUILD description entered the
package. For ConduitOS x86_64, `cargo xtask make host build` owns this full path and
`cargo xtask make host verify` recomputes both artifact digests and the description,
PROFILE, BUILD, and target bindings. The lower-level `cargo xtask make conduitos
image` command remains target-development machinery and emits no competing
canonical host-make identity.

BUILD still creates no host, boot, offer, body, plan, or play. Carrying the
bounded description as a boot asset establishes artifact provenance only;
validating it inside a fresh boot and deriving current offers remain separate
runtime obligations.

## Public schema vocabulary

New host-make schemas and APIs spell the public concepts `PROFILE`,
`BUILD`, and `IMAGE`, with conventional expanded type names such as
`HostProfile`, `BuildManifest`, and `HostImage`. They do not introduce `PROF`,
`MAKE`, or `IMAG` aliases. No compatibility alias is provided for pre-v0
project-owned lifecycle labels.

This note freezes the vocabulary, not a package manager, installer, dynamic
module system, or body lifecycle redesign.

### Regional preferences for the Linux terminal Mask

A GNU/Linux Host can let its foreground terminal viewer use the user's
measurement convention. Add this Base to the Host configuration:

```conduit
base = {kind: "locale/regional-preferences", implementation: "hosted/linux-regional-preferences@1", initialization: {temperature: "system"}}
```

Select `"fahrenheit"`, `"celsius"` or `"kelvin"` to override the locale.
The terminal shows one decimal place for °F and °C and two for K. With the Host
stopped, install the checked configuration using
`conduit host service configure local.host.conduit --state-dir STATE`.
Use this configuration-only workflow on a Host without a selected IMAGE.
After starting the Host, `conduit body terminal --state-dir STATE` applies
the preference to typed absolute temperature values in primary disclosure
rows. The inspector retains the source coordinates and shows the system time
zone when Linux identifies it through its zoneinfo installation. An unavailable
measurement convention leaves the original unit visible. Display-only
conversion preserves Face identity, observation time and action arguments.
