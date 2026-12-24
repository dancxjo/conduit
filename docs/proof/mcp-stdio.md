# Selected local MCP resource encounter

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
ordinary Mask Show; EOF, failure, or completed encounter closes the private
connection. The read-only provider retires immediately after the private Show
receipt, even if the peer queues extra input or stops reading stdout. There is no tool capability,
writable action, persistent MCP session, remote transport, OAuth, or tunnel
claim. A separate writable Mask must prove ordinary checked action authority.

The actual-process checkpoint includes success, unexposed resource, replayed
request ID, unadvertised tool call, malformed JSON, truncated EOF, held partial
line timeout, and empty EOF. The second actual-process proof uses the real
service loop for saturated stdout at initialization and after a selected read,
and raw pipelining of an extra fifth request. It preserves the same committed Body Face and
checks provider retirement. The separate owner and std-host carrier tests
compare the exact Face and independently issued terminal/MCP Shows. This does
not establish browser/spoken equivalence or full general MCP conformance.

## Private selected action checkpoint (not a public entrance)

The installed owner has a distinct MCP action carrier, not an extension of
the read-only resource Show. Its private owner-selected affine grant owns
one actual Unix stream, exact committed Todo Face, Host/Boot/generation,
workload revision, one checked `todo.add` Text argument contract, and a
10-second selection lifetime. There is no default grant issuer, no action
control dispatch or stdio action command, and possession of a generic local
control token does not create one. A future explicit owner selection UX
must bind the authorized client and action before handing this grant to
the service. The current product command remains read-only.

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
The read-only actual-child tests additionally
require `cargo xtask prove mcp-stdio` as described above. Browser/spoken
MCP equivalence, installed action stdio entry, remote discovery/session
semantics, native Tunnel and OAuth are not proven by this checkpoint.
