//! Original owner custody of Prepared receipts and the durable Started cut.
#![allow(dead_code)] // Wired when installed owner planning selects the multi-host path.

use super::{carrier::Carrier, Owner, StartupMemberSelection};
use conduit_body::BodyPlayIdentity;
use conduit_std_host::MemberFragmentPreparationReceipt;
use std::path::Path;

enum CommitOutcome {
    Prepared,
    Acknowledged,
    Unknown,
}

pub(super) struct PreparedFragmentMember<'a> {
    selection: &'a StartupMemberSelection,
    carrier: Box<Carrier>,
    receipt: MemberFragmentPreparationReceipt,
    commit: CommitOutcome,
}

impl<'a> PreparedFragmentMember<'a> {
    pub(super) fn prepare(
        owner: &Owner,
        selection: &'a StartupMemberSelection,
        carrier: &mut Option<Box<Carrier>>,
        play: &BodyPlayIdentity,
    ) -> Result<Self, String> {
        let proposal = owner
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        owner.require_current_native_member(&selection.member)?;
        let receipt = carrier
            .as_mut()
            .ok_or("member startup carrier is absent")?
            .prepare_fragments(
                &proposal.wake,
                &proposal.plan,
                play,
                &selection.member.host_advertisement,
            )?;
        Ok(Self {
            selection,
            carrier: carrier.take().expect("prepared carrier was retained"),
            receipt,
            commit: CommitOutcome::Prepared,
        })
    }
}

impl Owner {
    /// Commit only after every authenticated assignment is accounted for and
    /// Started is durably retained. The caller keeps custody of every carrier
    /// and receipt across an uncertain send or response.
    pub(super) fn commit_prepared_fragment_members(
        &mut self,
        root: &Path,
        members: &mut [PreparedFragmentMember<'_>],
    ) -> Result<(), String> {
        if self.host.is_playing() {
            return Err("member fragment Commit requires original owner Host custody".into());
        }
        for member in members.iter() {
            self.require_current_native_member(&member.selection.member)?;
        }
        let proposal = self
            .session
            .realization()
            .ok_or("member Body proposal is absent")?;
        if proposal.play.is_some() {
            return Err("member fragment Started was already retained".into());
        }
        let preparations: Vec<_> = members
            .iter()
            .map(|member| (&member.selection.member.host_advertisement, &member.receipt))
            .collect();
        let (play, wake) = self.host.acknowledge_member_fragment_preparations(
            &proposal.wake,
            &proposal.plan,
            &preparations,
        )?;

        let mut projected = self.session.clone();
        let authority = self.host.advertisement();
        projected
            .started(
                &authority.host_id,
                &authority.boot_id,
                play.clone(),
                wake.clone(),
            )
            .map_err(super::debug)?;
        // Refuse an oversized Commit while all members still hold preparations.
        encode_all(members, projected.evidence())?;
        super::super::continuing::startup::retain_acknowledgment(self, root, play, wake)?;

        let lengths = encode_all(members, self.session.evidence())?;
        let mut first_error = None;
        for (member, length) in members.iter_mut().zip(lengths) {
            match member
                .carrier
                .commit_fragments_encoded(&member.receipt, length)
            {
                Ok(()) => member.commit = CommitOutcome::Acknowledged,
                Err(error) => {
                    member.commit = CommitOutcome::Unknown;
                    first_error.get_or_insert(error);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

fn encode_all(
    members: &[PreparedFragmentMember<'_>],
    biography: &conduit_body::BodyBiographyEvidence,
) -> Result<Vec<usize>, String> {
    members
        .iter()
        .map(|member| {
            let (workspace, session_id) = member.carrier.commit_workspace();
            Carrier::encode_fragment_commit(&workspace, session_id, &member.receipt, biography)
        })
        .collect()
}
