# Native named-inference Back (#5694, #5696)

The optional std/Linux x86_64 glibc profile
`std/ort-cpu-inline-scalar-f32@1` installs one admitted CPU model behind the
existing `ModelComputeAdapter`, `PreparedModelInfer`, and ordinary Host Call.
Host preparation supplies a checked `ImportedOnnxResource`, an explicit worker
executable, the configured reviewed ORT library, and finite backing grants to
`hosted_native_model::prepare_native_model`. The selected capability and native
provider share the same immutable model owner and read custody.

The scalar F32 profile supports the reviewed 77-byte scalar F32 ONNX Identity graph,
ORT 1.23.2 CPU sequential execution, one required input/output named `scalar`,
and graph-local names `x`/`y`. All scalar IEEE-754 bit patterns are valid,
including signed zeros, infinities, NaN signs/payloads and subnormals. Selected
Plan inspection retains the exact checkpoint, adapter/profile and admission
identity. The retained admission checks the actual runtime, provider, precision
and artifact against those selected Plan facts.

Before creating the fixed I/O tensors or warming the session, the worker
checks the loaded ORT signature. Each profile requires its exact input and
output counts and names, no overridable initializers and the exact element
type, rank and dimension contract for every port. It releases the temporary names and type information during
preparation. API 23 reports rank without a separate shape-presence flag, so
the imported shape constraint and pinned graph digest remain essential.
Each layout admits one exact graph digest. Three require scalar shapes.

Before warmup, the worker asks API 23 for the data pointer and logical
byte length of each created input and output tensor. Both must match the
assigned slice of the prefaulted page for that shape. For example, the
one-element INT64 binding must report eight bytes even though the same
page also holds a two-element binding. A null, relocated, truncated or
padded binding fails preparation. These checks cover the caller-owned
tensor regions. They do not measure ORT's internal working memory.

## Paired scalar profile

`std/ort-cpu-inline-pair-f32@1` binds the 115-byte
`targets/std/tests/fixtures/model-pair-f32.onnx` graph. The two Identity nodes
connect `b` to `c` and `a` to `d`. The checked source names the input and
output ports `left` and `right`. The sidecar maps them to `a` and `b` on
input and `c` and `d` on output. A positional echo fails the swap check.
The two sides independently select the layout from the immutable graph.
The Plan identifies the paired adapter, and the backing ledger distinguishes
the paired worker from the single-port worker.

The paired request has a one-byte opcode, four-byte sequence and eight payload
bytes. The reply has the sequence and both outputs. Both results must match
bit for bit before the parent acknowledges the request. The original
single-port path still uses nine request bytes and eight reply bytes.
The paired test emits a receipt with the Source, Plan, Play, graph, sidecar,
admission, runtime build, worker digest and both encoded bundle digests after
checking the terminal outcome and decoded values. The CPU offer returns
`UnsupportedComputeClass` for an accelerator-only requirement. Selection from
that offer alone returns `ProviderUnavailable`. Host preparation also accepts
an exact execution provider through `prepare_native_model_for_provider`.
The paired test requests `CUDAExecutionProvider` with an absent worker path
and requires `ProviderUnavailable` before launch. It then requests
`CPUExecutionProvider` for the same graph and runs the installed worker.
These graphs do not establish CUDA execution or waveform capacity.

## Mixed scalar profile

`std/ort-cpu-inline-mixed@1` binds the 116-byte `model-mixed.onnx` graph.
The two Identity nodes preserve an INT64 on `left` and a FLOAT on `right`.
The packed payload is twelve bytes in each direction. The worker validates
both types against the loaded session and binds each port to an aligned
range on the prefaulted I/O page. The parent verifies all twelve reply
bytes before acknowledgment. The ordinary Play checks an integer outside
the exact range of binary64 and the sign bit of floating-point zero.
This profile has no variable axes, token sequence or audio output.

## Bounded sequence profile

`std/ort-cpu-bounded-i64@1` binds the 94-byte `model-sequence.onnx` Identity
graph. Both `x` and `y` must report a single symbolic axis named `sequence`.
The checked signature admits one or two INT64 elements. Preparation binds
and warms both shapes and reserves their canonical output writers. The
worker reuses the same backing page across calls.

The frame contains sixteen payload bytes and a one-byte width. Unused
bytes must be zero. A mismatched width, nonzero padding or changed value
prevents acknowledgment. Only the active elements enter the output bundle.
The resident worker test alternates widths 1, 2, 1 and rejects 3. This
proves a finite dynamic dimension on CPU. It does not cover arbitrary
sequence lengths or data-dependent waveform output.

## Fixed window encoder (#5220, #7525)

See [checkpoint provenance and evaluation protocol](speaker-encoder-evaluation.md).

The optional `std/ort-cpu-window-f32@1` profile selects one external
3,273,561-byte graph with SHA-256
`4026c25f3289465781123659e8013c53e1de1d6a97ba41c712e68848768c710e`.
It binds semantic `window` to graph input `audio` and `features` to output
`se`. The graph declares symbolic sample and channel dimensions and a
symbolic leading output dimension. This Back accepts only finite F32
[16,000 time samples, 1 channel] and returns [1 batch, 256 features].
The proof projects validated 16 kHz recognition PCM onto the 22,050 Hz
grid before constructing the tensor. The tensor itself has no sample-rate
field. The projection and tensor construction precede the model Play.
The worker warms the full window and seeds 4 MiB of temporary heap space
before backing measurement and syscall sealing. The same grant checks apply.

Supply the reviewed library and a separately held graph to run the proof.
The suite neither downloads weights nor opens a microphone.

```sh
CONDUIT_ORT_LIBRARY=/absolute/path/to/reviewed/libonnxruntime.so.1.23.2 \
CONDUIT_TEST_WINDOW_GRAPH=/absolute/path/to/encoder.onnx \
  cargo xtask check model-native-window
```

Three synthetic Plays check distinct and repeated inputs, finite typed
outputs, completion and parent allocation counts during Play. These checks
establish execution only. A vector can result even from silence. Neither
speech presence, speaker similarity, consent nor permission to retain
features follows from successful inference.

## Storage and lifecycle

I/O is already materialized in bounded inline storage. The selected Back
profile explicitly names that realization. It requests only the model-inference
Host Call and does not advertise a tensor-storage read authority. A tensor
reference carries no implicit read permission; it receives a typed refusal
before native execution. This profile never opens ambient storage for inputs.
A separate admitted tensor-read realization is needed for resource-backed I/O.

The worker retains #6208's authoritative finite mapping ledger and enforced
growth boundary. Parent canonical output, metadata readers, pipe frames and
output capacity are prepared before Play. The ordinary calling-thread Play
proof counts allocation/reallocation requests and checks unchanged kernel value
capacity. Native call-capacity exhaustion returns a refusal with no output.

The development lifecycle uses the existing kernel's pending Host Call custody,
not a model scheduler. One fixed transport request/reply slot belongs to the
exact request and prepared worker. Polling keeps ordinary operator cancellation
responsive; cancellation revokes publication before closing pipes, killing and
reaping that worker. Global operator cancellation retires the selected model
owner before the kernel clears its request table. Late/stale replies cannot
become outputs. A fresh worker requires fresh host preparation; Play never
silently reloads a lost, cancelled or exhausted session.

Completed Plays may retain the same already warmed, immutable preparation.
Runtime/model/precision/provider/profile/admission identities remain fixed;
this is not a cross-artifact cache. Normal owner retirement explicitly unloads
native dependencies. Parent pending canonical input and two metadata readers
are prepared before Play; native request/reply sizes are fixed per profile. They are 9/8 bytes for
scalar, 13/12 for paired, 17/16 for mixed 22/21 for bounded sequence and 64,005/1,028 for the window encoder.
All use a one-byte acknowledgment. Preparation has one 30-second Host deadline,
including Bootstrap, Ready and final admission ACK. That bounds pipe waiting,
not arbitrary filesystem/spawn/kernel stalls or native execution time.

The profile advertises cancellation and no model cache. It does not claim
graceful ORT internal shutdown, physical residency, hard real-time execution,
or interruption at a particular native CPU instruction. Native adversarial
proof pauses the actual prepared worker and observes its queued request before
normal operator Stop; that is pending-operation cancellation, not a native
computation performance measurement.

Run the repository proof with the explicitly configured installed runtime:

```sh
CONDUIT_ORT_LIBRARY=/absolute/path/to/reviewed/libonnxruntime.so.1.23.2 \
  cargo +stable xtask check model-native-inference
```

The entrance runs the native backing tests, including graph identity,
loaded signature, tensor region, ledger and transport checks. It also
checks scalar eligibility, paired swap, mixed types and bounded
sequence widths. It runs Source/Plan/Play for integer and IEEE-754 boundary
payloads and verifies parent storage behavior.
It also checks unsupported runtime/backing admission and an ungranted tensor
reference against the production prepared Host Call owner. A single remaining
native invocation must still succeed after reference refusal, then refuse on
capacity exhaustion. That negative is a direct Host Call control; positive
cases separately run the complete production kernel.

The entrance also executes strict pending-input/refusal controls, ordinary
controlled Value Plays and actual native retained-worker reuse/cancellation/loss.
Native worker identity, runtime/model digests, separate Play identities and raw
outcomes remain explicit. Fixture-provider controls do not establish ORT execution.

Normal CI compiles the installed-runtime tests and runs ordinary profile units.
The supported entrance explicitly selects the installed-runtime tests; it cannot
report success by leaving them ignored. No model/runtime is discovered or
downloaded, and default/portable builds retain the optional dependency boundary.
