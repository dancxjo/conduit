# Current language surface

This reference describes the checked development surface reviewed on
**9 October 2026**. The [[feature example index|Conduitese-feature-coverage]]
maps the complete reviewed surface and distinguishes the open language proposals.
Source tests linked below establish grammar and checking;
target tests establish the named execution paths. Published products can lag
`dev`. Detailed semantic laws live on the topic pages in the sidebar.

For the separately reviewed 24 December 2026 numerical examples and their
exact development/Candidate/local proof boundaries, see
[[Numerical Conduitese|Numerical-Conduitese]]. This does not revise the review
date of the whole language reference or claim that pending candidates ship.

## Declarations and status

- `plot` declares executable composition; its parenthesized **fore** is the callable signature
- `type` declares semantic value meaning
- `form` declares a portable representation, separate from type identity
- `host`, `body`, and `pack` declare construction or shipment truth, not live runtime state

The paired executable `form` to `plot` and representation `code` to `form`
migration is implemented on `dev` by [#4800](https://github.com/dancxjo/conduit/pull/4800).
Both former declaration spellings are rejected rather than retained as aliases. See the
[parser](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/surface_parser.rs)
and [syntax tests](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/syntax_check_tests.rs).

## Callable composition

### Named type parameters

```conduit
plot identity (
    item: type
    >> value: item
    result: item >>
) {
    value >> result
}
```

`type` is the canonical compile-time parameter declaration. When inference is insufficient, explicit application uses ordinary named arguments such as `identity(item = Text)`. This plot-parameter surface does not require runtime erasure, implicit `any`, or hidden closures. Owner: #4059.

### Explicit Current sampling

There is no implicit `$T -> T` coercion. `current/sample` samples one Current value for each accepted semantic trigger; `$T` yields `T`, and `$T?` yields `T?`. The sampled generation is the exact current generation causally visible when the trigger is consumed. It is distinct from cadence-driven `time/sample`.

Canonical concise spelling:

```conduit
note @ save-request >> save.value
```

Owner: #4064; first persistence proof: #4116.

### Finite variants

Construction is qualified by exact variant type:

```conduit
MusicEvent.note({ velocity: 96, pitches: [60, 62, 64] })
MusicEvent.rest
```

Graph matching is:

```conduit
event >> ? {
    [MusicEvent.note] >> play-note
    [MusicEvent.rest] >> keep-silence
}
```

The route carries the selected case payload to the destination. Within a pure
expression that consumes it, `.` denotes that payload. Current route arms use
`>>`; the optional leading `_` stage is a carried-value placeholder, not a
discard. Payloadless constructors omit empty-call ceremony. Closed variants
remain exhaustive. Owner: #4002. See the
[selector tests](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/tests/structured_selectors.rs).

### gear glyphs

A gear may have an ordinary word name or a lexical glyph name. A glyph names an already-defined kind or one configured gear occurrence; it does not define an operator, precedence, associativity, fixity, parser rule, overload set, effect, or runtime.

For a one-input / one-output fore:

```conduit
with text/upper as ^^

input ^^ output
```

has the exact checked meaning of `input >> text/upper >> output`.

For exact multi-input fores, glyph operands bind in canonical fore order. A reviewed variadic homogeneous fore may flatten repeated use into one gear occurrence, e.g. `a >< b >< c >> merged`.

The standard glyph prelude is in lexical scope by default:

```text
><   flow/merge
&>   flow/zip
?>   flow/race
<>   state/combine-latest
@    current/sample
```

A source file may opt out at its header:

```conduit
sans glyphs
```

Explicit glyph imports remain legal afterward. One glyph has one lexical referent; there is no type-directed overloading. Mixed adjacent glyphs require explicit grouping. The prelude is versioned with the language surface and participates in checked source identity; it is not a mutable ambient pack dependency.

Checked expansion, plans and signs expose the ordinary gear behind every glyph. There is no glyph runtime. Owner: #4335.

### Checked refinements and portable patterns

`when(...)` remains runtime graph filtering. Checked type refinements are written directly as relations on the type:

```conduit
choice: Text <= 8B in ["x", "y", "z"]
count: Count in 1..=100
code: Text <= 64B ~ /matches(?:lookahead)(?<name>[A-Z]+)/i
name: Text <= 8B not in ["admin", "root"]
excluded: Text <= 8B !~ /[A-Z]{2}/i
probability: F32 finite in 0.0..=1.0
```

Adjacent refinement relations are conjunctive:

```conduit
code: Text <= 8B in ["AB12", "CD34"] ~ /[A-Z]{2}[0-9]{2}/
```

`in [a, b, c]` is finite membership. `in a..b` is lower-inclusive / upper-exclusive; `in a..=b` is inclusive at both ends. Missing range ends express semantic openness: `Count in 4..` has no authored upper endpoint, while `Scalar in ..=1.000000` has no authored lower endpoint. This does not reserve infinite storage; each actual value still needs a finite admitted carrier. `in ..` adds no refinement and is rejected. See the [range tests](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/refinement_tests.rs).

`~ /.../flags` is the canonical portable text-pattern relation. Slash literals use Conduit's bounded regular language, not a host-selected regex dialect. The admitted language includes ordinary regular constructs plus non-capturing groups, named groups, and bounded-compilable positive/negative lookahead; it excludes backreferences, recursion, embedded code and any construct whose work cannot be admitted finitely.

`~ /pattern/` succeeds when the pattern has a match within the bounded text. Authors use canonical anchors when whole-value matching is intended. Flags are a finite reviewed Conduit set and participate in checked identity; a Boolean refinement does not admit a meaningless global-iteration flag.

`!~` excludes matching text. `not in` excludes membership. `finite` refines
only `F32`/`F64`, excluding infinity and NaN; a numeric range is a separate law.
These examples are Fore fragments. Complete checked fixtures and refusals are
in the [refinement tests](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/refinement_tests.rs).

The older `where pattern(...)`, `where range(...)` and `where member(...)` spellings are migration targets, not compatibility aliases. Owner: #4199.

## Native types, Forms, and record laws

### Quantities and finite containers

Native `250ms` is a checked `Quantity`; bare `Hz`, `kHz` and `°C` are checked
`Unit` values. Neither needs notation imports or quotation marks. `Quantity`
uses one bounded exact decimal codec carrying the full Unit descriptor;
`Empty` is the distinct empty product value. Dimension-specific consumer Types
use the same quantity codec and enforce their dimensions. Integer realizations
perform explicit checked projections with precision and range refusal.
Current development provides typed `units/convert(source = 1kHz, to = Hz)`,
`units/compare`, distinct temperature-difference operations, and all 24 SI
prefixes. `units/converted-equals(expected = 1000Hz)` consumes a validated
conversion receipt and emits an explicit Boolean projection. The optional
scoped import `with units/converted-equals as =?` abbreviates that same Fore. [[Units and quantities|Units-and-quantities]] contains complete plots,
prefix examples and precise representation/refusal boundaries.

```conduit
type Samples = collection U16 = 2
type Labels = sequence Text <= 2
```

An exact collection has two items; this sequence has zero to two. Element
constraints, actual count and named Type identity remain checked. See
[[container construction and indexing|Conduitese-by-example#finite-collections-and-variable-length-sequences]].

### Generic native types

Native type declarations can bind checked type parameters using angle brackets:

```conduit
type Pair<T> = {
    left: T
    right: T
}

type TextPair = Pair<Text <= 16B>
```

This differs from a plot's named `item: type` parameter above. Checking
substitutes each argument through the complete finite structure and its laws.
The concrete identity includes the exact generic declaration and arguments;
play receives no open parameter, runtime closure, or dynamic dispatcher.
Invalid arity, unused/duplicate parameters, unknown applications, and recursive
or unbounded instantiation refuse. See the
[generic type tests](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/syntax_check_tests.rs)
and [checker](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/native_type/generic.rs).

A real current family is
[`DataGenerationValue<T>`](https://github.com/dancxjo/conduit/blob/dev/semantics/data/types.conduit),
whose text specialization is bounded to 4096 bytes. This language support does
not mean all generic domain families have already migrated.

### Finite native Type value parameters (#5326)

A typed parameter binds an exact checking-time Info value; an unannotated
parameter still binds a Type:

```conduit
type Vector<T, N: U16> = collection<T, N>
type Tier<T, Capacity: U16> = sequence<T, Capacity>
type Window<H: U16, D: U16> = {
    window: Vector<U8, (H + 1) * D>
    history: Vector<Vector<U8, D>, H>
}
type Window2x64 = Window<2, 64>
```

`collection<T, N>` requires exactly N elements. `sequence<T, N>` admits
zero through N elements. The formatter retains existing `collection T = N`
and `sequence T <= N` spellings, which remain accepted. Use
`sequence T in Min..=Max` when the lower bound matters. Changing spellings
changes the Source identity and preserves the checked Type. Pack content
identities and Source-bound receipts follow the new bytes after an edit.
The formatter keeps the spelling and comments of existing declarations.
Coverage for a Source-owned parser is tracked in [S7](https://github.com/dancxjo/conduit/issues/6452).

The Window computes 192 items and a two-by-64 history. The first Info profile
uses U16 or a checked U16 refinement. Literals, `+`, `*`, and parentheses have
checked U16 intermediate arithmetic; every exact collection extent and sequence
maximum must fit the finite profile (currently 1 through 1024). Sequence minima
may be zero. Wrong kinds/arity, runtime dimensions, overflow, cycles and excessive
specialization refuse at Source spans. Refinements and `where` laws substitute
through nested shapes and validate generated construction and decode.

For the same declaration, `32 + 32` and `64` produce the same specialization.
A newly named declaration remains nominally distinct; a transparent `with`
alias preserves its owner's meaning. Shipped families retain checked private
helpers, integral domains, laws and original module/Source/package provenance.
`conduit expand file.conduit --json` and `conduit inspect file.conduit` expose
authored arguments and closed representations, including Type-only files.

The [actual Numeric Source](https://github.com/dancxjo/conduit/blob/dev/semantics/ai/fixed_numeric.conduit)
uses five families for the original vectors, matrix/bias references, history
and Window. Resource references, 32-byte digests and the closed `f32` case retain
their meaning. Its catalogue revision changes because checked identities change;
persisted old identities require an explicit migration, rather than relabeling.

An exact vector differs from a bounded variable sequence. Independent temporal
tiers can retain different actual counts, overlapping elapsed-time spans and
many-to-many occurrence relations. Capacity does not imply a shared phone index
or sampling clock. The private [compatibility witness](https://github.com/dancxjo/conduit/blob/dev/semantics/speech/tests/value_parameter_gesture_capacity.rs)
uses existing intent, IPA inventory, revision and anchored Audio trajectory
admission; it does not implement phonological gesture realization or replace
the common linguistic IR. Implementation and independent stable-release evidence
are tracked separately in [#5326](https://github.com/dancxjo/conduit/issues/5326).

### Compact Forms

This [checked-in declaration](https://github.com/dancxjo/conduit/blob/dev/semantics/alife/types.conduit)
keeps semantic alternatives separate from byte tags:

```conduit
type LeniaRegionChunkKind =
    work
    | result

form alife/lenia-region-chunk-kind = LeniaRegionChunkKind as u8 from 1
```

The compact form assigns consecutive `u8` tags beginning at 1. The checked
mapping owns finite extent/work, compatibility identity, and invalid-tag
refusal; generated bindings do not independently restate the mapping. This
example does not claim every proposed record or wire-layout encoding exists.

### Record laws

Records can own pure Boolean laws over the complete value:

```conduit
type Interval = {
    start: U32
    end: U32
    where .start <= .end
}
```

`where` laws participate in type identity and are enforced at generated
construction and decode boundaries. They use the finite checked expression
language. Real declarations include
[linguistic spans](https://github.com/dancxjo/conduit/blob/dev/semantics/language/types.conduit)
and [audio frame laws](https://github.com/dancxjo/conduit/blob/dev/semantics/audio/types.conduit).
The [generated-binding tests](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/rust_binding/generate_tests.rs)
cover refusal and independent bindings.

`variant/tag(value)` returns ordinary `Text`. A comparison such as
`variant/tag(.direction) == "mono"` is checked as text equality; the compared
literal is not validated against the variant alternatives. A typo can therefore
remain well-typed while making a law false. See the
[semantic call checker](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/expression_semantic_call.rs)
and the record-law syntax tests.

Construction-time enforcement is implemented by
[#4638](https://github.com/dancxjo/conduit/pull/4638). Completed
[#4639](https://github.com/dancxjo/conduit/issues/4639) carries applicable record
and scalar invariant facts into consuming-plot arithmetic proofs. For example,
`.end - .start` is proven safe when the input type establishes `.start <= .end`;
`.end + 1` remains checked without a sufficient upper bound. The
[portable arithmetic tests](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/canonical_expansion_tests.rs)
cover both outcomes. This is bounded proof propagation, not permission to erase
arbitrary arithmetic checks.

## Quantity expressions and named expression inputs

An expression-bodied plot can use its declared runtime input by name:

```conduit
plot distance-to-pitch (
    >> distance: Distance
    frequency: Frequency >>
) = (
    1760Hz - (distance / 1cm) * 55Hz
)
```

An opening parenthesis after `=` allows the expression to continue across
lines. Close all delimiters before a trailing comment. Ordinary Cord
statements still occupy one logical line. Line wrapping changes source
identity. The checker retains the authored spans and can show the equivalent
single-line Cord.

The name lowers to the same incoming-value operation as `.`. Neither spelling
introduces a loop or determines cadence. Authored spelling and spans remain
available for inspection. Linear quantities support compatible addition and
subtraction, same-family division to an exact Scalar ratio, and multiplication
or division by Scalar. Scaling preserves the physical family and Unit.
Affine Points and products of two dimensional quantities are refused by this
surface. Results must fit the admitted exact carriers: in particular, ratios
must fit Scalar's millionth representation without rounding. See the
[[continuous Theremin example|Conduitese-by-example#pocket-theremin-quantities-and-retained-state]].

## Bounded each, select, fold, and scan

These are checked activation coordinators around exact selected behavior,
not general loops or runtime closures. The following wrapper is copied from
[activation conformance source](https://github.com/dancxjo/conduit/blob/dev/architecture/plot/src/activation_tests.rs):

```conduit
plot flow/each (
    item: type
    result: type
    transform: kind (
        >> value: item
        mapped: result >>
    )
    >> values: item...|
    mapped: result...| >>
) {
    each: activate(maximum-items = 4) transform()
    values >> each.value
    each.mapped >> mapped
}
```

Here `flow/each` is a **source-defined wrapper**, not an implicit installed
catalog kind. With an exact checked `text/normalize` plot in scope, the fixture
specializes it with:

```conduit
mapped: flow/each(item = Text, result = Text, transform = text/normalize)
```

The same test file defines these body fragments within full declared fores:

```conduit
selection: select(maximum-items = 4) predicate()
values >> selection.value
selection.selected >> selected

folder: fold(initial, maximum-items = 4) integer/add()
items >> folder.item
folder.combined >> result

scanner: scan(initial, maximum-items = 4) integer/add()
items >> scanner.item
scanner.combined >> accumulators
```

- `activate` requires exact value-input/value-output behavior; a flow behavior is refused
- `select` calls a Boolean predicate and emits the retained original item through `selected` when true
- `fold` and `scan` require two value inputs, `accumulator` and `item`, and one `combined` output; the fixtures use exact `U64 <= 28B` ports and an `initial: U64` parameter
- `fold` returns one value on normal close; `scan` exposes the closing-flow progression
- `maximum-items` is a positive exact `u16` admission bound. It accepts a literal or a declared `U16` startup parameter. A specialization binds the parameter before expansion admits the activation, so each expanded activation has one exact capacity.

For example, a Plot with a startup parameter `capacity: U16` can write
`fold(initial, maximum-items = capacity) integer/add()`. Specialize that Plot
with `capacity = 3` or `capacity = 64`. The admitted capacity bounds the number
of items the activation accepts over the Play. The closing flow supplies the
actual count, and a fixed collection Type separately owns its exact length.

A catalog that installs an exact `flow/traverse` specialization can connect a
collection Value to a closing Flow. The traversal validates the complete input
against the selected collection Type and element envelope before emitting any
element, then emits in collection order. The closing flow has one item per
encoded element. The receiving activation still admits its own finite count.
The [integer squared-norm example](https://github.com/dancxjo/conduit/blob/773f730c66554527879e864b845aeaf6d2ac483a/semantics/ai/finite_numeric_reductions.conduit)
uses this conversion and an I64 fold over widened I32 samples. Arithmetic that
exceeds the I64 range refuses through the checked expression Back.
The [integer dot-product example](https://github.com/dancxjo/conduit/blob/773f730c66554527879e864b845aeaf6d2ac483a/semantics/ai/finite_integer_dot.conduit)
uses that traversal on both vectors, then applies bounded exact zip and an I64
fold. Both vectors share the exact collection Type. The zip waits for both
inputs to close and refuses an unmatched value or an exhausted pair limit.
Products and accumulation are checked I64 operations in arrival order.
The I32 pair's exact zip envelope is 209 bytes. The hosted test admits both
vectors into one sealed Plan and verifies the final Fold result at 3 and
64 elements.
The [cosine reduction](https://github.com/dancxjo/conduit/blob/773f730c66554527879e864b845aeaf6d2ac483a/semantics/ai/finite_float_cosine.conduit) widens
finite F32 components exactly into F64 with `value/f64`. Each multiply and
add rounds to F64, in input order. `math/sqrt-f64` accepts finite,
nonnegative F64 and refuses inputs outside that domain. The cosine entry
expects pairs from already validated, profile-compatible Embeddings.
It emits a distinct zero-norm outcome before division. F64 arithmetic admits
the full finite F32 component range for a positive U16 count. The result
preserves the rounded quotient without clamping. The hosted test admits
profile-compatible vectors into one sealed Plan with traversal, exact zip,
Fold and finalization. The Fold consumes the F32 pair's exact 235-byte
envelope. The test also rejects a mismatched semantic space before Play.
The [standalone norm](https://github.com/dancxjo/conduit/blob/773f730c66554527879e864b845aeaf6d2ac483a/semantics/ai/finite_float_norm.conduit) folds a
single F32 collection into its F64 Euclidean length. The
[normalization Plot](https://github.com/dancxjo/conduit/blob/773f730c66554527879e864b845aeaf6d2ac483a/semantics/ai/finite_float_normalize.conduit) takes
that result as one committed Current and makes a second traversal of the same
collection. A finite sampler supplies the fixed norm once per element, bounded
exact zip pairs it with that element, and an authored activation divides in F64.
A zero norm stays a typed refusal. The result is a closing Flow with the same
number of items as the input collection. `numeric/normalize-collection`
composes both passes over one admitted vector. It publishes the Fold result
through a closing singleton and a Current coalescer. The sampler waits for
that norm before its first emission.
Run `cargo xtask check numerical-collections` for these catalog examples and
the selected native reference comparison. The normalization
Plan retains separate queue bounds for traversal, sampling, pairing, and the
activation child. The hosted test admits one vector into the sealed Plan and
runs both passes in one scheduler. It verifies the exact ordered F64 outputs,
retention until acknowledgment, and normal close.

The predicate/combine declarations in the checking fixtures are contract
fixtures, not complete useful algorithms. Their execution is proved separately
through the selected target backs.

[#4378 is complete](https://github.com/dancxjo/conduit/issues/4378#issuecomment-5923888244)
for each/select/fold/scan and bounded collection from a closing flow. Evidence
covers [std activation](https://github.com/dancxjo/conduit/blob/dev/targets/std/src/flow_activation/tests.rs),
[browser runtime activation](https://github.com/dancxjo/conduit/blob/dev/targets/browser/runtime/src/flow_activation/tests.rs),
[installed browser behavior](https://github.com/dancxjo/conduit/blob/dev/targets/browser/runtime/src/flow_activation/tests/installed_inventory.rs),
and [shared collect laws](https://github.com/dancxjo/conduit/blob/dev/semantics/data/src/flow_collect_back_tests.rs).
Pressure, cancellation, abnormal termination, bounds, and receipt identity stay
explicit. Browser runtime/WASM proof is not browser interaction/E2E proof.
Embedded applicability was audited, but current admitted ConduitOS resident
plots do not exercise these combinators; this is not universal embedded
execution evidence.

## Resources and construction

### Runtime-bound resources

Canonical authored type spelling is `resource T`:

```conduit
region: resource machine/memory/mmio/region
surface: resource face/surface
```

Keep distinct:

```text
{ address, length }   forgeable descriptive info
&T                    ordinary info naming immutable data
resource T            admitted runtime possession
```

There are no resource literals and no parallel `capability T` wrapper. Owner: #4065.

### Imports and packs

Source imports use `with`:

```conduit
with audio/plots/tone
with math/geometry/{vector2, matrix2}
with house/sensors/temperature as room-temperature
with text/upper as ^^
```

Aliases may be ordinary names or admitted gear glyphs.

The authored ecosystem noun is **pack**. Pack authoring uses `pack.conduit`:

```conduit
pack house/sensors (
    version = 1.4.0
) {
    ship temperature
    need math/geometry = ^2.1
}
```

`package` is not an authored compatibility keyword. Resolution produces generated exact lock truth in `conduit.lock`. Pack/version/module/source/content/distribution identities remain distinct from semantic kind identity. Imports grant no runtime authority and execute no code. Owner: #4055.

### body wardrobe

mask remains an ordinary plot role; there is no `mask` declaration.

```conduit
with masks/native-graphical as graphical
with masks/spoken as spoken

body roseau {
    wear graphical, spoken
    want graphical over spoken
}
```

`wear a, b` is an unordered bounded set of permitted masks; comma order carries no preference. `want` is optional ordered policy only among eligible alternatives. Same-plan selection may use only exact routes already sealed by that plan; otherwise loss requires ordinary replacement planning. The legacy `wear a else b` spelling is rejected because its ordered fallback meaning cannot be silently migrated into unordered eligibility. Runtime `wear` and `doff` request planning where required and never mutate an immutable plan in place. Owner: #4115.

Body construction schema 2 owns this wardrobe shape. Schema 1 remains a
distinct legacy contract and is not reinterpreted as unordered eligibility.

### host source

host source is limited to construction truth: construction parameters, finite declared `resource` pools, concrete `base` boundaries, reviewed `back` realizations, and explicit policy/bounds.

```conduit
host conduitos-native (
    target = conduitos/x86_64/pc
    build = release
    loader = limine
) {
    surface: resource face/surface (
        slots = 4
        bytes = 8MiB
    )

    mmio: base machine/mmio

    framebuffer: back display/linear-framebuffer (
        memory = mmio
    )

    graphics: back face/graphics (
        surface = surface
        display = framebuffer
    )

    policy = {
        authority: explicit,
        ambient: false
    }

    bounds = {
        heap: 16MiB,
        calls: 64,
        signs: 1024
    }
}
```

`driver` and `facility` are not separate source ontologies. host source does not author current HostId, BootId, offers, device instances, authority, observations, lines, plans or plays. A line remains current connectivity realization, not profile source. Owner: #4117.


---
