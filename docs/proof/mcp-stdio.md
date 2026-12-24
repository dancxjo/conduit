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
