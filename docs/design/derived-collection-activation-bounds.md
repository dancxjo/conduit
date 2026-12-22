# Fixed collection extents in activation bounds

A generic numerical Plot can name the finite extent of its resolved collection
Type when its own algorithm clocks one activation per element.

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

Ordinary one-input paired Fore and inline Cords already remove much of the
naming ceremony. Multi-input expression bodies currently require the ordinary
checked pair-and-expression composition. The retention stages in the numerical
examples carry finite port contracts and remain part of the graph.
