//! Borrowed fragment startup messages on the existing authenticated owner carrier.
#![allow(dead_code)] // Multi-host owner orchestration is being connected.

use super::*;

#[derive(Serialize)]
#[serde(tag = "operation")]
pub(super) enum FragmentCommand<'a> {
    #[serde(rename = "PrepareFragments")]
    Prepare {
        session_id: [u8; 32],
        wake: &'a Wake,
        plan: &'a BodyPlan,
        global_play: &'a BodyPlayIdentity,
    },
    #[serde(rename = "ArmFragmentCord")]
    ArmCord {
        session_id: [u8; 32],
        cord: &'a crate::durable_host_control::startup_member::FragmentCordRequest,
    },
    #[serde(rename = "PrepareFragmentCord")]
    PrepareCord {
        session_id: [u8; 32],
        cord: &'a crate::durable_host_control::startup_member::FragmentCordRequest,
    },
    #[serde(rename = "ConfirmFragmentCords")]
    ConfirmCords {
        session_id: [u8; 32],
        receipt: &'a MemberFragmentPreparationReceipt,
    },
    #[serde(rename = "CommitFragments")]
    Commit {
        session_id: [u8; 32],
        receipt: &'a MemberFragmentPreparationReceipt,
        biography: &'a BodyBiographyEvidence,
    },
    #[serde(rename = "AdvanceFragmentCords")]
    AdvanceCords {
        session_id: [u8; 32],
        receipt: &'a MemberFragmentPreparationReceipt,
    },
    #[serde(rename = "DriveFragments")]
    Drive {
        session_id: [u8; 32],
        receipt: &'a MemberFragmentPreparationReceipt,
    },
    #[serde(rename = "AbortFragments")]
    Abort {
        session_id: [u8; 32],
        global_play: &'a BodyPlayIdentity,
    },
    #[serde(rename = "ReleaseCompletedFragments")]
    ReleaseCompleted {
        session_id: [u8; 32],
        receipt: &'a MemberFragmentPreparationReceipt,
    },
    #[serde(rename = "CancelFragments")]
    Cancel {
        session_id: [u8; 32],
        receipt: &'a MemberFragmentPreparationReceipt,
    },
}

impl Carrier {
    pub(in super::super) fn prepare_fragments(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
        play: &BodyPlayIdentity,
        actual: &HostAdvertisement,
    ) -> Result<MemberFragmentPreparationReceipt, String> {
        let started = std::time::Instant::now();
        self.send_command(&FragmentCommand::Prepare {
            session_id: self.session_id,
            wake,
            plan,
            global_play: play,
        })?;
        match self.receive()? {
            Reply::FragmentsPrepared { receipt }
                if receipt.global_play == *play
                    && receipt.host_id == actual.host_id
                    && receipt.boot_id == actual.boot_id
                    && receipt.offer_generation == actual.offer_generation
                    && !receipt.fragments.is_empty() =>
            {
                startup_timing("member-prepare", started);
                Ok(*receipt)
            }
            Reply::Refused { code } => Err(format!("member refused fragment preparation: {code}")),
            _ => Err("startup fragment preparation differs from the current member or Play".into()),
        }
    }

    pub(in super::super) fn arm_fragment_cord(
        &mut self,
        cord: &crate::durable_host_control::startup_member::FragmentCordRequest,
    ) -> Result<(), String> {
        self.send_command(&FragmentCommand::ArmCord {
            session_id: self.session_id,
            cord,
        })?;
        match self.receive()? {
            Reply::FragmentCordArmed { cord: actual } if actual.as_ref() == cord => Ok(()),
            Reply::Refused { code } => {
                Err(format!("member refused to arm the protected Cord: {code}"))
            }
            _ => Err("startup member armed a different protected Cord".into()),
        }
    }

    /// Send to both members before waiting for either protected handshake.
    pub(in super::super) fn send_prepare_fragment_cord(
        &mut self,
        cord: &crate::durable_host_control::startup_member::FragmentCordRequest,
    ) -> Result<(), String> {
        self.send_command(&FragmentCommand::PrepareCord {
            session_id: self.session_id,
            cord,
        })
    }

    pub(in super::super) fn receive_prepared_fragment_cord(
        &mut self,
        cord: &crate::durable_host_control::startup_member::FragmentCordRequest,
    ) -> Result<(), String> {
        match self.receive()? {
            Reply::FragmentCordPrepared { cord: actual } if actual.as_ref() == cord => Ok(()),
            Reply::Refused { code } => Err(format!(
                "member refused to prepare the protected Cord: {code}"
            )),
            _ => Err("startup member retained a different protected Cord".into()),
        }
    }

    pub(in super::super) fn confirm_fragment_cords(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<(), String> {
        self.send_command(&FragmentCommand::ConfirmCords {
            session_id: self.session_id,
            receipt,
        })?;
        match self.receive()? {
            Reply::FragmentCordsReady { receipt: actual } if actual.as_ref() == receipt => Ok(()),
            Reply::Refused { code } => Err(format!(
                "member refused to confirm protected Cord readiness: {code}"
            )),
            _ => Err("startup Cord readiness differs from the fragment preparation".into()),
        }
    }

    pub(in super::super) fn encode_fragment_commit(
        workspace: &Arc<Mutex<StartupMemberControlWorkspace>>,
        session_id: [u8; 32],
        receipt: &MemberFragmentPreparationReceipt,
        biography: &BodyBiographyEvidence,
    ) -> Result<usize, String> {
        codec::encode_retained_command(
            workspace,
            &FragmentCommand::Commit {
                session_id,
                receipt,
                biography,
            },
        )
    }

    pub(in super::super) fn commit_fragments_encoded(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
        length: usize,
    ) -> Result<(), String> {
        self.send_encoded(length)?;
        match self.receive()? {
            Reply::FragmentsCommitted { receipt: actual } if actual.as_ref() == receipt => Ok(()),
            Reply::Refused { code } => Err(format!("member refused to commit fragments: {code}")),
            _ => Err("startup committed fragment receipt differs from the preparation".into()),
        }
    }

    pub(in super::super) fn advance_fragment_cords(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<bool, String> {
        self.send_command(&FragmentCommand::AdvanceCords {
            session_id: self.session_id,
            receipt,
        })?;
        match self.receive()? {
            Reply::FragmentCordProgress {
                receipt: actual,
                ready,
            } if actual.as_ref() == receipt => Ok(ready),
            Reply::Refused { code } => Err(format!("member refused to advance Cords: {code}")),
            _ => Err("startup Cord progress differs from the committed fragment receipt".into()),
        }
    }

    pub(in super::super) fn drive_fragments(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<crate::durable_host_control::startup_member::FragmentRunProgress, String> {
        self.send_fragment_drive(receipt)?;
        checked_drive_reply(self.receive()?, receipt)
    }

    pub(in super::super) fn send_fragment_drive(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<(), String> {
        self.send_command(&FragmentCommand::Drive {
            session_id: self.session_id,
            receipt,
        })
    }

    pub(in super::super) fn poll_fragment_drive(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<Option<DriveReply>, String> {
        // The existing carrier keeps partial frames across timeouts.
        self.line
            .set_read_timeout(Some(Duration::from_millis(1)))
            .map_err(|_| "startup Drive poll timeout unavailable")?;
        match self.receive_reply() {
            Ok(Reply::Refused { code }) => Ok(Some(DriveReply::Refused(code))),
            Ok(reply) => checked_drive_reply(reply, receipt).map(DriveReply::Progress).map(Some),
            Err(error) => {
                let cause = match error {
                    ReceiveError::WorkspaceShared => "workspace shared",
                    ReceiveError::WorkspacePoisoned => "workspace poisoned",
                    ReceiveError::Carrier(error) => {
                        return Err(format!("startup Drive outcome unknown: carrier {error:?}"));
                    }
                    ReceiveError::Preflight => "reply preflight",
                    ReceiveError::Decode => "reply decode",
                    ReceiveError::Envelope => "reply envelope",
                    ReceiveError::Waiting => return Ok(None),
                };
                Err(format!("startup Drive outcome unknown: {cause}"))
            }
        }
    }

    pub(in super::super) fn abort_fragments(
        &mut self,
        play: &BodyPlayIdentity,
    ) -> Result<(), String> {
        self.send_command(&FragmentCommand::Abort {
            session_id: self.session_id,
            global_play: play,
        })?;
        match self.receive()? {
            Reply::FragmentsAborted {
                session_id,
                global_play,
            } if session_id == self.session_id && &global_play == play => Ok(()),
            Reply::Refused { code } => Err(format!("member refused to abort fragments: {code}")),
            _ => Err("startup abort acknowledgment differs from the fragment Play".into()),
        }
    }

    pub(in super::super) fn release_completed_fragments(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<(), String> {
        self.send_command(&FragmentCommand::ReleaseCompleted {
            session_id: self.session_id,
            receipt,
        })?;
        match self.receive()? {
            Reply::CompletedFragmentsReleased { receipt: actual } if actual.as_ref() == receipt => {
                Ok(())
            }
            Reply::Refused { code } => Err(format!("member refused to release fragments: {code}")),
            _ => Err(
                "completed fragment release acknowledgment differs from the original receipt"
                    .into(),
            ),
        }
    }

    pub(in super::super) fn cancel_fragments(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
    ) -> Result<(), String> {
        self.send_command(&FragmentCommand::Cancel {
            session_id: self.session_id,
            receipt,
        })?;
        match self.receive()? {
            Reply::FragmentsCancelled { receipt: actual } if actual.as_ref() == receipt => Ok(()),
            Reply::Refused { code } => Err(format!("member refused to cancel fragments: {code}")),
            _ => Err(
                "startup cancellation acknowledgment differs from the fragment preparation".into(),
            ),
        }
    }
}

fn checked_drive_reply(
    reply: Reply,
    receipt: &MemberFragmentPreparationReceipt,
) -> Result<crate::durable_host_control::startup_member::FragmentRunProgress, String> {
    match reply {
        Reply::FragmentRunProgress {
            receipt: actual,
            progress,
        } if actual.as_ref() == receipt => Ok(progress),
        Reply::Refused { code } => Err(format!("member refused to drive fragments: {code}")),
        _ => Err("startup execution progress differs from the committed fragment receipt".into()),
    }
}

#[cfg(all(test, unix))]
#[path = "drive_tests.rs"]
mod drive_tests;
