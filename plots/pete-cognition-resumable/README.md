# Resumable Pete cognition

The same cognition Gears use an episode State Back whose exact initializer is
selected before planning. The hosted application loads that initializer from
the Body and Wake checkpoint journal. The existing scheduler emits the initial
memory and advances it on each completed episode. The checkpoint Fore lets
the host persist each committed state using the synchronized file residence.

Each frame carries battery charge and charging state. The Situation Gear uses
the reviewed homeostasis policy to add derived energy and safety context while
preserving the raw observations.

The checkpoint holds the completed episode count and up to eight selected
observations and actual attempt outcomes within the resident memory's 16 KiB
bound. The last update names evictions due to the entry and byte limits.
If a newly selected episode cannot fit, the update refuses. Recovery checks the
owner and count before recalled history can enter a model request, whose limit
remains 4 KiB. A replacement Play continues the episode count in the same Wake.
Recovery upgrades earlier checkpoint profiles, including those that stored only
successful outcomes. Newer checkpoints retain provider-loss metadata for recall
after restart.

Run `cargo xtask check pete-cognition` for the proof. It commits the first Play's
checkpoint, reopens the journal, then selects the recovered bytes in a new
Host Boot and Plan. A fenced model verifies that the next episode recalls
the retained switch label. The application supplies the observation frames and
handles the checkpoint Fore. This proof covers graceful replacement and
synchronized checkpoint recovery within one Wake.

The same entrance includes the finite checkpoint/trace turnover conformance
from [#7029](https://github.com/dancxjo/conduit/issues/7029). One ordinary
resumable Play receives 32 full synthetic frames and makes 32 fenced model
calls. All 33 checkpoints preserve their owner and ordered completion count;
surviving memories remain complete. Each byte eviction is checked against the
nearest excluded suffix, encoded only in the test after Play. The first run of
this corrected contract retained episodes 30–32 in 8154 bytes; adding episode 29
required 10257 bytes, exceeding that run’s 8192-byte limit. Maximum model
request size was 3791/4096 bytes. The earlier exactly-four occupancy expectation
was invalid, and its failed observations remain separate.

With the 16 KiB profile and retention receipts, the same fenced workload
kept episodes 27–32 in 15,139 bytes. Adding episode 26 would have required
17,229 bytes. The largest model request was 3,906 bytes.

The actual debug history retained 128 records and reported 692 evictions. Replay
preserved the gap and unavailable parent ancestry with
`exact_reconstruction=false`. This is deterministic finite turnover proof with
a fenced model, not a timed soak, live model quality, physical sensing or
stable-release acceptance. [#6878](https://github.com/dancxjo/conduit/issues/6878)
still owns sustained load, slowdown, cancellation, recovery and independent
cadence proof. Raw local records remain under ignored `target/pete-trace-horizon/`;
durable publication is separate.

The same deterministic entrance also checks the clock boundary from
[#7036](https://github.com/dancxjo/conduit/issues/7036). Each case uses two
native Host instances with distinct Host/Boot identities and the same checkpoint
owner. A shared declared clock basis recalls the original source timestamp,
nonzero uncertainty and source Sign. With a different basis, even the same
numeric counter produces explicit `clock_mismatch` omissions and scoped
`no_history`; the archived evidence remains byte-identical. The first runtime
pair passed with maximum model request 3398/4096 bytes and checkpoint 3327/8192
bytes, making one fenced model call per Play.

These clocks are explicitly injected test evidence. This proves neither actual
clock correlation nor relation-backed transfer. The public operator's clock
producer and the missing relation ingress remain separate prerequisites under
[#6879](https://github.com/dancxjo/conduit/issues/6879). Fixture Host/Boot names
identify each case's configured realizations, not globally unique real machines.
