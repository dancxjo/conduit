# Concise finite numerical composition

Use an inline Gear when one checked Fore supplies an unambiguous input and
output for the Cord. Keep the Gear named when the graph uses several independent
ports, as it does for exact pairing and the normalization sampler.

The [integer dot product](../../semantics/ai/finite_integer_dot.conduit)
traverses its two collections into a named exact zipper, then folds the pairs.
The Fold declares its initial I64 value and maximum accepted item count.

```conduit
zipped: flow/zip/exact
sum: fold(0, maximum-items = extent(samples)) numeric/combine-product()
left >> flow/traverse() >> zipped.left
right >> flow/traverse() >> zipped.right
zipped.paired >> sum.item
sum.combined >> result
```

The explicit form names each `flow/traverse` Gear and connects its `collection`
and `values` ports on separate lines. In the concise form, the same checked
traversal Fore supplies those ends. The zip still requires equal closing
lengths. A closing Flow of pairs remains distinct from the input collection
values.

The [norm](../../semantics/ai/finite_float_norm.conduit) and
[cosine](../../semantics/ai/finite_float_cosine.conduit) name each widened
component once within its invocation. F32-to-F64 widening remains exact.
The multiplication, addition and arrival order are unchanged. The arithmetic
and retention Plots remain explicit pipeline stages. The retention stage owns
a separate bounded port and remains part of the expanded graph.

| Source | Lines before | Lines after | Named catalog or Plot Gear declarations before | After |
|---|---:|---:|---:|---:|
| Integer dot product | 49 | 38 | 6 | 2 |
| Norm | 78 | 67 | 7 | 2 |
| Cosine | 89 | 81 | 6 | 2 |

Line counts include comments and blank lines. The Gear column counts named
ordinary catalogue and Plot calls. It excludes the Fold declarations, which
remain named with explicit bounds. The numbers describe authoring size.

The hosted dot-product comparison runs the explicit and concise Plots with
one sealed scheduler per form at 3 and 64 elements. The test compares the
selected Backs, clocked Fold limits, retained bytes, external Fore and
internal queue envelopes, output under acknowledgment, and exact integer
result. Separate Plays refuse an empty payload during traversal and cancel
while output is awaiting acknowledgment. Both forms use the 209-byte Fold item envelope admitted by exact
zip for two I32 components.

The same hosted proof compares the number of parent scheduler calls through
normal completion. The count describes these fixture Plays and is independent
of the reduction in authored lines.

| Input elements | Explicit scheduler calls | Concise scheduler calls |
|---:|---:|---:|
| 3 | 51 | 57 |
| 64 | 967 | 1,095 |

These measurements count actual calls to the parent scheduler through normal
completion on the hosted fixture. Both forms return the same result and
reserve the same checked queue and activation envelopes. The measured counts
do not establish wall-clock latency or throughput.
