//! Convert an admitted Chat revision and transfer custody through the Face gate.
use super::{
    back::{BackBudget, BackFactory, InstalledBack},
    face_contribution_back::FaceContributionBack,
    prepared_face_route::{PreparedFaceProjector, PreparedFaceRoute},
};
use conduit_body::BodyPlayIdentity;
use conduit_core::PlannedGear;
use conduit_face::{FaceContributionBasis, FaceFragment};
use conduit_std_offers::{
    resident_chat_face_offer, RESIDENT_CHAT_DECODE_BYTES, RESIDENT_CHAT_FACE_IMPLEMENTATION,
    RESIDENT_CHAT_FRAGMENT_BYTES,
};

pub(super) type ResidentChatRoute = PreparedFaceRoute<ResidentChatProjector>;
pub(super) struct ResidentChatProjector(pub(super) BodyPlayIdentity);

impl PreparedFaceProjector for ResidentChatProjector {
    const NAME: &'static str = "Chat";

    fn project(
        &self,
        basis: FaceContributionBasis,
        bytes: &[u8],
        _: &str,
    ) -> Result<FaceFragment, String> {
        let fragment = conduit_chat::decode_resident_chat_fragment(
            bytes,
            &self.0,
            basis.checked_plot_id.clone(),
            RESIDENT_CHAT_DECODE_BYTES,
        )
        .map_err(|why| format!("resident Chat Face projection refused: {why:?}"))?;
        if fragment.basis != basis {
            return Err("resident Chat Face differs from the committed route".into());
        }
        Ok(fragment)
    }

    fn retained_backing_bytes(&self) -> Option<usize> {
        self.0
            .body_id
            .retained_backing_bytes()
            .checked_add(self.0.wake_id.retained_backing_bytes())?
            .checked_add(self.0.plan_id.0.capacity())?
            .checked_add(self.0.active_play_id.0.capacity())
    }

    fn projection_workspace_bytes(&self) -> Option<usize> {
        Some(RESIDENT_CHAT_DECODE_BYTES)
    }

    fn fragment_backing_bound(&self) -> usize {
        RESIDENT_CHAT_FRAGMENT_BYTES
    }

    fn fragment_backing_bytes(&self, fragment: &FaceFragment) -> Option<usize> {
        conduit_face::interactive_inspection_fragment_backing_bytes(fragment)
    }
}

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: RESIDENT_CHAT_FACE_IMPLEMENTATION,
    budget,
    prepare,
};

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let offer = resident_chat_face_offer();
    if placement.kind_id != offer.kind_id
        || placement.kind_contract_revision != offer.kind_contract_revision
        || placement.semantic_contract != offer.semantic_contract
        || placement.capability_id != offer.capability_id
        || placement.implementation_id != offer.implementation.implementation_id
        || placement.execution_profile_id != offer.implementation.execution_profile_id
        || placement.artifact_id != offer.implementation.artifact_id
        || placement.inputs != offer.inputs
        || placement.outputs != offer.outputs
        || placement.host_calls != offer.host_calls
        || placement.limits != offer.limits
        || placement.configuration.len() != 1
        || !placement.authority.is_empty()
    {
        return Err("resident Chat Face placement differs from its installed offer".into());
    }
    conduit_core::face_data_label(&placement.configuration)?;
    Ok(BackBudget {
        value_items: 0,
        value_bytes: 0,
        host_requests: 2,
        sign_items: 256,
        maximum_value_bytes: conduit_chat::MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let budget = budget(placement)?;
    Ok(InstalledBack::FaceContribution(
        FaceContributionBack::prepare_resident(
            placement.placement_id.clone(),
            budget.maximum_value_bytes,
        )?,
    ))
}
