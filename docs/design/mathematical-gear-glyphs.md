# Mathematical Gear glyphs

The version 1 lexical repertoire adds eight exact spellings: `⋅`, `⊙`,
`⊗`, `×`, `⊕`, `∧`, `∨`, and `⋈`. Each mathematical alias occupies one
Unicode scalar and at most three UTF-8 bytes. Ordinary ASCII aliases retain
their existing eight-byte limit and reserved punctuation.

A glyph resolves through the ordinary lexical `with` scope and needs a Kind
or Plot with a suitable checked Fore. One spelling has one referent in that
scope. The checked Fore determines arity, operand order, ports and semantic
compatibility. For instance, given an exact binary `pair` Plot, the locally
bound spelling is:

```conduit
with pair as ⋅
```

```conduit
a ⋅ b >> result
```

The spelling names `pair` in this fragment, so it carries that Plot's
semantics. Inspect the resolved Kind and operand roles with
`conduit expand <source.conduit> --json`. Use a named Gear when a reader needs
to see the role or startup configuration at the call site.

Whitespace keeps operands distinct. Mixed adjacent glyphs require explicit
grouping under the existing grammar. The lexer matches exact scalars and
refuses unsupported characters, multi-scalar mathematical spellings and
invisible modifiers. The Source retains UTF-8 byte spans and display columns
count Unicode scalars. Formatting preserves the exact glyph.

The existing temporal prelude keeps its current bindings, including `&>`
for `flow/zip`. Mathematical aliases require explicit scoped imports in
this version. The checked alias test compares Unicode and ASCII spellings,
including exact Type and Fore operand roles, checked identity, formatter
idempotence and editor highlight spans.

## Exact numeric pairing

The hosted integer dot-product proof checks the same exact matching of closing
Flows using the named `flow/zip/exact` Gear and this local alias:

```conduit
with flow/zip/exact as ⋈
```

```conduit
left-elements.values ⋈ right-elements.values >> paired
```

The paired component Type, finite maximum count and byte bounds still come from
the exact catalog specialization. The hosted comparison at 3 and 64 items
selects the same Back and Fore contracts, emits the same ordered pair bytes,
and refuses a mismatched collection Type. With `sans glyphs` the same checked
operation can instead be bound explicitly as `&>`; outside that local scope
the standard `&>` retains its ordinary `flow/zip` meaning.

The hosted proof also runs both aliases inside the complete sealed dot-product
Plan, through traversal, pairing, Fold and held result acknowledgment. Both
aliases produce the same integer result and reserve the same checked queues
and Fold storage as the named Gear at each size. Inspection pairs the glyph's
authored span with its exact checked generic Plot instance.

The Unicode and explicitly rebound ASCII spellings have identical checked and
expanded Plot identities. Each sealed Plan retains its own authored Source
identity. The named version exposes the intermediate Gear and its ports, which
helps when the proof needs to show where a bound or refinement applies.

## Prelude review

A default binding needs one stable ordinary Kind across the profiles that
claim to support it. Each qualified exact zip today selects a concrete
element Type and finite pair capacity from its catalogue. The checked dot
product is a source Plot whose exact Fore appears after its collection Type
and capacity are specialized. The qualified examples therefore use local
bindings at the point where those contracts are known. A future default for
`⋅` can use the existing prelude mechanism after a stable dot callable with
an exact Fore is available across the intended targets. `sans glyphs`
continues to provide the existing opt-out, and named calls remain available.
