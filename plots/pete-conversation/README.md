# Pete conversation

[The streaming Plot](streaming.conduit) connects microphone capture, speech
recognition, addressed Body chat, streaming generation, and ordered speech
playback. The Plot leaves equipment and Host selection to the Plan. In Hamm
Creek House, Motherbrain captured and played speech while Victus ran
recognition, Ollama, and Ryan synthesis.

## December 9 development proof

The following results use development source `d88231a6bd`.

- The installed two-Host Play answered two addressed cues. Motherbrain
  captured for 53 seconds, including during both replies, with zero sampled
  ALSA underruns or overruns. It acknowledged three new display Shows during
  that capture window. Playback began after both Ollama request-completion
  journal entries.
- A separate, instrumented Victus fixture ran live Ollama streaming and the
  native Ryan worker in one checked Play. The first Ryan PCM blocks arrived
  408 and 412 ms before Conduit decoded Ollama's terminal record. Both replies
  completed with 108,544 contiguous frames on one PCM clock. The sink was a
  local PCM file.
- An offline playback proof converted a verified Ryan waveform to 48 kHz
  stereo. Separate conversion tests preserved the PCM clock across ordered
  reply boundaries.

The fixture and raw captures remain outside Git. The SHA-256 of the streaming
proof log is
`0e0e33e8a4f77d9f2b7b9efa8d69fe7351000d7f56582d0985452ecc35eeebfc`.

## Remaining live proof

Time Motherbrain's first advancing playback sample against the directly
decoded Ollama terminal record on the same Wake and Play. The current
installed proof covers one finite distributed Play. Continuous service also
needs verified distributed Play renewal with explicit Lull respected. See
[the retained local renewal precedent](https://github.com/dancxjo/conduit/issues/7095).

A renewal trial uses `body start --startup-member` with `--renewals`.
The cohort selection supplies one `renewal_rendezvous` array entry per
successor. Each entry lists a fresh one-use rendezvous descriptor for every
member in the original order. The owner still checks the current membership,
offer, authority, and Cords before preparing the successor.

The December 9 renewal candidate `308c85826a` passed offline release and
configuration checks on Victus and Motherbrain. Both installed builds used
that source, and Motherbrain returned as its existing Part on the new owner
Boot while the Body was Lulled. The deployed trial supplied two fresh
successor descriptors through the normal Body Start entrance.

The initial cohort timed out before the test cue. The control client reported
`control-outcome-unknown`, and the owner retained an interrupted execution
with `startup control reply outcome unknown` and two unconfirmed participant
releases. The microphone and speaker were closed at the post-trial check.
The subsequent stop request remained pending with the retained Body Awake.
This trial establishes installed Part return and records the startup failure.
Physical playback before the provider terminal, distributed renewal, and
confirmed Lull after interruption still need live proof.

Fresh-Boot recovery subsequently restored the same Body to Lulled and
Motherbrain returned as the same Part. The interrupted execution receipt
survived recovery. This verifies recovery of the retained Body. It does
not establish a clean stop of the interrupted Play.

The installed control client gives Body Start ten seconds to respond.
Distributed cohort preparation runs inside that request, before the
owner replies. In this trial the operator harness also closed the temporary
carriers after the outcome became unknown. The interrupted receipt alone
cannot distinguish a slow startup reply from the effect of closing those
carriers. See [native startup deadline work](https://github.com/dancxjo/conduit/pull/7287).

A later installed trial retained `control-outcome-unknown` from the Start
client, then read the first Play as active on the owner. The next owner
snapshot retained that same Play's service-deadline receipt and identified
the intentional retry as a distinct Play. The three original evidence
hashes and exact identities were checked independently. After an unknown
Start, query the current owner and retain the observed disposition before
another Start. The member-operation deadlines in #7287 leave the outer
Body Start acknowledgment independently bounded to ten seconds.

A subsequent trial preserved the temporary carriers until Lull could be
verified. Body Start acknowledged the 90-second request, Motherbrain opened
capture, and its speaker advanced after the first Forebrain cue. About
67 seconds after the first observed Awake state, the owner recorded a
remote Back failure with `WorkBudgetExhausted` (detail 1). The receipt
left both participant releases unconfirmed, so the successor gate sent
no second cue. Motherbrain's capture reported XRUN. Stopping its display
service closed both audio devices. This run narrows the failure to
execution before the service deadline.

With 45-second Plays, the same two-Host candidate completed two automatic
renewals. Three distinct Plays kept the same Body, Parts, and Boots. The
first two ended at their service deadlines with both participant releases
confirmed. The operator then Lulled the third Play with both releases
confirmed, and the retained Body stayed Lulled for over 53 observed seconds.

Motherbrain playback advanced after cues on the first and third Plays.
The trial's cue gate missed the first successor, so there was no controlled
reply on the middle Play. The observed cue-dispatch-to-playback intervals
were 7.273 and 4.989 seconds. They include sending and playing a 1.899-second
Forebrain fixture and do not measure the pause after a human stops speaking.
The 90-second Back exhaustion and physical playback before Ollama finishes
remain open.

Recomputing placement identities from the accepted 90-second cohort selection
matched the failure to `pete-streaming-conversation/voice`, the native Ryan
reply-event Back on Victus. That installed build reported the same failure
detail for exceeding the segment limit within one reply and exceeding the
reply count for the Play. The receipt establishes the failing gear, while
the specific exhausted limit remains unknown. Development source now
distinguishes these two limits in remote failure receipts.

The failing 90-second window contains three HTTP 200 Ollama generation
entries and two Motherbrain playback intervals. Those counts are consistent
with the Plot's two-reply allowance. The server journal entries carry no
Conduit reply identity, so this observation leaves the precise limit
unconfirmed.

On the matched `572055b74c` installed release, a controlled 45-second
renewal trial produced advancing speaker output after a cue on both
consecutive Plays. The predecessor stopped at its deadline and released both
participants. A fresh Wake and Play ran on the same Body, Parts, and Boots.
The operator Lulled that successor with a second renewal still available.
Both releases were confirmed, there was no third Play in the next 48.130
observed seconds, and both audio devices closed.

Cue dispatch to advancing playback measured 7.138 and 4.932 seconds,
including the 1.899-second playback fixture. A physical Motherbrain scanout
was captured with microphone capture running, 285 ms after the display
acknowledged a current Show. The raw scanout and timing logs remain in local
proof output.

A controlled 90-second trial on the matched diagnostic release spaced three
short cues within one Wake. The first two produced advancing speaker output.
The third returned `WorkBudgetExhausted` detail 4 at the same Ryan placement,
identifying the per-Play reply allowance. The owner retained the interruption
with both participant releases unconfirmed. This reproduces a reply-limit
failure on the diagnostic release while the earlier receipt remains
ambiguous. A continuing conversation still needs a way to renew or refuse
further reply work before exhausting that allowance.

The configured Victus worker reserves eight synthesis calls. The checked
streaming Plot allows four segments per reply and two replies per Play.
Ryan preparation checks the product of these allowances against the worker
reservation. A third reply at four segments would require twelve reserved
calls. The 45-second renewal proof uses the existing eight-call reservation.
A wall-clock deadline by itself does not bound how many replies arrive before
the deadline.

An instrumented Victus owner measured the Ollama terminal decode directly
during one installed short-cue Play. Motherbrain stayed on the matched
diagnostic release. Conduit decoded the terminal while the speaker was
still prepared at hardware pointer zero. The first observed advancing
speaker sample followed the decode by 319–323 ms, with a 3.29 ms clock
offset envelope. The Body then Lulled with both participant releases
confirmed. This short reply did not exhibit physical playback before
terminal decode. The earlier Victus PCM-file result remains separate.

The proof-only observer emitted the completion event, process ID, and
timestamp. It emitted no prompt or generated text. The patch SHA-256 is
`49e2ad4eb53f2b9300d2887c969582726577b3d3c0bf4b7612049a6f8342c73a`.

The same timing run first sampled queued ALSA audio 215–219 ms after decode,
with 7,680 frames accepted and the hardware pointer still at zero. Another
104 ms elapsed before the first advancing sample, which showed the configured
24,000-frame start threshold had been reached. These are sample intervals.
They leave synthesis and transport combined before the first queued observation.

The selected reply playback Back passes `--buffer-size=24000` to
`aplay`. At 48 kHz that is 500 ms of PCM capacity. The command does not
set an explicit start delay, so the observed threshold also depends on
ALSA device behavior. The first queued frames already followed terminal
decode in this run. Changing only the playback buffer cannot establish
pre-terminal delivery for that sample.

For the next timing proof, correlate the first committed reply PCM block
on Victus, the first accepted frame on Motherbrain, and the first
advancing hardware pointer with the decoded Ollama terminal on the same
reply and Play. This identifies which interval accounts for the delay.
Use the existing playback report and provider observation paths to retain
these facts without retaining prompts, replies, or microphone audio.

## Reply-aware renewal design

The checked Plot should bound admission of addressed turns by the reply work
the Plan can fund. A turn reserves a reply before model generation starts.
Backpressure keeps a later turn bounded at its declared input. The Plot
also needs an explicit disposition for an offered turn it cannot retain
before the handoff.

After the last admitted reply, completion must include downstream playback
drain. Ollama's terminal record, Ryan's last frame, and the speaker's drain
are different observations. The owner can then use the existing renewal
lifecycle with an explicit completion reason and a fresh authorized
rendezvous. The proof must distinguish this boundary from a service deadline,
an operator Lull, and a failure with uncertain releases. Deadline renewal remains a separate path based on the retained deadline
cancellation.

A first acceptance case sends three separated addressed cues with two
reply reservations per Play. It checks that the first two finish in order,
the third receives an explicit bounded disposition or runs in the fresh
Play, and neither Ollama nor Ryan starts unreserved work. A saturated
Cord and a Lull during the final drain exercise the same boundaries.
Retain the related Play, Plan, reply, and release facts for the
[long-running cadence proof](https://github.com/dancxjo/conduit/issues/6878)
and the [durable Patchbay proof](https://github.com/dancxjo/conduit/issues/6875).
The [installed renewal precedent](https://github.com/dancxjo/conduit/issues/7095)
covers the separate deadline continuation.

The installed scalar `flow/gate` consumes data while disabled and is
therefore unsuitable as the sole turn-admission boundary. The design needs
an observable outcome for every offered addressed turn. A synthetic
two-reply design model checks that pressure does not consume a reservation,
a third offer cannot start generation, a stale or duplicate receipt cannot
advance a reservation, and confirmed drain alone does not override missing
participant release, missing successor authority, or operator Lull. These
are design checks. The ordinary Plot and installed cohort still need to
enact those cases through the kernel.

The existing reply playback Back already waits for a successful ALSA drain
before advancing its reply sequence when a playback process exists. An
empty reply advances the sequence without opening a process. The deployed
kind is a sink and its Host Call success carries no result value. A Plot
therefore cannot distinguish drained audio from an empty completed reply
through this Fore. To use this boundary for renewal, the checked
conversation needs a reply completion observation that distinguishes
those cases and carries the exact reply identity. A failed or cancelled
drain must remain distinct and cannot satisfy the completion condition.
The existing cohort terminal path can retain completion and confirm
release. Its renewal policy still requires an admitted reason for a new
Play after semantic completion.

The portable audio completion value has a fixed nine-byte encoding for the
reply sequence and the drained or empty disposition. The opt-in
`audio/play-observed-pcm-replies` Kind exposes it on `completion` after
successful reply completion. If the output
Cord is full, the Back must hold the original Host Call completion and
wait. It must not consume another PCM input or issue another drain. Closing
the PCM Flow closes the observation Flow after any pending completion is
delivered. The owner can consume normal checked completion evidence after
release. The member Drive progress flags remain aggregate.

A development cohort selection can now opt into renewal after semantic
completion with `renew_after_completion`. It still needs a finite
`--renewals` allowance and a fresh selected rendezvous for each successor.
The owner requires the exact predecessor receipt, drained kernels, terminal
Cords and confirmed participant releases. An operator stop or interrupted
execution cannot authorize this path. Pete's live conversation Plot still
needs to express its reply allowance and final drain as a checked
completion condition.

The checked Source marks semantic completion with `}.` at the Plot's
closing brace. The owner now refuses completion-triggered renewal for a
workset with no checked semantic completion Plot, before proposing a
Wake. A qualifying Plot still does not make the whole cohort terminal
until its original participants have drained their kernels and Cords.

### Closing capture at the turn limit

The current streaming Source uses `media/listen-microphone-pcm`. Its
only input opens capture, and the installed Back rejects a Plan fragment
with semantic completion. Changing the closing brace to `}.` alone
therefore cannot make the streaming Plot renew. Closing a downstream
Cord alone also cannot establish that the selected capture has stopped.

The required capture contract is a bounded PCM Flow whose producer can
close normally on an authored stop or demand boundary. The closing
authority belongs to the Plot that opened that capture. The selected
Back must finish the exact capture through Host Calls before it closes
its output. Today's capture cancellation requires a matching dispatched
request and reports `Cancelled`. A capture may still own the device
while a PCM result is waiting on its output Cord. A normal close needs
a way to release that capture in either state, using the same resource
selection, while preserving the disposition of the pending PCM result.

For Pete, the second admitted addressed turn closes further reply
admission and requests capture closure. Model generation, synthesis
and playback for the two admitted turns continue through their existing
Cords. The final exact `Drained` or `Empty` completion accounts for the
last reservation. A pending capture close, output blocked by pressure,
a terminal failure and operator Lull each keep their existing semantics.
The Plot is eligible for normal completion only once its Cords close and
drain. The owner must still confirm the entire cohort and its releases
before it can renew.

The native Conduit product passed all three cohort renewal tests on
Victus. The expiry regression verifies that an expired selected
rendezvous leaves retained Body truth unchanged. The companion tests
cover confirmed terminal releases and selection of a distinct one-use
rendezvous for the successor.

Four owner renewal fixtures passed on the same native product test
binary. A service deadline renewed once on the same Boot, and an
explicit Lull withdrew renewal when the deadline already owned the stop
slot. The maintenance Lull and standing-contact cases also passed.
These local owner fixtures leave distributed semantic completion and
operator Lull to the installed two-Host trial.

Ten native cohort and member Drive fixtures passed on that same binary.
They cover continued local progress while a member reply is pending,
bounded sweeps, refusal to retransmit an uncertain Drive, and leaving
an undrained resident's release unconfirmed at a deadline.

The exact retained-receipt predicate and its existing unit test also ran
in isolation on Victus. An explicitly enabled terminal receipt passed
with drained kernels, terminal Cords, and confirmed releases. Operator
stop, interruption, a mismatched Play, and incomplete release evidence
were refused by the test cases. This checks receipt eligibility. The
race between a live distributed completion and an operator Lull still
needs a cohort-level trial.

Before an audible trial, exercise both capture stop states with a fenced
provider. Close once with a dispatched capture request and once with
PCM blocked on the output. Verify one resource release, the declared
PCM disposition, no new capture request after close, and continued
drain of already admitted reply work. A paired Lull case must stay
stopped even if the last reply drains concurrently.

The development [renewal Source](renewable.conduit) places a two-item
admission boundary before the prompt, routes exhaustion to capture stop,
and exposes refusal and playback completion at its Fore. It selects
a one-shot snapshot of the committed Body context and a finite prompt
that closes its request Flow after the connected inputs have closed
and drained. A runtime proof must also account for the two observation
Flows at the Fore before reporting a terminal Play.

### Delivering the terminal observations

The installed cohort currently supplies external Fore limits only for
the resident Patchbay interaction input. The authoring planner requires
one exact queue limit for every bound external Fore. As written, the
renewable Source's refusal and playback outputs therefore have no
admitted consumer in that cohort entrance. The member Drive turn steps
the kernel and advances selected inter-member Cords. An aggregate
`kernels_drained` or `cords_terminal` flag cannot carry either receipt.

A silent foreground proof can attach an explicit observer to both
checked outputs using the existing external Fore delivery API. Bound
each output Cord to one item, with room for the exact nine-byte playback
receipt. The observer must accept each value and let both Cords become
terminal. The matching installed cohort needs selected observation
consumers as well. A retained record must identify the predecessor Play,
Fore port and delivery sequence, and preserve the playback reply and
disposition. The refusal pulse carries no transcript. A full observation
Cord must keep completion pending until that exact value is delivered.
This follows the existing Fore and Cord ownership rules and leaves the
ordinary Drive progress flags unchanged.

An offline Victus Plan check with the hosted Back definitions and fixture
resources reached the startup graph. The exact `turns.exhausted` to
`capture.stop` Cord closes a runtime feedback loop, and the planner
currently refuses it as `CyclicStartupDependencies`. Capture starts
from `request`. Its `stop` input can arrive only after capture has
produced data. The Plan needs to express that distinction using an
exact checked contract before this Source can run. The authored stop
Cord remains part of the candidate.

The existing planner already recognizes a selected zero-input Host Call
that produces the Kind's output as an independent startup source. On
Victus, changing only that call bound in a diagnostic fixture let the
Plan seal with all 13 internal Cords and both bounded Fore outputs.
The diagnostic did not execute. The real capture operation still takes
a request payload, so the changed fixture does not describe it.

For an installed renewable Plot, the checked capture placement can
declare a bounded start operation with zero input bytes. Starting that
operation requires the selected microphone grant and resource. It
creates one capture for the Play. Continuation and stop act only on
that exact capture. The first read can therefore start independently
of the authored stop input, and the existing startup rule can admit
the feedback Cord. A proof must cover stop before the first read is
returned, stop while PCM is staged, and operator Lull. The standing
request-driven capture Kind remains available for Plots that need an
authored start trigger.

The renewable Source now selects that zero-input start. A silent Victus
fixture Plan sealed with all 12 internal Cords and both Fore outputs
using the new offer. Kernel tests dispatched the zero-input call and
verified that the authored stop closed the PCM Cord after the exact
cancellation receipt. Provider execution and the installed cohort's
observation consumers still need proof.

The Victus hosted library tests now execute these boundaries with
fixture providers. The checked microphone IMAGE opened the synthetic
provider through the empty start call, staged a second PCM block behind
a full one-item Fore Cord, and accepted stop without waiting for space.
The first block remained deliverable. The second block did not escape,
the PCM Flow drained, and the Host resource ledger returned to idle.
The checked speaker fixture delivered an exact `Empty` reply receipt
without emitting audio frames. The admission, cancellation, snapshot,
and finite-prompt tests also passed in the same build. These are silent
fixture results. The installed two-Host Plot still needs the selected
observation consumers and a full renewal proof.

A second silent Victus fixture sealed the renewable Source as two
fragments. Capture, recognition, turn admission, conversion, and playback
were assigned to the member fixture. Context, prompting, generation,
reply commitment, and synthesis were assigned to the owner fixture.
Only admitted Text and Ryan PCM reply events crossed the two exact
fixture Lines. Each crossing used its value envelope and a one-item
Cord. The stop feedback stayed on the capture fragment. Both observation
Fores were retained. This used process-owned Line descriptions and
fixture Host facts. It establishes the placement and queue shape for a
two-Host Plan. Installed authenticated delivery and receipt consumers
still require their own proof.

The renewable resident Source now connects both receipts to ordinary
typed Flow drains. The latest two-fragment fixture Plan seals with
14 gears, 14 internal Cords and no external Fore bindings. The drain
Back consumes each receipt in order and completes on normal input
closure. The existing speaker fixture still exercises the exported
receipt value. The resident drain does not itself publish a durable
receipt. Retained cohort evidence still needs the existing observation
or playback-report path to surface those facts.

The exact renewable resident source tree also passed the Conduit Linux
product type check on Victus with native model backing enabled. That
check covers the installed capability selection and cohort planner code.
It does not seal a new Host IMAGE or run the installed Workset.

The renewable Victus and Motherbrain declarations passed the Host
configuration checker in a silent fixture using the workspace catalog
with the new drain and capture-start metadata supplied from the branch.
The fixture IMAGE manifests contained all 18 explicit Victus pins
and all 13 explicit Motherbrain pins. The serialized IMAGE fixtures
and source checksums are retained in the Victus build scratch. These
checks exercise declaration validation and manifest selection.
Source-matched executable bundles and installed preflight remain open.

Victus built the optimized Linux owner executable with native model and
display backing from the renewable branch. The public `conduit check`
returned no diagnostics for the retained renewable Plot. The installer
bundle was sealed with the exact source identity and its executable
matched the checked binary byte for byte. The new selected Host IMAGE
and the matching Pi 5 executable bundle still need to be prepared
before installed preflight.

The same source-matched release build produced the workspace Make
catalog used to generate the Victus and Pi 5 Host IMAGEs. Both IMAGEs
passed checksum verification. The sealed Victus executable accepted its
IMAGE and Host declaration in a fresh private `--no-start` installation.
No Boot was created. The standalone `xtask` build ran out of disk space,
so IMAGE generation used a focused driver linked to the already-built
Make libraries.

Victus subsequently sealed the matching Linux AArch64 release for
Motherbrain's Pi 5. On Motherbrain, the executable, Pi 5 manifest,
Host declaration, and IMAGE passed checksum verification. The candidate
accepted the declaration and IMAGE in a private `--no-start`
installation. Native startup, authenticated Line delivery, and a live
renewal remain to be verified.

A quiet equipment check confirmed that Motherbrain's selected USB card
and interface expose both device-zero PCM directions. Its selected ALSA
utilities and Whisper executable, language coverage, and checkpoint
matched the configured digests. On Victus, the Ryan worker, libraries,
checkpoint, and configuration reproduced the selected content identity
with its eight-call limit. The selected Ollama model appeared in the local
inventory. These checks read equipment metadata and retained files without
opening a PCM stream, starting a provider worker, or requesting generation.

The three native checked-recognizer tests passed on Victus. The
initialization fixture verified both advertised Whisper capabilities
without spawning the worker or opening capture. The refusal fixtures
covered changed, missing, foreign, and invalid selections.

The Pi 5 candidate also passed a private joined-state upgrade preflight.
The install preserved the retained Motherbrain Host and joined Body
record. After selecting the candidate IMAGE, `host service
configure-mask-cache` accepted the existing Picture Frame cache with
its policy rebound to the candidate release and configuration. The command
loaded and validated the cache offline. The live installation and mask
policy remained byte-identical, and the preflight created no Boot.

The successor-expiry fix has its own matched Victus and Pi 5 release pair
from source `fab20cd2d8`. Both executable bundles and selected IMAGEs
passed checksum verification. The owner checked the renewable Plot with
zero diagnostics and accepted its IMAGE in a private installation.
An upgrade rehearsal using a private copy of Victus's existing
installation also preserved its Host and owned Body records. The
live installation file matched its preflight checksum afterward.
The isolated, unjoined owner could not initialize the Ambient cache
because it had no retained Body. The actual Victus cache manifest
matched its retained digest, and its policy was staged privately with
the candidate release and configuration IDs. The retained-Body Boot
must select that owner policy as well as Motherbrain's Mask policy.
Separately, the sealed Victus executable completed a private provider
Boot with the same checked Ryan and Ollama selections and a timer.
That narrow IMAGE omits Ambient, membership, and audio equipment.
The private status reported a current Boot on the candidate release
with no Body. This proves native provider initialization without
starting a conversation or opening physical audio.
A retained development test executable separately passed the real
Gemma-to-Ryan conversation fixture on Victus with the selected Ryan
assets and worker. Its deterministic sink consumed the speech output
without accessing a physical speaker. The fixture used authored
inputs and ran for 50.62 seconds. It does not establish timing or
delivery on the installed candidate pair.
The same retained test executable also passed the reviewed PCM fixture
on Victus. One Play ran endpointing, Whisper, Gemma, and Ryan and
drained the reply to the deterministic sink. The inputs were two
checksummed prerecorded clips. No physical capture or playback was
selected.

The live Lulled workset still retains Ambient, Patchbay, and
`pete-streaming-conversation`. A read-only proposal check on Victus
accepted `pete-renewable-conversation` and separately identified the
exact checked streaming Plot for removal. Both proposals were based on
the same Body revision, and the before and after workset matched.
Neither proposal was adopted. The replacement command passed its
argument regression and the existing stopped-owner adoption tests
on Victus. The command change is newer than the staged release pair.
The rebuilt Victus CLI then generated one checked replacement proposal
from the live Lulled revision. It retains Ambient and Patchbay and
replaces the exact checked streaming Plot with the renewable Source.
The proposed workset matched the independently checked add and removal
results. The live workset was read again and was unchanged.

The staged Victus release already supports adopting that proposal
through the running owner's local control entrance. It checks the
exact current Boot and offer generation, the reviewed proposal and
cohort digests, and the independently selected renewable Source.
The cohort preflight plans the proposed workset in a staged session.
Successful adoption leaves the Body Lulled. Starting the new Play
is a separate operation with its own current cohort selection.

The native cohort preflight requires two free execution receipt slots.
Victus had one free slot in the retained Hamm Creek House snapshot.
The staged release's `conduit body archive-execution` command previewed
and transferred the oldest 32 receipts on a private copy of that state.
The rehearsal verified the archive checksum and receipt order, preserved
the latest receipt, and left 33 slots free. The live files matched their
original checksums afterward. During cutover, preview the transfer against
the stopped owner's current state and approve the index from that preview
before starting the new owner.

The installed start entrance permits up to 96 additional Plays. A
distributed cohort also needs a distinct selected rendezvous for each
successor. A clean cohort completion can retain two execution outcomes,
one before release and one after confirmed release. The staged cohort
checks two free slots at each admission. A local continuing run instead
checks the whole requested sequence before its first Play. For Pete's
one-renewal trial, the rehearsed archive gives both cohort Plays room.
The development branch now checks the remaining cohort sequence at each
admission as well. This guard is newer than the staged release pair.

Renewal preserves the Body and uses the newly committed Plan and Play to
publish a fresh conversation context snapshot. The renewable Source
wires no response feedback into its prompt and no checkpoint between
Plays. The prompt can carry admitted human messages within one Play.
The renewal trial proves continued service on the same Body.
[Autobiographical recall across longer histories](https://github.com/dancxjo/conduit/issues/6876)
requires its own retained, selected history evidence.

An offline check matched all 14 renewable gear placements to the
explicit Back pins in the sealed Host IMAGEs. The only cross-Host
Cords in that placement carry admitted text from Motherbrain to
Victus and reply PCM from Victus to Motherbrain. The check uses
Host roles and selected implementations. Current offers, authority,
and authenticated Lines must still be selected at admission.

The selected Ryan reply-event Back and PCM converter agree on a
1,838-byte maximum audio event. This covers 900 mono signed-16
samples, the 29-byte PCM header, and the 9-byte reply-event prefix.
Use the current converter input bound when preparing the return Cord.
The 229-byte bound printed by the retained paced fixture applies to
that fixture's smaller blocks.

Three silent Victus runs each exercised two replies through the
installed streaming model Back using the same live Ollama model digest.
The first speakable segment reached the Plan's output in 628–653 ms,
458–465 ms before the first reply completion. All three runs delivered
eight ordered events and preserved their reserved value capacity. These
timings include Plan/Play preparation and exclude provider discovery,
initialization, Ryan synthesis, the return Cord, and playback.

The separate spoken-history fixture passed three model-and-Ryan turns
in a single Play. From each submitted text turn to the first PCM frame
at the deterministic sink it measured 11.36 s, 15.51 s, and 19.89 s.
It drained 98,639 frames in all. These are timings for the history
fixture and its live model requests. The installed conversation uses
the resident streaming Source and needs its own end-to-end measurement.

The staged endpoint retains 400 ms of audio before speech onset and
normally waits for 800 ms of quiet before closing an utterance. Measure
that wait independently of Whisper and the model-to-speaker path.

The selected Ryan Back synthesizes one committed segment into a bounded
waveform and emits ordered PCM blocks from it as output capacity becomes
available. The next committed segment can arrive while Ollama is still
generating the reply. For the installed trial, distinguish the first
committed segment, the first Ryan PCM block, and the first frame accepted
by Motherbrain's playback Back. The reply completion port reports
`Drained` after the selected ALSA player drains, or `Empty` for a reply
with no playback. A drain observation measures completion. Audible onset
requires a separate physical observation.

The staged reply player requests a 24,000-frame ALSA buffer and a
256-frame period at 48 kHz. Those are 500 ms and about 5.3 ms of audio
respectively. They describe configured capacity and period. Measure
audible onset and XRUNs in the same run before changing the buffer.

The staged return Cord keeps one protected transfer in flight. Acceptance
retains that transfer. A delivery acknowledgment after consumption
clears it so the next PCM value can be sent. One full 900-frame Ryan block
carries about 41 ms of audio. A silent Victus-to-Motherbrain SSH probe
using the same encoded block size measured a 66 ms median acknowledgment
and 312 ms at the 95th percentile. That probe did not run the Cord or
speaker. Measure actual sustained Cord delivery alongside ALSA underruns
to identify whether a playback gap starts before the sink.

The renewable Plot selects `Pete` as both its spoken address and
its configured responder name. The finite chat prompt carries the responder
beside the Body snapshot under the existing 4,096-byte prompt bound. Changing
the responder changes the request identity. A prompt without a responder
still speaks as the Body and retains its original encoding.

The checked Plot test verifies the configured name. The prompt test
verifies distinct responder and Body names, quoted multibyte text, and
distinct request identities. A direct pinned Gemma3 diagnostic answered
`Pete` to the responder question and `Hamm Creek House` to the Body
question. For the live trial, repeat both questions and verify that an
utterance addressed elsewhere starts no model Host Call. Body-name
addressing can be an authored address policy independent of the name
the reply uses.

A development pair from source `3de54f5f69` checked the same named-responder
Plot on Victus and Motherbrain and emitted byte-identical Cord diagrams.
Both source-matched IMAGEs passed private `--no-start` configuration and
retained-installation upgrade and rollback rehearsals. Separate private
Boots initialized Ollama and Ryan on Victus and Whisper on Motherbrain.
Those Boots had no Body membership or PCM selection. The current Lulled
biography also produced a new checked workset proposal. All 14 selected
implementations are present in the staged IMAGEs.

The installed pair subsequently returned Motherbrain to its existing Part in
Hamm Creek House. Conduit approved the live cohort and adopted the renewable
Plot at workload revision 80 alongside Ambient and Patchbay. The first Start
failed before capture because the transfer omitted a Cord selection. The
interrupted receipt survived fresh-Boot recovery. Both Cord selections were
verified byte for byte on both Hosts before retrying.

The retry produced two distinct distributed Plays on the same Body and
participant Boots, including one automatic successor. Both ended at their
service deadlines with confirmed release of both participants. Motherbrain's
mic ran during both Plays without a sampled overrun. The speaker stayed closed.

A separate diagnostic Play used quieter acoustic prompts from Forebrain after
a level check found clipping. Victus completed one Ollama generation request,
and Motherbrain's USB playback pointer advanced while capture continued.
Neither device reported a sampled overrun or underrun. The trial recorded one
playback interval. The exact reply wording, two successive audible answers on
one Play, and playback before the provider's terminal event remain unverified.
The owner returned to Lulled with both participants released and both PCM
devices closed.

The private evidence archive is `pete-renewable-live.XcdEz7ht` on Motherbrain.
Its checksum index SHA-256 is
`c7d32e232707c43326ef646f2b7f7daf62410bef1044a863839783fba8a22bad`.

A matched-level acoustic comparison found that Ryan preserved the explicit
`Pete` address where eSpeak dropped it, with both stimuli within 0.11 dB at
the microphone and zero clipped samples. The bounded Conduit microphone
proof also accepted the Ryan address without retaining transcript text.
Forebrain's internal sink was subsequently raised in steps to 75 percent.
The calibration cue measured −15.25 dBFS active RMS with zero clipped samples.

With two separate Ryan questions, one installed Play accepted two Ollama
requests and Motherbrain showed two advancing USB playback intervals. The
microphone remained active during the first reply and had closed by the
second, consistent with the two-turn limit. The first advancing samples
were observed 7.18 and 9.22 seconds after the corresponding cue files
finished playing. Neither acoustic invocation was retained as room audio.
The exact reply words and human listening confirmation remain open.
The service deadline cancelled the Play with both participants released.
The owner returned to Lulled and both PCM devices closed. This run leaves
semantic drain and completion-triggered renewal unverified.

The private two-reply evidence archive is `pete-two-reply-live.GFwgdp8v`
on Motherbrain. Its checksum index SHA-256 is
`1db62ec9d5e4fad59624202ca480ccc4ee70822c757e38944c2504f325866ff3`.

A subsequent proof-only Victus build timestamped the decoded Ollama terminal
record for two distinct provider exchanges on one installed Wake and Play.
The matched Ryan cues used Forebrain's 75 percent speaker setting. Motherbrain
first advanced its USB playback pointer 432–461 ms after terminal decode
for the house reply and 313–342 ms after decode for the name reply. The
observed clock-offset interval was 3.12 ms wide. These are physical
playback bounds for the two tested replies. The proof retained the owner
Start acknowledgment separately from a prior Play's acknowledgment timeout.
No human audibility or reply wording was recorded.

Both Cords reached terminal state before the service deadline. The retained
cohort progress still showed undrained kernels. The deadline released both
cohort members and the owner-resident participant, and returned the Body to
Lulled. The timing verifier requires all three release records. The selected Plan includes two
`Live` resident Plots and Pete's `SemanticCompletion` Plot. The owner folds
drain across the whole cohort. The receipt identifies the outstanding
cohort condition while leaving the individual open kernel unidentified.

The two-turn terminal timing evidence is retained in
`pete-two-terminal-live.mVqvwnwN` on Motherbrain. Its checksum index SHA-256 is
`b02ae2a0b655abb0fd11b164b0067ab58ecd992e50a2db8ee5be26be05502564`.

A proof-only owner and Pi member build measured two more matched Ryan
cues in one installed Play at the same Forebrain gain. Cue end to first
USB speaker progress was 8.73–8.76 seconds for the house cue and
9.51–9.54 seconds for the name cue. The endpoint committed after
0.71 and 0.64 seconds. Whisper preparation took about 0.61 seconds per
cue, including provider verification and input staging. Launch to
transcript took 3.71 and 3.59 seconds. Transcript to Victus input was
61–68 and 111–118 ms. An earlier clip was still in recognition after
the name cue committed and the name cue waited another 1.41 seconds
before preparation. Both members and the resident participant released
at the deadline. Start was acknowledged. Human audibility and spoken
wording remain unverified.

A subsequent quiet Pi CLI comparison with the same Tiny.en model and
synthetic cues reduced the six-run median from 3.466 seconds to
1.937 seconds with the CPU-tuned Cortex-A76 provider. Each provider
preserved the exact addressed words on all six trials. One tuned house
trial took 4.465 seconds. The tuned provider stayed offline. Both
production releases were restored and Motherbrain returned as its
existing Part while the Body remained Lulled.

The combined timing and offline comparison archive is
`pete-pi-recognition-latency.f8gr75zi` on Motherbrain. Its checksum index
SHA-256 is `050676c7dd96c6c1862e452e57f47d153bea0d45ac58e680c5deb18aab911af4`.

The A76 recognizer was subsequently qualified on Motherbrain for the
two matched Ryan cues at 75 percent Forebrain gain. Two distinct
speaker processes reached ALSA DRAINING on one instrumented Play and
again on one production-source Play. The production run also observed
stdin EOF for each exact speaker PID. Neither PCM device showed XRUN in
these two runs. The service deadline released both members and the
resident participant. Capture and playback closed, and the Body returned
to Lulled. The checked production A76 configuration remained selected.
Human audibility and reply wording were unobserved.

An earlier A76 trial reached first speaker progress for the house
reply before a speaker underrun interrupted the Play. Capture then
stopped advancing during the name cue, before any new endpoint commit
or recognition launch. Recovery required restarting the owner and the
interrupted Play receipt left both member releases unconfirmed. The
later successful trials establish clean playback in their runs.
Deterministic release after a speaker fault remains open.

The passing two-cue archive is `pete-a76-two-cue-drain.zShIUqky` on
Motherbrain. Its checksum index SHA-256 is
`5b9265f632ef86a1e0133f62250faa109d55fd4dc2341eb1d11957ad43c7d7fe`.

The retained Motherbrain configuration also passed a prompt-free
operator Wake and Lull. Run `~/.local/state/pete-operator/pete wake`
on Motherbrain and leave it in the foreground. After it reports
`Listening`, run `~/.local/state/pete-operator/pete lull` in a second
terminal. This is the local operator wrapper for Hamm Creek House. It
uses a fresh pinned rendezvous and a bounded 120-second Play.

Keep the rendezvous alive through release. In an earlier trial the
wrapper stopped its rendezvous process on returning from Wake. Lull
then left the Play interrupted with both member releases unconfirmed.
With the foreground wrapper, the later prompt-free trial confirmed
both member releases and resident release for the same Play. It closed
both PCM devices, retired the rendezvous and temporary credentials, and
left the checked A76 configuration selected.

The control archive is `pete-operator/control-proof.0qgT1cia` on
Motherbrain. Its checksum index SHA-256 is
`80ebdc316e180da82fa799bf6f804358894ec3507fe37da2bd8d1c4ebaffe464`.

Recovered same-Host timings for the successful instrumented A76 Play
show Whisper launch to transcript of 2.09 and 1.98 seconds, with first
speaker progress 7.00–7.03 and 6.46–6.49 seconds after the house and
name cues ended. An extra recognition call remains unattributed. It
finished about 391 ms before the name endpoint commit. The name cue
queued for 1.08 ms. The missing post-trial clock sample leaves
cross-Host transit timing unverified for this run.

The prompt-free operator entrance also reached its 120-second service
deadline. After readiness, 396 consecutive running samples covered
98.94 seconds with both capture pointers advancing. The speaker
stayed closed. Both members and the resident released from the same
Play with the owner invocation unchanged, then the route retired.

The supplemental archives on Motherbrain are `pete-a76-successful-latency.0iWje5ot`
and `pete-operator/deadline-control-proof.2VFB1x8J`. Their respective
checksum index SHA-256 values are
`41d8db40aa47df96875203308c6be3dff84568dae8b5ad9d850211fa3440d694`
and `381004a961188c754bb99fee4428c8c0ffba16b5221f4163ca66e1c1efc01726`.
The existing Conduit evidence verifier accepted the compact installed
control package `pete-installed-control-package.IaF31CEF` with
manifest SHA-256
`795593df9e4caf92fb738a195e1a4cae398e948fe1e43cde0f8d05107e012655`.
This private package is scoped to installed speech drain, operator
Lull and deadline release. The public real-model Patchbay journey and
publication remain open under #6875.

A separate installed trial held capture open through two replies in
one Play. The checked Plot raised both turn admission and reply
limits to three while keeping `turns.exhausted` connected to
`capture.stop`. Its first Start refused before either PCM device
opened because three replies at four segments each exceeded Ryan's
attached eight-call reservation. The checked twelve-call owner IMAGE
required a new provider identity covering the same model assets and
the larger call limit.

With that IMAGE selected, one capture process consumed microphone
frames during both speaker intervals. The measured overlap was
1.937 seconds and 0.510 seconds. Both replies drained without XRUN,
and explicit Lull released both members and the resident from the
same Play. Human audibility and wording were unobserved. The
two-turn workset, eight-call Ryan configuration, and A76 member
configuration were restored and verified Lulled.

The trial and restoration archive is `pete-duplex-both-replies.OuO0PAAV` on
Motherbrain. Its checksum index SHA-256 is
`ada3c83a8a8367759806c641627b2d1910eec5a97587ac7be39d394aa2e0e86e`.

On the production releases, Pete played a Ryan-cued reply before a
45-second service deadline and again on the automatically admitted
successor. Both Plays used the same Body and participant Boots. The
microphone reopened on the successor after a 19.84-second gap between
the last and first running samples. Explicit Lull stopped the successor
with `stop_reason=operator` and both releases confirmed. The remaining
selected renewal did not occur, and the Body stayed Lulled past the
successor's nominal deadline. This trial used deadline-driven renewal.
It provides no authority for one completed Plot to stop a Live sibling.
See [#7095](https://github.com/dancxjo/conduit/issues/7095) for the
related installed-owner continuation and explicit Lull contract.

The private continuity evidence archive is
`pete-deadline-successor.Y3dvVZ9V` on Motherbrain. Its checksum index
SHA-256 is `dbcc23e061d8989cc56995a7302076f77408a3df50728af7c539c816002021d0`.

The installed Motherbrain supervisor also renewed a ten-minute Play with
the 4B model and full Whisper context. Four earlier Plays lost the carrier
roughly 180 seconds after rendezvous creation. The supervisor derived a
660-second rendezvous budget from the 600-second Play, allowing time for
preparation and release. The old Play reached its service deadline, released
both members and the resident, and the supervisor opened a successor with
advancing microphone frames.

On that successor, an addressed question reached Ollama and the reply drained
through the Motherbrain speaker with capture still running. First speaker
progress was 11.7 seconds after the cue ended. A shorter cue produced no
Ollama dispatch or speaker progress. This trial established deadline renewal
and physical PCM drain. Human audibility and turn-count renewal remain open.
The Motherbrain archive is `pete-oakesworth.wu50gVOL`. Its checksum index
SHA-256 is `c3c3368480bb7f4ca0e804f693bcdf199e0ed7a35856a93e25b3884c2be2df71`.

The rebuilt two-Host PCM fixture passed in 240.55 seconds on Victus.
Its two local kernels acknowledged three clip uplinks and 39 reply
events over loopback TCP using the 1,838-byte return Cord. The sink
drained 66,874 playback frames. It processed 4,500 quiet blocks at the
40 ms capture cadence over 180.68 seconds, with zero new clips and an
observable Sign retention gap. The third utterance added 8,359 playback
frames on the same Plays, with the exact third reply drain receipt.
These results cover the fixture's loopback Lines and deterministic sink.
An instrumented rerun timed all 39 transfers from the offer through the
consumption acknowledgment. It averaged 816 microseconds and reached
1,894 microseconds at maximum. The full rerun finished in 249.01 seconds
against its 250-second bound. The transfer timings exclude synthesis and
use loopback TCP, so they provide a local baseline for the Wi-Fi trial.

Provider recovery has a separate boundary. The ordered whole-result
generation kind can opt into a typed provider-loss result. The staged
streaming reply kind reports provider loss as a failed Host Call, and
semantic renewal requires drained kernels, terminal Cords, and confirmed
release. The quiet-tail fixture proves resumed speech after silence.
It does not exercise recovery after a model failure. A streaming
recovery proof must preserve any already delivered PCM and distinguish
the interrupted reply from clean completion before another turn plays.
Today the ordered model, committed speech, and PCM reply events each
encode only data and successful completion. An explicit interrupted
reply would need an ordered terminal disposition at each of those
boundaries. The speech committer could then discard unfinished text,
the sink could account for PCM it already accepted, and both could
advance past the same reply identity. Recovery should exercise loss
both before and after the first committed segment and confirm that a
later reply has a fresh identity.

A reply occupies part of an open Flow. Its interruption therefore needs
to travel with that reply's data and identity. The checked Fore's abnormal
terminal still ends the Flow when the selected Back cannot continue. The
Ollama stream decoder already distinguishes a missing provider close from
completion. The streaming reply codec and PCM reply codec only carry data
and completion today, so that distinction cannot reach playback in order.
A change to either wire contract needs compatible checked endpoints before
a Plan can admit the cross-Host Cord.

The recovery proof needs two controlled disconnects on a private provider:
one before any delta and one after a PCM frame has been consumed. Both
must identify the failed reply without claiming a clean drain. The second
must retain the consumed frame count, including when the terminal event
waits for Cord capacity. Exercise cancellation separately while that
terminal waits, then show a healthy response on a fresh reply identity
where the admitted provider remains available. If the selected Back
itself is lost, exercise the checked abnormal path and re-admit a Play
before the healthy response.

Keep the sink's observation separate from the producer's terminal
disposition. Today the PCM converter passes a completion marker unchanged,
and playback reports `Drained` after the player drains or `Empty` when it
received no frames. Those are successful observations. An interrupted
reply needs its own observation even if the sink drains a previously
accepted prefix. Count frames at the sink's acceptance boundary and
keep that count distinct from frames proven audible. A failed drain or
operator cancellation follows its existing terminal path.

An ordered interruption must wait behind accepted PCM under the same
byte and item limits as completion. Carry it through conversion without
synthesizing a frame. The sink advances to the next reply only after the
interruption is observed. Test refusal under a full completion Fore,
delivery after capacity returns, rejection of a repeated terminal, and
fresh reply playback. The existing pressure fix in #7285 concerns PCM
emission. These interruption tests also need to cover the sink's
observation Fore and the separately ordered terminal event.

For the separate [recorded recall follow-up](https://github.com/dancxjo/conduit/issues/6875),
the existing 18-output package passed Conduit's evidence verifier as
`diagnostic-incomplete`. Victus retains a verified copy in
`~/.local/state/pete-recorded-recall.K7x5e6kl`. Its manifest digest is
`c0321fad51cb7de7b7505977676ce4bbef2dd6fcd4bd22967b0a0fc2710c978e`.
The package remains local and the live Patchbay journey is still open.

Motherbrain's private joined-state rehearsal preserved its Host and Body
record and accepted the rebound Picture Frame cache. Neither installation
started a Boot. The remaining proof requires the installed pair to
start, deliver replies over the authenticated Line, and renew on semantic
completion with an operator Lull still able to stop it.

For the live trial, keep the owner's `conduit body status --json`
observations for the first Play, its terminal receipt, the distinct
successor, and Lull. A clean terminal receipt includes kernel drain,
terminal Cords and participant release. An operator stop has its own
cancelled receipt and last observed progress. The staged owner attaches
playback reports for its local fragment only. Its remote member release
entry identifies preparation and release, so collect Motherbrain's
playback evidence separately from the owner receipt.

The same sealed Pi 5 executable separately completed a private Boot
on Motherbrain with the checked Whisper selection and timer. Both
USB PCM directions remained closed. This verifies native recognizer
initialization on AArch64. The private IMAGE excluded the display,
capture, playback, and joined-state path.

Both Hosts also passed a private rollback rehearsal. The previous
executable refused to install while the newer checked configuration
was retained because it does not recognize the new Back pins. The
candidate executable cleared that selection through `host service
configure --clear` in the private state. The previous bundle and
checked configuration then restored the original installation record
apart from the private executable path. Motherbrain's original Mask
cache policy also validated. Neither rollback started a Boot.

## Refreshing this candidate after shared fixes land

The sealed pair remains tied to its recorded source. A trial with a later
tree needs a fresh matched pair and new IMAGEs. The development branch
includes earlier variants of several generic fixes now under review.
A merge preview against the current PR heads identified overlapping edits
in the speech pressure tests (#7285), scheduler storage (#7286), member
fragment drive (#7288), and acknowledged Cord delivery (#7290).
The bounded startup deadline change (#7287) merged in the preview.

During the refresh, use the reviewed shared implementation and check the
Pete-specific behavior at each overlap. In particular, retain the reply
completion ordering test for #7285 and verify that #7290 retires the Sign
only after the sink has consumed the value. Recheck the bounded remote
placement and the stop-to-capture path on the resulting tree before
replacing the staged pair.

The current #7288 Candidate exhausts remote Sign items in the local
authenticated fragment test. The staged Pete implementation separates
the local Drive window (8 ms, at most 16 sweeps, no idle wait) from the
remote window (96 ms, at most 64 sweeps). Its retained product test
binary passed that authenticated fragment test on Victus. Carry the
local and remote distinction into the refresh and exercise the remote
window with its selected reservation and real transport.

## Pressure evidence for the cadence soak

[#6878](https://github.com/dancxjo/conduit/issues/6878) needs to distinguish
a replaced pending value from a missed attention deadline and an evicted
trace entry. The kernel knows when the selected Cord's queue replaces its
newest pending value. That decision occurs in local routing, single remote
ingress, and atomic remote fan-out. The current route and ingress events
describe the incoming value. Patchbay's activity aggregation counts how
many observations it grouped for display.

Use the committed queue replacement as the observation boundary for every
Plot. A replacement observation needs the exact Cord and enough identity
to distinguish the replaced value from its successor. A refused write or
a blocked fan-out produces no replacement observation. Any mandatory Sign
storage must be included in preflight before queue mutation. If bounded
diagnostic evidence evicts an observation, Patchbay should show the gap
under its existing retention rules. Measure missed attention deadlines
against the Plot's declared cadence separately.

The existing coalescing tests cover local mixed-policy fan-out and remote
ingress pressure. Extend that proof to assert the recorded replacement on
each committed branch and zero replacements on a refused fan-out. Keep
confirmed-delivery Sign retirement and this new evidence distinct when
checking the shared scheduler changes in #7290.

## Time across Hosts

The current Linux operator sampling path includes the kernel Boot in its
clock basis. Motherbrain and Victus have distinct Linux Boot bases.
[Cross-Host recall](https://github.com/dancxjo/conduit/issues/6879) also
needs an admitted relation. The retrieval window currently omits a foreign
basis as `clock_mismatch`, preserving its saved timestamp.

Body time already carries Host and Boot identity, correlation generation,
uncertainty and a validity horizon. To use that evidence in retrieval,
bind the acquisition clock and scale explicitly to the correlation's
local clock. An equal clock label or equal numeric counter cannot supply
that binding. Project a comparison interval on the common Body basis
with the relation's uncertainty and rounding error. Keep the original
timestamp and relation provenance in the selected evidence. If the
relation cannot cover the sample, retain an omission and its cause.

The proof needs same-domain recall as a control, an admitted foreign
sample whose uncertainty interval fits the requested window, and refusals
for an unbound, expired or reset clock. It must also exercise an interval
that crosses the retrieval window boundary and preserve its uncertainty
in the model input. Distinct live Linux Boots establish the acquisition
environment. They do not establish a Body clock relation or a transferred
recall.
