//! Affine fragment and selected socket custody on the coordinating Host.
use super::cohort_completion::ReleaseOutcome;
#[cfg(unix)]
use crate::durable_host_control::startup_member::{
    drive_member_turn, SelectedTcpCords, TcpPreparation,
};
use crate::durable_host_control::startup_member::{FragmentCordRequest, FragmentRunProgress};
use conduit_body::{BodyPlan, Wake};
use conduit_std_host::{
    body_execution::CommittedBodyStartup, CommittedMemberFragments,
    MemberFragmentPreparationReceipt, PreparedMemberFragments, RunControl, StdHost, ThreadTimer,
};
use std::path::Path;

pub(super) struct LocalParticipant {
    prepared: PreparedMemberFragments,
    active: Option<CommittedMemberFragments>,
    #[cfg(unix)]
    sockets: SelectedTcpCords,
    expires_at_millis: u64,
    terminal_playback: Option<Vec<serde_json::Value>>,
    pub(super) release: ReleaseOutcome,
}

impl LocalParticipant {
    pub(super) fn prepare(
        host: &mut StdHost,
        wake: &Wake,
        plan: &BodyPlan,
        maximum_millis: u64,
    ) -> Result<Self, String> {
        let expires_at_millis = crate::durable_host::current_time_millis()?
            .checked_add(maximum_millis)
            .ok_or("owner fragment deadline overflow")?;
        let prepared = host.prepare_owner_fragments(wake, plan, &mut ThreadTimer)?;
        Ok(Self::from_prepared(prepared, expires_at_millis))
    }

    pub(super) fn from_prepared(prepared: PreparedMemberFragments, expires_at_millis: u64) -> Self {
        Self {
            prepared,
            active: None,
            #[cfg(unix)]
            sockets: SelectedTcpCords::default(),
            expires_at_millis,
            terminal_playback: None,
            release: ReleaseOutcome::Pending,
        }
    }

    pub(super) fn receipt(&self) -> &MemberFragmentPreparationReceipt {
        self.prepared.receipt()
    }

    pub(super) fn confirm_cords(&self) -> Result<(), String> {
        self.prepared.require_planned_cord_coverage()
    }

    pub(super) fn prepare_cord(
        &mut self,
        host: &StdHost,
        root: &Path,
        wake: &Wake,
        plan: &BodyPlan,
        request: &FragmentCordRequest,
        arm_only: bool,
    ) -> Result<(), String> {
        #[cfg(unix)]
        {
            let play = self.receipt().global_play.clone();
            let scope = TcpPreparation {
                root,
                wake,
                plan,
                play: &play,
                expires_at_millis: self.expires_at_millis,
            };
            self.sockets
                .prepare(host, &mut self.prepared, scope, request, arm_only)
        }
        #[cfg(not(unix))]
        {
            let _ = (host, root, wake, plan, request, arm_only);
            Err("selected owner Cords require a native Unix Host".into())
        }
    }

    pub(super) fn commit(
        &mut self,
        host: &StdHost,
        plan: &BodyPlan,
        startup: &CommittedBodyStartup,
    ) -> Result<(), String> {
        if self.active.is_some() {
            return Err("owner fragment Commit already acknowledged".into());
        }
        self.active =
            Some(host.commit_member_fragment_preparation(&mut self.prepared, plan, startup)?);
        Ok(())
    }

    pub(super) fn advance_cords(&mut self) -> Result<bool, String> {
        #[cfg(unix)]
        {
            let remaining = self
                .expires_at_millis
                .saturating_sub(crate::durable_host::current_time_millis()?);
            let timeout = u32::try_from(remaining).map_err(|_| "owner Cord deadline invalid")?;
            if timeout == 0 {
                return Err("owner Cord startup deadline expired".into());
            }
            self.active
                .as_mut()
                .ok_or("owner fragments are not committed")?
                .advance_retained_tcp_startup(timeout)
        }
        #[cfg(not(unix))]
        Err("selected owner Cords require a native Unix Host".into())
    }

    pub(super) fn drive(
        &mut self,
        host: &mut StdHost,
        control: &RunControl,
    ) -> Result<FragmentRunProgress, String> {
        #[cfg(unix)]
        {
            let active = self
                .active
                .as_mut()
                .ok_or("owner fragments are not committed")?;
            drive_member_turn(
                active,
                host,
                self.prepared.receipt(),
                control,
                self.expires_at_millis,
            )
        }
        #[cfg(not(unix))]
        {
            let _ = (host, control);
            Err("owner fragment execution requires a native Unix Host".into())
        }
    }

    pub(super) fn release_prepared(&mut self, host: &mut StdHost) -> Result<(), String> {
        if self.active.is_some() {
            return Err("owner fragment Abort requires uncommitted custody".into());
        }
        self.stop(host)
    }

    pub(super) fn stop(&mut self, host: &mut StdHost) -> Result<(), String> {
        if self.release == ReleaseOutcome::Released {
            return Ok(());
        }
        let result = match self.active.as_mut() {
            Some(active) => active
                .iter_mut()
                .try_for_each(|fragment| fragment.runtime_mut().cancel())
                .and_then(|()| host.release_committed_member_fragments(active)),
            None => host.release_member_fragment_preparation(&mut self.prepared),
        };
        self.release = if result.is_ok() {
            #[cfg(unix)]
            {
                self.sockets = SelectedTcpCords::default();
            }
            ReleaseOutcome::Released
        } else {
            ReleaseOutcome::Unknown
        };
        result
    }

    pub(super) fn snapshot_terminal_playback(&mut self) {
        self.terminal_playback.get_or_insert_with(|| {
            self.active
                .iter()
                .flat_map(|active| active.iter())
                .flat_map(|fragment| {
                    fragment
                        .runtime()
                        .playback_reports()
                        .map(move |(node, report)| {
                            let metrics = report.metrics;
                            serde_json::json!({
                                "fragment_play": fragment.identity(),
                                "node": node.0,
                                "backend": report.backend,
                                "resource_pool": report.resource_pool_id,
                                "lifecycle": format!("{:?}", report.lifecycle),
                                "blocks_committed": metrics.blocks_committed,
                                "frames_committed": metrics.frames_committed,
                                "last_reply_completion": report.last_reply_completion,
                                "reply_frame_progress": report.reply_frame_progress,
                                "discontinuities": metrics.discontinuities,
                                "underruns": metrics.underruns,
                                "first_commit_micros": metrics.first_commit_micros,
                                "maximum_inter_commit_micros": metrics.maximum_inter_commit_micros,
                                "minimum_write_micros": metrics.minimum_write_micros,
                                "maximum_write_micros": metrics.maximum_write_micros,
                                "total_write_micros": metrics.total_write_micros,
                                "period_frames": metrics.period_frames,
                                "buffer_frames": metrics.buffer_frames,
                                "timing_class": report.timing_class,
                                "clock_correlation": report.clock_correlation,
                                "committed_pcm_sha256": report.committed_pcm_sha256,
                            })
                        })
                })
                .collect()
        });
    }

    pub(super) fn terminal_playback(&self) -> &[serde_json::Value] {
        self.terminal_playback.as_deref().unwrap_or_default()
    }

    pub(super) fn release_completed(&mut self, host: &mut StdHost) {
        let released = self
            .active
            .as_mut()
            .is_some_and(|active| host.release_completed_member_fragments(active).is_ok());
        self.release = if released {
            ReleaseOutcome::Released
        } else {
            ReleaseOutcome::Unknown
        };
    }
}
