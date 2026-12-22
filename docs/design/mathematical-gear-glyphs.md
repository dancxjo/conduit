# Mathematical Gear glyphs

The version 1 lexical repertoire adds seven exact spellings: `⋅`, `⊙`,
`⊗`, `×`, `⊕`, `∧`, and `∨`. Each mathematical alias occupies one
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
