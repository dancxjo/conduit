# Environmental Body extraction inventory

Source audit, 11 November 2026. This is a decomposition and dependency audit,
not hardware, installed Play, recorder, or release acceptance.

The original inventory compares `dev` at `5e0d01d0a156cd17002a9714e1a33677547889c8`
and the environmental integration checkpoint at `a28a11877c7bd3424b41de1284e098f990f1d7cc`.
The focused shared-package delivery is based on current `dev`
`a464d6d5189b57a3d42b2fab6e36f9103efd1429`; its five extraction commits
apply without API reconciliation or changes to that base's semantics.
The latter is draft work under #6837; its capabilities and dependencies must not
be attributed to `dev`. SDL extraction is independently owned and is not part
of this change.

## Intended boundary

`bodies/environment` should contain the application's authored workset, Body
construction, application-specific configuration, examples and acceptance
documentation. Its Plots describe sampling, retaining, publishing and presenting
typed observations. Hardware attachments belong in checked Host descriptions;
device protocols, semantic contracts, bounded implementations, storage and
transport custody belong in their reusable Conduit layers.

Rust implementations may remain necessary for physical effects and bounded
execution. Moving application policy into a differently named Rust package is
not Conduitese composition. Conversely, Source that calls a Kind does not prove
that an initialized Back, resource grant, Plan or Play exists.

## Remaining responsibilities

| Checkpoint location | Responsibility and disposition | Existing acceptance owner |
| --- | --- | --- |
| `runtime/src/observation*`, `runtime/build_observation_source.rs` | DHT11 observation contracts, Forms and quantity packing. Keep device decoding with `plots/device-protocols` and the selected device implementation; expose semantic observations through shared contracts. Do not make the product compiler import a Body to learn a device Kind. | #6457; existing device protocol/catalog implementation |
| `runtime/src/publication*`, `canonical_storage.rs` | Bounded retained values, event sequencing and commit staging. Separate generic typed retention from the four environmental outcome channels. Reuse kernel commit/pressure/cancellation; no publication scheduler. | #6457, #6341; shared data/kernel owners |
| `runtime/src/appliance*`, `construction*`, `build*` | Application driver enum, hard-coded Source assembly and preparation sizing. Keep the sampling workset authored; shared Make/lowering consumes explicit checked Source, entries and a selected catalog. Do not promote `compile_default()` and its environmental include list into a general compiler. | #6447, #6457, #6341 |
| `runtime/src/recording*`, `profiles/recording.conduit` | Observation encoding, finite chunks, snapshot references and publication tracking. Keep domain Forms where appropriate; use shared typed record/snapshot/append machinery and exact committed receipts. A signed outbox is not the selected durable recorder. | #6354, #6358, #6359, #6360, #6465 |
| `face`, `runtime/src/retained_publication_face*`, `publication_face_custody*` | Environmental quantities/status and their Face projection versus local lifetime/read custody. Shared domain semantics and shared custody are separate extractions. Preserve provenance and last values independently of freshness. | #6461, #6374, #6409 |
| `history/src/{contribution,graph,browser,native}.rs` | Recorded-observation projection and paired graph realizations. History truth stays upstream; generic series, scales, gaps, units and Looks should be consumed by ordinary Masks. Current `HistoryGraph` hard-codes temperature/humidity and `environment/history@1`; relocating it would not produce a general chart. | #6461, #6465; shared Face/Mask owners |
| `http/src/{lib,mask,show_mailbox}.rs` | Global environmental publication, bespoke HTTP representation and finite Show custody. The mailbox's lifetime/withdrawal mechanism is reusable; the HTTP Mask's field selection and units are domain presentation. Do not turn this proof's static publication owner into a production Body service. | #6461, #6374, #6409 |
| `runtime/src/member_receipts*`, `host/src/member_binding.rs` | Signature/identity verification and securely reopening pinned evidence. Locate active membership protocol/custody in Body/Host machinery. First check against the newer installed-member path; retire obsolete duplicate evidence protocols rather than making both permanent APIs. | #6340, #6409, #6461 |
| `make/src/display_output.rs` | Checked TM1637 output composition and planned authority. Device protocol Source and selected output Back belong in shared protocol/Make layers; the application's choice to use that display remains authored. | #6378, #6457 |

The checkpoint contains roughly 11,454 source lines in `runtime`, 1,686 in
`history`, 1,155 in `face`, 848 in `http`, 529 in `make`, and 502 in `host`,
against 102 lines in seven profile `.conduit` files. These are inventory counts,
not an instruction to move every Rust line into shared production code. Tests,
proof adapters and old fixtures need their own disposition.

## Actual dependency problems

At the draft checkpoint, `products/conduit/src/plot_source/device_catalog.rs`
imports observation, recording and publication contracts from
`conduit-environment-runtime`. MCU source preparation and execution also depend
on that package. The production compiler's device catalog dependency does not
exist in the inspected `dev` source. It is a delivery boundary to repair before
promoting that draft, not a defect to attribute to released software.

The reusable environmental Face package exists on both sources. This slice
moves it to `semantics/environment-face` as a normal workspace package and
updates its real consumers, build tracking and focused proof entrances. The
existing API and implementation are retained without a forwarding crate at the
old path. The integration branch's extra borrowed-preparation methods must be
preserved when this extraction is adopted there.

This first move does **not** generalize the fixed `environment` subject, add
pressure sensing, make Face contribution an admitted Plot, or turn two graph
renderers into one shared Mask path. Those remain explicit follow-up work;
existing contribution and preparation tests cannot prove those outcomes.

A subsequent slice extracts the owned canonical selector from
`runtime::PreparedCaptureSelector` into the shared semantic catalog as
`PreparedCanonicalSelector`. Its preparation and execution algorithms are
unchanged: preparation owns the exact selector, validation and bounded output;
selection distinguishes a matched value, an explicit drop, a refused unmatched
variant and malformed input. Environmental kernel composition, display planning
proofs and the Pico proof now import the shared helper directly. There is no
forwarding export from the Body runtime. A musical control-event test exercises
the helper without the environmental runtime, including allocation-free
selection, rejection and output pressure.

The integration branch additionally supports linked/static selector storage.
That optimization is not present on the inspected `dev`; it must be preserved
and reconciled into the shared helper when adopting this extraction. Do not
replace its static preparation with a decoded Type tree or infer that the new
owned-helper tests qualify that separate path. The std selector realization's
placement/authority checks and its different prepared-storage policy are outside
this slice.

TM1637 output planning is another distinct shared responsibility. It moves from
the environmental Make library into
`mechanisms/implementations/tm1637-output-make`; its authored Plot is now
`plots/device-protocols/tm1637-output.conduit`. Its input remains a typed frame,
not a temperature or a page-selection instruction. The same ordinary planner
selects actual Host offers, exact local Fore and independently supplied write
authority. Its tests retain shared expression/selector implementations directly,
so neither production nor test dependencies require the environmental runtime.
The environmental Make package retains only its application specification proof.

The Plot's name changes from `environment-display-output` to `tm1637-output`;
newly prepared Source/Plan identities change accordingly. No alias or identity
compatibility claim is introduced, and installed firmware is not rewritten by
this source extraction. The existing environmental display-output proof entrance
now includes the shared package alongside application frame/packet checks.

The DHT11 observation realization moves to `mechanisms/devices/dht11` as a
`no_std` shared device package. The protocol and quantity Forms remain authored
in the existing device `.conduit` files. Optional kernel-step and source-capture
features retain the original conversion Back and checked request geometry;
neither installs a physical provider. Application publication borrows the one
shared immutable result schema. Device-only Forms/frame tests move with the
implementation while the Face/Mask integration remains with the application.
Direct consumers replace the Body-local observation module; no forwarding
module hides an unconverted caller.

The inspected integration draft has additional packing/static-storage APIs not
present on `dev`. Preserve those at adoption, just as for the Face and selector
extractions. This does not generalize the DHT11 contract into a promise that
every environmental sensor has the same fields or encoding; other devices
provide their own truthful observation realization.

## Authored construction gap

The inspected `make/body/src/construction_source.rs` accepts Body identity and
Host declarations (plus the separately handled Mask policy); its checked example
names one MCU and an optional browser. It does not implement an arbitrary central
Host-and-Line topology/workset language. Do not publish invented `line = ...`
syntax as runnable Conduitese. Extend the existing construction/check/Make
entrance with its owning contracts when that capability is implemented.

Desired Host descriptions name physical attachment, initialized Base choices,
finite resources and fabrication choices. Observations carry semantic quantities;
observe/sample/retain/present are operations. A temperature need not become a
hardware-specific `environment/current-temperature` Kind. Discovery and runtime
counterevidence inform planning; neither becomes execution authority.

## Delivery order and completion evidence

1. Separate shared domain contracts/projections from the Body and reconnect all
   consumers through the supported proof entrances. Prove hosted behavior and
   relevant `no_std` compilation without increasing recurring allocation.
2. Replace the draft compiler/MCU dependency on Body-local runtime code with
   shared explicit Source/catalog/implementation preparation. Prove another
   workset can use it without environmental defaults.
3. Reconcile typed retention/recording with the existing recorder owners. Prove
   actual committed identity, restart and acknowledgment recovery, not just codec
   equivalence or a signed transport batch.
4. Compose per-producer observation/history Faces and shared graph Looks through
   ordinary Mask routes. Prove multiple Hosts, gaps/staleness and units on both
   browser and native output with the same semantic input.
5. Retire superseded proof-only services and protocols after their replacement
   consumers are verified. Keep the application workset and Host construction in
   Conduitese, with truthful capability/refusal and physical acceptance evidence.

The extraction is complete only when shared production layers no longer import
the environmental application, its authored files determine application
composition, and the resulting installed Plots/Plans/Plays and shared Masks are
verified. A directory relocation or an isolated green test is not that gate.


## Focused current-dev qualification

This delivery contains only the shared Face, canonical selector, TM1637 output
preparation/Plot, and DHT11 observation moves described above, with their actual
consumers, workspace registration, proof entrances and standalone lock updates.
It does not contain the preservation draft's MCU continuation, native startup,
Source reselection, linked selector/packing APIs or newer `@2` pulse/expression
contracts. Current-dev runtime golden assertions are unchanged. The separate
draft's historical baseline failures and their repairs are not claims about
this source tree.

On the exact five-commit extraction, bounded hosted checks passed:

- Default shared-package tests: DHT11 observation 4, environmental Face 10,
  semantic catalog 325 (199 unit and 126 integration), TM1637 output Make 2:
  341 tests total, with no failing doc tests.
- DHT11 observation with all features: 5 tests, including optional kernel and
  source-capture coverage.
- `thumbv6m-none-eabi` compilation: DHT11 observation with all features;
  environmental Face and semantic catalog with default features disabled.
- The changed standalone environmental runtime consumer compiles with all
  features and its unchanged lock, using the same bounded local target cache.
- All 6 workspace-shard unit guards, including exact-once workspace coverage.
- The supported `cargo xtask ci pipeline evidence-retention` guard.

Normal/build/dev dependency inventories for DHT11 observation and TM1637 output
Make contain no environmental Body package. Raw receipts are retained outside
Git in the task outputs as `dev-extraction-*-20261111` logs and inventories.
The complete standalone environmental runtime suite was not rerun on this
current-dev extraction under the available disk headroom. These focused CPU and
cross-compilation checks do not prove device operation, installed Play or
accepted release publication.

## Delivery reconciliation, 11 November 2026

The initial shared extraction above landed through [#6867](https://github.com/dancxjo/conduit/pull/6867)
after full Candidate proof. This is development delivery, not release or device
acceptance. [#6870](https://github.com/dancxjo/conduit/pull/6870) separately carries
typed retention and its real publication adapter. The focused TM1637 Frame/packet
realization cut is [#6882](https://github.com/dancxjo/conduit/pull/6882), stacked on
retention. Its six device tests and 53 remaining Body tests, strict Body lint,
public output proof, lock/shard guards and Cortex-M0+ checks qualify that source
cut without importing the experimental MCU framework.

The remaining architectural boundary is explicit application composition.
The branch-only MCU preparation work in [#6837](https://github.com/dancxjo/conduit/pull/6837)
has shared checked-workset/software-offer helpers with production callers, but
its `software.rs` and `workset.rs` still select environmental publication channels
and recording contracts. Those choices must become explicit application/Host
adapter inputs; the shared compiler must not silently install the environmental
catalog. The helpers alone do not complete that migration.

Likewise, local commit ordering is not durable recording; trusted evidence is
not a selected recorder; a retained Face is not an admitted contribution or
Mask route. Recorder installation/restart, shared observation/history views and
retirement of superseded proof services remain with the acceptance owners in
the inventory above. These extractions remove reusable machinery from the Body;
they do not by themselves establish a wholly authored installed application.

## Show lease custody follow-up, 25 November 2026

The proposed Show cut moves the HTTP mailbox's single publisher, finite
publication budget, monotonic revision/lease ordering, expiry and withdrawal
into `conduit-face` under optional `show-custody`. The shared mailbox stores
bounded inert Show material and takes an admitted synchronous projection; it
contains no HTTP, units, environmental fields or Body service. The HTTP adapter
still resolves representation and supplies the exact prepared Face revision.
The proof-only global environmental publication service remains application-local.

A separate withdrawal flag allows nested reads and reentrant control/publisher
drop without borrowing the material mutably. Withdrawal suppresses every active
read result; the outermost read retires the retained material after releasing
its borrow. A reentrant write refuses with Busy. Closing custody cannot claim
another publisher or reconstruct the private owner from identifiers.

`cargo xtask prove environment http` passes three independent shared custody
tests, all seven HTTP tests (including zero recurring allocations), focused
strict shared/consumer Clippy and one compile-fail borrow-escape test. The
supported `cargo xtask prove environment http-target` checks the actual consumer
and shared custody on `thumbv6m-none-eabi`; library compilation passes. That
minimal profile retains the pre-existing catalog-only `NativeRustBinding`
unused-import warning in `component_layout_contract.rs`. It is not firmware
linking, physical HTTP operation, Host admission or a complete MCU memory proof.

## Snapshot publication extraction follow-up, 25 November 2026

The proposed snapshot cut moves exact-content observation and one-generation
Host Call commit staging from the environmental recording Back into the shared
resource-snapshot package under its optional `kernel-step` feature. A prepared
content validator supplies finite domain metadata; the environmental adapter
keeps JSON/observation parsing, sample cardinality, sequence-range meaning and
its existing digest namespace. The shared mechanism has no dependency on the
Body, device contracts or environmental Forms. Preparation refuses content and
encoded-reference extents beyond its supplied envelope.

The same ordinary kernel Host Call Back retains request/completion ownership.
Pressure, failed/denied/foreign completion, cancellation and a staged but
uncommitted output cannot publish observer state. Exact committed bytes remain
inspectable after later cancellation. This observer is process-local kernel
commit evidence, not a portable receipt, durable recorder installation or
producer ACK/retirement authority.

`cargo xtask prove environment history-commit` now checks the shared mechanism
and strict focused runtime lint in addition to the existing recording and
History composition. All 59 hosted tests pass: 20 shared snapshot tests, two
device Form tests, 15 recording tests and 22 History tests. This includes
allocation-free recurring publication/recovery checks and real Linux immutable
file publication/reopen with both graph projections. All focused strict lint
passes, and all 30 standalone lockfiles pass verification. Dependency lock
changes add only the local shared package/edge, preserving external versions.
Installed selected-recorder restart/ACK recovery and ordinary shared Mask routing
remain unproved by this extraction.
The supported `cargo xtask prove environment history-target` WASM library check
also passes with the shared publication mechanism enabled; this is compilation,
not browser execution or an installed Mask.

## Shared quantity history route, current development

The environmental history adapter can now contribute explicit producer-specific
series subjects through the shared `data/quantity-observation-series@1` Face
semantics. The shared interpreter checks producer Host/Boot/Plan/Play, source
membership, quantity contracts, actual producer Boot time, sequence gaps and
unavailability. Independent voltage observations exercise the same interpreter;
no environmental field names are selected by the shared layer. The original
Face retains the complete readings and publication reference.

The ordinary browser Mask prepares a finite projection (eight series, sixteen
available points per series), preserves separate unavailability and omission
counts, and draws independent observation dots. Exact unit conversion either
succeeds or produces a distinct refusal; absent readings never become zero.
`cargo xtask prove environment history` checks the shared interpretation and
actual environmental adapter. `cargo xtask prove environment history-owner-mask`
checks the ordinary checked Mask kernel and acknowledgement, then renders its
result in pinned Chromium with one worker and zero retries. This is CPU Mask
and browser renderer evidence; it does not establish a WASM Mask, installed
producer membership, recorder restart, or accepted release.

An installed history producer still needs an explicitly admitted projection Back,
finite IMAGE funding, kernel commit/custody transfer and the ordinary owner
contribution route. Existing owner reception checks exact producer identities;
adding a history-shaped Face directly to the owner would bypass that gate.
The shared route therefore does not retire the previous environmental proof
services or complete the extraction acceptance gate above.

`cargo xtask prove environment history-shared-native` separately exercises the
ordinary native Face renderer. Prepared plot references survive ordinary,
configured and structured layout; two axes and at most sixteen dots reserve
eighteen commands before pagination, within the unchanged forty-eight-command
scene bound. Seven CPU tests cover irregular time, unavailable readings,
malformed-input fallback, small/high-scale pages, multiple series, selected Look
and dimension-compatible temperature preferences. Interpretation and retained
projection storage are prepared before frame drawing. This does not establish
physical display output or whole-runtime allocation confinement.

The actual history adapter and shared Face layer also pass
`cargo xtask prove environment history-target` for `wasm32-unknown-unknown`.
This is cross-compilation, separately from executing a WASM owner Mask.

## Authored catalogue checkpoint, development, 26 November 2026

The application checkpoint and read-only seed Sources are recovered unchanged
from `057f48d32ce3223ce1530ddc1f50f2d53e3affe7`. The checkpoint has one JSON
input. Its publication's returned ResourceRef passes through a pure `some`
constructor into the named Body-lived `recorder-catalog` seed, bounded to 1 KiB.
The read-only Source preserves the exact expanded seed Gear identity, value Type,
initial `none` and configuration, with no update input. No direct reference-update
entry or old Make library is restored.

`cargo xtask prove environment catalogue-source` checks those authored cords and
pure execution against the normal shared Source/compiler APIs. Seven focused
checks cover the exact opaque returned reference, sole JSON input, shared seed,
profile/refusal bounds and the original ordered catalogue schema. The original
sixteen-reference catalogue fits the whole JSON text profile used by snapshot
publication. The distinct JSON tree profile refuses that text's total string
budget; the proof does not conflate the two contracts.

The catalogue codec in this proof is an application test fixture, preserving
validation, ordering and atomic replacement of the previous view. It is not a
new DHT11 device API or an installed catalogue reader. Catalogue validation
precedes the test's Source input; references alone prove neither prior chunk
publication nor storage admission. This is #6359's Source/expansion/pure-operation
boundary. Actual committed catalogue identity, old-seed preservation on failure,
fresh-process recovery, authenticated producer acceptance and retirement remain
runtime acceptance gates under the recorder owners.

On current `dev` plus the opaque-reference expression prerequisite, all seven
checks and strict focused lint pass. Workspace and standalone proof formatting,
evidence retention and all thirty standalone lock checks also pass. The lock
delta adds only three existing local test-dependency edges.

## Bounded preparation for the Body recorder, in development

The ordinary recorder composition needs explicit owned preparation for fresh
local State, selected content bindings and its qualified `some(ResourceRef)`
constructor. This slice adds requested-storage receipts to the existing Core,
Plot, lowering and semantic-catalog owners. It does not realize a recorder or
supply a selected filesystem Back.

Canonical Type/value buffers are reserved before serialization, including the
initial absent optional value. Local State tables reserve their exact count;
retained State transfer and multi-part State ownership remain outside this
profile. Content residence strings cloned by lowering have an explicit owner
and bound. The selected-Fore accounting prerequisite retains borrowed verifier
inspection and accounts the existing nested Line owners without cloning them
into temporary validation structures. Remote connections require separate
accounting and authority.

The authored optional-reference expression retains the original v2/v3 program,
Type and Kind identities. Its owned decoder/evaluator and qualified contract
constructor have bounded preparation models; unsupported expression contracts
remain distinct refusals. These models describe requested storage and do not
provide allocator confinement, Host authority or durable residence.

`cargo xtask prove environment body-residence-layout` exercises State commitments,
canonical serialization storage, selected-Fore verification and owned lowering,
then strict Core/lowering checks and Thumb compilation.
`cargo xtask prove environment body-residence-expression` exercises the owned
program and prepared Back plus all three qualified descriptor tests, followed by
strict Plot/catalog checks. The Linux Body caller, authenticated catalogue
acceptance, retirement and physical MCU adoption remain separate integrations.

On current `dev` plus this preparation slice, all thirty-nine layout checks and
eight expression/descriptor checks pass, together with the focused strict
Core/lowering and Plot/catalog checks and Thumb Core compilation. These are
preparation and portability results, not Body execution or recorder acceptance.

## Proposed selected JSON realization, 26 November 2026

The selected-JSON follow-up adds a Linux realization of the existing
`resource/publish-json-snapshot` and `resource/read-json-snapshot` contracts.
Root separately retains a directory descriptor, original authority grant and
local reference binding. The configured portable reference supplies none of
that custody. One exact immutable generation uses the existing shared file
record, publication and directory-synchronization boundary. Provider preparation
reserves its finite memory from an existing Host pool; selecting a residence
does not create memory capacity.

An authored Plot publishes JSON, constructs the canonical `ResourceRef?` value
with ordinary `some`, and commits it through Body-durable State. A fresh process
with a new Boot identity recovers the same Body/State, explicitly samples its
Current, projects the reference, collects exactly one value and invokes the
independently authorized reader. Current output history is separately admitted
before Play; it is not a larger Cord queue. Escaped output custody is never
recycled, and exhaustion refuses instead of growing storage.

This composition exposed and repairs three reusable gaps: prepared expressions
now validate opaque reference atoms through the Core borrowed codec; installed
State prepares its file paths and record/response buffers before execution; and
the kernel accepts a zero-byte semantic payload envelope while still requiring
positive physical queue capacities and enforcing finite item pressure. The
State file format, commit digest and publication ordering remain unchanged.

On the proposed source, `cargo xtask prove environment json-snapshot` passes
50 focused tests and strict Std library lint. These are deterministic installed
kernel, real file and fresh-process tests with explicit fixture authorization;
successful execution reports zero post-Play allocations. Missing or undersized
memory, invalid history bounds, malformed JSON, occupied publication and an
absent recorded reference refuse without advancing committed State.
The installed Back independently validates the exact prepared reference and JSON
bytes before emitting, including under pressure, and accounts for its retained
reference. The aggregate provider/Host/Back preparation remains within the
existing finite profile.

This is not physical power-loss, membership, producer ACK/retirement, released
artifact or multi-generation catalog acceptance. Actual environmental producer
acceptance and retirement still need their own authenticated content/sequence
contract and application composition. Full recorded-history browser transport
and replacement of the remaining legacy consumers are separate unfinished
completion gates above. These services must not be retired from this proof alone.

## Portable computation preparation follow-up, 25 November 2026

The current-dev follow-up extracts expression/selector initialization from
`appliance/software.rs` into the semantic catalog's `PreparedPortableOperation`.
Its inputs are one explicitly supplied checked gear, temporal contract and
selector input/output ceilings. It installs no environmental catalog, publication
channel, cadence, device provider, advertisement or authority. The environmental
adapter retains those application choices and exact checked-Fore/offer matching.
The existing selector Host Call and kernel Backs retain execution and commit
ownership; there is no new scheduler or forwarding implementation.

`cargo xtask prove environment appliance` includes the shared non-environmental
increment/refusal tests as well as the application construction and kernel proof.
This extraction does not complete shared workset preparation, installed recorder
recovery, ordinary history Mask routing or physical/release acceptance.

Focused hosted qualification passes: the two standalone shared preparation tests,
seven appliance/kernel tests, one construction test and two payload-extent tests;
strict Clippy for both focused consumers; and the appliance-only library check.
Formatting and patch hygiene pass. These are CPU/source checks, without an
installed Play, physical-device run or accepted-release claim.

The next cut moves retained offer custody into generic `ReadyBacks<T>` in the
semantic catalog. Exact fragment/placement matching, current Host/Boot and offer
epoch, one-time transfer, and post-transfer descriptor retirement retain their
existing algorithms. `ReadySoftwareBacks` remains the application adapter which
initializes environmental publication, observation and trigger operations; it
now delegates custody to the shared owner. Borrowed offers move with that owner,
without an alternate copy of selection or lifetime state in the Body.

A standalone non-environmental test supplies its own operation payload and offer
identities and proves retained ownership, source inspection and refusal of wrong
Host, Boot and stale/zero epochs. Existing application tests exercise forged
selected facts, contract/configuration changes, duplicate projection, replay and
actual kernel execution through the shared owner. The supported appliance proof
passes all 13 tests, both focused strict lint passes and the appliance library
check after this cut. Complete workset/catalog preparation and the remaining
installed recorder/history acceptance still require their own implementation.

## Proposed catalogue runtime CPU qualification, 26 November 2026

`cargo xtask prove environment catalogue-runtime` exercises the actual authored
checkpoint and read-only Sources with the selected JSON file executor and the
finite Fore Body-durable runner. The sixteen-reference application catalogue is
validated before delivery. The exact publication result reaches the 1 KiB
Body-lived seed; a fresh child process under a different fixture Boot recovers
that exact reference. An independently authorized new-Boot read then resolves
it against the actual original catalogue file and rechecks every reference in
order. A distinct Body starts at `none`.

Malformed JSON, an occupied immutable generation and ordinary precancellation
preserve the committed catalogue and old seed. The occupied case retains exactly
one staged candidate, as required by the existing publication protocol; it is
not selected as the committed generation and remains separate Root reconciliation
work. Readback still returns the original catalogue. No automatic retry or
candidate deletion is added. Queue capacity stays one; Current history is
explicitly admitted as two values for publication and one for recovery.

Four focused checks (two application runtime cases and two shared catalogue
fixture checks), including separate publish/recovery child executions, pass with
strict focused lint. A calling-thread allocation probe uses the public installed
Play markers: successful measured Play intervals make no allocation requests,
and value-store capacities remain unchanged. Preparation, other threads, peak
RSS and hostile-code confinement are separate claims.

Advertisements, grants and Body admission here are explicit CPU fixtures. File,
process and kernel behavior is exercised, but this is not installed CLI/resident
acceptance, machine-power-loss durability, proof of the listed prior chunks,
producer authentication/ACK/retirement, live membership or accepted release.
The qualification adds no production API or dependency and does not retire the
legacy recorder or services.

Formatting, evidence retention and all thirty standalone lock checks pass for
this qualification. It adds no manifest or lock changes.

## Proposed reported-quantity Face projector, 26 November 2026

The shared Face layer gains prepared projection of the exact Data batch and
two-channel snapshot profiles into an inspection contribution. Reported producer
Host/Boot/Plan/Play remain distinct from the inspecting contribution's checked
Plot, Plan and Play. Producer Boot-relative times, exact quantities, gaps and
unavailable reasons survive projection; unrelated arrival time supplies none
of those facts. The semantic Kind accepts the exact snapshot profile, not a
single batch or an untyped recording string.

Retained input validation and allocating projection workspace have separate
finite backing models. The closed inspection visitor refuses unsupported
action, temporal and semantic-composition ownership instead of silently omitting
it. The existing Ambient visitor and its behavior remain unchanged. These are
preparation contracts, not allocation-free Step or hostile-code confinement
claims.

`cargo xtask prove environment quantity-face` checks the pure contribution and
semantic Source contracts, strict focused lint and no-default-feature WASM
compilation. All eight focused tests and those checks pass on the proposed
source. This does not install a projection Back, fund an IMAGE, attach an
environmental Source or qualify browser/native output. The selected contribution
route and original-recording consumer remain the next application wiring cuts;
recorder ACK/restart, full-history transport, release acceptance and legacy
retirement retain their separate gates.

## Pure recording codec ownership

The opt-in `recording` feature in `mechanisms/devices/dht11` owns the existing
recording chunk encoder, reader, ordered recovery, fixed-cardinality snapshot
content and disposition Form. The Body runtime keeps explicit public-path
reexports and its actual snapshot Host Call Back and kernel commit observer.
The authored disposition source and its build generator move with the codec;
JSON bytes, Form identities, sequence/clock checks, fixed bounds, sealing and
publication behavior remain unchanged. Existing Body history consumers keep
their current APIs through those reexports.

This is an extraction with real recording/recovery consumers, not a new generic
quantity adapter, Source, storage executor or Mask route. It adds no Data
dependency, catalog registration, execution gate, authority or durable receipt.
`cargo xtask prove environment recording` checks the shared device feature and
existing Body chunk/recovery/publication tests. This entrance establishes CPU
behavior; installed recorder, restart, physical and release acceptance remain
separate. Related responsibility owners remain #6354, #6358, #6359, #6360 and #6465.

## Proposed recorded quantity adapter, 26 November 2026

The separate `quantity-history` device feature converts the original sealed
recording bytes into the shared reported-quantity contract. It uses the same
ordered reader and an independently supplied exact producer context. Both
quantities, sequence, producer Boot time, explicit gaps and each unavailable
outcome survive conversion. A caller selects a tail of one to sixteen samples
from the latest loaded chunk; previously recovered samples outside that view
remain explicitly counted. Malformed, foreign or out-of-order input preserves
the previous view. An oversized encoding refuses rather than shrinking the
selected window.

This is hosted allocating preparation with an explicit backing model, not
recurring Step work, another history store or proof of allocator confinement.
The original catalog/schema preparation, input/file custody, inline storage and
allocator overhead require their own admission. Default and recording-only
consumers do not enable the optional Data dependency. The focused entrance is
`cargo xtask prove environment recording-quantity`; its tests use actual shared
recording content and independently check the resulting Data encoding.
On the proposed source, all seventeen device/adapter tests, strict device lint
and no-default-feature Thumb/WASM checks pass. The ordinary recording entrance
also passes all twenty device/Body codec and publication tests. Both default
and recording-only normal dependency graphs leave Data disabled. Formatting,
evidence retention and all thirty standalone lock checks pass; the lock delta
adds only the optional local Data edge in the workspace graph.

The adapter is a prerequisite for refreshing the recorded-history Source
consumer, not that consumer's installed acceptance. Its sixteen-sample view
does not replace the existing full sixty-four-sample reading. Ordinary browser
and native routing, exact recorder commit/ACK/restart, released artifacts and
legacy-service retirement remain unfinished gates. Related: #6461 and #6465.

## RP2040 proof adapter cleanup, current development

The extraction branch's DHT11 proof now composes its local Back enum directly
from the shared expression, selector, observation and Host Call Backs. Its
ordinary and build-time environmental runtime dependencies are removed; the
existing inert Body-owned planning test fixture remains explicitly included and
tracked. Bounds, lifecycle delegation, authored sources and raw Host Call
plumbing are unchanged. The kernel and HTTP feature graphs no longer require
the environmental runtime or its retention/TM1637 protocol dependencies.

`cargo xtask prove dht11 check` and `cargo xtask prove environment source` pass.
Both `cargo xtask prove dht11 build-kernel` and `build-http` compile and convert
the Cortex-M0+ diagnostic image to UF2. This establishes compilation and CPU
contract compatibility, not physical execution. The historical branch-only
shared MCU/compiler migration described above is absent from this checkout;
this proof cleanup does not claim to have delivered that separate work.

## Proposed complete original-recording Source, 26 November 2026

The selected Linux Source now preserves the complete latest original generation,
up to sixty-four samples. A new opt-in DHT recording domain Info carries the
unchanged sealed JSON plus bounded reported context, channel metadata, recovery
counts and the immediate preceding boundary. Its canonical ceiling is derived
from the exact Type and field limits: 7,143 bytes. This is not a merged or
resealed chunk, another history store, a generic raw-JSON fallback or a larger
generic Data profile. Earlier accepted chunks affect reported recovery/outside
counts; the visible reading still contains only the latest loaded chunk, matching
the legacy consumer.

The separate generic Data adapter retains its existing sixteen-sample/4 KiB
member profile and extent refusal. The shared Face builder now also accepts
separately checked typed inputs up to sixty-four samples per channel, with its
own preparation model. Its existing Data16 API, fact ordering, backing ceilings
and initialized resource requirements remain unchanged. The concrete Std domain
projector adapts the checked recording Info into those ordinary quantity-series
facts; Face itself imports no DHT mechanism and decodes no recording JSON.

Root opens the explicitly selected existing directory and independently supplies
current Host/Boot read authority and Source-use authority. Producer metadata
supplies neither. Checked Make/IMAGE selection funds the worker, conversion and
projection before capture. Preparation freezes one exact original generation;
recurring Source calls copy its bytes without reopening files or allocating.
The common installed contribution route retains kernel commit, exact Owner
custody, finite escaped slots and retirement. Its extraction preserves Ambient.

The draft Source contract revision is now `@2`, with exact reported-generation
output and fifteen explicit initialization fields. There is no Source-level tail
selection. This replaces the unmerged draft's limited generic snapshot output;
it introduces no released compatibility alias. Missing fields, stale `tail`,
foreign identities, malformed records and unfunded or conflicting selections
refuse. Empty directory/reference values remain limited to the trusted unsafe
external-selection initializer; product Root requires actual selected custody.

Pure qualification passes six domain codec checks, three typed-builder checks,
six existing Data projection checks and two concrete Std projector checks, with
strict focused lint. The domain feature compiles without defaults for Thumb and
WASM; Face compiles without defaults for WASM. The focused Source gate passes
thirteen checks, including a closed selected-IMAGE sixty-four-reading run after
removing the original directory, plus semantic and Make checks and strict hosted
library lint. The actual product Owner test also passes with all sixty-four
original readings and both channels, exact quantities, times, gaps, recovery
metadata, and native primary/Details pages. Its fresh Face is 355,795 bytes.
This exceeds the legacy browser route’s 60 KiB admission. The additive profile
below now qualifies full-reading native CPU carrier/Mask composition.
The fresh Chromium/WASM transport and rendering proof below now passes.
The exact installed-offer refusal check, eight shared Back/custody checks, seven
funded Ambient checks and the installed funded custody check also pass. Strict
hosted library/test lint, formatting, evidence retention and all thirty
standalone lock checks pass; external dependency versions remain unchanged.

The existing `recording-source`, `recording-selected-host` and
`recording-owner-mask` entrances remain. `reported-generation` checks the new
pure/typed projection and portability contracts; `recording-owner64` produces a
fresh actual full-reading Owner/native CPU proof and ignored export. None of
these entrances grants producer trust or establishes Chromium/WASM execution,
live browser membership, physical Show, producer acceptance/retirement or accepted
release. Exact catalogue runtime qualification is tracked separately. Legacy
proof services stay until their replacement consumers and acceptance gates pass.


## Proposed ordinary full-recording browser profile, 26 November 2026

An additive generic owner Face profile keeps the ordinary raw `face/face@1`
Fore and Face/Show identities. Its checked Line admits a 512 KiB canonical Face,
a separately bounded 64 KiB owner route and their exact outer headers. The old
60 KiB Face response and old Line profiles retain their limits. The owner's
existing physical admission buffers already hold 2 MiB plus 1 KiB; this change
selects a larger exact Line within that capacity rather than claiming another
socket buffer. It introduces no encoded Face under the raw typed port.

Only the generic, unconfigured Mask can select this profile, with its exact
prepared Back and carrier evidence. Allocation-free JSON census and narrow
Face/Plan grammar checks precede owning model parsing. Unsupported composition,
action constructors, rich placement bindings and configured Looks retain their
existing refusal/selection behavior. They are not removed to fit the profile.
Selected Line Base identities remain strings distinct from an owning placement
Base binding; the preparation model accounts for their actual owned storage.

The optional checked Host setup prepares actual ABI buffers before advertising
its Full Back. A separately charged immutable Boot witness retains canonical
advertisement bytes and one checked generic template. Two exclusive 16 MiB
preparation leases fund current/replacement Mask custody; the Boot allowance is
separate. These are cooperative requested-storage bounds, not allocator or
hostile-code confinement. The maximum-identity Boot allocation census measured
4,737,979 requested bytes within its unchanged 16 MiB allowance. Canonical Face,
complete reading, lifecycle outputs and bounded acknowledgement handling are
prepared before Play; no spare unused buffer stands in for their ownership.

The genuine selected Source/Owner proof now also performs signed browser
membership and a real RFC6455 loopback exchange through the production response
admission and native C ABI. It preserves every original Face byte, all sixty-four
readings in each channel, scalar/typed facts, actions, relationships and two
ordinary sixteen-point plots with explicit omitted/unavailable counts. The Owner
accepts the returned exact Show; foreign Boot and retired membership checks
refuse. The Face is 355,795 bytes and its delivered frame is 366,209 bytes. The
independent native primary/Details traversal also passes. This is native CPU
protocol/ABI evidence, not Chromium, WASM, physical display or installed-release
acceptance. The three focused egress boundary checks pass, including unchanged
legacy refusal, changed profile/revision/seal refusal and actual output extent.
The Full ABI also retains distinct machine codes for malformed input, unsupported
shape/Look, identity mismatch, invalid seal, pressure, lifecycle and other
preparation failure. Seven focused cases preserve the old acknowledged Current
through failed preparation, and verify unchanged positively unselected legacy
refusals. All forty-four runnable Owner Mask tests pass; six artifact-dependent
cases remain explicitly ignored. Strict browser Make/offer/runtime lint and 105
focused JavaScript checks pass. The SDK's explicit setup entry reuses the same
verified default preparation without reinitializing live interfaces.


`cargo xtask prove environment face-profile-models` owns the portable census,
Plan-wire and selected-Fore model checks. `face-profile-runtime` owns the browser
profile storage/acknowledgement checks and focused strict lint.
`recording-owner64-abi` produces fresh ignored genuine Owner/native ABI evidence.
The `recording-owner64-browser HANDBOOK-PACKAGE` harness uses a fresh
WASM Host, ordinary UI Join and the normal Owner control/presence actor. Its
fresh pinned Chromium run now passes with one worker and zero retries. The
first retained run reached the ordinary WebSocket and advertised its exact inventory, then the Owner refused candidate
admission: the prepared Full Back plus the optional component Back produced 145
entries against the previous 144-entry collection bound. The finite
bound is now 145, with existing exact-limit acceptance and next-item refusal
checks included in this qualification entrance. This changes neither the
independent advertisement-byte bound nor membership authority. The Handbook
selects the Full WebSocket implementation alone for its Line Kind, preserving
Make's one-implementation-per-Kind rule. A second demonstrated refusal came
from the Handbook's legacy-only renderer artifact check after successful WASM
preparation; it now admits the exact Full generic artifact through the same
packaged presentation, while configured components retain exact selection.
The passing run correlates the actual 366,461-byte received owner frame,
canonical Face, all 138 subjects, 393 relationships and five actions, both
complete sixty-four-reading series, and the exact returned Show accepted by the
Owner. Both plots have sixteen points, sixteen omitted points and thirty-two
unavailable samples. The actual revision exceeds JavaScript's safe integer range
and remains exact. Ordinary Lull and same-Owner retirement pass. This is browser
protocol/rendering proof using original sealed-recording CPU inputs, not physical
capture, producer acceptance or stable-release acceptance. A separate fresh
native pair is only a typed rendering comparison oracle, never a replacement browser Host, Face or view.

After the ordinary Mask history retirement merged into `dev`, the refreshed
Recorder branch at `a0116c4119` built its Handbook from current source and passed
`cargo xtask prove environment recording-owner64-browser`. Pinned Chromium
ran one test with one worker and zero retries. A live Owner served both complete
series, accepted the exact Show returned by the fresh WASM Mask, and retired
the fixture service. The retained receipt records Chromium and WASM execution
from sealed software inputs. Installed Recorder acknowledgment, physical
acquisition and release acceptance remain open. Raw receipts and their
checksums are retained outside Git.

The Recorder recovery fixture also reopens the Owner with the same private
signing key and a fresh Boot. The producer returns to current membership and
explicitly selects the refreshed Owner contact before authenticating a new
session. The Owner replays the exact acceptance already persisted for the
original Recorder Play. A separate producer process reads the resulting
retirement. This fixture covers a previously retained acceptance and the
authenticated member state transitions. The installed TLS route and recovery
after a commit that precedes acceptance persistence still require proof.

The recorder commit-to-authenticated-acceptance/retirement and recovery vertical,
physical producer custody/wiring, compiler/MCU stack integration and retirement
of legacy consumers remain separate unfinished acceptance. None of these
proposed proof entrances grants producer authority or establishes stable release
acceptance.

## DHT recording publication domain, in development

The DHT-specific recording validator and its snapshot publication Back move
unchanged from the environmental runtime into the opt-in
`conduit-dht11-observation/recording-publication` feature. The adapter still uses
SnapshotPublicationBack and its exact process-local SnapshotCommitObserver;
there is no new store, scheduler, grant, receipt or producer acknowledgement.
The existing wire profile and content bytes remain unchanged. Default DHT
features stay empty, and pure codec users can select `recording` alone.

All current codec and publication consumers use the shared domain modules
directly. The environmental runtime's forwarding module is removed, and History
no longer depends on that runtime. The fifteen codec/recovery/publication tests
move with their implementation, preserving their bodies and allocation checks.
The supported `recording` and `history-commit` proof entrances follow those
owning targets and retain the original kernel/file/committed-History checks.

This cuts an application dependency; it does not qualify authenticated producer
acceptance/retirement, the separate preserved MCU draft caller, installed
recording or physical persistence.

Fresh qualification passes `cargo xtask prove environment history-commit`:
all fifteen moved recording checks run from the DHT package, optional publication
builds for Thumb/WASM, strict owning lint passes, and the existing real-file and
committed-History tests pass with direct shared imports. Kernel step-test helpers
are declared explicitly in the DHT and History dev-dependencies; neither package
relies on the removed runtime dependency to supply its fixtures. The normal
History dependency graph contains the shared DHT/snapshot layers and no
environmental runtime.

`cargo xtask prove environment history-target` and the surviving `appliance`
qualification pass, as do formatting, standalone lock preflight and evidence
retention. The lock changes add/remove local dependency edges and introduce no
new package versions. These are development-source/CPU/portable-build results;
Candidate, merged Integration and installed/physical acceptance remain distinct.

## Actual HTTP firmware caller, in development

The RP2040 `http-ap` diagnostic now keeps its prepared environmental Face with
the kernel-side publisher and gives HTTP readers immutable Shows through the
existing shared ShowMailbox. The former global mutable `PUBLICATION` is removed.
AP readiness remains separate service state; it grants no presentation custody.

Preparation admits one warming Show, one per bounded observation and at most one
freshness transition per observation: `2 * maximum_samples + 1` publications.
The Root supplies a separate finite custody deadline derived from the diagnostic's
sample count and period plus its existing freshness allowance. Producer clock
polling advances semantic freshness through the existing wait machinery. Stale
Shows retain the original values and provenance within custody; expiry returns
HTTP 503 instead of relabeling absent custody as stale data. An unchanged Face
revision neither consumes a new publication slot nor renews a lease.

Kernel completion drops its publisher. Radio/service failure withdraws through
its retained control. HTTP preserves a custody refusal across the existing
bounded socket close/reset/flush sequence, then terminates the service so that
withdrawal runs. Ordinary client failures and timeouts permit socket reuse only
after confirmed retirement. A request cannot mutate the upstream Face or choose
another publication owner.

The current CPU qualification passes all ten application HTTP tests and three
shared custody tests. The recurring caller measurement includes result decoding,
Face sealing, Show preparation, publication and rendering and observes zero
allocation attempts. This is finite diagnostic caller qualification, not a
resident product service, physical AP request/radio-failure evidence, general
retired-worker confinement, recorder acceptance or stable-release acceptance.

The complete `cargo xtask prove environment http` qualification, including strict
focused lint and shared custody doctests, passes. `cargo xtask prove environment
http-target` checks the no_std embedded library, and `cargo xtask prove dht11
build-http` builds the actual RP2040 caller and diagnostic ELF/UF2. Both pass;
no board was opened or flashed. Formatting, standalone lock preflight and the
evidence-retention guard pass. Reduced Face-feature builds retain their existing
unused-import warning, and the firmware build reports the dependency's existing
`proc-macro-error2` future-compatibility warning; neither is a new source failure.

## Ordinary Body residence integration, in development

The finite JSON and catalogue qualifications above do not exercise the ordinary
BodyKernel entrance. This slice connects selected State and JSON residence to
that existing Body execution path, with the original State Back, file format,
publication protocol and single execution kernel.

The IMAGE initializer retains the actual State directory descriptor, selected
JSON owner and exact checked Source/offer/configuration witnesses. Per-Play
preparation compares those witnesses before using the existing Backs. This
retained realization custody has a different lifetime from ReadyBacks' one-time
initialized-operation transfer. State and JSON Bases name distinct checked
preparation pools, and Body State storage requires explicit profile selection.
An authored reference or a serialized offer supplies none of that custody.

The initial profile admits one local partition with one fresh Body-lived State,
at most one selected JSON operation and one qualified optional-reference
constructor. State has an exact 1 KiB value bound; Current history is separately bounded
from one to sixty-four outputs per port, independently of Cord queue capacity.
Retained-State transfer, remote partitions and dynamic activation remain outside
this profile. Current-history exhaustion becomes a typed storage failure through
ordinary kernel cleanup; already committed State is not rolled back.

The selected State directory implementation pins its hashed child directory and
uses descriptor-relative file operations. Child/final symlinks refuse, and a
stale candidate hardlink is unlinked before exclusive creation. The existing
synchronized commit boundary remains authoritative.

`cargo xtask prove environment body-residence` qualifies the neutral ordinary
Body caller. `cargo xtask prove environment catalogue-body` separately uses the
unchanged application checkpoint and read-only Sources, decodes recovered
Current in a fresh process/Boot and independently reads the original catalogue
file. These are Linux CPU/file/process qualifications with explicit fixture
admission. Product CLI/resident recorder operation, genuine prior chunk
publication, authenticated producer acceptance/retirement, physical MCU
integration and stable-release acceptance remain separate unfinished gates.

Fresh current-source qualification: `body-residence` passes all nine regular
runtime tests and its explicitly invoked fresh-process helper, plus six focused
initialization/directory checks. The separately listed child helper remains
ignored in the parent census because the parent invokes it with its required
process inputs. The recurring Play intervals report zero allocation attempts;
this is calling-thread observation, not hostile-code confinement.

The current-source `catalogue-body` execution passes four regular checks and
its explicitly invoked fresh-process helper. It verifies the original catalogue
Source, same-Body recovered Current, independent immutable JSON readback, a
distinct Body's empty State, and refusal/precancellation preservation.

The existing `cargo xtask prove environment json-snapshot` qualification also
passes on this source, including the original finite selected caller, State
recovery/file checks and strict Std library lint.

Strict lint passes for both new qualification targets and the affected hosted
Make, Std offers and Linux snapshot packages. Formatting, all thirty standalone
lock preflights and the evidence-retention guard pass. These local results
precede Candidate admission and merged-source Integration.

Snapshot Host Call identities are shared by selected Text and JSON operations.
The Body dispatcher therefore selects a residence handler only for a node whose
actual provider it retained; errors from that provider return directly. Existing
Text operations keep their selected file handler. The `body-residence` gate also
runs the four existing Text publication/readback tests, including same-Body
reentry under a fresh Boot. The expanded twenty-check gate passes locally.

## Retire unused member-receipt fixtures, in development

The environmental runtime's optional `member-receipts` feature and the separate
`conduit-environment-host` package have no executable consumer on current `dev`.
Their only caller was the host package's seven synthetic file-binding tests.
This change retires that unused package, its exclusive fixture/lockfile and the
runtime's exclusive dependencies rather than extracting another membership API.

The retired compatibility formats are `joined-recorder@1/@2`, `joined-host@1`,
`observer-recovery-request@1` and `current-observer@1`. Current membership uses
Body's challenge/current-member machinery and the installed product's member
carrier. Those are independent production contracts; their checks do not promise
compatibility with the removed private-file/JSON formats or qualify recorder
acceptance and retirement.

The environmental HTTP package remains an actual RP2040 `http-ap` firmware
consumer and is preserved by this retirement. Its conversion to shared Show
custody and actual firmware-build qualification are recorded in the HTTP caller
section above; those checks do not establish physical operation.

Current-source qualification passes `cargo xtask prove environment source`
and `cargo xtask prove environment appliance`, including strict focused lint
and the surviving construction/sampling paths. The runtime also passes strict
all-feature library lint. Formatting, all twenty-nine remaining standalone lock
preflights and evidence retention pass. This is source/dependency retirement,
not an additional membership, recorder or physical acceptance claim.

## Explicit selected software metadata preparation, in development

The opt-in `offer-images` feature of shared embedded Make prepares current Wire
CapabilityOffer images for explicit selections against checked expanded gears.
It preserves selection order, exact configuration and current offer eligibility;
duplicate nodes, foreign contracts and invalid retention claims refuse. Expanded
JSON is bounded while serializing, and each document and retained collection has
separate expanded/image ceilings.

ESP32 Make's opt-in `source-definitions` caller consumes the existing checked
workset and an exact ordered entry/expanded-identity selection. It borrows the
original checked expansion and enforces collection ceilings across entries.
Neither package imports environmental application code or supplies default
application Sources, initialized providers, execution authority or firmware ABI.
The supported `cargo xtask prove environment source` entrance includes these
metadata preparations and their optional-feature boundaries.

This recovers only the selected-software/offer-image responsibility from
`0cbdcc5426064063600f22db422b67b7fb4140a9`. The old MCU compiler/runtime,
application driver selection, retained captures and physical equipment custody
are excluded. Actual MCU Source-to-factory execution, Root preparation funding,
installed recorder recovery and physical acceptance remain unfinished; metadata
size checks do not prove those contracts.

Current-source qualification passes the supported Source proof, including both
bounded writer tests, five selection/round-trip checks, the two new checked
workset caller checks and the owning packages' existing regressions. Both
packages pass strict all-target lint and optional-feature-disabled compilation.
The exact workspace shard feature-coverage guard, formatting, all standalone
locked dependency graph preflights and evidence retention pass. These local
metadata results precede Candidate admission and merged-source Integration.

## Application-owned preparation closure, in development

The authored appliance's fixed-kernel composition now belongs to the application
preparation module, rather than its kernel test. Make compiles the explicit
four-sample, 3000 ms Source with the ordinary planner and selected shared
implementations. Channel policy and reviewed fixed geometry remain application
choices; no environmental defaults enter the shared compiler.

`cargo xtask prove dht11 build-appliance` builds a separate RP2040 diagnostic
caller of that composition. Its code retains the actual Pico pulse provider,
independently issues current-Boot/Plan/Play possession for four operations, and
binds it while the complete verified Plan exists. The caller completes real
monotonic waits and capture requests through the existing kernel. USB output is
post-Play and is not required to start or pace the workload. Existing bench and
HTTP profiles retain their separate entrances.

The immutable Make material belongs to the independently trusted complete
firmware artifact. Deserialization and digests establish neither origin nor
native authority. Preparation verifies the complete Plan, retains opaque exact
placement pins, and retires the rich Plan before constructing software and the
kernel. Per-placement flash frames omit the duplicate expected semantic contract;
final transfer checks the original full pin against the initialized Back's
actual contract and moved configuration, then applies the existing exact owner
and one-time transfer checks. A changed frame refuses before factory allocation.
Late preparation refusal is terminal and promises no rollback.

The application prepares its audited effect-free software constructors in stable
largest-configuration-first order, placing every result at its unchanged lowered
node. Execution tables and native effects are not reordered. Replaced template
Boot strings stay inert through native binding and are retired with the Plan;
this prevents retained identities from fragmenting the reclaimed rich-Plan
storage. Canonical expression checks use the same complete encoder against
borrowed bytes, and canonical Kind output storage is reserved before temporary
program decoding. Neither optimization skips validation or changes canonical identity rules.

`cargo xtask prove environment appliance-memory` owns the 32-bit CPU
qualification. Its checkpoint passes all nineteen appliance-kernel checks, including
seven capture scenarios through rich Source, complete Make and consuming Make
callers, the full 960-event workload, and zero observed recurring allocations.
The fresh-Boot preparation trace also replays into the firmware's pinned
linked-list allocator at its unchanged 196 KiB capacity: peak allocator use is
198,620 bytes, leaving 2,084 bytes. Its independently counted requested-byte peak
is 197,524 bytes. The CPU fixture follows native-owner-first construction and
boxed staging, with the real issuance policy and a deterministic fixture key.
This is CPU ABI/allocator evidence, not Cortex alignment/stack, PIO/DMA timing,
physical wiring, installed execution or hardware acceptance.

The supported appliance qualification includes the compact custody/refusal,
canonical encoding/storage, Source/Plan, sampling and no-default-feature checks.
Final source lint, build and integration qualification remain separate gates.
Authenticated recorder acceptance/retirement and recovery, live producer
membership, physical operation and accepted release remain unfinished.
## Authored catalogue matching, in development

The application keeps its pending-generation/catalogue relationship in
`bodies/environment/profiles/catalogue-match.conduit`. It uses the existing
checked record, optional, conditional and exact ResourceRef equality operations;
there is no environmental Kind registration, native factory or product compiler
dependency on the Body. A matching result preserves the original pending facts.
An absent or different catalogue and invalid finite sequence facts do not match.
Valid gaps retain their original range and sample count; matching does not turn
them into a claim that every intervening observation exists.

This is an application law, not a commit receipt or producer acknowledgement.
Its supplied Current must still come from the actual selected State, and its
pending facts must still belong to the retained producer generation. An actual
caller must validate the catalogue against genuine chunk publications,
authenticate the exact returned payload under independent current authority,
and perform producer-owned retirement and fresh-process recovery. The law alone
does none of those things; it has no replay, storage or authority state.

The existing `cargo xtask prove environment catalogue-source` entrance owns
the checked/expanded/prepared-expression proof. Installed recipe admission and
the authenticated producer path remain open under #6465.

Fresh qualification passes all seven existing checkpoint checks and all three
matching-law checks, including exact original facts, absent/foreign references,
metadata aliases, singleton and gapped ranges, maximum-u64 boundaries and
allocation-free prepared execution. Strict lint of both test targets,
workspace/application formatting and evidence retention pass. These are
Source/prepared-expression results, not installed catalogue or producer proof.

## Actual catalogue State-to-law handoff, in development

The real selected-IMAGE catalogue run's complete initial and post-commit Current
frames feed the authored catalogue-matching law. The CPU Root uses a prepared
record composer to copy the actual Current Type and value node unchanged into
the law's candidate envelope. The pending-generation facts remain independently
supplied fixtures; the test does not replace Current with a reconstructed
reference or claim that those fixtures came from a real producer.

A second ordinary Body/Wake/Plan executes that Source through BodyKernel on the
same Body. This second Play uses the existing non-IMAGE path and its exact
planned generic expression offer; it does not extend the selected-IMAGE funded
recipe catalog. The existing allocation measurement covers the first selected-IMAGE
Play; this proof makes no whole-Play allocation claim for the non-IMAGE path.
The handoff between Plays is explicit Root orchestration, not
an invented Cord between independent Plays or an implicit Current-to-Value
coercion. Empty Current does not match, actual committed Current preserves the
pending facts, and an unrelated prospective catalogue cannot replace that
original Current to force a match.

This extends actual file/State output into the authored law. Prior chunk
publication, catalogue-to-chunk validation, producer/member custody,
authentication, replay protection, retirement and fresh-process recorder
recovery remain open. Existing fresh-process State readback remains its own
proof; it does not establish this complete recorder path or a selected-IMAGE
second Play.

Fresh `cargo xtask prove environment catalogue-body` qualification passes all
six regular checks and the explicit fresh-process State recovery child, followed
by strict owning-target lint. The two new checks execute the actual initial and
committed Current through the later Body Plays; the existing four checks retain
their original selected-residence, failure and recovery obligations.

## Stored recording to catalogue and law, in development

A separate native CPU cohort seals a shared DHT recording chunk containing
available quantities, an explicit capture timeout and a sequence gap. The
application's `chunk-checkpoint.conduit` uses the existing generic JSON snapshot
Back and a distinct Body-lived chunk-reference State. The returned reference
comes from actual committed Current. An independently selected read operation
then reads that stored chunk; exact bytes, original context, quantities, timeout,
order and gap are validated before catalogue publication. The catalogue contains
that returned chunk reference, and its actual committed State output reaches the
existing authored law in a later ordinary same-Body Play. Pending facts derive
from the validated chunk and independently retained synthetic context.

An occupied-slot case attempts different valid chunk bytes at an already
occupied immutable reference. It requires the existing typed failure, no new
Current event, unchanged committed files and actual recovery of the old
catalogue seed. Failure may terminate before initial Current delivery; any
initial value that does arrive must still be the old chunk reference. This
negative case validates encoder bytes during setup instead of repeating the
positive case's independent read Play. It retains the failed lifecycle and real
recovery while staying within the existing finite biography bound. The initial
five-Wake attempt was refused before its recovery Play with sign-capacity
exhaustion; no bound was raised and no history was rolled back.

These are actual generic snapshot/file/Body execution paths over synthetic
acquisition and CPU admission fixtures. They do not use or fabricate a DHT
publication observer, qualify the separate selected Recorder Back/producer
binding, authenticate an acceptance or retire a producer generation. Independent
readback is proved in the positive case, not inferred for the occupied-slot
setup. Non-IMAGE matching keeps its prior allocation-proof limitation. Physical
capture, authenticated acceptance/retirement and complete fresh-process recorder
recovery remain open.

Fresh `cargo xtask prove environment catalogue-body` qualification passes eight
regular checks and the explicit fresh-process State-recovery child, followed by
strict owning-target lint. The two recording checks include the actual stored
chunk readback/catalogue/law path and occupied-publication preservation. The
existing first-Play allocation checks remain active; later non-IMAGE matching
retains its stated measurement gap. Formatting passes.

## Fresh-process stored-recording chain, in development

A further CPU qualification connects the actual chunk/catalogue publications
above to a fresh process and independently initialized Boot. The parent drops
its prepared Hosts, Backs, Body and pending-generation values before starting
the child. The child's selected read Play obtains the same Body's durable
catalogue Current and its original immutable catalogue file. The file selection
uses the parent's committed-reference witness; the independently recovered
Current must equal it. Its reference Fore has no cord into the seed. The actual
catalogue bytes supply the chunk reference
for a second independently selected read; the original chunk bytes, context,
quantities, timeout and gap are validated before rebuilding pending facts.
Those facts must equal the parent's retained canonical assertion. The complete
actual Current frame then feeds the ordinary authored matching Play on the same
Body. Every original file remains unchanged through recovery and matching.

The initial longer chain encountered the existing finite Body sign limit.
The fixture now retains the actual workload transitions and complete terminal
Wakes through the existing biography APIs. Before child preparation, it seals
completed Wakes into digest-linked archive segments and synchronizes those
segments with their active evidence in one atomic checkpoint. It reloads and
validates that checkpoint before passing on the compacted Body. The child
validates the archive chain and appends its genuine read/matching lifecycle
in memory. This preserves the existing sign bound, Body identity and State
identities; it neither discards history nor introduces an execution kernel.

The focused parent and explicitly invoked child checks pass. This extends
fresh-process CPU/file/Body evidence to the stored-recording chain; the original
unchanged read-only Source recovery remains separately checked. Acquisition,
original producer context, storage grants and membership remain fixtures.
It does not implement an installed recorder ingress, authenticate a return,
retire a producer generation or establish physical or accepted-release proof.

Current-source `cargo xtask prove environment catalogue-body` passes all nine
regular checks and both explicitly invoked fresh-process helpers, followed by
strict owning-target lint. The two child helpers remain ignored in the parent
census because their parents supply the required process inputs. Formatting and
the evidence-retention guard pass. The separate shared Body-residence gate
also passes its nine regular execution checks and explicit recovery child,
six initialization/directory checks, and four existing Text publication/read
checks for the preparation-helper extraction used by this fixture.


## Retire the standalone history renderers, in development

The fixed HistoryGraph, its direct HTML/native renderers and the static preview
example/browser proof have no production caller. They are removed after their
remaining tests move to the existing shared quantity-series contribution,
PreparedQuantitySeries and ordinary NativeFaceScene. The retired
`history-preview` and `history-browser` entrances do not stand in for the
separate actual Owner/Mask browser route. The package guide documents the
current-source Handbook prerequisite and that existing route.

The adapter still owns ordered recording interpretation and current/history
contributions. Complete 64-observation and explicit tail/outside counts, exact
quantities and unavailable outcomes, independent producer Boot axes, real-file
readback, original commit observers and refusal preservation remain tested.
Plot omission remains separate from removal of retained readings. ConduitOS no
longer carries its unused environmental runtime dev-dependency.

The three native history custody tests now feed the real ordinary renderer's
series pages into the production compositor. Both temperature and humidity
reach actual retained CPU pixels, with unavailable observations and gaps left
unplotted. Display loss still withdraws the prepared Show, and another Face
revision's scanout acknowledgement cannot complete it. This replaces the
renderer input, not those lifecycle obligations or the compositor implementation.

Current-source `history`, `history-commit`, `history-native`,
`history-shared-native` and `history-target` supported gates pass, including
owning strict lint, all three compositor cases, seven shared native cases and
WASM compilation. These are local deterministic/file/compositor results. They
do not qualify two genuine producer Hosts, freshness expiry, configured Looks,
authenticated recorder acceptance/retirement, physical scanout or stable release.
The ordinary full64 Owner/browser evidence remains a separate recorded gate.

## Explicit installed Owner residence, in development

The existing selected State/JSON residence now has a foreground product consumer.
`conduit host service configure … --residence-source …` checks the explicit Host
and workset Source with Make and retains their exact IMAGE. `conduit body own`
then keeps the original initialized State directory and JSON provider custody
through ordinary Body planning and execution. Generic ResourceRef/JsonText
meanings are available to the product checker; their presence grants no storage
or initialized Back. This finite Linux profile admits one Body-lived optional
reference State, its selected JSON publication and the reference constructor.

The foreground owner's `residence-run` publication request accepts an optional
`expected_current` condition. Use `"absent"` to require an uninitialized State.
To update a reviewed value, pass `{"exact":[...]}` with the complete byte array
from the previous `committed_current` or recovered `initial_current`. The
`reference` field alone omits the optional wrapper. A delivered `none` value
does not by itself prove absence of a stored generation. Exact comparisons
require 1 to 1024 bytes. Omission preserves the existing unconditional
operation. Explicit null, unknown conditions and conditions on read-only
requests are refused.

A stale comparison refuses preparation before publication. Re-read Current
and review the proposal again before submitting a new conditional request.
Matching the predecessor grants no authority and does not guarantee a commit.
Check the terminal result and the committed Current. This guard covers the
single selected State and cannot coordinate multiple independent stores.

An explicit stopped publication-to-readonly transition preserves the exact State
identity, Type, initializer, bound and selected State/timer equipment. It prepares
a genuinely fresh Host Boot and checks the new ordinary Plan before publishing
selection, complete workset Sources, same-Body biography, archives and prior
execution custody through the existing Owner journal. Startup's exact Source pin
remains intact. Configuration recovers a pending journal before validating a
potentially stale installation binding; the installation's separate 64 KiB
reader frame is enforced before journal publication.

`cargo xtask prove environment residence-owner` passes six named public CLI
cases using the actual release-sized executable and synthetic release/admission
metadata, plus a focused installation-growth refusal test. They cover exact
publication, occupied-generation preservation, neutral readonly recovery,
Source/reference/State/root refusals, same-Body recovered Current under new Boots,
retained execution history and interrupted tuple/Source-inventory replay. Strict
Conduit binary/test lint and compilation of all test targets pass locally.

The result preserves the kernel's actual terminal/failure/cleanup facts. Its
owned output-observation stop is distinct from a deadline; a returned storage
reference is not authenticated producer acceptance. A failed occupied publication
can leave one unselected candidate while preserving published bytes and State;
that is not a cleanup-success claim. These are local Linux CPU/file/process
results, not Candidate, merged-source, accepted-release, general resident-service,
physical producer or authoritative producer retirement qualification.

## Installed member and Recorder checkpoint, 5 December 2026

The development tree includes the installed member cohort entrance, selected
protected Cords and the explicit member-local clock peer selection. The Owner
retains the selected Plan and verifies each member's preparation before Commit.
Member delivery and release retain exact execution evidence. The Owner keeps
original custody when a terminal or release reply remains uncertain. See
[#7244](https://github.com/dancxjo/conduit/pull/7244) and the wire-compatible
startup selection lint repair [#7250](https://github.com/dancxjo/conduit/pull/7250).

The selected Recorder Back verifies the original member's attributed generation
against the installed IMAGE. The Owner retains the signed acceptance in the
same execution journal as the terminal receipt. After a committed receipt, the
software recovery fixture reopens the Owner and producer on fresh Boots,
verifies the original acceptance for the exact generation and checks the
producer's retained retirement. The producer refuses retirement when the
generic JSON publication supplies no selected Recorder evidence. See
[#7247](https://github.com/dancxjo/conduit/pull/7247).

The remaining installed proof must start with an admitted sampler and exact
acquisition time, carry its sealed generation through the authenticated member
Line, exercise commit, acceptance and producer retirement, and resume across
fresh Boots. It must cover the interruption between the Recorder's storage
effect and the Owner's terminal journal. A bare on-disk chunk cannot establish
the Recorder's committed kernel step or authorize retirement. Complete the
same checked history graph on browser and native Masks with independent
producer identities, gaps, staleness and units before retiring the earlier
proof routes. These checkpoints cover software evidence. Physical acceptance
remains open.

## Recorder recovery qualification, in development

The Recorder recovery implementation has passed local software qualification
through `cargo xtask prove environment recording-installed`. The selected Linux
Host retains the exact producer Host, Boot, Plan, Play and sample count in its
configuration. The test initializes the Recorder from that retained selection
on a fresh Boot. The producer residence retains the sealed generation before
signing, and the Owner retains its issued challenge before returning it.

For first publication, the proof runs the authored sampler under the exact
producer Host and Boot with a simulated pulse provider. The checked kernel
commits the observation, and the producer seals it under that Plan and Play
before the installed route sends it over pinned TLS. The recovery cases
start with a kernel-committed capture timeout under the same exact producer
selection. They preserve its Boot time and unavailable disposition through
a signed payload that never reached the Owner and a Recorder effect that
committed before the Owner journal. A fresh Recorder Play can reconcile the exact retained
snapshot under its current admitted storage binding. The Owner signs and
journals acceptance after that Play commits. The test also refuses a producer
retirement write, reopens the byte-identical pending generation in a new
process, and retries the same journaled receipt with unchanged Owner execution
history. `--conduit-bin` exercises the release CLI for configuration and
explicit member return. A separate process confirms the original generation
retired and refuses a different reference. Receipt replay resolves the
original signed attempt across the current execution index and its selected,
verified archives. The archive recovery case publishes a real signed
acceptance, places it in a verified archive, and checks that a fresh
producer Boot retires the original generation over pinned TLS without
adding a new execution receipt. Corrupt archive data or an ambiguous match
refuses recovery before another Recorder Play can start.

After pinned-TLS publication and retirement, the proof reopens that exact
Recorder file through the ordinary selected History Source on a fresh Boot
of the Recorder's Host. The initialized worker retains the original producer
Host, Boot, Plan and Play from the checked recording. Selecting a different
producer Boot refuses initialization. Both attempts preserve the Recorder's
files byte for byte. With explicit workset approval supplied by the test, the
retained Body runs the History Source and publishes the original producer
identity, sequence, Boot clock and typed quantities in its Face. The native
CPU scene and authenticated browser CPU runtime consume the same Face. The
browser returns its Show acknowledgement over the planned Line.

`cargo xtask prove environment recording-committed-browser HANDBOOK-PACKAGE`
continues that one-producer proof in pinned Chromium. The CPU browser leaves
and its admission window closes before the ordinary control actor serves the
same retained Body. A fresh WASM Host joins over its own authenticated Line,
starts a new History Play through the control actor, and receives the current
Face and an accepted Show. The proof checks the original producer context,
sequence, Boot clock and displayed quantities against the CPU proof.
Leaving the browser withdraws its current Part without stopping the active
History Play. The owner then Lulls explicitly, as fresh-Boot admission
requires a Lulled Body. Reloading returns the same browser Host and Part
under a new Boot. A new History Play presents the same committed recording,
and the Owner accepts a distinct Show before ordinary Lull.

A separate software proof runs the checked sampler Plan through the kernel
with a simulated pulse provider. It checks the admitted request identity,
captures simulated Boot time at acquisition, and seals the committed
publication under the exact producer Plan and Play without allocating at
append. The geometry refusal produces no acquisition time and cannot seal
a recording. The authored appliance test also exercises repeated acquisition.
A second pulse can become dispatchable before the prior publication commits.
The sampler leaves that request in its admitted kernel slot until its one
acquisition record is consumed by the committed publication. Other Host
Calls remain eligible. The Pico diagnostic uses the same bounded handoff.
The returned acquisition borrows the exact committed publication, so the
recording caller appends the checked value and its paired Boot time together.
The recording proof also seals four successive publications from the actual
authored appliance kernel. It checks the original Plan and Play, each sequence
and Boot time, and the distinct sample dispositions without allocating during
Play. Geometry refusal produces no sealed generation.

The shared series proof composes two independently configured producer
histories with overlapping sequences and different Boot clocks. It checks
that a foreign generation refuses without consuming a slot, each series
retains its own failure and gap, and unit changes preserve source quantities
and time coordinates.

The remaining production qualification starts with the installed sampler's
admitted capture and Boot clock, binds that producer to the planned member
Cord, and follows the retained recording into ordinary browser and native
Masks with independent producer identities. The existing Pico diagnostic
build exercises compile-time composition. Physical acquisition, physical
retirement qualification, and accepted release evidence remain open.
