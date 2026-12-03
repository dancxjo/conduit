# Recording content

`cargo xtask prove environment recording` checks the shared DHT recording
codec, ordered recovery and publication adapter. The opt-in `recording` feature
in `conduit-dht11-observation` owns the pure codec and generates the disposition
Form from `recording.conduit`; observation quantity Forms are unchanged.
The separate `recording-publication` feature exposes the DHT content validator,
snapshot Host Call Back and exact kernel commit observer through
`conduit_dht11_observation::recording_publication`. It reuses the generic snapshot
Back and does not enable storage execution or grant authority. Default device
features remain empty. Temperature and relative humidity remain semantic
quantities.

A chunk owns at most 64 fixed-width samples and 4,096 JSON bytes. It retains
producer Host/Boot/Plan/Play and exact Type/Form identities. Failures occupy a
sample with their explicit disposition. Sealing allocates nothing and preserves
bytes; it does not publish them or claim durable completion.

The prepared reader validates complete canonical content before replacing its
loaded chunk. Ordered history recovery admits a finite chunk count, retains one
chunk, exposes sequence gaps across boundaries, and refuses overlap, replay,
reversed producer clocks, foreign context and capacity excess atomically.
Tests recover 64 chunks and 4,096 samples without execution allocations.

Root must independently admit storage, exact generations, authority, membership
and Lines. `cargo xtask prove environment history-commit` also exercises the
original kernel/file/committed-History composition with explicit CPU fixture
admission. The existing wire profile and encoded bytes are unchanged by the
module extraction. Installed recording, authenticated producer acceptance and
retirement, and physical overnight operation remain separate appliance work.
