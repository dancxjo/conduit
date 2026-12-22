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
