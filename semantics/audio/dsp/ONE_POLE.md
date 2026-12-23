# Complementary one-pole filters

Development work for #5217. Run `cargo xtask check dsp-shared-compositions`
from this development checkout for the component and installed proofs. `dsp/one-pole` is ordinary checked Source. It
returns both a low-pass sample and the input-minus-low-pass high-pass sample,
plus the next explicit history and decremented finite frame budget. Reset
uses zero history. Cancellation, invalid profile and exhausted work refuse
without producing a new state. The caller retains its previous cursor.

This is an explicit coefficient-domain profile. The caller owns the admitted
PCM rate; the component introduces no clock and does not accept a Hertz cutoff.
For a fixed Q14 retention `a`, the low-pass recurrence is
`y = trunc((x * (16384-a) + previous * a) / 16384)`. The high-pass output is
`x-y`, symmetrically saturated to -32767..32767. The retained history is the
unsaturated low-pass result, which remains inside that range by convexity.
Both products and their sum fit I32 for the admitted operands. No float,
nonfinite, denormal, device effect or hidden state is involved. Each low-pass
update truncates by less than one sample code. For a fixed pole `a/16384`,
accumulated error relative to the ideal real recurrence is bounded by
`1 / (1-a/16384)` sample codes. High-pass DC rejection therefore includes
quantization bias; it is not an exact zero-DC claim. Saturation can additionally
change the high-pass output when the complementary difference exceeds range.

Retention is in 0..16383; the feedback pole is strictly below one. The coefficient may change explicitly at frame boundaries: every update is
a convex combination of the input and previous state, and truncation toward
zero cannot increase its magnitude. Thus arbitrary admitted coefficient
sequences preserve the same bounded state; this is stronger than checking
only two endpoint poles. Frequency-response claims apply only to a fixed
coefficient. An Hz-to-coefficient projection remains unimplemented. The explicit caller-carried remaining counter is bounded to 0..65536 and
consumes one unit per accepted frame; zero reports exhaustion. A continuing
consumer passes the committed counter/history or explicitly prepares a new
budget. This component does not own a whole-Flow lifetime quota. The authored
coefficient sequence is retained separately.

This component does not establish physical playback, calibrated pressure,
band-limited oscillation, or completion of the parent DSP issue.

Use `audio/dsp/one-pole-value` inside a checked Value-to-Value step such as a
Scan combine Plot. Its `frame` and `result` ports retain the exact
`OnePoleFrame` and `OnePoleOutcome` Types. The enclosing Scan owns
initialization, history, and its finite activation count. The closing-Flow
`audio/dsp/one-pole` export remains available for caller-supplied frame state.

The installed proof derives an explicitly named Value temporal profile from
the unchanged owned equation and verifies their canonical expression programs
are identical. Production local-expression factories execute it in the ordinary
kernel under a named test boundary, with held-output pressure and cancellation.
The proof compares sixteen committed frames against independent wide arithmetic
and reloads serialized history/work across freshly prepared Plan windows. The original closing-Flow profile is independently executed with eight explicit
frame/state inputs, gapped admission, held output pressure and normal closure.
The Value-profile case proves recurrence continuation from committed state;
the Flow case proves transport of caller-supplied frame/state items. Neither
introduces hidden feedback or establishes physical playback.


The [bounded stream Source](one-pole-stream.conduit) shows the signal and
coefficient supplied together for each accepted frame. It initializes zero
history and admits up to 64 frames. Its output carries low and high samples
or a typed refusal. The existing hosted recurrence proof exercises the same
underlying Scan and combine Plot with a selectable initial state. The stream
Fore and its fixed initializer are checked through authoring expansion.
`cargo xtask check acoustic-flow` exercises the stream's own sealed hosted
Play with changing coefficients, reset, acknowledged output under pressure,
and a sticky cancellation outcome. Two producer partitions produce the same
reference samples without allocations during Play.
