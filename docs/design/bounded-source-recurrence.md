# Bounded source recurrence

Use an ordinary `scan` when a closing input flow clocks a finite state transition
and each accepted item should publish the new state. Its startup value supplies
the initial accumulator. The combine Plot receives the exact previous
accumulator and one item, and returns a new accumulator of the same Type.
The accepted input sequence defines cadence. The scan admits a positive finite
item count before Play and carries normal and abnormal termination through the
existing activation contract.

The [one-pole example](../../targets/std/tests/fixtures/one-pole-recurrence.conduit)
accepts sample commands with explicit reset and cancellation. Its combine Plot
supplies the previous Q14 history and remaining budget to the authored filter
equation. Reset applies to the current sample. The semantic `cancelled` result
stays latched across subsequent commands in this example. Closing the Flow
still supplies its separate normal terminal.

The [two-state belief example](../../targets/std/tests/fixtures/two-state-belief.conduit)
uses the same scan contract. Its prediction uses transition probabilities
of 0.1 from state 0 to state 1 and 0.8 from state 1 to itself. An observed Boolean
selects likelihood ratios of 3:1 or 1:3. Missing evidence emits the prediction
without normalization. Impossible evidence emits a latched zero-evidence
result. An explicit reset supplies a probability in `0..=1000`. A reset
outside this range emits `invalid_input` until a valid reset. The transition uses
integer permille and truncates after prediction and normalization. The
largest unnormalized state weight is 3,000, so the normalized numerator fits
in I32.

The hosted fixture tests prepare the scan and its exact source-derived child
Plan, then execute the same factories with different authored initial beliefs
or filter histories. They exercise delayed inputs, observed queue pressure,
held outputs, normal close, and allocation-free Play. Before the first input,
the filter retains its exact Plan-bound Play identity and remains active without
emitting a value or a terminal. Cancelling the Play while an output is held
invalidates that output and subsequent input, and emits a cancellation Sign.
The filter test compares one producer block with a partitioned delivery against an independent Q14
reference. Partitioning preserves the Source and Plan identities. Starting
from a different initial history changes both identities on the same Host
and Boot. The tests exercise a single Play lifetime and retain the checked
and expanded identities in the Plan.

In Patchbay, select the filter's `flow/scan` Gear to inspect the combine Plot
and its checked identity, maximum accepted items, Play accumulator Type, and
initial-state digest. The digest identifies the authored startup bytes. The
input and output front cords show the closing Flow boundaries. Changing the
initial history replaces the graph basis, so a retained selection from the
previous graph must be resolved again.

Run `cargo xtask check workspace-test-hosts-std` for the two hosted
specimens. The planner tests in `workspace-test-foundation` check that an
ordinary combinational loop fails before Play and that a continuity approval
cannot promote Step state into Play state.
