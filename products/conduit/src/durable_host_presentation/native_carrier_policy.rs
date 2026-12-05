//! Explicit cooperative Root transport selection, separate from managed Mask storage.
//! The retained contact supplies endpoint and pin authority. This policy supplies
//! finite work, byte and time allowances before the native connection opens.
use conduit_std_host::secure_websocket::NativeClientIoBudget;
use std::time::{Duration, Instant};

const MAX_OPERATION_MILLIS: u64 = 3_000;
const MAX_IO_CALLS_EACH: u32 = 1_024;
const MAX_CIPHERTEXT_BYTES_EACH: usize = 1024 * 1024;

/// Root-level transport admission, not a Plan, membership or memory grant.
/// The allowance covers one connection's handshake and current finite exchange;
/// no peer progress can renew it. These are explicit policy maxima, not inferred
/// heap bytes. TLS/WebSocket/OS driver residence stays at the independently
/// selected cooperative Root boundary, like SDL's platform driver residence.
/// `native_client_limits().whole_managed_backing_bytes` remains unqualified.
/// Native raw buffers, DTOs, Face/Plan/Scene owners and their preparation are
/// separately charged to the original selected IMAGE counter.
pub(in crate::durable_host) fn operation_budget(
    timeout: Duration,
) -> Result<NativeClientIoBudget, String> {
    if timeout.is_zero() || timeout > Duration::from_millis(MAX_OPERATION_MILLIS) {
        return Err("native carrier operation lifetime is outside selected Root policy".into());
    }
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or("native carrier operation deadline overflow")?;
    Ok(NativeClientIoBudget {
        deadline,
        read_calls: MAX_IO_CALLS_EACH,
        read_bytes: MAX_CIPHERTEXT_BYTES_EACH,
        write_calls: MAX_IO_CALLS_EACH,
        write_bytes: MAX_CIPHERTEXT_BYTES_EACH,
    })
}

/// Managed storage of this native codec, not the opaque Root TLS/OS driver.
/// Expected concrete DTOs avoid serde's tagged Content tree and arbitrary Host
/// advertisement ownership. Received advertisements remain borrowed RawValue;
/// outgoing advertisements are borrowed and bounded before serialization.
/// Existing installed identity management stays at the selected Root boundary.
///
/// Six frame-sized string sets cover current candidate/request/grant/ack plus
/// contact/credential and challenge/proof overlap (no retained history). Four
/// frame lengths cover owned decoded strings and reusable escape scratch;
/// numeric signature Vec growth is separately charged at two frame lengths.
/// Serializers have one preallocated frame and chunks have an8192-byte ceiling.
/// Preparse compression/inflation uses the existing closed Plan wire inventory.
/// This conservative charge is retained so future codec scratch stays funded.
pub(in crate::durable_host) fn managed_context_bytes() -> Result<usize, String> {
    use super::native_route::NativeRoute;
    use conduit_body::{
        FederationChallenge, FederationInspection, MembershipCredential, PartReturnChallenge,
    };
    use conduit_std_host::selected_native_mask::FundedNativeContext;
    const FRAME: usize = 64 * 1024;
    let parts = [
        FundedNativeContext::<NativeRoute>::managed_owner_bytes(),
        NativeRoute::managed_raw_buffer_bytes(),
        6 * FRAME, // Simultaneously live fixed DTO string-owner sets.
        4 * FRAME, // Concrete serde string/escape preparation.
        2 * FRAME, // Numeric signature Vec moving growth.
        FRAME,     // Bounded JSON output, allocated before writing.
        8192,      // One current return chunk.
        3 * FRAME, // Bounded refusal text and formatting overlap.
        2 * std::mem::size_of::<FederationChallenge>(),
        std::mem::size_of::<FederationInspection>(),
        std::mem::size_of::<PartReturnChallenge>(),
        std::mem::size_of::<MembershipCredential>(),
        std::mem::size_of::<crate::durable_host::membership::MemberContact>(),
        std::mem::size_of::<conduit_body::PartReturnProof>(),
        std::mem::size_of::<crate::durable_host::owner::MemberReturnProofDocument>(),
        std::mem::size_of::<conduit_body::FederatedReceivingSession>(),
        std::mem::size_of::<crate::durable_host::routed_join::MemberReturnFrame>(),
        // Expected concrete wire wrappers add kind/schema String descriptors
        // around the above payloads; at most one is decoded at a time.
        std::mem::size_of::<(String, String)>(),
        std::mem::size_of::<crate::durable_host::routed_join::MemberEncounter>(),
        conduit_face::PlannedMaskPlot::json_wire_preparation_bytes(),
    ];
    parts.into_iter().try_fold(0usize, |n, part| {
        n.checked_add(part)
            .ok_or_else(|| "native codec managed storage overflow".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn root_admission_is_finite_and_does_not_reclassify_tls_storage() {
        assert!(operation_budget(Duration::ZERO).is_err());
        assert!(operation_budget(Duration::from_millis(3_001)).is_err());
        let budget = operation_budget(Duration::from_secs(1)).unwrap();
        assert_eq!((budget.read_calls, budget.write_calls), (1_024, 1_024));
        assert_eq!(
            (budget.read_bytes, budget.write_bytes),
            (1024 * 1024, 1024 * 1024)
        );
        assert!(budget.deadline > Instant::now());
        assert_eq!(
            conduit_std_host::secure_websocket::native_client_limits().whole_managed_backing_bytes,
            None
        );
    }
}
