//! Local request classification and authentication access.
use super::Request;

impl Request {
    pub(in crate::durable_host_control) fn is_member_carrier(&self) -> bool {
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

    pub(in crate::durable_host_control) fn token_mut(&mut self) -> &mut Vec<u8> {
        match self {
            #[cfg(target_os = "linux")]
            Request::MemberRecordingBegin { token, .. }
            | Request::MemberRecordingPublish { token, .. }
            | Request::MemberRecordingRecover { token, .. } => token,

            #[cfg(target_os = "linux")]
            Request::RevokeMember { token, .. }
            | Request::StopMember { token, .. }
            | Request::BodyMemberReview { token, .. }
            | Request::Notebook { token, .. } => token,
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
