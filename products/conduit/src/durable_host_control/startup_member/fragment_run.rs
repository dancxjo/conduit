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
        authentication::validate_current(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            &mut self.checked_image,
        )?;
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
        let began = std::time::Instant::now();
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_current(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            &mut self.checked_image,
        )?;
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
            let checked = began.elapsed();
            let progress = drive_member_turn(
                active,
                host,
                &receipt,
                &self.control,
                authenticated.federation.expires_at_millis,
                None,
                None,
            )?;
            let total = began.elapsed();
            if total.as_millis() >= 150 {
                eprintln!(
                    "rehearsal slow member drive checked_ms={} execution_ms={} total_ms={}",
                    checked.as_millis(),
                    (total - checked).as_millis(),
                    total.as_millis(),
                );
            }
            Ok(Reply::FragmentRunProgress { receipt, progress })
        }
        #[cfg(not(unix))]
        {
            let _ = active;
            Err("committed native fragment execution is unsupported on this Host".into())
        }
    }
}

#[cfg(unix)]
type PatchbayInput<'a> = (
    usize,
    &'a conduit_std_host::BodyLiveForeQueue,
    &'a mut dyn conduit_std_host::body_execution::PatchbayInteractionHost,
);

#[cfg(unix)]
pub(crate) fn drive_member_turn(
    active: &mut conduit_std_host::CommittedMemberFragments,
    host: &mut StdHost,
    receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    control: &conduit_std_host::RunControl,
    expiry: u64,
    mut chat: Option<(
        usize,
        conduit_std_host::body_execution::PreparedChatReceipts,
    )>,
    mut patchbay: Option<PatchbayInput<'_>>,
) -> Result<FragmentRunProgress, String> {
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
    use std::time::{Duration, Instant};
    const MAXIMUM_WINDOW: Duration = Duration::from_millis(96);
    const ORDINARY_IDLE: Duration = Duration::from_millis(2);
    const SPEECH_IDLE: Duration = Duration::from_micros(250);
    const ORDINARY_SWEEPS: usize = 64;
    const SPEECH_SWEEPS: usize = 384;
    let deadline =
        Instant::now() + MAXIMUM_WINDOW.min(Duration::from_millis(remaining(expiry)?.into()));
    let speech = active.iter().any(|fragment| {
        let runtime = fragment.runtime();
        runtime.has_member_observed_speaker() || runtime.has_member_streaming_speech()
    });
    let (maximum_sweeps, idle_interval) = if speech {
        (SPEECH_SWEEPS, SPEECH_IDLE)
    } else {
        (ORDINARY_SWEEPS, ORDINARY_IDLE)
    };
    drive_sweeps(
        maximum_sweeps,
        || Instant::now() < deadline,
        || {
            drive_member_sweep(
                active,
                host,
                receipt,
                control,
                expiry,
                chat.as_mut(),
                patchbay.as_mut(),
            )
        },
        || {
            std::thread::sleep(
                idle_interval.min(deadline.saturating_duration_since(Instant::now())),
            )
        },
    )
}

#[cfg(unix)]
fn drive_sweeps(
    maximum_sweeps: usize,
    within_budget: impl Fn() -> bool,
    mut sweep: impl FnMut() -> Result<FragmentRunProgress, String>,
    mut wait_for_work: impl FnMut(),
) -> Result<FragmentRunProgress, String> {
    let mut progress = sweep()?;
    let mut made_progress = progress.progressed;
    for _ in 1..maximum_sweeps {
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
    mut chat: Option<&mut (
        usize,
        conduit_std_host::body_execution::PreparedChatReceipts,
    )>,
    mut patchbay: Option<&mut PatchbayInput<'_>>,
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
        let chat = chat.as_deref_mut().filter(|route| route.0 == index);
        let patchbay = patchbay.as_deref_mut().filter(|route| route.0 == index);
        if !control.stop_requested() {
            if let Some((_, chat)) = chat.as_ref() {
                progress.progressed |= chat.feed_cohort_fragment(active[index].runtime_mut())?;
            }
            if let Some((_, queue, _)) = patchbay.as_ref() {
                progress.progressed |=
                    queue.feed_protected_fragment(active[index].runtime_mut())?;
            }
        }
        let kernel = active.advance_member_kernel_with_owner_receivers(
            host,
            &fragment.play,
            &mut timer,
            control,
            chat.map(|(_, chat)| {
                chat as &mut dyn conduit_std_host::body_execution::ChatInteractionHost
            }),
            patchbay.map(|(_, _, receiver)| {
                &mut **receiver
                    as &mut dyn conduit_std_host::body_execution::PatchbayInteractionHost
            }),
        )?;
        match kernel {
            MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled) => {
                return Err("committed member kernel was cancelled".into());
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
            64,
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
            64,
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
            64,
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
            64,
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
