//! Bounded wire control for authenticated, owner-coordinated member startup.
use super::Signature;
use conduit_body::{BodyBiographyEvidence, BodyPlan, BodyPlayIdentity, MembershipCredential, Wake};
use conduit_std_host::body_execution::{
    DelegatedBodyPreparationReceipt, DelegatedBodyTerminalReceipt, StartupOwnerChallenge,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Session {
    pub(crate) id: [u8; 32],
    pub(crate) member: MembershipCredential,
    pub(crate) owner: conduit_body::FederationPeer,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "operation", deny_unknown_fields)]
pub(crate) enum Command {
    BeginResume {
        session: Box<Session>,
        challenge: Box<StartupOwnerChallenge>,
    },
    Resume {
        session_id: [u8; 32],
        challenge: Box<StartupOwnerChallenge>,
        owner_signature: Signature,
    },
    Prepare {
        session_id: [u8; 32],
        wake: Box<Wake>,
        plan: Box<BodyPlan>,
        global_play: BodyPlayIdentity,
    },
    PrepareFragments {
        session_id: [u8; 32],
        wake: Box<Wake>,
        plan: Box<BodyPlan>,
        global_play: BodyPlayIdentity,
    },
    ArmFragmentCord {
        session_id: [u8; 32],
        cord: Box<FragmentCordRequest>,
    },
    PrepareFragmentCord {
        session_id: [u8; 32],
        cord: Box<FragmentCordRequest>,
    },
    ConfirmFragmentCords {
        session_id: [u8; 32],
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    CommitFragments {
        session_id: [u8; 32],
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
        biography: Box<BodyBiographyEvidence>,
    },
    AdvanceFragmentCords {
        session_id: [u8; 32],
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    DriveFragments {
        session_id: [u8; 32],
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    ReleaseCompletedFragments {
        session_id: [u8; 32],
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    CancelFragments {
        session_id: [u8; 32],
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    AbortFragments {
        session_id: [u8; 32],
        global_play: BodyPlayIdentity,
    },
    Commit {
        session_id: [u8; 32],
        preparation_id: String,
        biography: Box<BodyBiographyEvidence>,
    },
    Poll {
        session_id: [u8; 32],
        preparation_id: String,
    },
    Cancel {
        session_id: [u8; 32],
        preparation_id: String,
    },
    Release {
        session_id: [u8; 32],
        preparation_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FragmentCordRequest {
    pub(crate) connection: conduit_core::ConnectionId,
    pub(crate) source: conduit_std_host::FragmentPreparationReceipt,
    pub(crate) sink: conduit_std_host::FragmentPreparationReceipt,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) enum Progress {
    Prepared,
    Running,
    Terminal,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FragmentRunProgress {
    pub(crate) progressed: bool,
    pub(crate) kernels_drained: bool,
    pub(crate) cords_terminal: bool,
    pub(crate) pressured: bool,
}

/// An exact selected speaker that drained its committed PCM.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FragmentPlaybackCompletion {
    pub(crate) play: conduit_core::ActivePlayIdentity,
    pub(crate) placement: conduit_core::PlacementId,
    pub(crate) frames: u64,
    pub(crate) pcm_sha256: String,
}

pub(crate) const MAX_FRAGMENT_PLAYBACK_COMPLETIONS: usize = 8;

#[derive(Serialize, Deserialize)]
#[serde(tag = "outcome", deny_unknown_fields)]
pub(crate) enum Reply {
    Challenge {
        session_id: [u8; 32],
        challenge: Box<StartupOwnerChallenge>,
        member_signature: Signature,
    },
    Resumed {
        session_id: [u8; 32],
        member_offer_digest: [u8; 32],
    },
    Prepared {
        receipt: Box<DelegatedBodyPreparationReceipt>,
    },
    FragmentsPrepared {
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    FragmentCordArmed {
        cord: Box<FragmentCordRequest>,
    },
    FragmentCordPrepared {
        cord: Box<FragmentCordRequest>,
    },
    FragmentCordsReady {
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    FragmentsCommitted {
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    FragmentCordProgress {
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
        ready: bool,
    },
    FragmentRunProgress {
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
        progress: FragmentRunProgress,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        playback: Vec<FragmentPlaybackCompletion>,
    },
    CompletedFragmentsReleased {
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    FragmentsCancelled {
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    },
    FragmentsAborted {
        session_id: [u8; 32],
        global_play: BodyPlayIdentity,
    },
    Committed {
        receipt: Box<DelegatedBodyPreparationReceipt>,
    },
    Progress {
        receipt: Box<DelegatedBodyPreparationReceipt>,
        progress: Progress,
        terminal: Option<Box<DelegatedBodyTerminalReceipt>>,
    },
    Released {
        session_id: [u8; 32],
        preparation_id: String,
    },
    Refused {
        code: String,
    },
}
