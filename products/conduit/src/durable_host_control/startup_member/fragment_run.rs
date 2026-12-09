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
        authentication::validate_committed(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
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
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        let expiry = authentication::validate_committed(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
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
            let progress = drive_fragment_window(
                active,
                host,
                &receipt,
                &self.control,
                expiry,
                DriveWindow::Remote,
            )?;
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
pub(crate) fn drive_member_turn(
    active: &mut conduit_std_host::CommittedMemberFragments,
    host: &mut StdHost,
    receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    control: &conduit_std_host::RunControl,
    expiry: u64,
) -> Result<FragmentRunProgress, String> {
    drive_fragment_window(active, host, receipt, control, expiry, DriveWindow::Local)
}

#[cfg(unix)]
#[derive(Clone, Copy)]
enum DriveWindow {
    Local,
    Remote,
}

#[cfg(unix)]
fn drive_fragment_window(
    active: &mut conduit_std_host::CommittedMemberFragments,
    host: &mut StdHost,
    receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    control: &conduit_std_host::RunControl,
    expiry: u64,
    window: DriveWindow,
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
    let (millis, sweeps) = match window {
        DriveWindow::Local => (8, 16),
        DriveWindow::Remote => (96, 64),
    };
    let deadline =
        Instant::now() + Duration::from_millis(millis.min(u64::from(remaining(expiry)?)));
    drive_sweeps(
        sweeps,
        || Instant::now() < deadline,
        || drive_member_sweep(active, host, receipt, control, expiry),
        || {
            // A remote Drive covers a bounded residence window. Polling
            // briefly for new local work avoids one owner RTT per sample.
            if matches!(window, DriveWindow::Remote) {
                std::thread::sleep(
                    Duration::from_millis(2)
                        .min(deadline.saturating_duration_since(Instant::now())),
                );
                true
            } else {
                false
            }
        },
    )
}

#[cfg(unix)]
fn drive_sweeps(
    maximum_sweeps: usize,
    within_budget: impl Fn() -> bool,
    mut sweep: impl FnMut() -> Result<FragmentRunProgress, String>,
    mut wait_for_work: impl FnMut() -> bool,
) -> Result<FragmentRunProgress, String> {
    let mut progress = sweep()?;
    let mut made_progress = progress.progressed;
    for _ in 1..maximum_sweeps {
        if (progress.kernels_drained && progress.cords_terminal)
            || !within_budget()
            || (!progress.progressed && !wait_for_work())
            || !within_budget()
        {
            break;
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

    #[test]
    fn drive_stops_at_quiescence_and_preserves_progress() {
        let mut steps = 0;
        let progress = drive_sweeps(
            16,
            || true,
            || {
                steps += 1;
                Ok(FragmentRunProgress {
                    progressed: steps == 1,
                    kernels_drained: false,
                    cords_terminal: false,
                    pressured: steps == 2,
                })
            },
            || false,
        )
        .unwrap();
        assert_eq!(steps, 2);
        assert!(progress.progressed);
        assert!(!progress.kernels_drained);
        assert!(progress.pressured);
    }

    #[test]
    fn remote_drive_can_make_progress_after_an_idle_sweep() {
        let mut steps = 0;
        let mut waits = 0;
        let progress = drive_sweeps(
            4,
            || true,
            || {
                steps += 1;
                Ok(FragmentRunProgress {
                    progressed: steps == 2,
                    kernels_drained: steps == 3,
                    cords_terminal: steps == 3,
                    pressured: false,
                })
            },
            || {
                waits += 1;
                true
            },
        )
        .unwrap();
        assert_eq!((steps, waits), (3, 1));
        assert!(progress.progressed && progress.kernels_drained && progress.cords_terminal);
    }

    #[test]
    fn drive_never_exceeds_time_or_sweep_budget() {
        for (within_budget, max_steps) in [(false, 1), (true, 16)] {
            let mut steps = 0;
            drive_sweeps(
                16,
                || within_budget,
                || {
                    steps += 1;
                    Ok(FragmentRunProgress {
                        progressed: true,
                        kernels_drained: false,
                        cords_terminal: false,
                        pressured: false,
                    })
                },
                || false,
            )
            .unwrap();
            assert_eq!(steps, max_steps);
        }
    }
}
