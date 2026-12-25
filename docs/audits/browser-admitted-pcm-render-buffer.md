# Bounded opt-in continuous PCM render buffer

Status: source checkpoint and light Node controls only; compiled browser product
and physical audio playback are not yet qualified.

The protected Integration trace (run 51831132259, exact 542df7f625f396a769d066025d46a6c763497b05,
artifact 17868248092, SHA256 aef6f400c93a2d0a59326460b464b412f61ebce0042f3d4fb42f6077a6fdd544)
retained 753 sustained schedules. One 160 ms interval between scheduling calls
caused gaps of 80.6667 ms and later 5.6667 ms. The served PCM adapter was
byte-identical to prior accepted dev. This is not floating-point comparison error.

The portable existing audio/continuous-play Kind and its two-source browser
adapter remain selected as before. An explicitly authored
audio/buffered-continuous-play chooses the new browser profile
browser/pcm-render-buffer-six@1. The ordinary Cord queue stays at two; the
independent browser/audio-render-buffer resource binds exactly 98,304 decoded
PCM bytes (6 buffers x 2,048 frames x 2 channels x 4 bytes), in addition to the
existing single output resource. This is a logical PCM payload reservation, not
a guarantee of WebAudio implementation overhead or physical memory availability.
At most six playing/scheduled AudioBufferSources, 40–42 ms homogeneous PCM blocks,
210 ms startup lead, and 465 ms maximum render horizon are admitted. Ordered
frame clock/start, rate and layout are checked; disallowed blocks or actual
underruns refuse, never repair with silence, repeated or discarded input.

HostCall completion acknowledges scheduling and bounded credit, not physical
audible completion; normal drain waits for every retained source, cancellation
and close stop them. The oldest retirement releases credit. One finite 160 ms
callback stall is covered when a six-block 41.667 ms buffer has been established;
longer/earlier stalls are not guaranteed. The new profile is not hard real time.
Remote voice retains legacy admission and rejects the new resource unless a
future reviewed remote-owner profile explicitly supports it.

Actual Node tests exercise legacy two-source scheduling, one-byte-short and
foreign selections, a deterministic 160 ms delayed oldest callback, exact
adjacency and credit, cancellation and real late render-clock refusal. The
ordinary Pocket Theremin authored consumer opts in; its existing strict
adjacency check remains unchanged, with bounded latency assessed against the
new profile's declared render horizon rather than the historical two-source
limit. The full installed browser and generated catalog qualification remains
mandatory. No resource count or package size ceilings changed.
