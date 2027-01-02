# Selected local MCP encounters

MCP is a local interface Mask. The Body retains authority, planning, Play,
and lifecycle decisions. The read and action commands have separate grants
and Shows. Each encounter accepts one initialization, one initialized
notification, one listing and one selected operation.

## Version negotiation

Both carriers support only `2025-06-18`. They echo that version when
requested. For a different valid calendar date in `YYYY-MM-DD` form,
such as `2025-11-25`, they return `2025-06-18`. The client must support
the returned version to continue. Invalid dates are refused. Initialization
requires a capabilities object and nonempty client name and version
bounded to 128 and 64 UTF-8 bytes respectively. Negotiation confers no
action authority. The action carrier requires the owner's selection before
it processes initialization.

## Selected read-only resource

`cargo xtask prove mcp-stdio` is the explicit actual-process checkpoint. It
builds the exact current hosted Conduit executable (using Cargo's reported
artifact rather than a user's installed binary), then starts that executable
as a stdio child against a disposable installed Todo owner and the ordinary
authenticated local service. No user installation, credential, network
listener, tunnel, or external service is selected. The proof is intentionally
explicit rather than a new automated CI lane: ordinary Candidate's product
unit tests do not execute the separately built actual-process test.

The supported product entrance is
`conduit body mcp --state-dir <installed-owner-state>` on a local Unix Host.
It offers one selected read-only resource, the verified Todo remaining count,
using MCP protocol version 2025-06-18. One initialization, one initialized
notification, one resource listing and one resource read form the entire
bounded encounter. Every stdin line and inherited pipe output has a finite size and deadline. Stdout
contains only correlated JSON-RPC responses, never private owner authentication
or Show receipts. Successful read output follows the acknowledged exact
ordinary Mask Show. EOF, failure, or completed encounter closes the private
connection. The read-only provider retires immediately after the private Show
receipt, even if the peer queues extra input or stops reading stdout. This carrier advertises resources only.
It cannot issue an action grant.

The actual-process checkpoint includes success, unexposed resource, replayed
request ID, unadvertised tool call, malformed JSON, truncated EOF, held partial
line timeout, and empty EOF. The second actual-process proof uses the real
service loop for saturated stdout at initialization and after a selected read,
and raw pipelining of an extra fifth request. It preserves the same committed Body Face and
checks provider retirement. The separate owner and std-host carrier tests
compare the exact Face and independently issued terminal/MCP Shows. This does
not establish browser/spoken equivalence or full general MCP conformance.

## Private selected action checkpoint (explicit local owner selection)

The installed owner has a distinct MCP action carrier, not an extension of
the read-only resource Show. Its private owner-selected affine grant owns
one actual Unix stream, exact committed Todo Face, Host/Boot/generation,
workload revision, one checked `todo.add` Text argument contract, and a
10-second selection lifetime. The default product command remains read-only;
a separate local waiting client cannot mint its own grant. From the actual
installed owner, open its selected terminal Mask:

```sh
conduit body terminal --owner-show --state-dir <installed-owner-state>
```

A separate local MCP client uses the actual stdio command:

```sh
conduit body mcp-action --state-dir <installed-owner-state>
```

The latter prints a waiting session ID to stderr, not MCP stdout, and waits
up to 60 seconds. It does not advertise any tool or provider yet. On the
current selected terminal Show, explicitly enter the indicated command
`mcp grant <waiting-session-id> todo.add`. The owner validates the exact
pending Body, Face/revision, Host/Boot/generation, terminal Plan and selected
available Show, consumes the pending actual stream, retires the terminal,
and then selects the checked single-action grant. A registration token or
an MCP connection alone cannot grant authority. One pending slot is finite;
disconnect, timeout, early input, or replaced terminal basis retires it.
The terminal reports only an approved encounter, not action success.
No other Body action, public listener or persistent client grant is exposed.

After selection, `tools/list` offers only `todo.add`. Its input is an object
with one required string field, `text`. The selected Face contract admits
1–72 UTF-8 bytes. JSON Schema `maxLength` counts characters. The listing
states the byte limit and Conduit checks the encoded bytes independently.
For example, 37 copies of `é` require 74 bytes and are refused.

The two-second transport deadlines still apply while a client chooses
whether to call the tool. A slow client can lose its selection after
discovery. The stdio bridge allows up to 30 seconds for the submitted
action result. The success content reports the action, state revision,
terminal Sign and verified readback. Unexposed actions, duplicate IDs and
invalid arguments produce JSON-RPC errors. A malformed call can have a null
response ID. Before grant, refusal can end the owner connection without
any public MCP response. A lost outcome requires independent owner
inspection. Never retry automatically.

This checkpoint does not establish automatic discovery by a particular
agent, durable MCP sessions, remote access, OAuth or Tunnel support.

The actual private JSON-RPC tool listing and call flow goes through the
distinct selected renderer/interaction Backs, acknowledged available Show,
typed interaction Fore, owner validation and retirement before the ordinary
installed Todo action Play. The client receives success only after committed
terminal Sign and verified readback. A lost response is an unknown outcome,
not a new grant or retry. No storage is directly mutated by the Mask.

Run the ordinary registered hosted product tests:

```sh
cargo test --locked -p conduit --bin conduit mcp_ -- --test-threads=1
```

They exercise the actual private installed Todo owner and stream; compare
independently restored terminal semantics for the same action and distinct
Shows; reject unexposed/replayed calls, missing/wrong/empty/oversized or
ambiguous arguments, expired or mismatching grant basis, and real changed
Host offer generation; prove a pipelined repeat and lost result cannot
cause an additional effect. A gated real service test queues a valid call and
an extra frame, then closes every client descriptor before the selected input
can be consumed; the prior committed receipt and Face remain unchanged.
Linux/Android detect an actual peer write-half hangup despite queued bytes;
other Unix Hosts conservatively refuse ambiguous trailing input. A real
post-commit runtime marker failure, injected after verified readback, retains
the committed Todo result but returns outcome-unknown, never a definite refusal or automatic retry.
The actual-child tests additionally require `cargo xtask prove mcp-stdio`
as described above. The explicit owner-selection test launches both real
local product commands against the ordinary service loop: queued MCP stdin
cannot produce stdout/tools before grant, terminal commands remain responsive
while pending, a selected valid tool call commits exactly once, and losing
stdout after the selected call returns outcome-unknown without a retry.
Browser/spoken MCP equivalence, remote discovery/session semantics, native
Tunnel and OAuth are not proven by this checkpoint.

A lost owner approval response is separately outcome-unknown: the selected
client may have received a grant, but no action result is established. The
terminal exits rather than retrying. The registered control-wire fault test
receives the actual owner request but loses its reply, observes an unchanged
committed Body before the selected client calls, then verifies exactly one
ordinary committed action and refuses reapproval through the retired Show.

Immediately before consuming owner approval the actual selected terminal
provider must still be quiet and open. A delayed approval with terminal EOF,
including queued junk before EOF, retires the lost terminal without granting
the waiting client or starting a workload. The registered real control-frame
test exercises both cases.

Selected-provider publication and retirement are mandatory service
boundaries. If a terminal or MCP provider changes its offered generation
but cannot publish the current marker/speech generation, the owner service
fences further control, with no workload started. An internal error after
submission is still outcome-unknown and also fences the service rather than
asserting that the published generation is current. A lost wire response
after verified successful submission is different: one committed effect,
unknown to the client, and no automatic retry. The real disposable marker
fault tests exercise both terminal and MCP retirement and reject subsequent
owner control on the fenced runtime. Diagnostics remain owner-local.
