# Numerical Conduitese

## See a time shift in two spectra

What changes when a pulse arrives half a frame later? Run the
[authored spectra Plot](https://github.com/dancxjo/conduit/blob/dev/semantics/ai/examples/spectra.conduit)
with the Linux CLI built from this change. This is a development example
for the installed finite numerical Value profile. Stable release and browser
support have separate acceptance.

From the checkout root, choose unused output paths and run the Plot once.

```sh
conduit run semantics/ai/examples/spectra.conduit --report spectra.json --artifacts spectra-signs
```

You should see **First**, then **Second**, followed by the retained results.
Each long line contains 161 pairs of real and imaginary components. Read
just the first three pairs at the end of the saved report's inspection.

```sh
conduit inspect spectra.json
```

| Presented value | Bin 0 | Bin 1 | Bin 2 |
| --- | --- | --- | --- |
| First | (1, 0) | (1, 0) | (1, 0) |
| Second | (0.5, 0) | (−0.5, ≈0) | (0.5, ≈0) |

The first frame has 320 samples and a unit pulse at sample 0. The second
has a half-height pulse at sample 160. Moving by half a frame flips the sign
of every odd bin. The small imaginary residues come from evaluating the
transform with finite arithmetic. The input and output elements are binary32.
The selected forward, unnormalized transform accumulates in binary64 before
narrowing each component. The check compares the presented and retained
values exactly, including those residues.

Each transform can begin once its own input is available. Both feed a
result and a structured Face through explicit Cords. The Host chooses the
physical placement and presents in the order shown. A planned region describes placement.
Look for the measured worker intervals to check simultaneous CPU work.

### Follow a receipt

Inspection shows the producer, selected Back, planned region and the
identifiers of the Face, result and terminal Signs. Open the corresponding
`sign-<id>.json` file under `spectra-signs` with `conduit inspect`. Both
presentations and both results belong to the same completed Play. Inspecting
a single Sign shows one observation. Inspecting the full report also checks
the two branches of each fanout against each other. Neither runs the Plot again.

The full report also yields a read-only Observatory Face. Its linear
inspection links each preview to the complete encoded result by digest,
to both Cords, and to the original Host and Boot. The worker bytes and
lane units describe the Plan's reservation. The workers have retired.
On Linux the development command also records the queue wait, thread
CPU time and delay to Back completion for each transform when both samples
are available. Look for `physical_overlap=observed` to see evidence of
simultaneous progress. An inconclusive or unavailable reading leaves the
question open.

The Linux qualification passes that same Face to an attached terminal
Mask and checks the foreground's acknowledgement against the frame and
Show. The Mask has its own rendering Play. Running `conduit inspect` only
reads the saved evidence and issues no Show.

### Try a refusal

In a copy, replace the first frame's opening `1.0, 0.0` with
`2.0e38, 2.0e38`. Use the same run command with the copy and fresh output
paths. Each input fits, but the sum in bin 0 exceeds finite binary32.
Expect an unsuccessful exit without a completed result or success report.
The current diagnostic reports failure to retire the numerical Play cleanly.
It does not yet identify the overflowing bin.

### How this lesson stays checked

| Evidence | Source-matched check |
| --- | --- |
| One and two workers where admitted, ordered Host Calls, Stop, pressure and fresh reuse | `cargo xtask prove resource-frame --locked` includes `installed_numeric_presentation` |
| Independent native arithmetic and analytical impulse checks | `cargo xtask check fixed-numeric-dsp` includes `native_spectra_pair` |
| Command, altered receipts and open-input failure | [Installed CLI test](https://github.com/dancxjo/conduit/blob/dev/products/conduit/tests/numeric_results/presentation.rs) |

All three read the same Plot. The [measurement notes](https://github.com/dancxjo/conduit/blob/dev/docs/performance/spectra.md)
separate startup, checked reuse, execution and inspection costs.
