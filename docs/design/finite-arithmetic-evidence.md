# Arithmetic evidence for a checked expression Gear

An arithmetic receipt records the exact Source, checked Plot, expanded Plot,
Gear and expression contract revision. Preorder indices locate arithmetic
operations within that Gear's checked portable program. Each entry records
whether the existing range checker established the arithmetic bound or the
operation still needs its Play check. For an indexed fixed collection the
receipt also records the zero-based index and the exact checked extent.

The verifier takes Source and an independently selected Plot and Gear. It
reruns the ordinary checker and expansion, then compares each claim against
the resulting expression program. A receipt has no authority to change a
program, waive any check or select a Back. The replay currently accepts the
ordinary source-checker context supplied by the caller. The verified receipt
can be compared with a sealed Plan placement. It checks the
exact expression configuration, Kind revision, semantic contract and Fore
against the checked Gear. The caller supplies an independently expected
placement, implementation, execution profile and artifact. A changed
artifact needs a new qualification even if it is eligible for the same Kind.
Target-specific literal construction and Back fidelity require their own
evidence.

The receipt scope permits a single pure expression Gear, at most 64 KiB of
hex-encoded program and at most 512 visited nodes. The Source checker retains
its own independent size limits. Capacity refusal means the inspection did
not complete. Proof search and execution budgets remain properties of the
existing checker and Plan.

| Boundary | Evidence |
|---|---|
| Source checking | Types, refinements and consuming arithmetic facts derived from accepted declarations |
| Generated binding and decode | Exact Type, finite byte envelope and retained law validation |
| Plan verification | Exact selected contracts and finite admitted work |
| Play | Exact Value admission and remaining dynamic arithmetic checks |
| Arithmetic receipt | Replayable evidence of arithmetic and fixed-index bounds for one expression |
| Qualified estimate | Model or numerical error claims require independent evidence with its own assumptions |
| Unknown | Claims outside the exact program and eligible Back are unverified |

For an Interval with `.start <= .end`, the checker establishes that
`.end - .start` fits its unsigned result. The same Type permits zero as a
start value, so `.end / .start` still refuses a zero divisor during Play.
A changed Source or forged disposition fails replay. A tail projection
`.items.2` is safe for a three-element collection. Specializing the collection
to two elements refuses expansion. The checked input still requires a
complete encoded Value at Play.

`conduit inspect <source.conduit>` shows the arithmetic sites in the
checked entry Plot, their proof or dynamic-check status, and any proved
fixed collection index extents. A sealed Plan and independently qualified
Back are still required for evidence about a selected placement.

## Induction over finite state

A verified receipt can check a U16 Value-to-Value transition over an explicitly
supplied closed interval. The verifier first checks the initial value against
that interval. It then prepares the exact expression and evaluates its
successor for every state in the interval under the checked input and output
Fore contracts. A refused step or successor outside the interval prevents an
inductive receipt. The work is limited to 1,024
states and the same 512-node transition profile.

The belief prediction specimen uses integer permille. Its transition
`(1000 + 7 * p) / 10` starts at 400 and preserves `0..=1000` for all 1,001
possible states. The transition uses the no-observation prediction from the
[two-state recurrence example](https://github.com/dancxjo/conduit/issues/7515).
Changing the coefficients to `(2000 + 9 * p) / 10` produces successor 1,001
at state 890 and refuses the proof. The receipt covers this one-step function
and initializer. The enclosing scan still owns cadence, accepted item
limits, closure and cancellation.
