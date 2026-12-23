# Bounded ONNX import preparation (development)

`onnx_metadata::inspect_onnx` examines supplied immutable bytes during preparation.
`imported_onnx::ImportedOnnxResource::bind` retains an existing
`AdmittedModelResource`, including its immutable storage, signature and admitted
read grant. Neither operation opens a path, contacts a network, downloads a model
or invokes an inference provider.

The ONNX wire field reference is
[onnx-ml.proto at 18a4972ac6482703dc105de8ade85574207bd241](https://github.com/onnx/onnx/blob/18a4972ac6482703dc105de8ade85574207bd241/onnx/onnx-ml.proto).
The parser is a bounded metadata reader, not a general protobuf implementation
or an ONNX operator/type/topology checker.

## Identities and bounds

The graph SHA-256 identifies raw file bytes. Existing model content and resource
descriptor identities retain their own domain-separated meanings. The computed
sidecar identity binds the admitted resource descriptor, graph SHA-256, semantic
signature identity, graph name and ordered mappings in both directions.

Graph-local names map explicitly to existing `ModelSignature` ports. Local model
names do not become universal semantic port names. Input and output counts must
match exactly and every mapping is unique within its direction. Graph-required
inputs and all outputs remain required; the held optional-input extension below
admits absence only for inspected dynamic-optional inputs. A matched port has one
exact dtype, rank and finite dimension envelope.
Fixed graph dimensions require that exact dimension in the semantic signature;
symbolic dimensions use its finite bounds. Repeated symbols require consistent
bounds across inputs and outputs. `validate_named_inputs` and
`validate_named_outputs` additionally check actual dimensions against the
semantic signature and require shared symbols to have one actual size across
the corresponding input/output values. These are preparation validators.

Preparation defaults to 16 MiB of graph bytes. A caller with an explicit
inspection budget may supply it to `ImportedOnnxResource::bind_with_inspection_budget`.
Operator inspection uses the same immutable admitted bytes. This grants no
execution resources. Other limits remain eight operator-set imports,
32 total input/output ports, eight dimensions per port and 128 UTF-8 bytes per
name. Each visited protobuf message has a 65,536-field traversal limit; nesting
depth is fixed by the supported schema paths. All preparation allocations are
bounded by these limits. There is no Play implementation in this component.

The initial profile accepts dense i8/u8/i16/u16/i32/u32/i64/u64/f32/f64 tensor
ports. An explicitly declared empty shape is a rank-zero scalar: exactly one
element, zero axes and exactly its dtype width. An absent shape remains unknown
and refuses. Unknown dimensions, zero dimensions, string/bool/half tensors, sequence/map/sparse/opaque port types,
multi-device node configurations, sparse initializers, training graphs and
local functions refuse. Every top-level initializer is inspected for external
storage. Named attributes admit typed floats, integers, byte strings, lists
of those primitives and single inline tensors. Numeric lists share a limit of
65,536 elements per attribute across packed and unpacked fields. Inline tensors
receive the same external storage checks as initializers. Nested graphs and
other tensor carriers refuse. No external data is
opened, including otherwise valid relative paths.

## External initializer preparation (#5219)

On targets with pointer atomics, `onnx_metadata::external::materialize`
accepts an admitted model and up to 32 ordered, independently admitted
immutable tensors. The caller pins the raw SHA-256 of the original model,
each tensor and the expected standalone model. Supply one whole tensor per
unique location label and initializer name. Labels are single ASCII names.
No path, network, offset, range or extra metadata is resolved. Attributes and
nested graphs receive no external-data exception.

The initializer's element type and concrete dimensions must match the held
tensor. Preparation sizes the rewritten graph before allocating its output.
The explicit byte limit, capped at 16 MiB, applies to the input model, total
weight payload and output model individually. The original resources remain
held by the caller. Unchanged wire fields are copied verbatim. Replaced
initializers drop the external reference and storage flag and append raw
tensor data. The enclosing lengths use minimal protobuf encodings.

The returned bytes pass ordinary metadata inspection. They have their own
identity and require fresh model admission, signature and sidecar checks
before provider selection. The original grants confer no execution rights.

## Proof boundary

Data owns one bounded `NamedTensorBundle` over existing `TensorValue` values.
Names, dtypes, dimensions, axis roles and content/resource descriptors retain
their existing owners. Model signature validation matches semantic port names;
sidecars translate those names to checkpoint-local graph names. Canonical Native
encoding retains the bundle order and is subject to Core's 262,144-byte encoded
value bound, independently of the model file byte bound.

The `model/infer` Fore uses this carrier in both directions and a required typed
semantic `ModelSignature` startup parameter. The ordinary catalog and planner
match the signature and admitted execution properties. Checked Source contains
no provider, artifact path or device selection. The former single-tensor
invocation surface has been migrated to canonical named bundles.

`PreparedModelInfer::prepare_imported` retains imported model custody. An exact
Back profile binds the checkpoint, graph/signature/sidecar identities, runtime,
artifact and execution profile, IR/opset ranges and supported operator names.
Admission occurs before provider loading. Operator names alone do not establish
arbitrary graph semantics: the initial reference fixture Backs accept only their
exact checked graph identities. Produced replies retain the admitted runtime.

The selected Plan contains a bounded native inspection property with the real
model Gear's semantic-to-graph port correspondence and selected checkpoint/Back
identities. Its reader checks the selected realization. This is inspectable
Plan data; a rendered Patchbay presentation is not established by these tests.

The imported Add/Sub fixture executes multiple named inputs/outputs through
checked Source, Plan and the production kernel. A separate imported Identity
fixture executes bounded symbolic widths one, two, then one, with exact output
bundles and unchanged kernel value capacity; width three refuses. Wrong graph,
sidecar, signature, operator/opset profile, runtime, shape and memory cases are
covered at their owning boundaries. The supported model-inference suite passes
57 tests across 21 targets at executable source
`996cefe6e85c2991f51a773cfcad5b2494d21bd4`.

This is held, unmerged preparation for #5219. Its original portable scope still
needs acceptance of the rank-zero scalar prerequisite, optional/model-defined inputs
and a numeric finite-only policy when required downstream. Approved external
file admission and rendered Patchbay inspection also remain unsupported here.
The initial profile refuses external tensor references without opening files.
Actual ORT realization remains separate #5220; fixture execution does not prove
ORT execution, current-source CI/Integration, publication or whole #5219 closure.


The #6210 rank-zero prerequisite extends the existing Tensor/ModelSignature
contracts and expands their finite axis bounds to 0..=8. A scalar's empty shape
has an empty product of one element; it is distinct from rank one of length one.
The raw tensor codec, canonical Native bundle and borrowed view check the same
exact dtype width. Checked-in I64 and F32 Identity graphs and authored Source
exercise the ordinary imported preparation and selected Plan inspection in
`model_infer_onnx_scalar`; focused scalar storage and refusal cases accompany
those fixtures. The supported model-inference suite passed 68 tests across 24 targets at clean
Source `9cacd3ca8d8ae486112ba81d1f35b692c25505f1`; the source-bound receipt is in
`docs/audits/evidence/rank-zero-imported-model-20261021`. CI/Integration/merge
remain delivery gates.

The #6302 development candidate adds an explicit `numeric_policy` to each
canonical model tensor constraint: `ieee` preserves existing floating encodings and `finite_only`
requires actual finite F32/F64 values. The policy participates in signature and
selected Plan identity. Shared owned and borrowed validation checks inline values
without rewriting payload bytes; finite-only floating resource descriptors refuse
as unverifiable, rather than opening data or inferring finiteness from a digest.
Integer encodings are finite by construction.

The supported model-inference suite passed 78 tests across 26 targets at
`cbc66b635de725b20e220f5265207f49b49bf275`, including real checked Source, Plan
and Play plus provider-effect/output-publication refusals. Focused strict Clippy
passed at `c65e91c1770d13097ad716a8ab44b6ec48539c04` after two test-only error
assertion style corrections; production objects are unchanged from the full
suite. The refreshed delivery retains those implementation objects. Relevant
Candidate/Integration and merge remain delivery gates. This child does not close
the parent's optional-input, external-data or rendered-Patchbay acceptance gaps.

## Optional-input preparation (#6312)

The importer inspects genuine dynamic optional tensor inputs
only with ONNX IR 8 or newer. Graph-derived presence must match the canonical
model signature exactly. An absent optional input is omitted from the existing
named bundle; present values retain the same tensor checks. Owned and borrowed
symbol tables bind only actual values in the current invocation, and output
names remain mandatory. Nested optional types and optional outputs refuse.
Execution requires explicit values for required inputs. Preparation can
materialize graph defaults as described below. External references must first
pass the separate external initializer preparation and standalone admission.

All possible input maxima still participate in preparation admission. A zero-byte
actual inference invocation is allowed after that admission; other compute
operations retain their existing positive-input rule. Positive offer capacities,
queue item limits, model/output/working-memory bounds and selected Back identity
remain checked. No new provider authority or Core Option carrier is introduced.

Two immutable Identity fixtures have exact graph-hash-bound Backs: one projects
the required input while ignoring an unused optional hint, and the other returns
an inline constant with both graph inputs optional. Prepared tests cover ordinary
Source/Plan/Play, absent/present/absent and empty/present/empty invocations,
pre-effect refusals, current symbols and allocator effects. They are registered
in `cargo +stable xtask check model-inference --locked`.

The supported suite passed 93 tests across 30 targets, with zero ignored, on
prepared source `330e05561829aed05511e8bebcaa47c200c648bd`; focused strict Clippy
also passed on that source. The [retained proof packet](https://github.com/dancxjo/conduit/tree/7fe3e427aebcd10d67f89dfb51fe521d45e36bb3/docs/audits/evidence/model-optional-inputs-20261023/330e05561)
includes the actual test executables, logs, receipts and earlier failures.
The refreshed delivery preserves the feature code; Candidate and relevant
post-merge Integration remain required on the delivered source. No ONNX checker,
ORT execution, rendered Patchbay proof or parent #5219 completion is claimed.

### Staging a large tensor output

`PreparedTensorGenerationStore` reserves a fixed number of payload slots
before execution. The owner budgets the full slot count times the maximum
value size, plus metadata. The total retained-byte limit separately bounds
publication. Use a distinct namespace per residence. The store has no file
resolver, reader grant or cross-Host transport.

Staging copies whole elements into the next unpublished slot and computes
the tensor digest, item count and version from the actual result. After
request, runtime and shape-symbol checks, the caller supplies the canonical
output bundle and that candidate to
`PreparedModelTensorIo::publish_tensor_output`. It accepts one staged
resource alongside inline outputs. A failed check or cancellation before
publication leaves the version unreadable. Published versions remain
immutable until the store is dropped. Full storage refuses another result.

For one resource output, `PreparedTensorGenerationOutput` prepares the port,
dtype, axes and maximum shape once. Only the trailing dimension may vary.
Each write binds the staged reference and digest, then checks the complete
canonical descriptor against the actual extents. Writing grants no access
and leaves publication to the checked caller.

For a known output extent, `PreparedTensorGenerationStore::stage_with`
lets a producer fill the unpublished byte slot directly. The store checks
capacity and whole elements before calling the producer. The producer must
report the exact number of bytes written. Cancellation, a short fill or
an overreported extent leaves the slot unpublished. A subsequent fill sees
zeroed bytes. The byte slice promises no native tensor alignment. The owner
still checks the descriptor and numeric policy before publication.

For fragmented delivery, `begin_fill` checks the complete extent before
the first read. Each `fill_next` call offers at most its byte budget and
calls the producer once. Only reported progress updates the cursor and
the incremental content digest. The caller decides whether to yield on
pressure or drop the fill on cancellation, EOF or provider loss. A fill
may span partial elements. Only an exact total can become a candidate.
Model validation still independently verifies the completed payload and
its numeric policy before publication.

The Unix test sends 118,784 bytes through a socket pair in 4,093-byte
fragments with a 1,601-byte read budget. It checks pressure, exact message
boundaries and allocation counts. This exercises the storage API with a
real nonblocking reader. The native worker protocol still uses small
fixed frames.

The tests use synthetic F32 payloads of 29,696 and 20,992 samples. The
allocation probes cover staging through descriptor construction, validation
and publication, plus subsequent lookup. An independent owned encoding
outside the probe verifies byte equality. This local storage path does
not yet supply a native ORT output buffer or an installed speech route.

### Preparing a read for one local model input

A std Host owner can call `PreparedModelInfer::with_input_generation`
during preparation with one input port, an immutable store already in its
custody, and one complete encoded reference. The store must contain that
published generation. The binding lives for this preparation and is required
on every invocation. An inline replacement, a different version with identical
bytes or an unbound resource cannot select a read. Retirement releases the
store after unloading the provider.

The receiving Fore validates the declared shape, exact contents and numeric
policy before calling the adapter. `ModelComputeInvocation::input_bytes`
borrows only the selected port's bytes. Neither the store nor a lookup handle
enters the worker. The native CPU and linear F32 providers use this path.
The owner must separately admit the retained storage. This local binding
does not select a remote provider or convey authority over a Line.

### Checking tensors already in custody

`PreparedModelTensorIo::validate_outputs_with_resources` checks an output
bundle alongside borrowed payloads that the caller already holds. Each
resource-backed output requires one matching port and the complete encoded
reference, including its version. The validator checks the declared extent
before hashing the bytes and applies the port's numeric policy to the same
slice. It rejects missing, extra and duplicate bindings. Inline outputs
continue to use their own contents.

At a receiving Fore, `validate_inputs_with_resources` applies the receiving
signature to the same immutable generation. Bind each `ModelTensorResource`
by the input port name and keep the original encoded reference intact.
Even an IEEE input requires its bytes and exact version. A finite-only
input rejects a non-finite value that an IEEE producer was allowed to emit.

Neither check opens files or grants access. A Host must independently
admit the storage and keep the exact version alive through use. A descriptor
alone still cannot establish finite floating-point contents. This check
does not implement an ORT session or transfer ownership of output storage.

### Completing an unpublished output in the hosted adapter

The optional `Staged` terminal lends the Host one unpublished tensor
generation alongside the model execution and its named output port.
The Host checks the pending request, model, runtime, input, descriptor,
actual contents, shape relationships and destination capacity before
publishing the generation and copying its descriptor into the result slot.
Any refusal drops the candidate. Plain `Produced` supplies no resource
bytes and still refuses a resource descriptor alone.

This commits storage at Host Call completion. A later consumer still needs
a grant and an owner that retains the version through use. Neither consumer
delivery nor playback follows from storage publication. The large-output
Play in `model_infer_pending` uses a synthetic provider with 29,696 F32
values to exercise this boundary independently of native worker support.

## Inspecting graph-input defaults (#5219)

For IR 4 and later, a dense initializer named by a required graph input can
supply an inline `raw_data` default. Inspection records its concrete dimensions
and raw SHA-256 separately from the graph input declaration. It checks the
element type, rank, fixed and repeated dimensions, and exact byte count.
Binding applies the semantic input's axis bounds and numeric policy.
`ImportedOnnxResource::input_default` looks up a semantic input name through
the checked sidecar and borrows the exact little-endian bytes from the
admitted model. An ordinary weight or an output constant has no such binding.

A graph default does not make a tensor into an ONNX optional value. The
required input still needs an explicit value for every invocation. A supplied
value can use any shape the signature and current invocation permit. Its
symbolic dimensions are not pinned to the default. This profile declines
typed-field defaults, segmented data, and defaults on optional inputs.

During preparation, callers can opt into `prepare_inputs_with_defaults` with
a total byte budget for copying initializer data. Supplied values take
precedence, including invalid ones. Missing inputs with verified defaults
acquire the declared semantic name and axis roles, the concrete initializer
shape and the original little-endian bytes. Each copy must fit inline storage
and the remaining cumulative budget. The completed bundle passes ordinary
input validation, including shared symbols across supplied and defaulted
values. A missing required input without a default still refuses. The
execution signature, normal validation and Host Call remain unchanged.

### Inspecting an executed default in Patchbay

`cargo xtask check model-inference` includes a non-speech Add/Sub checkpoint.
The fixture admits the external tensor for graph input `y`, then independently
admits the standalone graph. Its caller supplies `left = 2` and budgets four
bytes to fill `right = 3`. Changed weight bytes, a different standalone digest
and a three-byte default budget must all fail before creating the provider.

The ordinary Std Play must deliver `upper = 5` and `lower = -1`. Patchbay
receives the expansion and Plan used for that Play. The linear Plan view
must identify the graph, descriptor, sidecar, signature, admission and all
four bounded port mappings. This CPU fixture uses a reviewed Add/Sub Back.
Installed ORT execution has a separate proof.

## Native output larger than inline storage (#5220)

The pinned CPU Expand profile exercises the generation boundary with a real
graph. The fixture in `targets/std/tests/fixtures/model-expand-f32.onnx`
has one scalar F32 input `x`, an INT64 shape initializer containing 29,696,
and one Expand node producing `y` with 29,696 F32 features. Both semantic
ports require finite values. The profile admits only the pinned artifact
and exact signature.

Preparation reserves 118,784 bytes per admitted call for immutable outputs
in addition to worker and reply storage. The parent checks the complete
reply against the input before acknowledging it. Completion publishes a
generation and returns its descriptor through the ordinary named output.
The store belongs to the prepared provider. Before installing it, the
preparing owner can delegate a local reader with
`prepared.output_reader("scalar")`. Given the encoded resource reference,
`reader.read(&host, &reference)` borrows the published bytes for that
version. The borrow keeps the Host from advancing until the consumer
finishes. A reader keeps only the port identity alive. A new preparation
of the same model requires a new reader even when the descriptor matches.

A local reader cannot fetch a remote generation, inspect an unpublished
candidate, retain access after teardown or stream partial waveforms.

On a configured Linux x86-64 CPU Host, `cargo xtask check model-native-inference`
checks the retention grant, two distinct output digests and versions, the
parent allocation probe, and refusal without output beyond the call budget.

### Nested graph diagnostics

A graph-valued node attribute stops metadata and operator inspection with
`NestedGraph { node, attribute }`. Both positions start at zero and count
only nodes in the outer graph and attributes within that node, in wire order.
This includes both singular and repeated graph payloads. Inspection stops
before traversing the nested bytes. No partial operator inventory is eligible
for provider selection. The refusal identifies the first such payload reached
during inspection and makes no claim about the validity of its contents.

The opt-in `inspect_onnx_with_branches` preparation API inspects both arms of
single-output, standard-domain `If` nodes and returns the combined operator
inventory with the outer metadata. The 4,096-node limit includes the outer
graph and every arm together. Each arm must be named, nonempty and flat,
with one typed tensor output. The two element types must agree. Branch-local
inputs, initializers, sparse data and further graph attributes are refused.
Captured outer values and inline tensor attributes use the existing envelope.

This inspection does not establish topology, rank agreement, runtime buffer
bounds or execution eligibility. In particular a conditional squeeze can
change rank. The ordinary resource binder still requires the flat profile.

An owner can explicitly choose `ImportedOnnxResource::bind_with_branches`
under the default byte limit. It keeps the existing resource and signature
checks and binds the combined operator inventory to the imported resource.
Its sidecar identity uses `model/onnx-bounded-if-signature@1`, so even a flat
graph inspected this way needs a separately reviewed checkpoint. Exact Back
admission checks the opset domain and operator allowlist for both arms.
This does not extend the installed native worker's set of eligible layouts.
