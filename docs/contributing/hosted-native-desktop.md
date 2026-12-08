# Hosted member desktop (development)

The selected Linux display service can connect its original initialized touch,
mouse and keyboard input to the ordinary native Mask of an already joined Body.
This is the current-source hosted consumer tracked by #7222, following #7207
and #7212. It uses the current owner route and native Mask.

## Select the entrance

Use a source-matched Linux release built through `cargo xtask make host release
--native-display --platform linux --output OUTPUT`
with its checked display configuration and matching IMAGE. Retain that exact
configuration with `conduit host service configure CONFIGURATION --image IMAGE
--state-dir MEMBER_STATE` while the member service is stopped. The configuration
must select one KMSDRM display, its finite surface/Mask/input resources and actual
native input. Existing service installation and VT selection are described in
[the local Linux owner guide](shared-body-owner.md).

The Host must already retain membership and its private continuity key. Fresh
Birth/Join remains at the existing reviewed browser or terminal entrance. A
local Body that currently owns/lends this same StdHost cannot also lend it to
this foreground consumer; that composition is explicitly refused.

On the owner, select the existing member credential and expose its standing
contact with `conduit body member-route --standing-contact`. Supply the existing
`--state-dir`, `--member-credential`, `--route-bind`, `--route-url`,
`--route-tls-cert`, `--route-tls-key` and explicit `--authorize-route` arguments.
This emits public contact metadata, then serves one finite authenticated session
at a time. The existing command without `--standing-contact` remains finite.

Independently transfer that descriptor and select it on the member with
`conduit body member-contact --descriptor CONTACT --state-dir MEMBER_STATE
--authorize-route`. Then enter through `conduit host service run --state-dir
MEMBER_STATE` (or its installed service manager). A retained contact supplies
endpoint/pin selection only. Fresh same-connection resolution, signed PartReturn
when Boot changes, current-member authentication, owner route and scanout Show
acknowledgement still precede usable input.

## Behavior and limits

The event loop preserves ordered physical observations in batches of at most
sixteen raw SDL entries. Held feedback paints once per batch; press, release,
keyboard and semantic submission retain flush barriers. Stitched completion
uses the shared eight-phase presentation pump. A new Show fences historical
input and waits for old held contacts to release. Local paging issues no Body
action. Unknown action outcomes are never replayed.

The managed profiles are the flat reader and the built-in Picture Frame Look.
Both support flat Faces and no-argument actions. Graph reading, quantity-series
plots and argument editors remain outside these memory profiles. Ordinary local
input refusals repaint a bounded notice under the same Show.

Picture Frame requires the checked `viewer/visual-preferences` selection
`look: "picture-frame"` and an independently selected local photo cache.
While the service is stopped, run `conduit host service configure-mask-cache
POLICY --state-dir MEMBER_STATE`. The policy uses
`conduit.install/ambient-policy@1` with role `mask`, the installed Host, joined
Body, configuration and bundle identities, and the absolute manifest path and
32-byte SHA-256. The cache holds exactly four checksummed opaque RGBA planes.
Bind the policy again when those installation identities change. Clearing
the selection with `--clear` returns to the flat reader on the next Boot.

Each new Picture Frame Show acquires one read lease under its planned renderer
resource Cord. Local paint and stitched redraw borrow that lease and select
pixels by exact image identity and version. Retiring the Show ends its lease.

The current owner protocol has finite grants. Before renewal, input is retired
and output withdrawn; the member waits for the old listener window to end
before resolving again. A blank interval is deliberate unavailability, not a
live historical Show. Reading position is restored only against the new Face.

## Custody and proof boundary

Kernel/raster/input custody and exact Plan reservations stay in the original
initialized StdHost. Native framing, DTOs, preparse, Face/Plan/Scene preparation
and retained managed storage use that IMAGE's original counter. There is one
kernel and one raster; binding retirement preserves their actual allocations.

The selected contact, existing identity persistence, TLS/WebSocket/OS and SDL
platform drivers remain explicit cooperative Root admissions. Native TLS has
fixed message limits, no resumption cache, and absolute time plus TCP call/byte
fences before parsing. Its receipt deliberately does **not** claim a complete
third-party allocation total. Managed-store accounting is not a whole-Root
64 MiB guarantee, RSS measurement or hostile-code confinement.

CPU allocation tests, SDL dummy-driver tests, pinned TLS tests, compilation,
installed Linux/Threebee operation and bare-metal ConduitOS prove different
things. This source path has no installed or stable-release acceptance merely
because its deterministic checks pass. Threebee's retained preview remains
separate until a source-matched replacement supports and proves its selected
appearance and image access.
