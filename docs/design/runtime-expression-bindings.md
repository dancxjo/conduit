# Runtime expression bindings and finite matches

Design for [E1](https://github.com/dancxjo/conduit/issues/7513). The examples on
this page describe proposed syntax.

Plot-level immutable locals capture startup values. Inline expressions already
read the current typed input with `.`, refine variant payloads with `is`, and
evaluate only the selected arm of a conditional. Ordinary Plot composition can
name stages, and graph `select` exposes a case payload on a Cord. The examples
below keep intermediate values and cases inside one expression invocation,
where there is no Cord, queue or scheduling transition between them.

```conduit
let previous = (.reset ? 0 : .history) in
let low = (.sample * (16384 - .retention_q14) + previous * .retention_q14) / 16384 in
let difference = .sample - low in
OnePoleOutcome.samples({
    low: low,
    high: difference < -32767 ? -32767 : difference > 32767 ? 32767 : difference,
    history: low,
    remaining: .remaining - 1
})
```

A binding is immutable. Its initializer runs once when control reaches it, and
the name is visible only in the body after `in`. Bindings have no self-reference
or forward references. Keep `.` attached to the original invocation input.
Initially refuse shadowing of visible names, including the declared input port
name. The sample branch above belongs under the existing cancellation, profile
and budget guards. Retain the exact checked I32 operation order and truncation.

```conduit
match .reserve {
    absent => EnergyClassification.unknown,
    measured(value) => value < 0 || value > 1000
        ? EnergyClassification.invalid_profile
        : value <= .critical_permille
            ? EnergyClassification.critical
            : value <= .low_permille
                ? EnergyClassification.low
                : EnergyClassification.nominal
}
```

Evaluate the scrutinee once. Require exactly one arm for every case of the
checked finite variant and reject unknown tags and incompatible payload
patterns. Resolve arm tags and payload Types with the existing checked variant
rules. An arm payload name is visible only in that arm. Check every arm against
the common result Type and execute only the selected arm. The energy example
still validates the threshold profile before inspecting the reserve.

Keep source ranges on the binding, initializer, uses, scrutinee, case labels
and arm expressions. Lower local reads to checked slots with finite value
bounds. Account for each slot's storage while it is live, each initializer's
work once, and the maximum work of any reachable arm. Keep prepared storage
bounded before Play. Preserve existing arithmetic and variant refinements
when checking a selected branch. The same checked meaning must drive reference
and prepared evaluation. Std automatic admission remains subject to the profile
and refinement checks owned by [#6406](https://github.com/dancxjo/conduit/issues/6406).
