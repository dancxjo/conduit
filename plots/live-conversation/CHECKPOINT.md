# Pete working checkpoint, 22 December

Use the combined `codex/pete-working-checkpoint` branch. Preserve the exact
commit used for a run with `git rev-parse HEAD`. This is a development
candidate. No installed owner has been migrated by checking out this tree.

## Resume the conversation

1. Run `cargo xtask check owner-face`. Inspect
   [the encounter](encounter.conduit), [follow-up](follow-up.conduit) and
   [Chat](main.conduit) together. Keep the acknowledged Chat action as the
   entry to the existing conversation. The first turn needs an address.
   A qualified second turn within 30 seconds can omit it.
2. Follow the [stopped owner review](README.md#review-streaming-model-equipment-on-each-host)
   with the current Body and workload revision. Preserve the installed workset
   and keys. A private Boot advertisement expires with that Boot.
3. Use Motherbrain's USB Audio Device for capture and playback. Forebrain
   supplies recognition, model execution and the independent prompt speaker.
   Check the selected sound card and mixer first. The measured USB setting
   was 49 percent. Avoid opening a second capture handle during a Play.
4. Compare the [four-clause probe](README.md#committed-text-through-the-frozen-ryan-worker)
   with the [selected-speaker run](README.md#selected-speaker-run-for-7407).
   The latter uses eSpeak and controlled input. The former uses Tongues
   and the frozen ONNX worker with synthetic text. Neither proves the
   combined experience.

The 22 December physical check used the four-clause probe's optional
in-memory observer. It received four little-endian byte counts followed by
22,050 Hz mono F32 samples. The test joined the clauses with 6,000 silent
frames between them, converted to 48 kHz stereo signed 16-bit PCM and played
once. Capture began 350 ms before playback. Motherbrain returned 112,000
mono samples at 16 kHz with peak magnitude 1,836. Forebrain Whisper Tiny
English found Pete, worth, listening, conversation and know. Only the
presence checks were retained. This used temporary diagnostic wiring.
There is no supported one-command physical replay yet.

Next connect the existing committed Chat output to the shared Ryan
realization under the selected spoken Mask. Keep recognition open through
playback and classify the matching self-observation before addressing.
Test with a new question and a related unaddressed follow-up. Record one
Wake identity, distinct turn identities, ordered audio acknowledgements,
time to first sound, end of playback and continued capture. Reject a
third turn caused by Pete hearing himself.

## Recognize across restarts

Use the introduction, sample, query, ranking and display Plots in this
directory. Run the catalogue and paged recovery checks before collecting
anything. A fresh Boot needs new read authority. An empty published gallery
and a missing manifest have different meanings. Keep original authorized
records separate from rebuildable indexes under #3954.

For #7525 use explicit local opt-in and confirmed display names. Enroll
two participants with varied phrases. Restart, disable LLMs and test new
sentences plus unknown, overlapping and replayed speech. Check the private
Chat label, correction and revocation. Leave ambiguous speech unnamed.
The synthetic gallery evidence does not establish personal recognition.

## Play and recover a patch

Run `cargo xtask prove journey patchbay --on native` for the current
workbench. Start from the ordinary oscillator and one-pole filter in
`semantics/audio/dsp/`. The finite composition reference is
`targets/std/tests/fixtures/acoustic-value-frame.conduit`. It does not
establish a playable instrument. Verify audible gain and filter changes
during the same Play, then save and reopen the actual patch and controls
under a fresh Boot. Compare the restored Source, controls and selected
audio route before declaring recovery.

## Two-turn acoustic fixture on the lab pair

The subsequent opt-in test
`microphone_intervals_reach_two_committed_spoken_replies` exercises one
`chat-turn-stream` Play. The internal operator fixture is
`proof/audio/playback-reference/native/room_chat.py`. It requires an
explicit audio authorization, the compiled `committed_chat_face_stream`
test executable and a Tongues bundle containing the release
`probe/target/release/tongues-ryan-worker` and its ORT library in `ort/`.
Use the Rust worker source in the same proof directory and the pinned
Tongues revision in the README. The observer in `room_voice.py` counts
completed requests across cues and replies. After 32 it closes input,
requires a successful exit and prepares a fresh worker on the next request
within the original time budget. A truncated or abandoned stream ends the
session. A device-free Forebrain check rendered 34 requests through Ryan
Medium and verified clean handoff before request 33. This exercises the
external observer only.

The foreground fixture runs on Forebrain,
with the installed Ryan Medium and Whisper Tiny English assets, local
Gemma 3, passwordless SSH to Motherbrain, exclusive USB capture and
playback, and the specified Forebrain mixer setting. It temporarily raises
the cue speaker and restores it after each question. Keep a supervising
timeout and verify both mixers and capture closure on exit.

The observer sends only mono 16 kHz signed PCM intervals with frame offsets
to the recognition adapter. It reads the committed reply selected by the
spoken Mask and reports the external player's drained byte count. It never
issues a Conduit audio receipt. An initial lab run returned “My full name
is Pete Oakesworth.” followed by “Blue.” after an unrelated sky question.
The short second answer was not independently intelligible to the room
recognizer. The current fixture instead asks why ice floats. The room
microphone recovered Pete and worth after the first answer, then ice and
water after the second. The returned markers alone cannot establish the
scientific correctness of the answer.

One USB capture handle spans both prompts and both answers. The second
prompt starts only after the first reply drains. Each listen now streams
100 ms microphone blocks to the existing Tongues endpoint detector. The
fixture applies fixed 4× capture gain, a 17,000 millionths RMS threshold,
a 12-frame onset window and 800 ms trailing silence on address (400 ms on follow-up). It retains up to
600 ms extra lead-in within that listen so the quiet vocative survives.
The earlier higher gain admitted room noise through the clip ceiling.
Without the lead-in, the truncated question took the Face reading route.

The detector selected 37,920 and 43,840 samples in one successful run.
Whisper took 1.23 s per clip. Chat committed replies 284 and 315 ms after
submission. The microphone returned Pete and worth, then ice, water and
float. The test checks the first address and the absence of another
address in the second recognized message.

The fixture still opens each listen and holds the closed-turn callback
during a bounded handoff. It cannot certify autophony discrimination,
continuous scheduling, the standing Body, or speech through a Plan-selected
Ryan Back. Do not deploy this observer as a service.

### Forebrain cue onset

Three direct digital renders contained the opening “Why”. With silent
padding, the first 100–200 ms measured near the room noise floor on
Motherbrain. Even a second of digital silence failed to preserve the word.
The Forebrain fixture now sends a ramped 460 Hz signal at about −40 dBFS
for 500 ms through the same ALSA stream before each cue. This only affects
the test speaker. The address detector now ends at 800 ms of quiet.

In the integrated rerun the physical intervals were 56,480 and 50,240
frames. Whisper recovered all six words of “Why does ice float in water?”
in order. The test refuses a missing opening word before submitting the
recognized message. Three reply segments drained. Independent microphone
checks found ice, water, dense and float in the first, no tracked keywords
in the second and water in the third. These observations do not establish
verbatim acoustic reproduction of the full reply.

### Playback timing and remaining waits

The room fixture now writes each bounded Ryan packet as it arrives over a
private SSH connection shared with capture. It checks partial writes and
requires the speaker process to drain successfully before reporting bytes.
The diagnostic microphone reader takes its post-roll and runs Whisper on a
separate thread. At most two observations are outstanding. An unavailable
or overwritten range cannot be reported as observed.

In the 22 December streaming run the first Ryan packet arrived 148 ms
after the fixture began processing the name reply and 180 ms into the
first follow-up segment. These are packet times, not time to audible sound.
Whisper took 1.22 and 1.24 s before Chat submission. The follow-up's three
segments committed 336, 444 and 461 ms after submission. The last speaker
drain was at 8.18 s for 292,352 PCM bytes (6.63 s of audio). The microphone
recovered all six question words, both name markers and selected words
from the first and third response segments. The middle segment drained
without matching a tracked keyword. The fixture still opens one player per
segment and waits for its drain before requesting the next synthesis.

### Recognition after capture overlap

The next room run checked the installed Whisper executable and model during
capture, at most 64 reads of 64 KiB per 100 ms block. Each listen owns a
fresh scanner. The final read, digest comparison and both path checks stay
on the launch path. Dropping a listen abandons the scan. The installed
non-overlapping callers retain their previous verification path.

With this change the post-endpoint recognition calls took 353 and 326 ms
on Forebrain. Chat committed its first segments 288 and 338 ms after
submission. The first Ryan packets arrived 153 and 201 ms into processing
those segments. These separate measurements exclude the 650 ms silence
window and cannot establish time to first audible sound. All six words of
the second question were recognized and all three answer segments drained.
The microphone returned the surname marker and selected answer words.
No personal enrollment or autonomous listening was involved.

On shortening the follow-up silence window to 400 ms, one run at the
earlier −52 dBFS cue lead-in missed “Why”. Two trials at −40 dBFS
recovered the six words both from the endpoint and independently from
the full microphone interval. The latter check also passed with 250 ms
of extra trailing zeros. This does not isolate the cause of the miss.
Keep the exact-word assertion when repeating the acoustic regression.

### Unscripted room participant

The internal observer also accepts `--authorize-participant-audio` in
place of `--authorize-room-audio` with the same executable and bundle.
Use only with a consenting speaker. This selects a separate ignored test,
skips Forebrain cue generation, mixer access and reply transcription, and
prints each listening window. Start with “Pete” or “Hey Pete” and a
question. Wait for “Listening for follow-up” after the reply drains and
ask a related question without the name. The address window allows eight
seconds. The follow-up capture can wait up to 30 seconds including
endpoint silence. The checked follow-up policy still counts time from
the previous admission, including playback and recognition. The acoustic Play requests
a stop after 70 seconds. The external capture remains bounded to 85 seconds. No enrollment occurs. Before the first Chat input,
silence or an unrelated utterance opens a fresh interval on the same
microphone, up to three address windows total. No samples from the missed
interval are resubmitted. After a silent follow-up or an unaddressed
utterance recognized after expiry, the participant fixture opens up to two
fresh eight-second address windows on the same handle. A new admission
renews the checked follow-up period. The original two-turn scripted mode
still requires the exact ice cue.

In a physical trial a separate Forebrain speaker process asked “Hey Pete,
tell me the capital of Japan.” and “And what about France?” over the air.
A temporary observer checked the committed text for Tokyo and Paris
respectively before Ryan synthesis. Both checks passed and the player
drained both replies. The follow-up took 306 ms for recognition, 263 ms
to first commit after submission and 48 ms to first Ryan packet after
handoff. This excludes endpoint silence and speaker startup. Two previous
attempts failed the first-address gate. These were synthetic stimuli,
not a human trial or independent confirmation of audible words. The two
turns share a fixture context and Play, with no standing listener after exit.


A subsequent participant-mode run left the first window silent and played
“The window is open” from a separate process in the second. Neither
produced a Chat input. The third window accepted the Japan question.
The France follow-up required no new address. The temporary text check
again found Tokyo and Paris in the respective replies. Both players
drained in the same run. Recognition took 328 and 313 ms for the two
admitted turns. Recovery did not require a microphone or process restart.
This demonstrates recovery after a missed address, not a lower miss rate.

### Four turns in one Play

Participant mode accepts an optional final turn count of 2, 3 or 4 after
the bundle path. The default remains two. Each new listen starts after
the preceding reply drains. The observer checks the turn number and the
test compares every acknowledged segment with its committed Face text.
The Play closes its input when the last selected question is admitted.
Four is the existing generated-turn bound. There is no automatic rollover.

To repeat the separate acoustic regression, select
`--authorize-context-audio` with the same executable and bundle and no
turn count. Forebrain asks for Japan's capital and follows with “And what
about France?”, “What about Italy?” and “And Germany?” on the same USB
capture. Only the first cue addresses Pete. Expected city names are
checked in committed output only. The cue text is never submitted to Chat.

In the first integrated run all four expected names appeared in order and
Ryan playback drained for each. The independent microphone check identified
Tokyo only. An empty marker list is inconclusive. Recognition took 297–331
ms, first commit 222–274 ms after submission and first Ryan packet 25–45
ms after handoff. These measurements exclude endpoint silence and do not
establish audible latency, human intelligibility or a standing owner Wake.

A stricter rerun checked all words of each follow-up before Chat admission.
The first words “And”, “What” and “And” survived. A missing word, wrong
turn, extra speech or failed cue player now fails the context trial.
These assertions apply only to the synthetic cues. Participant speech
has no expected transcript.

All four expected capitals reached committed output in one Play and all
four Ryan segments drained. Recognition took 293–359 ms and submission
to commit took 254–286 ms. The separate room transcription recovered
Tokyo and Paris only. Forward versus reversed scores were 0.665/0.278,
0.676/0.348, 0.756/0.675 and 0.642/0.283. The narrow third margin leaves
the pronunciation of Rome unresolved. Both mixers returned to their
initial settings and the USB capture handle closed.

### Acoustic return and segment spacing

Both synthetic room modes use NumPy and SciPy on Forebrain. The observer
compares the exact bounded Ryan packets against the continuous microphone
ring after playback. It resamples 22,050 Hz to 16 kHz and searches full
overlaps for the strongest absolute cross-product. It reports a normalized
score at that offset and a separately aligned reversed-reference control.
Participant mode skips both this comparison and the diagnostic transcription.
No score is a playback receipt, word recognition or an admission decision.

For Tokyo, Paris, Rome and Berlin the forward scores were 0.724, 0.571,
0.687 and 0.663, versus 0.240, 0.123, 0.495 and 0.406 reversed. The
microphone recognizer identified Tokyo and Paris only. The listener
reported a pronunciation issue with Rome. Check Tongues pronunciation
separately before treating this as intelligible speech.

The three ice-answer segments measured 0.528, 0.441 and 0.644 forward
versus 0.121, 0.060 and 0.261 reversed. The estimated spacing between
aligned PCM buffers was 518 and 328 ms. This excludes pauses within the
rendered audio. In this baseline each segment waited for the preceding
external player to drain before requesting synthesis.

The observer now accepts one successor while the current player drains.
The sender checks the selected committed Mask text before staging it.
One ordered reader checks the exact turn, index and bounded whole-sample
byte count before releasing credit. The observer starts the initial player
in parallel with synthesis and can hold one successor packet at the drain
gate. Its active player queue holds two packets. It never acknowledges
synthesis as playback or starts a second player before the first drains.

Two physical reruns prepared both successor packets during preceding
playback. Estimated gaps were 65 and 191 ms, then 140 and 178 ms with
concurrent initial player setup. All segments drained in order and each
forward return exceeded its reversed control. These are individual runs,
not a latency guarantee. The external player still reopens per segment.

### Physical input through the checked encounter

The physical fixture now prepares the encounter and follow-up expressions
from this directory. It binds the deadline to the committed Fore's Play ID.
The spoken Mask applies the selected encounter policy to the qualified
recognition event. Only successful Chat admission renews the clock.
The fixture still selects the given name and alias explicitly and uses
a fixture Show. Its initial participant prefilter can request another
capture but cannot admit a turn. The scripted cue checks additionally
require omission of the name on follow-ups to prove that path.

In the four-turn room regression the committed replies contained all
four expected capitals. Only Tokyo was recognizable in the independent
microphone transcript. A controlled Mask test retained the punctuation
in “Hey, Pete, tell me about Mars.”, refused a follow-up before admission,
accepted it at 29 seconds and refused it at 30 seconds. Ordinary text
matching remains exact. Spoken matching also permits a comma immediately
before the configured space in a multiword address.

The physical fixture still uses a local Chat input queue. A resident
owner must supply lifecycle, current contribution and Show evidence for
its own dispatch. This run did not establish those prerequisites.

The two-cue regression requires the first question to select the Mask's
deterministic name reading on the current Face. The observer reserves
turn zero for this text readout, checks the external player drain and
opens the next listen. It does not fabricate a Show completion. The
follow-up about ice enters Chat as its first user message. In a physical
run the reading contained Pete Oakesworth and drained 64,512 PCM bytes.
Whisper recovered the complete unaddressed question. Both generated
segments drained with a 171 ms estimated buffer gap. The microphone
correlated with the reading but returned no name keywords. Only the
opening interval supports a deterministic reading in this fixture.

### Paired recognition check

Eight independent physical cue intervals (four name questions and four
ice questions) were decoded in memory with the same Whisper CLI, English
and four threads on Forebrain. Each pair used identical complete microphone
samples with 4× gain. Model order alternated between pairs of questions.
Both Tiny English and Base English recovered all eight normalized word
sequences. Median CLI times were 318 and 636 ms respectively, rounded to
milliseconds. This compares complete clips outside Host admission. Base
has no selected coverage declaration in this run. Keep Tiny selected.

Two more two-turn runs compared the Tongues interval with the same audio
extended to the start, end or both edges of the supplied 100 ms blocks.
All four recognized sequences agreed across all four cuts. This does not
resolve earlier occasional misses. Optional lead-in is capped by both the
start of this listen and remaining capacity in the 96,000-frame clip.
The input ring retains the latest six seconds, advancing by 160 samples
before each detector decision. It discards expired samples without resetting
the detector when a listen crosses eight seconds. The maximum utterance
length stays unchanged.

### Delayed follow-up regression

The context trial now waits nine seconds after the first drain before
playing the France cue. This is a stricter trial than the earlier four-turn
run. It also decodes each synthetic cue directly before opening capture.
The diagnostic resamples to 16 kHz and pads 600 ms before and 400 ms after.
It never supplies Chat input, retries a cue or selects a preferred render.

The first delayed trial recovered every word of the France and Italy
questions. Their answers drained and the microphone transcription found
Paris and Rome. The last question failed the opening-word check. A separate
control played one render of “And Germany?” three times. Tiny English heard
“In Germany” in the digital source and in all three room captures.
The next integrated run decoded the France cue correctly before playback
but failed its final word check in the room. These trials establish a
successful delayed follow-up and a remaining recognition failure. They
do not establish reliable four-turn conversation after a pause.

### Returning after expiry

Select `--authorize-readdress-audio` instead of the two-turn flag with the
same executable and bundle. The observer asks about Japan, sends 300
quiet 100 ms capture blocks without a cue, then asks about Spain without
addressing Pete. The test requires a complete recognized question and an
expired checked encounter. It must reopen without submitting Spain to Chat.
The observer then addresses Pete about France and asks about Italy without
a new address. Three replies must commit Tokyo, Paris and Rome in order
and drain. No expected words are sent to the model by the observer.

The controlled encounter test rejects an unaddressed request at 30 seconds
and keeps rejecting it after a provisional fresh address. Admission of
that address makes the next follow-up eligible in the same Play.

The physical evidence is partial. An early run drained three replies but
only the third contained the expected capital. Subsequent runs check each
input independently before submission. One missed the opening address.
In the separated-vocative run, Tokyo drained, the complete Spain question
was recognized after expiry and no Chat input was submitted for it.
The next address was detected but the transcript failed the word check
at “capital”. All four digital cues had decoded correctly. This remains
a bounded lab fixture with intermittent recognition failures.

### Address recognition diagnostics

A separate paired comparison on Forebrain used eight synthetic questions
over the air, including two starting with just the given name. Each pair
used the same in-memory Motherbrain samples at 4× gain. The diagnostic
aligned each rendered cue with its microphone return and included up to
600 ms before and 400 ms after it. This alignment is available to the
lab observer only. Model order alternated. Tiny English recovered 5/8
word sequences (median 321 ms rounded), Base English 6/8 (623 ms).
Base additionally recovered “And Germany?”. Both missed both given-name
openings. These are CLI measurements outside the planned recognition path.

On a second set of twelve synthetic questions, Tiny English decoded each
clip without a hint, with “Pete.” and with “Pete Oakesworth.”. Each
condition recovered 5/12 complete sequences. Of five intended addresses,
only the “Hey Pete” example started with a recognized address in all
three conditions. None of the other seven clips began with a detected
address. This small sample does not establish a false acceptance rate.
No hint, alternate model, or fuzzy name matching was installed.

The opening and renewal checks share the encounter's selected address
set with Mask routing. They do not add aliases inferred from failed
transcriptions. The admission test also exercises a different given name,
a full name and an explicit nickname, rejecting an unrelated name and a
full name with no request.

Three further independent France cues showed internal quiet gaps of
640, 620 and 650 ms at the room threshold on a reference-aligned 10 ms
grid. At the old 650 ms cutoff, the third clip decoded only “Hey Pete”.
Allowing 900 ms in the offline comparison preserved the entire question
on the same samples. This is a diagnostic grid, not a replay of the Host
endpoint. The room fixture now allows 800 ms on address, adding 150 ms
of margin over the observed gap. Follow-ups retain the 400 ms setting.

The subsequent 800 ms address trial passed in 50.81 seconds with one
open Motherbrain USB microphone and one Chat Play. Forebrain spoke the
four questions. Tiny English recovered every required word. The first
admission committed Tokyo. After 300 quiet capture blocks the checked
encounter had expired. The complete Spain question was recognized and
rejected without Chat submission. A fresh “Hey Pete” admitted France,
then Italy needed no address. The answers committed Paris and Rome.
All three Ryan players drained. Recognition took 304–348 ms. Submission
to commit took 228–275 ms and the first Ryan packets took 32–49 ms from
handoff. These timings exclude the endpoint wait. Independent room
transcription found Tokyo only. The mixer settings were restored and
the capture handle closed. This one pass does not establish a standing
listener, bare-name reliability, or human intelligibility.

### Resumed owner with live room input

The opt-in `--authorize-resident-audio` observer mode takes the **conduit
binary test executable** containing
`microphone_questions_share_one_resumed_owner_wake` and the same Tongues
bundle as the room fixture. It uses a temporary named Body and installation,
not the standing service or its keys. Allow time for workset preparation,
discard of the first owner and reconstruction under a different Boot.
The observer waits for the first listen before opening the USB microphone.
The owner checks the recovered Body ID, name, workset and revision and
requires ambient Home, Patchbay and Chat in one Play.

The first cue asks for the time without an address. The owner must route
it as perception only, with no reading or current follow-up. The observer
requires a second opening interval before any response. Forebrain then
asks “Hey Pete, what time is it?” followed by “What is your full name?”
without an address. Both readings come from the composite Face through
the spoken Mask. The test requires a current encounter before the name
question. Only one fresh opening interval is funded by this fixture.
A second missed address fails the trial.

The unaddressed activity question
uses the same owner encounter. Each committed Chat clause is forwarded
as it appears. A bounded lab worker handles recognition and waits for
external player drains while the owner progresses. After those drains
a terminal Mask question exercises the same Chat history before Lull. The
fixture verifies the Lulled journal and removes its temporary state.
External drain reports are not Conduit playback receipts. This exercise
does not install a permanent listener or enroll a person.

The first physical run read the clock but rejected “Hey, Pete” at a
typed-text assertion. The fixture now uses the same spoken punctuation
handling as the Mask. The next run passed in 139.54 seconds including
temporary installation, recovery and Lull. The Mask read “It is 8:20 AM.”
and “My name is Pete Oakesworth.” The unaddressed activity question
produced “I'm currently processing your request.” The terminal question
received a separate answer about tides. Only the three spoken turns
were sent to the external player.

Whisper took 339, 357 and 323 ms. The first Ryan packets arrived 140,
107 and 140 ms after text handoff. The three external players drained
75,264, 66,560 and 82,432 PCM bytes. Forward/reversed microphone scores
were 0.607/0.154, 0.525/0.062 and 0.529/0.096. Independent transcription
found Pete and worth on the name reading. It did not confirm the time
or activity wording. The USB handle closed and both mixers returned to
their initial values. These timings exclude endpointing and do not
measure latency to the first audible word.

### Resumed owner with a streamed reply and a spoken follow-up

Select `--authorize-resident-stream-audio` with the same owner test
executable and bundle. The clock and name questions are followed by
“Explain rain in three sentences.” and “What about snow?” without a fresh
address. The fourth question replaces the terminal input in this mode.
The test checks the recognized word sequences before submitting them.
No expected reply text is supplied. The same recovered owner must remain
active through the final external drain before Lull.

The owner hands off committed clauses through a bounded queue. For a
generated reply, the lab worker sends numbered clauses followed by an
empty frame at the next index. The observer streams Ryan packets to one
player while further clauses arrive. It limits a turn to 32 segments and
30 seconds of mono PCM. Only after a successful player exit does it send
the ordered segment lengths. The worker checks the turn, index, whole
samples and total size before allowing another question. These reports
share one external drain. They cannot establish individual Show outcomes.

For segments one and two after the initial segment of the rain answer,
the observer checks that the first packet was ready before the preceding
PCM could have finished at nominal speed. This measures synthesis lead.
An independent diagnostic compares each reference with the microphone
near its expected position in a bounded 36-second rolling window. The
alignment difference estimates the gap between segments. It includes
device clock error and is meaningful only for strong matches.

The original per-segment player trial passed in 172.86 seconds including
installation, fresh Boot recovery and Lull. The owner read “It is 8:32 AM.”
and “My name is Pete Oakesworth.” It generated three sentences about rain
in six segments, then answered the unaddressed snow question in four
segments. All twelve external drains arrived in order. On both generated
turns the first two Ryan packets were logged before the observer saw the
closed Chat reply. All eight successor packets began arriving during
previous playback. This is observed log order and does not time the
model's internal end of generation.

Whisper took 317–346 ms per question. Microphone alignment estimated
200, 107, 188, 120 and 135 ms between rain segments, then 191, 124 and
182 ms between snow segments. All twelve forward scores exceeded their
reversed controls. Neither complete acoustic intelligibility nor uninterrupted
sample delivery follows from these measurements.

Three subsequent attempts stopped at address admission before reaching
the new single-player path. The first lost “Hey Pete” to “Hey, peace”
and the next read the clock but decoded the second address as “Hi Pete”.
Both substitutions also appeared in independent digital stimulus
transcription. With the given name alone the microphone transcript was
“What time is it?” and the digital transcript began with “B”. The
fixture retained the original address set. A missed address ends the
trial and does not count as a successful playback check.

With “Hey Pete, what time is it?” and “Hey Pete, what is your full
name?” as single phrases, a four-turn run passed in 159.90 seconds
including recovery and Lull. The digital check heard “Hey P” on the
second cue, but both microphone addresses passed. The Face readings
were “It is 8:52 AM.” and “My name is Pete Oakesworth.” Whisper took
302–360 ms. Ryan produced six segments about rain and three about snow.
The USB player exited successfully once per generated reply. All eleven
forward scores exceeded their reversed controls. Estimated gaps in ms
were −0.4, 0.5, 1.2, 0.5 and 0.5 for rain, then 0.4 and −0.3 for snow.
Small negative estimates reflect alignment uncertainty. The microphone
was released and both mixers restored. This run establishes a continuous
acoustic example within measurement precision. It does not establish
reliable address recognition or prove every spoken word intelligible.

### One address after ambient speech in the recovered owner

The single-address streaming trial routed the initial “What time is it?”
as perception only, reopened capture, read “It is 8:58 AM.” and answered
the unaddressed name question. It stopped before Chat submission because
the microphone recognition contained “free sentences” for “three
sentences”. The digital cue transcription contained “three”. The earlier
four-turn success used two addresses and does not cover this change.

The single-address activity trial passed in 135.42 seconds including
installation, recovery and Lull. It also withheld the ambient question.
The spoken readings were “It is 9:00 AM.” and “My name is Pete Oakesworth.”
The next unaddressed question reached Chat and the committed reply was
“I'm currently processing your request.” The terminal Mask then received
a reply about tides in the same Play. Whisper took 320–331 ms. The three
external drains covered 67,584, 60,416 and 90,112 bytes. Microphone
forward/reverse scores were 0.543/0.152, 0.514/0.103 and 0.602/0.121.
No USB PCM handle remained open and the two mixers were restored.

### Mixed readings and conversation without a turn script in the owner

Use the same owner test executable and bundle with the internal room
observer. Choose exactly one mode.

- `--authorize-dialogue-audio` uses the independent Forebrain speaker.
  It asks the time and full name without an address, waits nine seconds after the
  next listen opens, addresses Pete for his full name,
  asks why the sky is blue, asks the time again and asks why clouds are
  white. After playback the audit requires two perception-only inputs, then
  reading, Chat, reading and Chat. The observer checks the full name,
  civil minute format and topic words. These checks do not grade the
  explanation or verify each word acoustically.
- `--authorize-renewal-audio` extends the synthetic dialogue. The observer
  waits 23 seconds after the sky explanation before asking for the time.
  The half-duplex owner starts the authored follow-up window when it
  reopens listening after the matching drain. Admission still starts
  the window for callers that can keep listening during speech. After
  the fourth reply drains, the observer waits 32 seconds from the next
  listen. An unaddressed time question must stay perception only. A fresh
  address must elicit Pete’s full name, and an immediate time question
  without another address must receive the local clock reading. Allow a
  155-second service budget and up to 175 seconds of external capture for
  this mode. Preparation precedes capture. The sixth drain must open
  another listen. Only a clean service deadline may end this trial.
- `--authorize-dialogue-participant` is for a consenting person present
  at the equipment. No synthetic prompts or expected route checks run.
  Wait for the listening notice and start with an address. Allow the
  speaker to finish before the next question. Four answered requests
  end the trial. This mode does not run a second transcription, collect
  reference audio, print reply clauses or enroll the speaker. Recognized
  conversational input can reach the selected local model.

- `--authorize-listening-participant` requires a consenting participant
  present throughout. It uses the same participant privacy restrictions,
  with no reply count. The 15-minute owner service budget includes speech.
  The external recorder has a 920-second safety limit. If the deadline
  interrupts a reply, the trial fails instead of counting an extra drain.

All four modes use the same owner encounter. The selected Mask decides whether
an observation stays perception only, reads the Face or submits to the
resident Chat Fore. Participant listening reopens after each perception-only
result within the service budget. The synthetic sequence sends each
prompt once. Independent refusals are bounded separately. An unexpected
reply or a refusal of a required address fails the trial.
The service budget includes listening and playback. It defaults to 65 seconds.
While waiting for a resident turn, the listener keeps the detector and
bounded clip history across quiet periods. It checks owner shutdown
between packets. This does not extend the semantic follow-up window.
Exhausting the service budget without completing the dialogue still
fails the trial. The observer is external lab equipment.
The temporary owner is separate from the installed service.

The first mixed run delivered four replies but failed the intended
experience. The clock follow-up went to Chat and produced “One time is
it.” The original completion check missed this. The synthetic mode now
checks routing and content after delivery. No alternate clock wording
or recognition substitution was added.

The audited synthetic run passed in 152.32 seconds including restoration
and Lull. After withholding the first observation, the Mask read “My name
is Pete Oakesworth.” Chat explained Rayleigh scattering in four segments.
The Mask then read “It is 9:10 AM.” and Chat explained scattering by
cloud droplets and ice crystals in two segments. Recognition took
310–336 ms. All eight forward scores exceeded their reversed controls.
Estimated join offsets were 1.6, −0.3, 0.4 and 0.5 ms. The USB handle
closed and both mixers returned to their original settings. The prior
misroute remains evidence of variability. No human participant trial
was performed in this check.

### Checking what entered the spoken encounter

In the synthetic dialogue trial the independent observer now compares
the intended English cue, its direct digital transcription and the
committed microphone event. Six fixed SHA-256 digests leave the test
owner only after the last drain through a fresh file in the private
temporary directory. The observer removes the file before comparison.
It compares ordered ASCII alphanumeric words, ignoring case and
punctuation. A missing committed event cannot match. A mismatch fails
the trial even if the reply passes its topic check. Matching single-word
omission positions are one-based and describe text differences only.
They cannot establish where an acoustic loss occurred. Participant mode
receives no audit destination and produces no such evidence.

In the first physical run with these comparisons all five direct
transcriptions matched. The third microphone turn differed from both
the cue and the direct transcription of “Why is the sky blue?” Pete
answered “Because he’s a Smurf.” The four other microphone turns matched.
The owner completed the expected routes in one Wake. The independent
trial failed. Single-word omission diagnostics were added afterward.

The resident rig selects eight decoder threads and full audio context.
In the first delayed-address run, 147,520 microphone frames (9.22 s)
separated the first clip end and the second clip start. All five committed
inputs matched their prompts. The independent digital check misheard
the second cue as “AP, what is your full name?” It never supplied words
to the owner. The four replies covered Pete Oakesworth, Rayleigh
scattering, the clock and cloud color. All eight acoustic comparisons
exceeded their reversed controls. Median recognition was 260 ms.
The trial ended in Lull after four replies. Continuous installed
listening and recovery after unattended service shutdown remain open.

### Response timing on the microphone clock

After playback, the synthetic observer aligns the cue and first reply
segment against Motherbrain's 16 kHz capture. The last five seconds of
the current listen are the maximum cue search window. The observer
excludes leading and trailing reference blocks below −30 dB relative to
peak block energy. The 10 ms blocks approximate speech activity.
An abrupt edge shifted the estimate by a block in a synthetic check.
This is an acoustic estimate, with no claim of human audibility.
Missing windows or a forward correlation no better than its reversed
control leave the estimate unavailable. A known-lag preflight checks
the calculation before the synthetic dialogue opens the microphone.

Each row below compares two separate room trials in milliseconds. The
split is the end of the last microphone packet supplied to the detector.
The second interval includes recognition, routing, any generation,
synthesis and speaker startup. It cannot isolate Ollama latency.

| Question | Default total | Before split | After split | 120 ms buffer total | Before split | After split |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Name | 1929 | 1124 | 806 | 1506 | 728 | 778 |
| Blue sky | 2679 | 376 | 2303 | 2395 | 343 | 2053 |
| Clock | 1093 | 422 | 671 | 975 | 296 | 679 |
| White clouds | 2068 | 343 | 1725 | 2122 | 358 | 1764 |

Both trials matched all five committed inputs, including the delayed
address. Both independent digital checks heard “Hey P” for “Hey Pete”.
All eight segments per trial drained. The experimental 120 ms buffer
with 30 ms periods gave weaker acoustic comparisons on several segments
and inconsistent post-capture gains. The default player remains selected.
These are single observations with fresh renders and varying clock text.

### Reusing the resident viewer

The observer prepares one viewing Host and one terminal Mask Plan before
service. It validates the Host advertisement, closes any preceding
no-input Play and presents each revision through a new Play and Show.
This remains a terminal presentation with an external acoustic observer.
The owner decision interval starts after recognition and ends after
routing and any admission. It fell from 212–238 ms to 22–35 ms in these
runs. It excludes time waiting for the Chat reply.

One intermediate trial routed the clock to Chat and answered “One time
is it.” Another detected a second perception-only interval before the
scheduled address and stopped. The audit now writes its comparisons
before asserting final routes. The current synthetic run deliberately
tests two unaddressed inputs before the delayed address.

All six committed inputs matched in the subsequent trial. The direct
digital decoder differed on cues two and three. Both initial questions
remained perception only. All eight reply segments drained and each
forward correlation exceeded its reverse. Times below are rounded
milliseconds. The first two columns are observer intervals. The final
column uses independent microphone alignment.

| Reply | Last packet sent to first reply header | Header to Ryan PCM | Acoustic response |
| --- | ---: | ---: | ---: |
| Name | 304 | 111 | 1247 |
| Sky | 1497 | 271 | 2223 |
| Time | 297 | 130 | 921 |
| Clouds | 1228 | 286 | 1898 |

From admission to the first committed Face readout, the two generated
replies took 1212 and 932 ms. These intervals include model work, text
commitment and presentation. They are not first-token measurements.

### Following a committed reply

The spoken Mask now polls an admitted turn on its current Face and Show.
A quiet interval remains waiting. A closed source can still have unread
rows. A pending speech batch keeps pressure until the matching receipt
arrives. Cancellation and failure stop passive dispatch. Neither a
closed text stream nor a consumed text row confirms speaker delivery.
The resident text observer uses this shared decision and independently
checks the consumed text against the final publication.

In a controlled restored-owner run with Ollama, the two model replies
closed correctly but the answer about current activity claimed the Body
was summarizing the conversation. Three instruction-only variants
instead continued the prior topic or echoed a previous answer. They
were withdrawn. The controlled trial proves turn progression and
closure, not factual grounding. The current scheduling summary alone
does not establish which activity a person would recognize.

### Two encounters during one restored Wake

The extended physical trial on 22 December used Forebrain for synthetic
prompts and Motherbrain USB for microphone capture and Ryan playback.
All nine committed microphone observations matched the expected words
after normalization. The independent decoder of the eighth digital cue
disagreed. No expected words were supplied to the owner.

Observations 1, 2 and 7 stayed perception only. The fourth reply drained
before the 32-second pause. The next address elicited “My name is Pete
Oakesworth.” The immediate unaddressed follow-up elicited “It is 12:11 PM.”
Estimated acoustic onset for those last two answers was 1.17 s and 0.78 s.
All ten reply segments had stronger forward than reversed correlation.
That comparison cannot certify intelligibility or exclude all gaps.
The temporary owner requested Lull after six replies. This exercises
expiry and renewal within one Wake. Continuous installed listening,
capture during speech for addressing, and speaker recognition remain open.

### Listening after the last scheduled prompt

The later deadline trial keeps the same encounter and reopens capture
after every drain. The six expected answers are an observer assertion,
not a service stop condition. A replayed or older admitted observation
cannot extend the encounter through a new reader. Unaccepted Chat actions
do not advance the admitted sequence.

The first Tiny English trial reopened the microphone for 25.15 seconds
but failed the final time question. A separate Base English trial produced
a Chat request before the scheduled post-expiry address and stopped.
The input cause is unknown. The observer now checks the launch boundary
and cancels delayed stimuli when the test ends. To compare a different
provider, select `--recognition-bundle` with a directory containing
`whisper-cli`, `model.bin` and `coverage.bin` from
`cargo xtask make host declare-whisper-language` for exactly those files.
The independent decoder and owner use the same selected model. Fresh
synthetic prompts vary between runs, so this is not a model benchmark.

On 22 December the next Tiny English trial matched all nine microphone
prompts and all nine direct decodes. The two clock replies began about
1.02 and 0.85 seconds after the corresponding prompts. The observer
measured another 28.12 seconds of open listening after the sixth drain.
The owner retained a clean deadline and returned to Lull. No participant
session or permanent installation was exercised.

### Independent perceptions during a scheduled pause

Two later runs stopped when the owner declined a microphone interval
before the third cue launched. The synthetic observer now accounts for
up to eight additional refused intervals ending before launch or after
the last drain. It keeps the original stimulus pending and sends the next
consecutive capture block. A reply before launch still fails. A refusal
after launch cannot move an expected answer to another cue. The temporary
audit records one digest per observation, including a zero digest for
missing text, and compares scheduled positions without searching for a
match. The participant path has no such audit.

One run missed the renewed address after the first four replies. The
following run matched all nine microphone prompts, including both
addresses, even though the direct decoder heard “Hey P” on the second
address. Ryan rendered six answers. The clock responses began an estimated
0.96 and 0.86 seconds after the prompts, and listening continued for 29.02
seconds after the final drain. No extra perception occurred in that passing
run. It does not establish reliable recognition under interference.
