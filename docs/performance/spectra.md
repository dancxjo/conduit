# Two spectra through the installed CLI

[Run the lesson](../../wiki/Numerical-Conduitese.md) on Linux with the
[canonical Plot](../../semantics/ai/examples/spectra.conduit). These are local
development measurements on Forebrain. The user-facing command and tests share
the same 3,755 bytes of Source. No accepted release, deadline, general scheduler
speedup or simultaneous CPU execution is established here.

## What to measure

1. Start a fresh prebuilt process for each cold run. Time the command through
   exit, including report and artifact writes. Time inspection separately.
   Run the [command stage test](../../products/conduit/src/numeric_results.rs)
   alone in a fresh test process to distinguish catalog initialization from
   cache access. Its test-only markers follow the real source loader and output
   writers. The time between markers includes intervening routing work.
2. In a warm process, [alternate](../../products/conduit/src/hosted_numeric.rs)
   checking the original bytes again and reusing a single checked expansion.
   Retain the exact same output writer type and check all observation kinds
   and bytes. Both cases use fresh Host admission, Boot, Plan and Play.
3. Compare the [installed worker runs](../../targets/std/tests/region_persistent_host_lifetime/installed_numeric.rs)
   with `cargo xtask prove resource-frame --locked`. Check the actual selected
   worker count. A machine offering one worker cannot qualify a two-worker
   comparison. Keep the Host Calls and terminal evidence in both cases.
4. Check the [native reference](../../semantics/ai/tests/fixed_numeric_dsp/spectra.rs)
   via `cargo xtask check fixed-numeric-dsp`. Record build profile separately.
   For the optimized reference measurement the same test file was compiled
   independently at Rust optimization level 3 with release libm 0.2.16.
   Its timed interval begins after loading the two input arrays and ends with
   both output arrays. It uses the same loop order, libm sine and cosine,
   binary64 accumulation, binary32 narrowing and finite checks. It does no
   Source validation, reservation, scheduling, Face presentation, cancellation,
   Sign recording or report writing.

## What the report can tell you

The [read-only projection](../../products/conduit/src/numeric_inspection.rs)
connects each completed presentation to the original producer's selected Back,
planned region and lane resource, both Cords, retained result, Play and terminal.
It checks the full payload before displaying a few bins. The stored identities
are historical. Replaying inspection cannot establish current availability.
A cancelled Play may have presented a prefix without producing completed results.
The report has no CPU-interval samples. Worker timing, phase costs and pressure
counts here come from the separate focused test logs.

## Local measurements

The prebuilt unoptimized Linux command took 6.334 s once with report and
artifact writes. A separate inspection took 370 ms. Both Face values, both
retained results and their saved inspections matched every one of the 644
binary32 components from the optimized Rust reference, including small
imaginary residues.

In a separate fresh command test process, the path from load through output
took 6.717 s. The standard catalog dominated. This Source contains no
`audio/dsp` lexeme. It requests the derived numerical catalog, so the loader
clones the standard catalogs, installs the additional definitions and parses
again. The DSP catalog initializer did not run.

| Stage | Milliseconds |
| --- | ---: |
| Standard catalog | 6135.16 |
| First parse | 21.53 |
| Clone for numerical additions | 0.40 |
| Install numerical additions | 381.02 |
| Second parse | 21.25 |
| Check | 58.32 |
| Expand and route | 4.96 |
| Local Host setup | 2.05 |
| Run through receipt projection | 23.87 |
| Build, validate and render snapshot | 7.87 |
| Write report | 11.68 |
| Write artifacts | 48.54 |

Within the run interval, worker initialization took 0.74 ms, planning
3.88 ms, preparation including joint admission 10.77 ms, activation 0.33 ms,
drive 5.77 ms and retirement 0.26 ms. The remaining time includes result
projection. The driver recorded 13 rounds and zero pressured transfers.
Reported control and controller backing were 1,100,444 and 3,502 bytes.
These counters exclude other allocations and do not measure resident memory.

| Repeated work | Runs | Median ms | Range ms |
| --- | ---: | ---: | ---: |
| Warm product, check and execute | 6 | 130.30 | 121.60–132.81 |
| Same checked expansion, fresh execution | 6 | 25.68 | 23.41–26.45 |
| Installed owner, one worker, Source through receipts | 3 | 156.81 | 156.57–167.87 |
| Installed owner, two workers, Source through receipts | 3 | 160.33 | 156.97–171.51 |
| One worker, drive only | 3 | 4.32 | 4.06–4.72 |
| Two workers, drive only | 3 | 7.11 | 6.70–7.35 |
| Optimized Rust arithmetic pair only, warm | 9 | 1.33 | 1.27–2.18 |

The first native pair took 2.75 ms. The native reference and Conduit have
different build profiles and responsibilities, so these numbers cannot
establish a runtime overhead ratio. The host lacked a warm product release
build and had insufficient memory headroom for a separate optimized build.
The unoptimized two-worker drive was slower for this mixed workload.
Reusing the checked expansion helped repeated runs. A new command process
still pays for its own catalogs.

These small samples leave full allocation and copy counts, per-lane waits,
physical overlap on this mixed Play, optimized product timings and sustained
workloads open. See [#6092](https://github.com/dancxjo/conduit/issues/6092)
and [#6122](https://github.com/dancxjo/conduit/issues/6122) for the broader
comparison.
