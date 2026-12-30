//! Directional planning facts for the process-owned loopback transport.

use conduit_core::{
    BaseImplementationId, BaseInstanceId, LineAvailability, LineAvailabilitySign, LineContinuation,
    LineContract, LineDuplex, LineId, LineOffer, LineOrdering, LineReliability, LineScope,
    LineSecurity, LineTrafficShape, LinkAuthorityReference, LinkBinding, LinkBindingId,
    LinkCredentialReference, LinkEndpoint, LinkEndpointId, LinkLimits, SignId,
};
use conduit_signal::SIGNAL_ENCODED_LEN;

pub(crate) const PRODUCT_WEBSOCKET_MAXIMUM_FRAME_BYTES: u32 = 2_048;

pub(crate) fn line_offer(
    source: &conduit_std_host::StdHost,
    sink: &conduit_std_host::StdHost,
) -> LineOffer {
    let line_id = LineId::from(format!(
        "body-line/{}/{}",
        source.advertisement().host_id.as_str(),
        sink.advertisement().host_id.as_str()
    ));
    let binding_id = LinkBindingId::from(format!("{}/binding", line_id.as_str()));
    LineOffer {
        line_id: line_id.clone(),
        binding: LinkBinding {
            binding_id: binding_id.clone(),
            source: LinkEndpoint {
                host_id: source.advertisement().host_id.clone(),
                boot_id: source.advertisement().boot_id.clone(),
                endpoint_id: LinkEndpointId::from("product/std-source/egress"),
            },
            sink: LinkEndpoint {
                host_id: sink.advertisement().host_id.clone(),
                boot_id: sink.advertisement().boot_id.clone(),
                endpoint_id: LinkEndpointId::from("product/std-sink/ingress"),
            },
            base: BaseImplementationId::from("conduit.base/websocket-rfc6455@1"),
            base_instance_id: BaseInstanceId::from("product/std-websocket/loopback-instance"),
            credential: LinkCredentialReference::None,
            authority: LinkAuthorityReference::ProcessOwned,
            limits: LinkLimits {
                maximum_in_flight_items: 1,
                maximum_payload_bytes: SIGNAL_ENCODED_LEN,
                maximum_buffered_bytes: SIGNAL_ENCODED_LEN,
                maximum_frame_bytes: PRODUCT_WEBSOCKET_MAXIMUM_FRAME_BYTES,
            },
        },
        contract: LineContract {
            scope: LineScope::LocalNetwork,
            traffic_shape: LineTrafficShape::Message,
            duplex: LineDuplex::FullDuplex,
            ordering: LineOrdering::Ordered,
            reliability: LineReliability::Reliable,
            continuation: LineContinuation::None,
            security: LineSecurity::PlaintextNetwork,
        },
        availability: LineAvailabilitySign {
            line_id,
            binding_id,
            availability: LineAvailability::Ready,
            sign_id: SignId::from("product/std-websocket/line-ready"),
        },
    }
}
