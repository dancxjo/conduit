# Hosted member desktop (development)

The selected Linux display service can connect its original initialized touch,
mouse and keyboard input to the ordinary native Mask of an already joined Body.
This is the current-source hosted consumer tracked by #7222, following #7207
and #7212. It does not restore the older installed presentation runtime.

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

The first managed profile is the default flat reader with no-argument actions.
Configured Looks/picture pages, graph reading, quantity-series plots and argument
editors do not have a qualified memory policy here and are refused. This
consumer does not infer image read access from resource metadata. Ordinary
local input refusals repaint a bounded notice under the same Show.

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
