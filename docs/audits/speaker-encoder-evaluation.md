# Speaker familiarity evidence (#7423, #7525)

## Checkpoint and signal contract

The local Daringsby file, [Voxudio release asset 266991516](https://github.com/mzdk100/voxudio/releases/tag/model)
and the [checkpoint at the release-era revision](https://github.com/mzdk100/voxudio/blob/b19e5d7597453f38cbaff03bb7c3b037ce1d9cea/checkpoint/speaker_embedding_extractor.onnx)
agree on SHA-256
`4026c25f3289465781123659e8013c53e1de1d6a97ba41c712e68848768c710e`.
The asset is 3,273,561 bytes. The proof uses an operator-supplied copy.
The [repository license](https://github.com/mzdk100/voxudio/blob/b19e5d7597453f38cbaff03bb7c3b037ce1d9cea/LICENSE)
is Apache-2.0. Training data, upstream weight lineage, redistribution rights
for those weights and independent verification performance remain unverified.
Keep the checkpoint out of the repository.

The matching [export example](https://github.com/mzdk100/voxudio/blob/b19e5d7597453f38cbaff03bb7c3b037ce1d9cea/see.py)
and [Rust consumer](https://github.com/mzdk100/voxudio/blob/b19e5d7597453f38cbaff03bb7c3b037ce1d9cea/voxudio-rs/src/model/see.rs)
require 22,050 Hz. The [reference encoder](https://github.com/mzdk100/voxudio/blob/b19e5d7597453f38cbaff03bb7c3b037ce1d9cea/model/see.py)
forms a spectrogram with a 1,024-sample window and 256-sample hop, then
uses layer normalization, six convolutional layers, a 128-unit GRU and a
256-dimensional projection. Its example uses 16 kHz for speech detection
and maps active spans onto the encoder grid. The two rates serve different
operations. Verify exported behavior independently of Python loop semantics.

The [installed proof](native-model-inference-profile.md#fixed-window-encoder-5220-7525)
uses 16,000 mono F32 samples at 22,050 Hz (about 726 ms). A second requires
88,200 bytes, beyond the 65,536-byte inline tensor bound. A raw tensor's
shape alone cannot attest its cadence. The synthetic
proof starts with signed mono 16 kHz PCM and uses the recognition projection
and clip binding shared with spoken Chat. A controlled ASR result carries
the same opaque interval. A SHA-256 and length check precedes conversion.
The clip-relative target offset and count distinguish windows sharing
that source. Before inference, the fixture qualifies the interval with the
finite microphone producer’s Play and placement. The simulated producer uses
the installed clock derivation. Live routing still needs to carry that
qualification from the admitted capture branch.

A separate step in the same check sends a synthetic tone through the selected
finite microphone provider and planned speech window Cord. It verifies all
21 delivered blocks against the original PCM, including the 16-frame tail.
The Host rejects an interval one frame beyond delivery and refuses new
qualification after retirement. Changing one byte of the clip fails before
overwriting the projected tensor. The sealed worker consumes that tensor
and returns a finite feature vector. This step uses a fixture executable,
without physical capture, personal enrollment or a live speaker decision.

`audio/s16-mono-16000-to-f32-22050-hann-sinc32@1` maps target index k
to source position 320k/441. Each of the 441 precomputed fractional phases
uses a DC-normalized Hann-windowed sinc over 32 source frames, from 15 before
the floor of that position to 16 after. Index zero refers to the source
origin. There is no output timestamp shift. Insufficient left or right
context refuses the window instead of padding. The proof checks a 440 Hz
reference across blocks and a second overlapping slice. It runs the converter
in caller storage before Play. Live scheduling, quality gates, consent and
a checked selection policy remain open. No live microphone is exercised.

An admitted resource-backed tensor or separately calibrated window aggregation
is needed for longer trials. Overlapping windows share evidence.

## Published synthetic pages and recovery (#7422, #3954)

`cargo xtask check model-native-window` also runs two independent instances
of the pinned encoder on synthetic tones. In the producer process a native
graphical Mask on a memory display presents a bounded name entry followed
by a separate local enrollment confirmation or decline. Scripted input
submits ordinary Face interactions. The previous entry and a previous
session’s choice must fail against the current Show. The fixture supplies
the private view and session-to-participant mapping. An installed
`familiarity-introduction` Play accepts a name submission only for review.
Confirmation requires a later revision, the exact reviewed proposal and
the current participant binding. The owner supplies these facts after
the Mask checks the interaction. The Plot receives no name or audio.
Confirmation order is reversed relative
to gallery slot order. The replacement process runs no introduction.

Before projecting enrollment samples, an installed `familiarity-sample` Play checks each offer. The
fixture takes consent and participant binding from the matching scripted
session and supplies sample confirmation, quality and single-speaker facts.
Source qualification, capture frame bounds, playback reference coverage,
accepted intervals and remaining capacity come from the controlled run.
A decline, another participant’s confirmation, a repeated interval offered
to the other slot, a replacement producer and a full slot must each get the corresponding
refusal. Those offers skip window conversion and inference. Each still
yields a committed user message from controlled recognition. The trial
uses one ordered capture timeline and a two-sample limit per slot. The
first slot contains 440 Hz and the second contains 880 Hz and 881 Hz from
separate intervals. It does not
establish real speaker quality, liveness or participant consent.

The producer publishes three immutable pages and their manifest. The selected IMAGE residence Plot
publishes a bounded synthetic owner record and commits its reference through
`keep ResourceRef? <= 1KiB for life`. One version covers the exact manifest
reference, two slots with independent consent flags and optional chosen
names, the gallery consent and binding revisions, and the indexed consent
revision. No authority accompanies the record.
The producer then prepares an authorized deletion, writes both remaining
pages at the successor generation and exits before publishing its manifest.
A replacement Boot runs the read-only Plot with no manifest input. Its recovered Current
selects an independent snapshot read Play. The fixture checks the owner
record against the retained reference, then selects a separate read of
the referenced manifest. Exact content, generation and
profile checks precede opening all three pages under fresh read grants. With
query authority, an installed exact-search Play ranks the repeated tone
first. A separate source read must return all 256 components unchanged.

Three controlled recognition events commit identical words under distinct
turn identities. Independent searches of repeated 440 Hz and 880 Hz tones
select different slots. For 880 Hz the top two records belong to the same
slot. A two-hit search must leave the turn unnamed. A complete search
compares the winning score to the third hit from the other slot. The
fixture checks the exact difference on the comparison scale. It applies the later result first, checks
each label alone, then displays both recovered names on a single private
Face in turn order. Crossing the two intervals leaves both rows unnamed.
A held-out 1320 Hz tone has a matching interval and distinct best scores
for the two profiles below the repeat threshold. It stays unnamed alongside both named
turns. A separate adverse gallery assigns the same 440 Hz features to two
different slots. Both score as highly as the successful repeat. The tie
must leave the row unnamed regardless of ordering.

The three searches of the 440 Hz tone against the original gallery must
yield identical ranked hits.
Only the matching interval and producer can put the fixture name above the
text in the native graphical Mask. An earlier interval from the same Play
and the same frame offset on a replacement microphone Boot both leave the
row unnamed. So do an old result after a gallery generation change and the
two records of the sole remaining profile after deletion. The exact-repeat test maps cosine
to unsigned millionths and requires the top bin. This tests correlation
and projection, not a calibrated threshold for people.

Before publishing any gallery change, the fixture reuses the successful
search and committed row. Switching to a shared view, withdrawing consent,
renewing consent at a later revision or correcting the binding each returns
the original shared Face unchanged. The native graphical commands must show
“Human” above the text and omit the fixture name everywhere. The fixture
uses the recovered revisions as its baseline and supplies these hypothetical
changes directly.

The scanout trial uses a synthetic Chat Body and Wake and a single native
read-only Mask on a cooperative 1280 × 800 memory display. It commits the
shared Face, the private Face and a shared successor. Replaying the original
shared revision after the private Show would violate the compositor’s
monotonic revision requirement. The owner therefore prepares the successor
from the canonical shared Face at a fresh revision. The private pixels must
differ and every restored pixel must equal the first frame. A second run fails the
display commit during withdrawal. Pending writes do not change the visible
buffer. The private pixels remain visible despite the loss of the Show and
render receipt. Restoring output alone produces no Show. The fixture owner
then requests a fresh revision and Play, verifying that the committed pixels
again match the original shared frame. Physical scanout and delivery of a
live withdrawal event remain unverified.

The fixture drives a correction from Alex to Aleks through the native
graphical Mask. Entry and review are separate Shows. The review displays
only the proposed name and explains that voice samples stay unchanged.
The confirmation action identifies the selected slot and binding revision.
The installed introduction Plot must refuse a different participant’s
confirmation. Declining and replaying old interactions cannot change the
binding. Only the accepted proposal supplies the replacement text.

The owner
publishes a new binding revision and commits its reference through Body KEEP.
A replacement Boot must reject the previous owner bytes and the old private
label. It reads the same manifest under fresh selections and repeats the
query. The ordered hits must remain identical while the private Chat heading
changes to Aleks. This exercises persistence and projection. The Mask input and
participant association are synthetic. In two controlled interleavings, a second review remains on
screen while the owner commits either the correction or withdrawal and
recovers on a new Boot. The Mask accepts the late choice against its own
current Show. The owner compares the original and recovered references.
The installed Plot refuses confirmation in both cases, so neither stale
proposal supplies a name. This covers changes before the decision.

A separate correction to Alec completes confirmation before withdrawal.
The fixture delays that write until the withdrawn owner has been recovered.
Each update requires the exact reviewed KEEP bytes in the selected Body
residence. Initial creation requires absence. The delayed writer receives
`StaleRecovery` before Play starts, emits no Current and leaves every file
unchanged. A matching predecessor pins its generation through recovery.
Linux writers serialize the subsequent generation check and publication
on the binding directory. This protects one State among cooperating writers.
It does not make the biography, index pages and KEEP one atomic transaction.
Physical input and participant authority remain unverified.

The owner then commits withdrawal with the original manifest still current.
The consent revision advances. The first slot loses consent and its name,
while the second slot retains both. A new Boot
recovers that state before deletion proceeds. The in-flight hit stays
unnamed even at the unchanged gallery generation. The checked
`familiarity-query` Plot holds complete searches because the indexed
consent revision still lags. It requires the exact current manifest and
equal revisions. This conservative rule pauses the entire gallery when
the search would include an ineligible profile.

Before opening a search adapter the fixture owner compares the selected
manifest reference with the recovered one. That fact, both revisions,
the count of consenting profiles and the indexed sample count enter
the checked query Plot. The harness prepares two Plans for the same
Plot with distinct installed expression Backs and reuses them across
revisions. Both must complete with a single decision matching the reference
evaluation. The installed decision controls whether the adapter is opened.
The original gallery reuses one installed search Host and Plan for both
enrolled tones, a held-out tone and a truncated query. Each Play checks the
current owner against the manifest bound to that adapter. Substituting a
different gallery refuses the query. After correction, withdrawal must also
block the already prepared replacement search before any deletion runs.
The refusal cases fail if the opening callback runs. Running both Plans
is a conformance check. The harness still connects separate Plays and
does not implement continuous admission on a live microphone route.

The private display Plot checks gallery identity again when projecting a
completed result. The fixture compares the manifest selected for the search
with both the original owner record and the latest owner record. A control
replaces just the manifest after a successful search, keeping the generation,
consent revision, bindings, scores and utterance fixed. The private Chat row
stays unnamed with the replacement and shows the approved label with the
original. This tests two explicit owner snapshots. A live owner must still
supply the current snapshot and preserve the result's exact provenance.

The owner then reconciles the staged pages under fresh write authority,
publishes the new manifest and records the applied consent revision.
Another Boot recovers both samples of the remaining profile. The old manifest still
fails the query check. The new one passes under separate query authority.
The recovered state feeds the display decision for the old result and
the remaining profile.

The second withdrawal removes the remaining binding before either sample
is deleted. Each recovery inventories source identities by exact slot value
under fresh page reads. An incomplete selection or wrong manifest reference
must fail instead of reporting an empty inventory. Separate delete authority
is required for each mutation. The fixture recovers two samples, then one,
then zero under three new Boots. Neither a similarity search nor a retained
deletion cursor is needed. The policy refuses to open a query adapter
throughout, including after the revisions agree on the empty gallery.

The fixture retains completed Wakes through the bounded biography archive,
synchronizing and validating each segment before using the compacted Body.
This is logical removal from the current index. Historical pages and owner records remain.
No participant data enters this fixture.

The harness supplies the retained Body, synthetic consent and quality facts,
selects grants and connects separate Plays. Ranking and display run through
the checked expression evaluators after the installed search. No microphone
or participant enrollment is involved.
This exercises hosted Body-lived KEEP for an owner record reference after a
completed publication. It does not establish power-loss safety, an atomic
multi-file transaction, a recoverable consent ledger or identification
accuracy. A live consumer needs a current
authorized source generation across Lull, Wake and restart. Derived indexes
must be replaceable from permitted evidence and stale results must lose
eligibility immediately upon withdrawal. A surviving file grants no access.

## Private graphical projection (#7525)

A separate synthetic test reopens 24 exact sign-pattern vectors grouped into
eight opaque profiles. The installed search returns a complete ranking and
a four-hit prefix in separate Plays. The test feeds the returned hits to
the checked ranking and private display expressions. The prefix contains a
distinct runner-up but still fails the completeness gate.

The fixture supplies a confirmed label and exact turn association. The native
graphical Mask emits that heading immediately before the first question even
after a second question arrives. Withdrawal or a different binding slot leaves
the questions visible without that label. The private projection changes the
Face identity and revision. It preserves message text, authorship and Body
reply segments. Rebuild from the original shared Face for each decision and
discard the previous private revision when authorization changes.

This inspects graphics commands without a physical screen. It does not join
the synthetic tone encoder trial to a real participant, supply durable consent,
or install a private route on a live Body. The route owner must correlate the
capture interval, utterance and current Face, fund the projection and ensure
only the selected private audience receives it.

## Held-out synthetic speech controls

The optional native window comparison runs without a microphone, LLM or
personal enrollment. The external lab generator
[`voice_controls.py`](../../proof/audio/playback-reference/native/voice_controls.py)
takes the Tongues worker bundle described in the
[room checkpoint](../../plots/live-conversation/CHECKPOINT.md), a directory
of operator-supplied voice models with JSON sidecars, and a new output path.
Use its second sentence list with `--second`. Only use the generated
controls for this comparison. Each file holds 18 consecutive 2.5-second
16 kHz mono S16LE clips, ordered by voice then sentence. With the native
window equipment selected as in the [native proof](native-model-inference-profile.md#fixed-window-encoder-5220-7525),
supply the file as `CONDUIT_TEST_SYNTHETIC_VOICES` to
`cargo xtask check model-native-window`. Look for six synthetic result
lines. A run without the file exercises the original controls only.

For each voice, the first three phrases form one profile and the last
three are queries on a different simulated capture Boot. Each comparison
excludes one profile completely. Each clip contributes one observation.
The first window starts at sample 3308 on the 22,050 Hz grid. The pooled
control adds windows at 19845 and 36383. Normalize the individual vectors,
sum and normalize per clip, then sum and normalize per profile. The
diagnostic compares cosine scores outside the live decision path.

On Forebrain, each pair of enrolled voices ranked correctly for all six
known queries in both lists. The table gives the lowest genuine score
minus the highest score assigned to any of the three unseen queries.
A negative gap means no single minimum score separates these examples.
The rows reuse queries and are not independent trials.

| Excluded voice | First list, one window | First list, three | Second list, one | Second list, three |
| --- | ---: | ---: | ---: | ---: |
| Ryan medium | 0.052 | 0.190 | 0.141 | 0.214 |
| Amy medium | 0.021 | 0.033 | 0.042 | -0.006 |
| LJSpeech high | -0.053 | 0.026 | 0.004 | -0.003 |

The input SHA-256 digests were
`31dd78de95b50bde1842897b25d23c14a3799ad0c64190d2d05e9286b0f10397`
and `04c3077c63e1c089339ef19ec315df569c2799b164413729f92fb985253be23a`.
New synthesis can vary. No threshold was fitted and no names were
assigned. These synthetic voices do not measure human error rates.

## Comparative protocol, pending participant consent

Use the same authorized source intervals for Voxudio, SpeechBrain ECAPA-TDNN
and a pinned WeSpeaker checkpoint. Record exact weights, frontend, precision,
Back and device for each. Rebuild each gallery in its own embedding space.
Keep device latency and model preparation separate from warm execution and
time from end of speech to display. Record peak backing and gallery bytes.

1. Partition by participant, recording session and source interval before
   slicing. Keep enrollment, calibration and held-out sessions disjoint.
   Enrolled speakers recur across sessions with new phrases. Reserve distinct
   unseen speakers for calibration and evaluation. Derived copies stay with
   their source. Repeat a recording only as a numerical control.
2. With explicit local consent and a confirmed binding, try 20–60 seconds
   of varied enrollment speech per person. Compare 1, 2, 3, 5 and 10 seconds
   of usable speech when supported. Report insufficient or unsupported trials
   separately. Vary day, microphone, position, noise and distance. Include
   alternating speakers, overlap, playback of Pete, replay, silence, provider
   loss and restart. Preserve the basic Chat turn on familiarity failure.
3. Reject nonfinite and zero-norm observations. Compare a normalized sum of
   unit vectors with bounded individual templates using exact cosine search.
   Group by opaque profile before selecting a distinct runner-up. Track
   dispersion and independent source counts. Calibrate score and margin
   per profile configuration on calibration sessions only. Freeze both before
   evaluation. Never turn a cosine into an identity probability.
4. Tabulate counts and denominators by condition. Report unknown speakers
   assigned a name over unknown trials, enrolled speakers left unnamed over
   enrolled trials, wrong names over enrolled trials, and abstentions over all
   trials. Keep ambiguous, insufficient, unavailable and unknown distinct.
   Report correct names and coverage alongside errors. Empty denominators
   are unavailable. Report participant and session counts with every result.
5. Keep provisional results separate. Only explicit confirmation and current
   consent can add evidence. Test correction, withdrawal, deletion and restart
   against stale gallery generations. A match grants no authority. Never log
   names, raw audio or feature vectors in benchmark reports.

Use checked source for portable ranking and policy (#7514). Evaluate temporal
accumulation (#7425) only after measuring independent trials and calibrating
speaker changes. No recognition accuracy or enrollment claim follows from
the current synthetic execution proof.
