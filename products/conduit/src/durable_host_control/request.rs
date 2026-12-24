//! Exact local control request wire, without dispatch or authority.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Request {
    Status {
        protocol: u16,
        token: Vec<u8>,
    },
    BodyInspect {
        protocol: u16,
        token: Vec<u8>,
    },
    BodyInvite {
        protocol: u16,
        token: Vec<u8>,
        ttl_seconds: u64,
        candidates: Option<Vec<RendezvousCandidate>>,
    },
    BodyPrepareInvitationRoute {
        protocol: u16,
        token: Vec<u8>,
        ttl_seconds: u64,
        bind: std::net::SocketAddr,
        public_url: String,
        certificate: std::path::PathBuf,
        private_key: std::path::PathBuf,
        authorize_route: bool,
    },
    BodyAdmit {
        protocol: u16,
        token: Vec<u8>,
        request: Box<PortableSpawnAdmissionRequest>,
    },
    BodyBrowserStart {
        protocol: u16,
        token: Vec<u8>,
        expected_host_id: String,
        new_host_verifying_key: Option<[u8; 32]>,
        maximum_millis: u64,
    },
    BodyBrowserBegin {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        binding: LinkBindingId,
        frame: Box<BrowserAdmissionIngress>,
        encoded_bytes: u32,
    },
    BodyBrowserComplete {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        frame: Box<BrowserAdmissionIngress>,
    },
    BodyBrowserOffer {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        credential: MembershipCredential,
        disclosure: OfferDisclosureRequest,
    },
    BodyBrowserMaskRoute {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        credential: MembershipCredential,
        binding: LinkBindingId,
        #[serde(default)]
        evidence: Option<Box<crate::durable_host::owner::BrowserCarrierLineEvidence>>,
    },
    BodyBrowserShow {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        binding: LinkBindingId,
        request: OwnerFaceSnapshotRequest,
        show: Box<MaskShow>,
    },
    BodyBrowserComponentMask {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        binding: LinkBindingId,
        request: OwnerFaceSnapshotRequest,
        show: Box<MaskShow>,
        look: conduit_std_host::browser_admission::BrowserComponentLook,
        recipe: conduit_std_host::browser_admission::BrowserComponentRecipe,
    },
    BodyBrowserWardrobe {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        binding: LinkBindingId,
        request: OwnerFaceSnapshotRequest,
        owner_plan_id: Option<conduit_core::PlanId>,
        basis_revision: u64,
        action: Option<MaskWardrobeAction>,
    },
    BodyBrowserAbort {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
    },
    BodyBrowserCancel {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
    },
    BodyBrowserLeave {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        credential: MembershipCredential,
    },
    BodyReturn {
        protocol: u16,
        token: Vec<u8>,
        encounter: Box<crate::durable_host::MemberEncounter>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        recover_recording: bool,
    },
    #[cfg(all(test, feature = "member-return-prototype"))]
    BodyMemberImageReturn {
        protocol: u16,
        token: Vec<u8>,
        command: Box<body::image_member_return::Command>,
    },
    BodyMemberReturnBegin {
        protocol: u16,
        token: Vec<u8>,
        credential: MembershipCredential,
        advertisement: Box<HostAdvertisement>,
    },
    BodyMemberReturnComplete {
        protocol: u16,
        token: Vec<u8>,
        proof: Box<crate::durable_host::owner::MemberReturnProofDocument>,
    },
    BodyMemberCarrierBegin {
        protocol: u16,
        token: Vec<u8>,
        credential: MembershipCredential,
        advertisement: Box<HostAdvertisement>,
        line: conduit_core::LineId,
        security: conduit_core::LineSecurity,
        expires_at_millis: u64,
        maximum_frames: u32,
    },
    BodyMemberCarrierComplete {
        protocol: u16,
        token: Vec<u8>,
        challenge: Box<conduit_body::FederationChallenge>,
        signature: Vec<u8>,
    },
    #[cfg(target_os = "linux")]
    MemberRecordingBegin {
        protocol: u16,
        token: Vec<u8>,
        session: conduit_core::LinkBindingId,
        producer_nonce: [u8; 32],
    },
    #[cfg(target_os = "linux")]
    MemberRecordingPublish {
        protocol: u16,
        token: Vec<u8>,
        session: conduit_core::LinkBindingId,
        payload: String,
        signature: Vec<u8>,
        maximum_millis: u64,
    },
    #[cfg(target_os = "linux")]
    MemberRecordingRecover {
        protocol: u16,
        token: Vec<u8>,
        session: conduit_core::LinkBindingId,
        payload: String,
        signature: Vec<u8>,
    },
    BodyMemberCarrierRetire {
        protocol: u16,
        token: Vec<u8>,
        session: conduit_core::LinkBindingId,
    },
    BodyMemberLeave {
        protocol: u16,
        token: Vec<u8>,
        credential: MembershipCredential,
    },
    Face {
        protocol: u16,
        token: Vec<u8>,
        request: OwnerFaceSnapshotRequest,
    },
    BodyLocalFace {
        protocol: u16,
        token: Vec<u8>,
    },
    BodyClaimAlarm {
        protocol: u16,
        token: Vec<u8>,
        body: conduit_body::BodyId,
        boot: conduit_core::BootId,
    },
    BodySettleAlarm {
        protocol: u16,
        token: Vec<u8>,
        body: conduit_body::BodyId,
        boot: conduit_core::BootId,
        play: conduit_core::ActivePlayId,
        outcome: crate::durable_host::owner::AlarmOutcome,
    },
    BodyLocalWardrobe {
        protocol: u16,
        token: Vec<u8>,
        body_id: conduit_body::BodyId,
        face_id: String,
        face_revision: u64,
        advertisement: conduit_core::HostAdvertisement,
        owner_plan_id: Option<conduit_core::PlanId>,
        basis_revision: u64,
        action: Option<MaskWardrobeAction>,
    },
    BodyNativeMaskRoute {
        protocol: u16,
        token: Vec<u8>,
        member: Box<crate::durable_host::owner::MemberPresentationBasis>,
        face_line: Box<LineOffer>,
        return_line: Box<LineOffer>,
        #[serde(default)]
        terminal_interaction_line: Option<Box<LineOffer>>,
        #[serde(default)]
        spoken_selection: Option<
            Box<conduit_std_host::direct_spoken_template_mask::RemoteSpokenTemplateSelection>,
        >,
        expires_at_millis: u64,
    },
    BodyNativeComponentMask {
        protocol: u16,
        token: Vec<u8>,
        member: Box<crate::durable_host::owner::MemberPresentationBasis>,
        request: OwnerFaceSnapshotRequest,
        show: Box<MaskShow>,
        look: conduit_face::ComponentMaskLook,
        recipe: conduit_std_host::browser_admission::BrowserComponentRecipe,
    },
    BodyNativeMaskShow {
        protocol: u16,
        token: Vec<u8>,
        request: OwnerFaceSnapshotRequest,
        show: Box<MaskShow>,
    },
    BirthWidgetFace {
        protocol: u16,
        token: Vec<u8>,
    },
    BirthInteraction {
        protocol: u16,
        token: Vec<u8>,
        show: Box<MaskShow>,
        interaction: FaceInteraction,
    },
    BodyInteraction {
        protocol: u16,
        token: Vec<u8>,
        show: Box<MaskShow>,
        interaction: FaceInteraction,
        #[serde(default)]
        not_after_millis: Option<u64>,
    },
    #[cfg(unix)]
    BodyAttachedTerminalInteraction {
        protocol: u16,
        token: Vec<u8>,
        route_plan_id: conduit_core::PlanId,
        show: Box<MaskShow>,
        interaction: FaceInteraction,
    },
    #[cfg(unix)]
    BodyAttachedTerminalWardrobe {
        protocol: u16,
        token: Vec<u8>,
        route_plan_id: conduit_core::PlanId,
        show: Box<MaskShow>,
        basis_revision: u64,
        command: terminal_attach::TerminalWardrobeCommand,
    },
    #[cfg(unix)]
    BodyAttachedTerminalMcpGrant {
        protocol: u16,
        token: Vec<u8>,
        route_plan_id: conduit_core::PlanId,
        show: Box<MaskShow>,
        session_id: String,
        action_id: String,
    },
    #[cfg(unix)]
    BodyAttachedTerminalRefreshShow {
        protocol: u16,
        token: Vec<u8>,
        route_plan_id: conduit_core::PlanId,
        show: Box<MaskShow>,
    },
    BodyBrowserInteraction {
        protocol: u16,
        token: Vec<u8>,
        window_id: String,
        binding: LinkBindingId,
        request: OwnerFaceSnapshotRequest,
        show: Box<MaskShow>,
        interaction: FaceInteraction,
        #[serde(default)]
        not_after_millis: Option<u64>,
    },
    BodyNativeGuestInteraction {
        protocol: u16,
        token: Vec<u8>,
        request: OwnerFaceSnapshotRequest,
        show: Box<MaskShow>,
        interaction: FaceInteraction,
        not_after_millis: u64,
    },
    #[cfg(target_os = "linux")]
    Notebook {
        protocol: u16,
        token: Vec<u8>,
        command: crate::cli::NotebookCommand,
    },
    BodyStart {
        protocol: u16,
        token: Vec<u8>,
        maximum_millis: u64,
        #[serde(default)]
        todo_new_list: Option<String>,
        #[serde(default)]
        startup_member: Option<Box<crate::durable_host::owner::StartupSelection>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authorize_startup_chime: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authorize_microphone_capture: Option<bool>,
    },
    BodyStartRenewing {
        protocol: u16,
        token: Vec<u8>,
        maximum_millis: u64,
        renewals: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        startup_member: Option<Box<crate::durable_host::owner::StartupSelection>>,
    },
    BodyLull {
        protocol: u16,
        token: Vec<u8>,
    },
    BodyMaintenanceLull {
        protocol: u16,
        token: Vec<u8>,
    },
    Join {
        protocol: u16,
        token: Vec<u8>,
        expected_boot_id: String,
        expected_offer_generation: u64,
        claim: SpawnInvitationClaim,
        secret: Vec<u8>,
    },
    InstallBodyContext {
        protocol: u16,
        token: Vec<u8>,
        expected_boot_id: String,
        expected_offer_generation: u64,
        context: BodyConversationContext,
    },
    ObserveLocalModelPool {
        protocol: u16,
        token: Vec<u8>,
        realization: PoolRealizationEnvelope,
    },
    BodyMemberCarrierReceiver {
        protocol: u16,
        token: Vec<u8>,
    },
    StartupMember {
        protocol: u16,
        token: Vec<u8>,
        command: Box<startup_member::Command>,
    },
    PrepareRemote {
        protocol: u16,
        token: Vec<u8>,
        expected_boot_id: String,
        expected_offer_generation: u64,
        plan: Box<Plan>,
    },
    PreparePoolMember {
        protocol: u16,
        token: Vec<u8>,
        expected_boot_id: String,
        expected_offer_generation: u64,
        plan: Box<Plan>,
        selection: PoolSelectionEvidence,
        consumer_placement_id: PlacementId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        demand: Option<Box<conduit_std_host::LocalModelPoolDemand>>,
    },
    PollPoolStream {
        protocol: u16,
        token: Vec<u8>,
        active_play_id: String,
    },
    ExchangeRemote {
        protocol: u16,
        token: Vec<u8>,
        frame: Vec<u8>,
    },
    ReleaseRemote {
        protocol: u16,
        token: Vec<u8>,
        identity: ActivePlayIdentity,
    },
    InspectWorkerText {
        protocol: u16,
        token: Vec<u8>,
        identity: ActivePlayIdentity,
        expected_offer_generation: u64,
    },
    CompleteWorkerText {
        protocol: u16,
        token: Vec<u8>,
        result: Box<conduit_std_host::worker_text_result::WorkerTextResult>,
    },
}

impl Request {
    pub(super) fn is_member_carrier(&self) -> bool {
        #[cfg(target_os = "linux")]
        if matches!(
            self,
            Request::MemberRecordingBegin { .. }
                | Request::MemberRecordingPublish { .. }
                | Request::MemberRecordingRecover { .. }
        ) {
            return true;
        }
        matches!(
            self,
            Request::BodyMemberCarrierReceiver { .. }
                | Request::BodyMemberCarrierBegin { .. }
                | Request::BodyMemberCarrierComplete { .. }
                | Request::BodyMemberCarrierRetire { .. }
        )
    }

    pub(super) fn token_mut(&mut self) -> &mut Vec<u8> {
        match self {
            #[cfg(target_os = "linux")]
            Request::MemberRecordingBegin { token, .. }
            | Request::MemberRecordingPublish { token, .. }
            | Request::MemberRecordingRecover { token, .. } => token,

            #[cfg(target_os = "linux")]
            Request::Notebook { token, .. } => token,
            Request::Status { token, .. }
            | Request::BodyInspect { token, .. }
            | Request::BodyInvite { token, .. }
            | Request::BodyPrepareInvitationRoute { token, .. }
            | Request::BodyAdmit { token, .. }
            | Request::BodyBrowserStart { token, .. }
            | Request::BodyBrowserBegin { token, .. }
            | Request::BodyBrowserComplete { token, .. }
            | Request::BodyBrowserOffer { token, .. }
            | Request::BodyBrowserMaskRoute { token, .. }
            | Request::BodyBrowserShow { token, .. }
            | Request::BodyBrowserComponentMask { token, .. }
            | Request::BodyBrowserWardrobe { token, .. }
            | Request::BodyBrowserAbort { token, .. }
            | Request::BodyBrowserCancel { token, .. }
            | Request::BodyBrowserLeave { token, .. }
            | Request::BodyMemberCarrierBegin { token, .. }
            | Request::BodyMemberCarrierComplete { token, .. }
            | Request::BodyMemberCarrierRetire { token, .. }
            | Request::BodyMemberLeave { token, .. }
            | Request::BodyReturn { token, .. }
            | Request::BodyMemberReturnBegin { token, .. }
            | Request::BodyMemberReturnComplete { token, .. }
            | Request::Face { token, .. }
            | Request::BodyLocalFace { token, .. }
            | Request::BodyClaimAlarm { token, .. }
            | Request::BodySettleAlarm { token, .. }
            | Request::BodyLocalWardrobe { token, .. }
            | Request::BodyNativeMaskRoute { token, .. }
            | Request::BodyNativeComponentMask { token, .. }
            | Request::BodyNativeMaskShow { token, .. }
            | Request::BirthWidgetFace { token, .. }
            | Request::BirthInteraction { token, .. }
            | Request::BodyInteraction { token, .. }
            | Request::BodyBrowserInteraction { token, .. }
            | Request::BodyNativeGuestInteraction { token, .. }
            | Request::BodyStart { token, .. }
            | Request::BodyStartRenewing { token, .. }
            | Request::BodyLull { token, .. }
            | Request::BodyMaintenanceLull { token, .. }
            | Request::Join { token, .. }
            | Request::InstallBodyContext { token, .. }
            | Request::ObserveLocalModelPool { token, .. }
            | Request::BodyMemberCarrierReceiver { token, .. }
            | Request::StartupMember { token, .. }
            | Request::PrepareRemote { token, .. }
            | Request::PreparePoolMember { token, .. }
            | Request::PollPoolStream { token, .. }
            | Request::ExchangeRemote { token, .. }
            | Request::ReleaseRemote { token, .. }
            | Request::InspectWorkerText { token, .. }
            | Request::CompleteWorkerText { token, .. } => token,
            #[cfg(all(test, feature = "member-return-prototype"))]
            Request::BodyMemberImageReturn { token, .. } => token,
            #[cfg(unix)]
            Request::BodyAttachedTerminalInteraction { token, .. } => token,
            #[cfg(unix)]
            Request::BodyAttachedTerminalWardrobe { token, .. } => token,
            #[cfg(unix)]
            Request::BodyAttachedTerminalRefreshShow { token, .. }
            | Request::BodyAttachedTerminalMcpGrant { token, .. } => token,
        }
    }
}
