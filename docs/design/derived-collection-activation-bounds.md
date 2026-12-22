# Fixed collection extents in activation bounds

The [integer dot product](../../semantics/ai/finite_integer_dot.conduit) names the finite extent of its resolved collection
Type because its algorithm clocks one activation per element.

```conduit
sum: fold(0, maximum-items = extent(samples)) numeric/combine-product()
```

`samples` is a compile-time Type parameter or a named concrete Type.
Checking resolves the name to the exact Type, unwraps nominal representations,
and reads the existing fixed collection length. For three or 64 elements, the
checked activation carries the same positive U16 as an explicit bound of
three or 64. A scalar or variable-cardinality sequence has no fixed
collection extent under this spelling.

The expression supplies only a finite item ceiling. The expansion and Plan
still check the actual operand Fore, element contracts, bytes, queue capacity,
per-child work and selected Backs independently. The coordinator still checks
every admitted item and refuses excess input. Explicit positive integers and
U16 startup parameters remain available where a different bound belongs to the
algorithm. No callable, Type lookup or extent calculation runs during Play.
`conduit expand --json` shows the authored bound's basis, checked maximum
item count, and input and output bytes. `conduit inspect` on the sealed Plan
artifact shows the resolved ceiling and the separately selected queue and
concurrency limits.

Ordinary one-input paired Fore and inline Cords already remove much of the
naming ceremony. Multi-input expression bodies currently require the ordinary
checked pair-and-expression composition. The retention stages in the numerical
examples carry finite port contracts and remain part of the graph.

The hosted dot-product test checks the derived and explicit forms at three and
64 items. Both expand to the same checked operation and run on the same Host
advertisement with the same selected element reduction. Their Source
identities remain distinct. The test also supplies a smaller explicit bound
and observes the Fold refuse the excess item. An advertisement without an
eligible Fold Back is refused during placement even with a valid derived
bound. The checker test specializes a
Text map with `extent(TextBatch)` and an existing checked behavior parameter.
