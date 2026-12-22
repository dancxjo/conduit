# Where Pete's decisions live

This [#7426](https://github.com/dancxjo/conduit/issues/7426) audit covers
homeostasis, retention and episode ranking. It describes source paths. The
installed workset and its selected Backs need separate evidence.

## Homeostasis

[Homeostasis](plots/homeostasis.conduit) passes both the original power
observation and a projected request through separate Cords.
`pete/project-homeostasis-power` adapts the input.
[Energy classification](plots/energy-classification.conduit) owns the inclusive
critical and low comparisons, missing reserve and invalid profile cases.
`pete/assemble-homeostasis` checks the observation and retains source facts.
The [native reducer](src/homeostasis.rs) still contains a reference energy
decision and makes the thermal and pressure decisions itself.

Move the latter comparisons into checked source, sharing the pressure rule
between compute and storage. Keep signed temperatures distinct from permille.
Check both sides of each cutoff, equal cutoffs, absence and invalid profiles.
Keep freshness, source capacity and policy identity checks at assembly.
Changing a threshold must never bypass physical safety enforcement. Reconcile
[repeated catalog defaults](src/homeostasis_catalog.rs) with the composing
Plot before claiming one source of defaults.

## Retention

[Memory](../../plots/pete-memory/main.conduit) splits projection, selection
and storage. `pete/select-memory` selects explicit requests, corrections,
effect results and biography. `pete/store-selected-memory` still needs an
available provider, authority, a valid candidate and space. The direct
[native retain method](src/pete_memory.rs) duplicates the selection rule.
Migrate callers to the checked decision before retiring that copy. Keep
correction targeting and supersession semantics visible when separating them
from validation and atomic writes. Selection alone grants no read or write.

[Retention tests](src/pete_memory_tests.rs) change selection while preserving
write refusal. [Energy tests](tests/energy_classification.rs) change source
under one evaluator. Neither establishes cross-Host equivalence.

## Episode ranking

[Cognition](../../plots/pete-cognition/main.conduit) supplies context limits,
ordering, instructions and a relevance profile. Selecting a profile leaves
these decisions inside `body/episode-retrieval-context` today.

1. [Term matching](../../semantics/chat/src/episode_recall.rs) counts distinct
   normalized query terms across content and identity. ASCII tokenization,
   stop words and the percentage alias affect the answer.
2. [Item selection](../../semantics/chat/src/episode_retrieval_context/relevance.rs)
   gives human reports containing a question mark zero points. Later items
   win equal scores, including zero. The episode takes the larger of its
   best item score and its outcome score. A matching outcome can therefore
   retain an episode whose items all scored zero. Only then are zero-score
   episodes dropped.
3. [Context assembly](../../semantics/chat/src/episode_retrieval_context.rs)
   breaks equal episode scores in the opposite direction, preferring the
   earlier group. It retains the representative's original rank and provenance.

Start with a bounded fold over scored items carrying the winning index and
score. Compare it with the current implementation on ties, outcome-only
matches, exclusions and empty selections. Preserve omission counts and
source identities. Move term policy separately from validated decoding.
A changed rule needs a distinct policy identity. Recheck and replan the
changed source on the same executable, then compare every claimed Back
on the same inputs, refusals and work limits. A native optimization needs
that equivalence evidence before it can stand in for the authored policy.
