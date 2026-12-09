//! Funded ordinary kernel turns for the original local residents of a Body Plan.
use super::{startup::PreparedStartupScope, *};
use crate::{
    installed_std::body_kernel::{
        funded::TickPreparationLayout,
        native_source::{NativeBodyOwner, NativeBodySource},
        BodyExecutionState,
    },
    kernel_preparation::{ImageMemoryLease, KernelResourceReservation},
};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PROFILE;

#[must_use = "retire or abort the original resident kernel before dropping its ticket"]
pub struct PreparedResidentKernel<'provider> {
    kernel: Option<BodyKernel<'provider>>,
    execution: Option<BodyExecutionState<'static>>,
    scope: PreparedStartupScope,
    memory: ImageMemoryLease,
    reservations: Vec<KernelResourceReservation>,
    committed: bool,
    terminal: Option<Result<TerminalDisposition, String>>,
}

pub struct ResidentKernelTerminal {
    pub terminal: TerminalDisposition,
    pub failure: Option<String>,
    pub cleanup_failure: Option<String>,
}

impl StdHost {
    /// Retain the original initialized providers for a coordinator scope.
    /// Uncommitted preparation is automatically aborted when the scope exits.
    /// A committed kernel requires Stop or completion and terminal release.
    #[allow(clippy::too_many_arguments)]
    pub fn with_prepared_resident_kernel<R, T: TimerAdapter>(
        &mut self,
        request: &BodyRunRequest<'_>,
        play: &BodyPlayIdentity,
        timer: &mut T,
        interaction: Option<&BodyLiveForeQueue>,
        has_face_observer: bool,
        coordinate: impl FnOnce(
            &mut Self,
            &mut PreparedResidentKernel<'static>,
            &mut T,
        ) -> Result<R, String>,
    ) -> Result<R, String> {
        self.with_retained_resident_source_custody(
            |host, sources, [ambient_return, compiler_return]| {
                let [ambient, compiler] = sources;
                let owners = [
                    Some(NativeBodyOwner::Retained {
                        source: ambient,
                        returned: ambient_return,
                    }),
                    Some(NativeBodyOwner::Retained {
                        source: compiler,
                        returned: compiler_return,
                    }),
                ];
                let mut resident = PreparedResidentKernel::prepare(
                    host,
                    request,
                    play,
                    owners,
                    timer,
                    interaction,
                    has_face_observer,
                )?;
                let outcome = coordinate(host, &mut resident, timer);
                let abort = if resident.committed {
                    Ok(())
                } else {
                    resident.abort(host)
                };
                if !resident.reservations.is_empty() {
                    host.kernel_resources
                        .quarantine_retirement(std::mem::take(&mut resident.reservations));
                    return Err(match outcome {
                        Ok(_) => {
                            "resident coordinator returned with unreleased kernel custody".into()
                        }
                        Err(error) => format!("{error}. Resident kernel custody was not released"),
                    });
                }
                abort?;
                outcome
            },
        )
    }
}

impl<'provider> PreparedResidentKernel<'provider> {
    pub(crate) fn prepare(
        host: &mut StdHost,
        request: &BodyRunRequest<'_>,
        play: &BodyPlayIdentity,
        owners: [Option<NativeBodyOwner<'provider, '_>>; 2],
        timer: &mut impl TimerAdapter,
        interaction: Option<&BodyLiveForeQueue>,
        has_face_observer: bool,
    ) -> Result<Self, String> {
        let scope = conduit_body::PreparedBodyFragment::prepare_for_host(
            request.wake,
            request.plan,
            play,
            &host.advertisement,
        )
        .map_err(|_| "resident preparation requires the exact current Body assignment")?;
        let layout = TickPreparationLayout::prepare_resident_scope(
            request,
            scope,
            &host.advertisement,
            &host.kernel_resources,
            timer,
            host.playback.as_ref(),
            owners
                .each_ref()
                .map(|owner| owner.as_ref().and_then(NativeBodyOwner::initialized)),
            interaction,
        )?;
        let memory = host
            .kernel_resources
            .fund_tick_preparation(layout.peak_bytes)?;
        let mut selected = scope.single_fragment_residents();
        let first = selected
            .next()
            .ok_or("resident kernel needs a local Plot")?;
        let mut parts = [first; conduit_body::MAX_BODY_PLOTS];
        let mut count = 1;
        for (slot, part) in parts[1..].iter_mut().zip(selected) {
            *slot = part;
            count += 1;
        }
        let scope = PreparedStartupScope::new(request.plan, play)?;
        let mut kernel = BodyKernel::prepare_funded(
            &parts[..count],
            &play.active_play_id,
            false,
            &layout,
            &host.advertisement,
            host.playback.as_ref(),
            Some(NativeBodySource {
                owners,
                registry: &host.base_registry,
                host: &host.advertisement,
                wake: request.wake,
                plan: request.plan,
                play,
            }),
            interaction,
            &[],
            None,
        )?;
        kernel.prepare_face_contribution_routes(
            request.wake,
            request.plan,
            play,
            &host.advertisement,
            has_face_observer,
        )?;
        kernel.require_supported_execution()?;
        let mut plans = [(&first.plan, false); conduit_body::MAX_BODY_PLOTS];
        for (entry, part) in plans.iter_mut().zip(&parts[..count]) {
            *entry = (&part.plan, false);
        }
        let reservations = super::prepared::reserve_prepared_kernel(
            &mut kernel,
            timer,
            &host.advertisement,
            &mut host.kernel_resources,
            &plans[..count],
            0,
            layout.clock_identity_bytes,
            &memory,
            FIXED_KERNEL_STORAGE_PROFILE,
        )?;
        let execution = kernel.execution_state(None, None);
        Ok(Self {
            kernel: Some(kernel),
            execution: Some(execution),
            scope,
            memory,
            reservations,
            committed: false,
            terminal: None,
        })
    }

    /// Roll back exact preparation before Started. Dropping the unstarted
    /// kernel returns its provider borrows, then the original Host ledger
    /// releases its reservations. Failed release retains the remainder.
    pub fn abort(&mut self, host: &mut StdHost) -> Result<(), String> {
        host.kernel_resources
            .require_input_memory_owner(&self.memory)?;
        if self.committed {
            return Err("committed resident kernel requires Stop and terminal release".into());
        }
        self.kernel.take();
        self.execution.take();
        self.release_reservations(host)
    }

    pub(crate) fn require_prepared_for(
        &self,
        host: &StdHost,
        plan: &BodyPlan,
        play: &BodyPlayIdentity,
    ) -> Result<(), String> {
        host.kernel_resources
            .require_input_memory_owner(&self.memory)?;
        if self.committed
            || self.kernel.is_none()
            || self.reservations.is_empty()
            || self.scope != PreparedStartupScope::new(plan, play)?
        {
            return Err("resident preparation differs from the pending Body Plan or Play".into());
        }
        Ok(())
    }

    pub fn commit(&mut self, startup: &CommittedBodyStartup) -> Result<(), String> {
        if self.committed {
            return Err("resident kernel was already committed".into());
        }
        let witness = startup.for_prepared_scope(&self.scope)?;
        self.kernel
            .as_ref()
            .ok_or("resident kernel has been released")?
            .bind_startup(Some(witness))?;
        self.committed = true;
        Ok(())
    }

    /// Return true on terminal work, including a failure to be finalized by
    /// finish. A turn neither waits for external work nor releases custody.
    pub fn advance(
        &mut self,
        host: &StdHost,
        timer: &mut impl TimerAdapter,
        control: &RunControl,
        fore_output: &mut Option<&mut dyn BodyForeOutputAdapter>,
        face_observer: &mut Option<&mut dyn BodyFaceContributionObserver>,
    ) -> Result<bool, String> {
        host.kernel_resources
            .require_input_memory_owner(&self.memory)?;
        if !self.committed {
            return Err("resident kernel has no committed Started witness".into());
        }
        if self.terminal.is_some() {
            return Ok(true);
        }
        match self
            .kernel
            .as_mut()
            .ok_or("resident kernel has been released")?
            .drive(
                self.execution
                    .as_mut()
                    .ok_or("resident execution state is absent")?,
                &mut std::io::sink(),
                timer,
                fore_output,
                face_observer,
                control,
                &host.advertisement.host_id,
                &host.advertisement.boot_id,
                None,
                None,
                &mut None,
                &mut None,
                false,
                false,
                &|| false,
            ) {
            Ok(None) => Ok(false),
            Ok(Some(disposition)) => {
                self.terminal = Some(Ok(disposition));
                Ok(true)
            }
            Err(error) => {
                self.terminal = Some(Err(error));
                Ok(true)
            }
        }
    }

    pub fn finish(
        &mut self,
        host: &mut StdHost,
        timer: &mut impl TimerAdapter,
    ) -> Result<ResidentKernelTerminal, String> {
        host.kernel_resources
            .require_input_memory_owner(&self.memory)?;
        let terminal = self
            .terminal
            .take()
            .ok_or("resident kernel is not terminal")?;
        let result = self
            .kernel
            .take()
            .ok_or("resident kernel has been released")?
            .finish(
                self.execution
                    .take()
                    .ok_or("resident execution state is absent")?,
                terminal,
                timer,
                &host.advertisement.host_id,
                &host.advertisement.boot_id,
                None,
                None,
                None,
            );
        if result.cleanup_failure.is_none() {
            self.release_reservations(host)?;
        }
        Ok(ResidentKernelTerminal {
            terminal: result.terminal,
            failure: result.failure,
            cleanup_failure: result.cleanup_failure,
        })
    }

    fn release_reservations(&mut self, host: &mut StdHost) -> Result<(), String> {
        while let Some(reservation) = self.reservations.last() {
            host.kernel_resources.release_borrowed(reservation)?;
            self.reservations.pop();
        }
        Ok(())
    }
}
