//! Authenticated bounded execution on the original committed fragment custody.
use super::*;

impl MemberRun {
    pub(super) fn release_completed_fragments(
        &mut self,
        host: &mut StdHost,
        root: &Path,
        receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    ) -> Result<(), String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_current(&self.session, authenticated, host.advertisement(), root)?;
        if self
            .fragments
            .as_ref()
            .is_none_or(|ticket| ticket.receipt() != receipt)
        {
            return Err("completed release differs from the retained fragment preparation".into());
        }
        let active = self
            .active_fragments
            .as_mut()
            .ok_or("committed fragments are absent")?;
        host.release_completed_member_fragments(active)
    }

    pub(super) fn drive_fragments(
        &mut self,
        host: &mut StdHost,
        root: &Path,
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    ) -> Result<Reply, String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_current(&self.session, authenticated, host.advertisement(), root)?;
        if self
            .fragments
            .as_ref()
            .is_none_or(|ticket| ticket.receipt() != receipt.as_ref())
        {
            return Err(
                "member execution turn differs from the retained fragment preparation".into(),
            );
        }
        let active = self
            .active_fragments
            .as_mut()
            .ok_or("committed fragments are absent")?;
        #[cfg(unix)]
        {
            let progress = drive_member_turn(
                active,
                host,
                &receipt,
                &self.control,
                authenticated.federation.expires_at_millis,
            )?;
            Ok(Reply::FragmentRunProgress {
                receipt,
                progress,
                playback: playback_completions(active)?,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = active;
            Err("committed native fragment execution is unsupported on this Host".into())
        }
    }
}

pub(crate) fn playback_completions(
    active: &conduit_std_host::CommittedMemberFragments,
) -> Result<Vec<FragmentPlaybackCompletion>, String> {
    let mut completions = Vec::new();
    for fragment in active.iter() {
        for (node, report) in fragment.runtime().playback_reports() {
            if report.lifecycle != conduit_std_host::hosted_audio::PlaybackLifecycle::Drained
                || report.metrics.frames_committed == 0
                || report.metrics.underruns != 0
                || report.metrics.discontinuities != 0
            {
                continue;
            }
            if completions.len() == MAX_FRAGMENT_PLAYBACK_COMPLETIONS {
                return Err("selected playback completions exceed the bounded member reply".into());
            }
            let placement = fragment
                .runtime()
                .kernel_identity()
                .placement_for_node(node)
                .ok_or("drained playback has no retained placement")?;
            completions.push(FragmentPlaybackCompletion {
                play: fragment.identity().clone(),
                placement: placement.clone(),
                frames: report.metrics.frames_committed,
                pcm_sha256: report.committed_pcm_sha256,
            });
        }
    }
    Ok(completions)
}

#[cfg(unix)]
fn drive_member_turn(
    active: &mut conduit_std_host::CommittedMemberFragments,
    host: &mut StdHost,
    receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    control: &conduit_std_host::RunControl,
    expiry: u64,
) -> Result<FragmentRunProgress, String> {
    require_started_fragments(active, receipt)?;
    use std::time::{Duration, Instant};
    const MAXIMUM_WINDOW: Duration = Duration::from_millis(96);
    const IDLE_INTERVAL: Duration = Duration::from_millis(2);
    let deadline =
        Instant::now() + MAXIMUM_WINDOW.min(Duration::from_millis(remaining(expiry)?.into()));
    drive_sweeps(
        || Instant::now() < deadline,
        || drive_member_sweep(active, host, receipt, control, expiry),
        || {
            std::thread::sleep(
                IDLE_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
            )
        },
    )
}

#[cfg(unix)]
pub(crate) fn drive_owner_fragment_turn(
    active: &mut conduit_std_host::CommittedMemberFragments,
    host: &mut StdHost,
    receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    control: &conduit_std_host::RunControl,
    expiry: u64,
) -> Result<FragmentRunProgress, String> {
    require_started_fragments(active, receipt)?;
    drive_member_sweep(active, host, receipt, control, expiry)
}

#[cfg(unix)]
fn require_started_fragments(
    active: &conduit_std_host::CommittedMemberFragments,
    receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
) -> Result<(), String> {
    if active.len() != receipt.fragments.len()
        || active
            .iter()
            .zip(&receipt.fragments)
            .any(|(part, retained)| {
                part.identity() != &retained.play
                    || part
                        .sessions()
                        .iter()
                        .any(|session| !session.machine().startup_completed())
            })
    {
        return Err("member execution requires the original started Cords and fragments".into());
    }
    Ok(())
}

#[cfg(unix)]
fn drive_sweeps(
    within_budget: impl Fn() -> bool,
    mut sweep: impl FnMut() -> Result<FragmentRunProgress, String>,
    mut wait_for_work: impl FnMut(),
) -> Result<FragmentRunProgress, String> {
    const MAXIMUM_SWEEPS: usize = 64;
    let mut progress = sweep()?;
    let mut made_progress = progress.progressed;
    for _ in 1..MAXIMUM_SWEEPS {
        // Extra sweeps service protected Cords. Preserve one owner-driven
        // turn when no live Cord can settle the evidence from another sweep.
        if progress.cords_terminal || !within_budget() {
            break;
        }
        if !progress.progressed {
            wait_for_work();
            if !within_budget() {
                break;
            }
        }
        progress = sweep()?;
        made_progress |= progress.progressed;
    }
    progress.progressed = made_progress;
    Ok(progress)
}

#[cfg(unix)]
fn drive_member_sweep(
    active: &mut conduit_std_host::CommittedMemberFragments,
    host: &mut StdHost,
    receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    control: &conduit_std_host::RunControl,
    expiry: u64,
) -> Result<FragmentRunProgress, String> {
    use conduit_kernel::scheduler::SchedulerStatus;
    use conduit_std_host::{
        remote_cord_sessions::{MemberCordEvent, MemberTcpDataTurn},
        MemberKernelTurn, ThreadTimer,
    };

    let mut progress = FragmentRunProgress {
        progressed: false,
        kernels_drained: true,
        cords_terminal: false,
        pressured: false,
    };
    let mut timer = ThreadTimer;
    for (index, fragment) in receipt.fragments.iter().enumerate() {
        remaining(expiry)?;
        let kernel = active.advance_member_kernel(host, &fragment.play, &mut timer, control)?;
        match kernel {
            MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled) => {
                return Err("committed member kernel was cancelled".into())
            }
            MemberKernelTurn::Scheduler(SchedulerStatus::Drained) => {}
            MemberKernelTurn::Scheduler(SchedulerStatus::Idle) => progress.kernels_drained = false,
            MemberKernelTurn::HostWork
            | MemberKernelTurn::Scheduler(SchedulerStatus::Progress { .. }) => {
                progress.kernels_drained = false;
                progress.progressed = true;
            }
        }
        for endpoint_index in 0..active[index].sessions().len() {
            let endpoint = active[index]
                .sessions()
                .iter()
                .nth(endpoint_index)
                .ok_or("committed member Cord inventory changed")?
                .endpoint;
            match active.advance_retained_tcp_data(&fragment.play, endpoint, remaining(expiry)?)? {
                MemberTcpDataTurn::Idle => {}
                MemberTcpDataTurn::Pressured { .. } => progress.pressured = true,
                MemberTcpDataTurn::Received(MemberCordEvent::Pressure { .. }) => {
                    progress.pressured = true;
                    progress.progressed = true;
                }
                MemberTcpDataTurn::Received(MemberCordEvent::Cancelled { code }) => {
                    return Err(format!("committed member Cord was cancelled ({code})"));
                }
                MemberTcpDataTurn::Received(MemberCordEvent::Failed { code }) => {
                    return Err(format!("committed member Cord failed ({code})"));
                }
                _ => progress.progressed = true,
            }
        }
    }
    progress.cords_terminal = active.iter().all(|part| {
        part.sessions()
            .iter()
            .all(|session| session.machine().completed_terminal())
    });
    Ok(progress)
}

#[cfg(unix)]
fn remaining(expiry: u64) -> Result<u32, String> {
    let millis = expiry.saturating_sub(crate::durable_host::current_time_millis()?);
    if millis == 0 {
        return Err("committed member execution authorization expired".into());
    }
    u32::try_from(millis).map_err(|_| "committed member execution deadline invalid".into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn progress(progressed: bool, ended: bool) -> FragmentRunProgress {
        FragmentRunProgress {
            progressed,
            kernels_drained: ended,
            cords_terminal: ended,
            pressured: false,
        }
    }

    #[test]
    fn drive_continues_after_idle_and_stops_at_terminal() {
        let mut sweeps = 0;
        let mut waits = 0;
        let observed = drive_sweeps(
            || true,
            || {
                sweeps += 1;
                Ok(progress(sweeps == 2, sweeps == 3))
            },
            || waits += 1,
        )
        .unwrap();
        assert_eq!((sweeps, waits), (3, 1));
        assert!(observed.progressed && observed.kernels_drained && observed.cords_terminal);
    }

    #[test]
    fn drive_yields_to_owner_when_cords_are_terminal_and_kernel_is_live() {
        let mut sweeps = 0;
        let observed = drive_sweeps(
            || true,
            || {
                sweeps += 1;
                Ok(FragmentRunProgress {
                    cords_terminal: true,
                    ..progress(true, false)
                })
            },
            || panic!("terminal Cords need no idle wait"),
        )
        .unwrap();
        assert_eq!(sweeps, 1);
        assert!(observed.cords_terminal && !observed.kernels_drained);
    }

    #[test]
    fn drive_rechecks_time_budget_after_idle_wait() {
        let within = Cell::new(true);
        let mut sweeps = 0;
        drive_sweeps(
            || within.get(),
            || {
                sweeps += 1;
                Ok(progress(false, false))
            },
            || within.set(false),
        )
        .unwrap();
        assert_eq!(sweeps, 1);
    }

    #[test]
    fn drive_stops_at_sweep_budget_when_always_ready() {
        let mut sweeps = 0;
        drive_sweeps(
            || true,
            || {
                sweeps += 1;
                Ok(progress(true, false))
            },
            || panic!("ready fragments need no idle wait"),
        )
        .unwrap();
        assert_eq!(sweeps, 64);
    }
}
