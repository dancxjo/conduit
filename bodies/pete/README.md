# Pete application

Pete is one concrete body/application built with Conduit. This crate composes
ordinary Conduit robotics, sound, presentation, and indicator meaning for
Pete's iRobot Create hardware; it is not generic architectural substrate.
Create Open Interface is a bounded device
protocol over an exact UART base; it is not a Conduit line and it does not own
planning, scheduling, or authority.

Ordinary application composition lives directly under `src/`. Historical
deterministic capstone specimens are fenced under `src/proof/`, compiled only
for this package's tests, and are not re-exported as Pete's reusable API.

The static workload check enters through `cargo xtask check pete`; physical
proofs enter through `cargo xtask prove pete`. The std host supports live
observation plus bounded speaker, indicator, and reduced-safety drive verticals.
Each entrance requires exact host, boot, base, and robot identities and retains
machine evidence without promoting it into Pico W or human proof.

The historical Netherwick project's Brainstem revision and its responsibility migration ledger
remain recorded in the [migration ledger](../../docs/architecture/pete-brainstem-migration.md). The old
describe-only fixture runtime and product-facing demo are intentionally absent.

Pico W realization and physical safety HIL remain separate proof classes.

The [Pete workstream](https://github.com/dancxjo/conduit/issues/2229) tracks the
continuous multi-plot body. Resident workload, memory, and the full physical
capstone have separate prerequisites; individual observation or drive proofs
do not establish that whole experience. See [STATUS](../../STATUS.md) for
recorded evidence before attempting hardware work.

See [semantic ownership](semantic-ownership.md) for the current division of
homeostasis, retention and ranking between checked source and native code.
