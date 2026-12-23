# One pending worker across two Plays

Run `cargo xtask check owner-face` on Linux. The
`owner-face.worker-text` step includes
`retired_worker_cannot_publish_or_release_the_last_reusable_play`
for [#7649](https://github.com/dancxjo/conduit/issues/7649).
The test uses one durable service runtime and its actual installed remote
fragment kernel. It calls the service handler in process with a test token.

| Identity or custody | Reuse and retirement rule |
| --- | --- |
| Host, Boot, offer | The fixture fixes Host and Boot and uses offer generation 1. These are equality checks, with no counter advancement here. A different Boot or offer cannot be inferred from a reused request number. |
| Source, checked Plot, Plan, placement | Both admissions use the very same fragment from the checked uppercase Plot. Content identity and identical output are deliberately insufficient to distinguish executions. |
| Worker and Play | One remote fragment slot holds one admitted worker. StdHost binds Plan, Host, Boot and a checked u64 Play sequence. The last two issuable values are MAX−2 and MAX−1. Two subsequent preparations must both refuse exhaustion, even after the slot is empty. |
| Request and effect | The sink Back issues a kernel-local u32 request with checked advancement. Both workers issue the same node, call and request. The service reconstructs the pending result including its Play basis before writing, and consumes pending custody before attempting output. |
| Resource reservation | The worker owns the kernel reservation. The external release request names the exact active Play and requires service authentication. The ledger validates charged instances and pool usage before debiting. Its internal token is never handed to the client. |

Cancellation of A before delivery must produce no output and vacate both
slots. While B is pending, an authenticated release for A must return
`remote-release-play-mismatch`. A repeated cancellation marker for A must
leave B untouched. A's result must return `worker-text-result-mismatch`
without writing. B must still own the original pending result, write once
and release successfully. The remote driver admits at most 64 steps per
drive and the cancellation reader inspects at most one byte beyond the
expected identity. The test uses no sleeps or wall-clock deadlines.

This checks the Play-scoped right to release the worker's reservation.
It does not test a separately issued resource read lease, cloning private
ledger tokens, hostile process confinement, DMA, or durable Boot allocation.
Those distinctions matter to the wider [lifetime review](https://github.com/dancxjo/conduit/issues/6409).

## Companion resource provider control

Run `cargo xtask prove resource-frame --locked`. The publication test
`retired_lease_cannot_read_or_release_reprepared_identical_binding` releases
the first reader and retires A, then publishes B with exactly the same binding,
version and bytes. Both choose the first reader slot and first local issuance.
The copied lease from A must fail both read and release with `StaleLease`.
B must still refuse retirement until its own reader reads and releases.
The provider must then reclaim all payload bytes.

Each preparation takes one checked process-local scope. Both that counter
and the per-provider reader counter issue 1 through u64::MAX − 1 and refuse
at u64::MAX. A private counter test exercises repeated exhaustion without
resetting the live allocator. Scope allocation happens outside Play. This
provider control is separate from the worker's Play-scoped reservation above.
