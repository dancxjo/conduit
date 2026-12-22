# Naming a value within one invocation

Proposal for [#7513](https://github.com/dancxjo/conduit/issues/7513).
The examples below use parenthesized binding groups and exhaustive expression
arms. The prepared binding profile admits fixed-width integers, Boolean, F32 and F64.

[Immutable locals](../../wiki/Plots-and-flow.md#immutable-locals) name startup
values. The [resolver](../../architecture/plot/src/syntax_check/resolution.rs)
refuses runtime capture there. A helper Plot can already name a computation,
but passing all the other current fields through it changes the graph just to
reuse one arithmetic result. The existing [portable expression](../../architecture/plot/src/expression_program.rs)
is a tree. Substituting a subtree at every use does not establish shared work.

## One expression, one input

The [one-pole filter](../../semantics/audio/dsp/one-pole.conduit) spells
the Q14 weighted sum five times. Here is a proposed replacement for just
the successful branch, after the cancellation, profile and remaining-work
checks in their current order.

```conduit
(
    let previous = !.reset ? .history : 0
    let low = (.sample * (16384 - .retention_q14) +
               previous * .retention_q14) / 16384
    let difference = .sample - low
    in OnePoleOutcome.samples({
        low: low,
        high: difference < -32767 ? -32767 :
              difference > 32767 ? 32767 : difference,
        history: low,
        remaining: .remaining - 1
    })
)
```

Recognize a binding group only in expression position after an opening
parenthesis. Use contextual `let name = expression` clauses and a single
`in expression` result. Delimit clauses at the group's own nesting depth.
Whitespace alone never ends a clause. Preserve existing uses of `let` and
`in` as field names, literal content and standalone input names. Retain a
span for each binding, initializer and reference.

A name is visible to subsequent clauses and the result. Refuse duplicates,
shadowing, forward references, cycles and unused bindings. A field label
does not introduce a name. The current input and its refinements remain
in scope. Check one exact Type per binding from its initializer. For a conditional with
an untyped literal arm, put the typed arm first, as in `previous` above.
Refuse ambiguous initializers and incompatible uses.
No binding captures another port, crosses a suspension or survives a frame.

Evaluate initializers in declaration order once on entry to the group.
Propagate the first refusal. An unselected branch never enters its group.
In this example a cancelled frame cannot read a malformed history through
the new arithmetic. A valid frame performs two weighted multiplications
and one Q14 division. The coefficients sum to 16384, so the magnitude of
the sum is bounded by 32767 × 16384 = 536854528. Preserve signed truncation
before subtraction. The difference lies in [-65534, 65534] before clipping.
The three named I32 payloads need at most 12 bytes together. This excludes
intermediate arithmetic, framing, result buffers and evaluator metadata.

## Exhaustive variants

Reuse [graph case spelling](../../wiki/Current-language-surface.md#finite-variants)
for an expression selector. For example, inside the validated threshold
branch of [Pete's energy classification](../../bodies/pete/plots/energy-classification.conduit)
the proposed expression is

```conduit
(.reserve >> ? {
    [EnergyReserve.absent] >> EnergyClassification.unknown
    [EnergyReserve.measured] >> (
        . < 0 || . > 1000 ? EnergyClassification.invalid_profile :
        . <= critical ? EnergyClassification.critical :
        . <= low ? EnergyClassification.low : EnergyClassification.nominal
    )
})
```

Here the enclosing group binds `critical` and `low` from the input record.
Evaluate the selector once. Each arm must name a distinct case of that
exact closed Type, covering all cases. Reuse selector validation and
payload refinement. Within an arm, `.` denotes its payload. Refuse a payload
read in an empty case. Only the selected arm runs. Unify result Types across
all arms. This expression emits one value and introduces no routing Gear.

## Implementation checks

- Retain a typed binding and scoped references in the checked program.
  Assign immutable lexical slots during preparation. Reject out-of-scope,
  wrong-Type and cyclic references when decoding as well as checking.
  Include binding structure in program identity and preserve source mapping.
  Never turn shared references into repeated evaluation during lowering.
- Charge every initializer once, every read and the most expensive eligible
  branch. Fund all live slots, scratch, result bytes and proof metadata before
  Play. Verify that consecutive frames and refusals cannot reuse stale values.
  An unsupported Back must decline eligibility before execution.
- Compare reference and prepared execution with the existing filter over
  extremes, both clipping directions, negative truncation, reset, invalid
  profiles, cancellation and exhaustion. Instrument actual operation counts.
  Check an invalid unselected division and a selected refusal. Keep arithmetic
  witness admission under [#6406](https://github.com/dancxjo/conduit/issues/6406).
- Recheck and replan the same filter and a source-only policy edit on one
  unchanged Host. Record source bytes, checked work, slot capacity and real
  consumer output independently. Formatting or parser acceptance alone
  establishes none of those execution claims.
