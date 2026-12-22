# Live conversation evidence

The `chat-turn-stream` Plot sends ordered committed replies through the shared
Chat Face for graphical and spoken Masks. Run the deterministic owner Face
checks with `cargo xtask check owner-face`.

## When a follow-up can omit the name

In the resident owner proof, [the encounter Plot](encounter.conduit)
requires a qualified user event and either an address or a current
follow-up. [The follow-up Plot](follow-up.conduit) decides how long the
window lasts with `elapsed < 30s`. The owner measures elapsed time on
the same Play’s monotonic clock and supplies a Duration. At exactly 30
seconds the window has closed.

Changing the comparison to `elapsed < 1250ms` shortens the window without
changing the Host. The boundary tests check the final nanosecond before
expiry and the expiry instant. This policy governs address continuity.
It does not increase the model’s turn allowance or establish that a room
microphone is listening.

## What reaches the next prompt

In `chat-turn-stream`, the model sends each event to both
`speech/commit-generated-turns` and `llm/completed-turns-to-text`. The
speech path can publish a committed segment before generation ends. The
second path starts with empty Text, which adds no history item. A normal
completion sends the exact nonempty answer to `conversation.response`.
The prompt records it with Body authorship. Removing the collector and
its two Cords leaves the human messages in history and the speech path intact.

The collector holds at most 4,096 UTF-8 bytes. It refuses overflow and
out-of-order events. Cancellation or a stream ending mid-answer cannot
publish a partial answer to history. A blocked output retains its place.
The model's wording and what the speaker played are separate facts.

History belongs to this running conversation. The prompt keeps up to 16
items and selects the recent suffix that fits alongside the current input,
Body summary and instructions in 4,096 bytes. The selected generation
stream still admits at most four turns. Neither restart recovery nor
renewal of that allowance is established here.

## Review streaming model equipment on each Host

Start with checked Host Source for the running target. Provision the Face
slots, runtime memory and other equipment for the intended workset in that
input. For example, a Host serving both Ambient and Chat needs room for both
Faces. With the model already present locally, run this on each provider:

```sh
conduit host service review-model my-host.conduit \
  --selected-model gemma3:latest --model-endpoint http://127.0.0.1:11434 \
  --model-memory-mib 4096 --model-profile stream-generate-turns \
  --resident-chat > reviewed.host.conduit
```

Omit `--resident-chat` for a provider that only adds inference. Use a fresh
output path. The command prints checked Host Source with the observed model
content identity, pinned capabilities and five model budgets. It refuses
conflicting pools or a second model Base. The memory allowance is an operator
choice, not a measurement of available GPU memory.

Review is read-only. It neither installs a model nor reserves resources.
The endpoint stays in the separate model selection. Boot must still verify
the selected provider against its IMAGE, and the Plan must admit the work.

### Check a stopped Ambient owner before Wake

After the owner retains the matching model selection, checked configuration
and Make IMAGE, use the observed Body ID and workload revision.

```sh
conduit body migrate-ambient-workset --prepare-only --state-dir "$owner" \
  --expected-body "$body" --expected-workload-revision "$revision"
```

Preparation takes both owner locks and can recover a pending owner journal.
It rechecks the provider and initializes the selected equipment in a private
Boot. The returned `advertisement` describes that Boot only. Treat the output
as local equipment information. The Boot ends when the command exits.

This check does not adopt a workset, start a Play or prove aggregate capacity.
The legacy migration still refuses a model-equipped owner. Keep
`--prepare-only` in place when checking equipment.

### Install resident Chat once and start it again

On a stopped, Lulled Linux owner with the reviewed headless Ambient IMAGE
and matching `stream-generate-turns` selection, the local operator can run

```sh
conduit body install-resident-chat --state-dir "$owner" \
  --expected-body "$body" --expected-workload-revision "$revision"
```

This command preserves the current stock Ambient Home and Patchbay. It
accepts those two residents alone or with the reviewed finite conversation
whose checked identity starts with `abda2061`. The policy compares the full
Source and checked identities, rejects other worksets and installs only the
bundled `resident-chat-turns`. The receipt identifies the private preparation
Boot and both worksets. The Body remains Lulled.

After starting the installed Host service, use the ordinary Body controls.
Run the first command again after Lull or after restarting the service.

```sh
conduit body start --state-dir "$owner" --maximum-millis 900000
conduit body face --state-dir "$owner" --json
conduit body lull --state-dir "$owner"
```

Use the current Chat action on the new Face for each turn. A fresh Wake
requires a fresh Show. This preserves the resident configuration across
Wakes. It does not restore a previous transcript or attach a microphone.

## Selected-speaker run for #7407

The native `live_mask_plays_two_replies_on_selected_speaker_in_one_wake` proof
ran at `1e877df854` with controlled recognition input, Forebrain's Ollama,
and the selected USB speaker on Motherbrain at 49% volume (−19 dB).
The test dispatched both questions through the current acknowledged Chat
action within one Wake and verified the canonical name property independently.

| Reply acknowledged by the audio path | PCM frames | Reported underruns | Submission to playback acknowledgement |
| --- | ---: | ---: | ---: |
| “Pete Oakesworth.” | 58,582 | 0 | 2.05 s |
| “I am currently awake and available to assist you.” | 130,989 | 0 | 3.49 s |

Acknowledgement includes playback. These measurements do not establish
time to first audible speech. The proof supplied the second recognized
question after the first reply completed. Physical microphone continuity,
in-room listening, and the standing owner's ambient clock were outside
this run.

## Nonblocking delivery rerun

At `00329239aa`, the same USB speaker proof queued each committed sentence
for its speech worker. The controlled follow-up entered on the committed
turn closure while the first reply was still awaiting playback
acknowledgement.

| Turn | Question submission to sentence committed | Question submission to playback acknowledgement |
| --- | ---: | ---: |
| Name | 244 ms | 1.81 s |
| Follow-up | 283 ms | 4.49 s |

Both replies played in order with zero reported underruns. The follow-up
acknowledgement includes time spent queued behind the first reply.

## Three sentences and a distinct follow-up

The selected-speaker test asks for three specific sentences and checks that
each is independently acknowledged, in order. The first run played all three
without reported underruns, then exposed a replay of the earlier request in
the follow-up. With the Plot's current-message instruction, the selected
speaker test acknowledged all three sentences and the distinct reply
“Yes, I am awake and ready to respond.” The graphical follow-up proof also
passed. Two other cases in that batch timed out at Ollama discovery over the
SSH tunnel before they could start conversation.

## Historical Piper runtime measurements

An earlier three-sentence proof used the Ryan Medium checkpoint through
Piper's Python runtime. Pete's intended backend is the Rust Tongues ONNX
backend used by Netherwick's `pete-mouth`. The timings below describe the
previous runtime. On Motherbrain's USB output, that trial played all three sentences and the distinct
same-Wake follow-up in order with zero reported underruns. The first sentence
reached the Chat Face at 174 ms and playback acknowledgement at 8.70 s. In the
eSpeak rerun, the same sentence reached the Face at 230 ms and playback
acknowledgement at 2.19 s. These are measured drain acknowledgements from
individual runs and include provider preparation and playback. They do not
establish the latency of a resident Ryan worker.

The retained-worker probe from `cd3df622e0` was also rerun on Motherbrain
with the same installed Ryan Medium model. Across three fresh worker starts,
readiness took 771–782 ms. Across nine requests after readiness, the first PCM
packet took 200–262 ms from text submission (median 236 ms). Every run checked
that a second request was refused while one was active, that an active request
could be cancelled, and that dropping the worker cleaned it up. This probe
measures synthesis only and uses no microphone, speaker, or live Body Play.

A separate cold-path measurement on Motherbrain started Piper three times
with the same model and voice settings. Each fresh process produced its
first 256 raw PCM bytes in 995–1,015 ms. Independently reading and hashing
the 249.8 MB runtime inventory took 1,056–1,066 ms. The inventory scan hashes
files individually for timing and is separate from Conduit's canonical
provider identity check. The current ordinary streaming Back rechecks the
provider at segment entry and completion. Together, those measurements
identify recurring work in the current route that the warm synthesis
measurement excludes. Neither measurement opened the speaker.

## Rust Tongues Ryan probe on Forebrain

Netherwick's `pete-mouth` selection in `f43ff13846b4` loads
`tongues_tts::OnnxSpeechBackend` and sends an utterance plan to its streaming
synthesis interface. A Rust probe exercised that interface at Tongues
`b03702798db5`, with the existing Ryan Medium checkpoint and ONNX Runtime
1.23.2. Both runs reused one model session for three independent utterances.
The probe produced mono PCM at 22,050 Hz.

| Stage | Two Forebrain runs |
| --- | ---: |
| Model load | 520–580 ms |
| “My name is Pete Oakesworth.” to first PCM, including pronunciation | 190–192 ms |
| “I am listening.” to first PCM, including pronunciation | 76–77 ms |
| “We are having a conversation.” to first PCM, including pronunciation | 121–125 ms |

The probe exited successfully on both runs and produced audio for every
utterance. ONNX Runtime nevertheless emitted duplicate-schema diagnostics.
The dynamic loader reported one ONNX Runtime library initializer on the
second run. This evidence covers the Rust voice backend only. It leaves
qualification of the runtime diagnostics and playback through the installed
spoken Mask open.

In a separate room rerun, Forebrain's speaker prompted the active clock
fixture and Motherbrain spoke the first clock reading. Capture continued
during and after the reply. The second clip reached the recognizer but failed
the exact clock-question check, so that run did not demonstrate two successful
room turns.

The bounded native Tongues worker fixture is in
`proof/audio/playback-reference/native/tongues_ryan_worker.rs`. On Forebrain,
the same loaded process reported readiness in 578 ms and returned first PCM
in 204, 80 and 75 ms for three requests. A request announcing 1,025 bytes was
rejected before payload input and produced no response bytes. This establishes
worker framing and warm synthesis for the pinned Tongues runtime above.
Installation through the spoken Mask and physical playback are separate proofs.

The ARM room fixture using the shared clock interaction parser was exercised
twice with Forebrain's native Tongues cue for the second question. Motherbrain
played the first reading in both runs and kept the same capture handle open.
After the first reply, both second clips reached recognition and were eligible
for addressing. Whisper returned “time is it” each time, including with 250 ms
of leading silence in the test stimulus. The shared parser emitted no clock
action, so there was no second spoken reading. A control using the first cue
for both questions stopped at the unchanged acoustic calibration gate (0.292
training correlation and 2.01 dB held-out attenuation). None of these runs
establishes a successful spoken follow-up.

A repeat of the control passed calibration and completed both clock turns
with the same known Forebrain cue. Both recognized “What time is it?” and
produced distinct, acknowledged Motherbrain speaker Plays in the fixture.
The same microphone handle captured 32,440 and 32,400 frames while the
respective Plays were active, and 3,600 and 5,040 frames after them. The
second question did not use another wake. The original digital Ryan file
also recognized as “What time is it?” when submitted directly to the same
Forebrain Whisper executable and model. The failed Ryan follow-up therefore
requires the room or capture path to reproduce. This fixture retains no raw
room audio and uses eSpeak for the clock reply. It does not qualify Ryan
through the installed spoken Mask.

The exact second-cue gain shaping used by the room harness also produces
“What time is it?” when submitted digitally to the pinned recognizer.
The over-air onset loss therefore remains downstream of cue preparation.

For the installed Ryan Back, [#5221](https://github.com/dancxjo/conduit/issues/5221)
requires the shared admitted ORT execution path. The framed fixture calls
Tongues' own `OnnxSpeechBackend`, which creates a session internally.
The current native model worker prepares one scalar float input and output;
the Ryan graph needs token, length, and scale tensors and a bounded variable
waveform output. Wiring the fixture into the installed Mask would bypass the
shared model requirement. The model execution prerequisites remain
[#5219](https://github.com/dancxjo/conduit/issues/5219) and
[#5220](https://github.com/dancxjo/conduit/issues/5220).

The locally installed Ryan checkpoint declares three graph inputs:
`input` (INT64 `[batch_size, phonemes]`), `input_lengths` (INT64
`[batch_size]`), and `scales` (FLOAT `[3]`). Its FLOAT `output`
declares four dimensions, `[batch_size, time, 1, Unsqueezeoutput_dim_3]`.
These are declarations read from the graph, not measured bounds. The
configuration specifies one speaker, US English, and 22,050 Hz. Graph
SHA-256 is `abf4c274862564ed647ba0d2c47f8ee7c9b717d27bdad9219100eb310db4047a`
and configuration SHA-256 is
`44034c056cb15681b2ad494307c7f3f2e4499d1253c700c711fa0a4607ffe78d`.
The pinned Tongues source already provides plan-to-phoneme projection before
the ONNX backend. The installed path must couple that projection to the
committed speech intent and admit limits for the symbolic axes explicitly.

The shared API23 loader on Forebrain reports a more specific signature
after opening this checkpoint. The second output axis becomes the fixed
extent 1 with no symbol. The loaded shape is therefore
`[batch_size, 1, 1, Unsqueezeoutput_dim_3]`. The installed metadata test
checks the loaded ports independently and rejects the unresolved graph
declaration at this later boundary. Keep the original graph declaration
for import. Neither observation bounds the final sample count or admits
the checkpoint for execution.

On Forebrain the exact 63,201,294-byte Ryan graph passed
`ImportedOnnxResource::bind_with_inspection_budget` with a 64 MiB preparation
budget on candidate `adea9d27fd`. The local test retained custody of the
graph bytes, matched their pinned SHA-256 and bound three named inputs and
one output against a candidate one-batch signature. Its proposed request
maximum was 1,024 token IDs and its proposed result maximum was 661,500
samples. These are inspection budgets for that test, not measurements of
the ORT allocator or confirmation of runtime output shape. This check
exercised graph admission only, with no synthesis or playback.

The pinned Tongues runtime reported actual Ryan output shapes
`[1, 1, 1, 29696]`, `[1, 1, 1, 20992]`, and `[1, 1, 1, 35840]` for
the three existing synthetic test utterances on Forebrain. The last axis
held the samples in all three runs, despite the graph labeling the second
axis `time`. The F32 payloads were 118,784, 83,968 and 143,360 bytes,
each above the 64 KiB inline tensor limit. This makes bounded result
custody a requirement even for short clauses. A finite-only resource-backed
float result also needs its bytes validated during admitted custody:
the current named-tensor numeric validator refuses a reference whose
contents it cannot inspect. Neither the byte cap nor the finite-value
check should be relaxed to accommodate speech.

A Forebrain probe used Conduit's shared CPU ORT session constructor against
the pinned Ryan checkpoint and runtime, with Tongues-projected token IDs.
The runtime opened in 491 ms. Two runs in the same session took 81 and
67 ms and returned finite F32 waveforms of 26,112 and 22,272 samples.
The probe exercised the shared runtime constructor before native worker
memory grants, typed model Host Calls and Mask execution are connected.
Its output checks occur after the native run, so they do not establish
pre-admitted allocation bounds.

The isolated Forebrain probe also ran with Linux address-space ceilings
and core dumps disabled. The two short requests completed at 384 MiB
(about 314 MiB peak RSS). At 192 MiB ORT preparation refused; at 256 MiB
the process loaded and then aborted on allocation. Repeated inference on
one combined three-sentence request refused at 384 and 512 MiB. At 768 MiB
all eight runs completed, taking 605–638 ms per inference and reaching
538,944 KiB peak RSS. Feeding the same material as four ordered clauses
completed 16 calls under a 512 MiB ceiling. Individual calls took 56–230 ms
and peak RSS was 378,292 KiB. The 384 MiB clause trial completed its first
two calls before refusing the third. These are observed process limits
for the probe inputs, not a worker admission profile or worst-case bounds.
The observed abort also requires a supervisor terminal distinct from
successful output or graceful refusal.

### Committed text through the frozen Ryan worker

The opt-in Forebrain test `installed_tongues_commit_to_frozen_waveforms`
feeds split text deltas through one streaming committer. The projection
companion in `proof/audio/playback-reference/native/tongues_projection.rs`
uses `speaking` and `tongues-tts` (default features disabled) from Tongues
`b03702798db5a5e7d174278ac2fc1233f171b02e`. It requires the English
lexicon. The parent supplies the verified voice configuration and checks
ordered replies. Only the isolated worker runs the graph. This fixture
covers four short clauses with at most 80 IDs each. Reserving 64 MiB of
scratch before freezing allowed the longer clauses to finish under the
same private memory ceiling. This observation establishes no general bound
for arbitrary text.

With the dictionary alone, Tongues omitted the unknown surname and still
produced a finite waveform. The companion now refuses unknown or guessed
pronunciations. The fixture uses the existing pronunciation table to render
“Oakesworth” as “Oaks worth” for projection only. The committed spelling
stays intact. Whisper Tiny English transcribed the in-memory digital output
as “My name is Pete Oaksworth. I am listening. We are having a conversation.
What would you like to know?” Separate recognition of each clause agreed.
This is synthetic evidence. Live Mask selection, room playback and capture,
and continuing conversation require separate proof.

### Retained Ryan output through a PCM conversion Play

The same installed test accepts an optional fresh WAV destination through
the internal fixture setting `CONDUIT_TEST_RYAN_WAV`. The observer reads
the four retained tensor generations after the parent has acknowledged
all four replies. It projects finite samples to 22,050 Hz mono signed PCM,
with at most 117 frames per block and one continuous sample clock.
It adds no silence. A separate checked Plot feeds the closing PCM Flow
through `audio/convert-pcm-profile` and `audio/play` with a WAV grant.
The Plan includes exactly those two Gears. The synthesis worker remains
outside that Play. The test checks the successful terminal, admitted
block count, cumulative frame conversion and file payload against the
artifact receipt. This receipt cannot establish speaker delivery.

On Forebrain, 112,128 input frames produced 244,089 stereo frames at
48 kHz. The one-item queue admitted all 961 blocks. The 3,837 full
attempts did not advance the input sequence. The two channels agreed
and neither clipped. Whisper Tiny English independently decoded all
four clauses from a 16 kHz mono copy. This was synthetic input with no
microphone capture or personal enrollment.

The converter now declares closing input and output Flows. Single-text
synthesis retains one text Value and declares a closing PCM output Flow
because one request may generate many blocks. Both Kind revisions advanced
to 3. Recheck and replan older selections before using the new contracts.

### Installed owner checks

The standing Victus owner reported Pete Oakesworth in Lulled state with no
current realization. A non-adopting `body propose-workset` check against
that installed executable rejected this branch's `resident-chat-turns`
Source with “selected Source did not check.” The standing owner still
retains the ambient resident, Patchbay and legacy renewable conversation.
The passing two-question room fixture therefore cannot certify a Wake of the
standing installation. The candidate owner must first check the resident
Source with its matching catalog, admit Chat and Patchbay under the same
selected Body Plan, and keep Motherbrain's microphone and speaker in that
Play.

The standing executable's structured checker first refused the full
specimen at the `CommittedSpeech` reply Port with `CND-FRM-053`.
Checking only the unmodified `chat-turn-stream` and `resident-chat-turns`
declarations isolated `CND-FRM-028`: the installed catalog has no startup
signature for `body/chat-turn-prompt`. Both checks preceded any workset
adoption or Wake. This distinguishes the installed checker limitation from
the candidate planner refusal tracked separately in #7412.

A direct Ollama service check exercised the currently installed
`gemma3:latest` checkpoint on Victus and Forebrain. Both reported digest
`a2af6cc3eb7fa8be8504abaf9b04e88f17a119ec3f04a3addf55f92841195f5a`
and all reported model memory in VRAM. Victus returned its first streamed
text in 5,450 ms cold and 217 ms warm. Forebrain reported 4,879 ms cold and
24 ms warm. The reported allocations differed (4,346,470,528 versus
2,875,520,450 bytes), so the installed defaults were not normalized for a
hardware comparison. These direct calls do not prove Conduit placement
or end-to-end response latency.

The isolated Forebrain owner executable built from this branch revision
`cd97f48565` accepted the two unmodified resident Chat declarations in
`conduit check --json`, with no diagnostics. This verifies the candidate
catalog resolves the startup signature refused by the standing checker.
It does not establish Plan adoption or start a Body Play.

The candidate's Forebrain release test binary passed eight external Fore
feeder tests, six live queue tests, and ten funded execution tests. The
new two-queue regression refuses duplicate ports and a foreign Wake
notifier and observes a pending value on the second queue even when the
first is idle. These tests exercise queue preparation and kernel behavior.
They do not exercise the installed owner's Send handler or room audio.

The funded owner candidate compiled on Forebrain with the Body context,
Chat prompt, streamed model, speech commitment and committed Chat Face
paths enabled. Motherbrain passed the six speech commitment tests and the
eight Chat prompt tests, including escaped and multibyte inputs at the
request bound. These checks establish individual contracts and candidate
compilation. The retained workset still needs an authorized Chat revision
and a two-turn proof through the installed owner.

Forebrain's release executable checked the resident Chat source with no
diagnostics. The subsequent selected-IMAGE regression confirmed that the
Chat prompt, generated speech commitment and committed turn projection
are advertised when pinned in the checked IMAGE. The identical timer
IMAGE without those selections advertised none of them. A subsequent
Forebrain test bound the live `gemma3:latest` Ollama provider to a checked
headless IMAGE, matched its five explicit resource pools, and refused a
mismatched model identity. The candidate owner binary compiled with the
same admission path. These checks exercise IMAGE initialization. The
standing workset still needs a checked IMAGE and authorized Chat
revision before testing generation in an installed Body Wake.

### Joint clock and Chat proof (#7403)

On Forebrain, the native test
`clock_and_chat_share_the_selected_face_base` initialized one checked
Linux IMAGE with an Ollama provider, a clock worker, and two resident
Face slots. It ran the clock and Chat Plots in one Body Play and projected
their committed fragments into the same Body Face. After a second clock
observation, the spoken reader stayed silent, refused the previous Show,
and answered “Pete, what time is it?” from the refreshed `local-time`
property. The test checked the exact minute, the available Chat Send
action, the common Play identity and retirement of both contributions.

The original reader check used a fixture Show. The stronger check attaches
a local terminal provider to an observer Host. For each revision it renders
the Body Chat heading and exact civil time into a bounded terminal frame,
checks the write acknowledgment against the Show identity, and closes the
terminal interaction without submitting a keyboard event. The same Mask Plan produces a fresh
Play for the second revision. The spoken segment must identify that Show,
Face and revision and cite the observed clock property.

The clock samples real time. The weather peer runs on loopback. The
controlled recognizer and the recorded-PCM test
`whisper_clock_question_reaches_the_acknowledged_joint_face` both use the
echo-qualified committed recognition event. The latter used Whisper tiny.en
on Forebrain with synthetic 16 kHz mono input. Two other synthetic voices
transcribed as “Beat” and were unsuitable for proving a Pete vocative.
No aliases were inferred. The test prepares one Whisper adapter and two
recorded clips before the Wake. It starts recognition only after the first
acknowledged Show. The second clip starts after the reading is interrupted.
Neither projection has a speaker reference. The terminal writes to memory.

The proof harness runs the terminal and recognition outside the Body
scheduler. A bounded channel delivers committed contributions and recognition
completions to the reader in arrival order. A full or disconnected channel
returns the original contribution to the kernel observer with an explicit
refusal. The reader checks the current Show and source lifetimes when the
recognition arrives, without waiting for another clock tick. This exercises
a local observer and a test-owned recognizer. Remote scheduling remains open.

The test cancels the pending spoken segment before any audio delivery.
In the recorded case, the same reader then routes “What are you doing
right now?” through the available Chat action without a second vocative.
The resident Chat Fore must accept the original recognition identity, and
the generated reply must close against that turn in the same Body Play.
Forebrain returned “I'm chatting with you right now.” This checks a
follow-up after interruption. It leaves live capture during a Wake,
speaker playback, graphical presentation, a protected remote Mask route
and adoption by the standing owner open.

## Review a resident replacement without adoption (#6448, #6449)

On a Linux owner, select the retained Body, workload revision and exact
checked identity of the resident to retire. Use the owner and generation
of the proposed Source snapshot. The following command emits conditional
proposal Info and leaves the installed workset unchanged.

```sh
conduit body propose-workset \
  --state-dir "$CONDUIT_STATE_DIR" \
  --expected-body "$BODY_ID" \
  --expected-workload-revision "$WORKLOAD_REVISION" \
  --remove-checked-plot "$PREVIOUS_CHECKED_PLOT" \
  --source plots/live-conversation/main.conduit \
  --source-owner "$SOURCE_OWNER" --source-generation "$SOURCE_GENERATION" \
  --entry resident-chat-turns
```

Omit the removal for an addition. For removal alone, omit all four Source
arguments. Retained residents keep their exact Source and checked identities.
Historical review verifies the stored biography and checks the new Source
against this executable's catalog. It does not prepare equipment, recompile
the other residents, approve a replacement or start a Wake. A stale Host
configuration can still block installation even when the proposal succeeds.
