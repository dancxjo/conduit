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

On Linux, run the ordinary command and read the same retired Play again.

```sh
conduit run semantics/ai/examples/spectra.conduit --report target/spectra.json
conduit inspect target/spectra.json
```

The optional `linux_steps` record binds two transform samples to the Play,
their placements, local consume and completion sequences, and the lane pool
before and during reservation. Each worker keeps fixed storage in its mailbox.
The clock readings include instrumentation overhead. Queue time runs from
Step submission until the worker starts timing execution. Commit wait runs
from the end of the consuming Step through the end of the Step that emitted
`BackCompleted`. It includes any intervening scheduling and execution, and
does not measure presentation acknowledgement. CPU utilization is per Step.
A missing record, including an old report, leaves physical overlap unavailable.
The CPU overlap test below applies to this pair only. If either Step reports
more CPU time than its wall interval, inspection marks that row `clock_skew`
and credits zero overlap. Excess above 1 ms invalidates the report. Treat report data as
Host observations, with no independent attestation of clock readings.
Phase costs and pressure counts below come from separate focused test logs.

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

## Physical lane comparison on Linux

Use `cargo xtask prove resource-frame --locked` from the same checkout as
the [Source](../../semantics/ai/examples/spectra.conduit). Retain the source
revision, the working tree status and the complete log. Look for
`physical_lane_equivalence` in the mixed retirement step. The
[proof](../../targets/std/src/installed_std/numeric_values/mixed.rs)
requests actual reservations of one, two and four workers through the
installed numeric Host. This is a test-only placement choice. Neither Source
nor the ordinary CLI requests a lane count. Provision four available Linux
CPUs for the whole comparison. A smaller Host can report a reservation as
unavailable. A passing suite by itself does not establish physical overlap.

Group the records between `retained` and `mixed` by Play. These records come
from one checked Source with a separate sealed Plan, reservation and
retirement for each run.

- Match the two `binary32` arrays against the one-worker results. The test
  also compares both ordered Face values and checks the exact acknowledged
  prefix on Stop and receiver loss. A failed or cancelled Play emits no
  successful results.
- Read `reserved` for the change in pool availability. Each `occupancy` row
  identifies an actual Linux thread and its Plan region, managed storage,
  stack, scratch and mailbox. The stack is included in managed storage.
  Mailbox backing belongs to service control. These figures exclude OS and
  allocator overhead.
- Command occupancy divides summed command wall time by the common interval
  from the first to last measured worker command. It excludes setup, queue
  waits and retirement outside those commands. Descheduling inside a command
  counts toward wall time. Thread CPU time is recorded separately.
- Each `transfer` reports a single typed cross-region item. Its monotonic
  timestamps mark worker replies for offer, admission and delivery. The
  interval from admission to delivery includes controller work and waiting
  for acknowledgement. Local Cords require no such transfer.
- `commit` records Back completion in the local kernel sequence space.
  `effect` binds the presentation request to its kernel acknowledgement.
  Pending time runs from worker pickup reply to the start of the completion
  command, including Host processing. Use `sign` for owner-visible order.
  Never sort independent local sequence numbers into a global timeline.
- The overlap calculation uses the two Steps that committed the transform
  inputs. Subtract the enclosing monotonic interval and 1 ms from the sum
  of their thread CPU times. Clamp to zero and the wall intersection.
  A positive value supports simultaneous progress of that pair only. Zero
  on distinct threads is inconclusive. Serial reference intervals, placement
  counts and wall overlap alone give no speedup or affinity evidence.

The extended test probe uses additional fixed storage and prints after
retirement. The earlier comparison predates ordinary Step timing. Controlled fixture
Backs prove their own contracts. Emulator time cannot qualify physical
execution. Bare-metal ConduitOS SMP and preemption remain unsupported by
this proof.

For two equally sized, separate components with matching terminal fan-out,
the Planner can balance receiver visits. On two workers it can move
input-free producers upstream. On four workers the two kinds of receivers
have separate lanes. Both choices can increase transfer bytes. The Planner
retains the receiver-first cut rule and the Host still owns presentation.
A different topology, placement order or Host load can yield inconclusive
timing even when the output and ordering checks pass.
