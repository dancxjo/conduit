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
pub struct PreparedResidentKernel {
    kernel: Option<BodyKernel<'static>>,
    source_custody: Option<ImageMemoryLease>,
    interactions: [Option<BodyLiveForeQueue>; conduit_body::MAX_BODY_PLOTS],
    requires_patchbay_receiver: bool,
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
    /// Prepare the local resident partitions of this Body Play from the exact
    /// installed Host. The ticket can be held across coordinator requests.
    /// Abort before Started, or drive to terminal and finish after Started.
    pub fn prepare_resident_kernel(
        &mut self,
        request: &BodyRunRequest<'_>,
        play: &BodyPlayIdentity,
        timer: &mut impl TimerAdapter,
        interactions: &[&BodyLiveForeQueue],
        has_face_observer: bool,
    ) -> Result<PreparedResidentKernel, String> {
        if request.plan.body_time_requirement.is_some() {
            return Err("resident kernel requires an untimed Body Plan".into());
        }
        let (mut prepared, source_custody) = self.stage_resident_source_custody(
            |host, [ambient, compiler], [ambient_return, compiler_return]| {
                PreparedResidentKernel::prepare(
                    host,
                    request,
                    play,
                    [
                        Some(NativeBodyOwner::Retained {
                            source: ambient,
                            returned: ambient_return,
                        }),
                        Some(NativeBodyOwner::Retained {
                            source: compiler,
                            returned: compiler_return,
                        }),
                    ],
                    timer,
                    interactions,
                    has_face_observer,
                )
            },
        )?;
        prepared.source_custody = Some(source_custody);
        Ok(prepared)
    }
}

impl PreparedResidentKernel {
    fn prepare(
        host: &mut StdHost,
        request: &BodyRunRequest<'_>,
        play: &BodyPlayIdentity,
        owners: [Option<NativeBodyOwner<'static, '_>>; 2],
        timer: &mut impl TimerAdapter,
        interactions: &[&BodyLiveForeQueue],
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
            interactions,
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
            interactions,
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
        kernel.bind_conversation_context(host.body_conversation_context.as_ref())?;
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
        let requires_patchbay_receiver = request.plan.plots.iter().any(|part| {
            interactions.iter().any(|queue| {
                queue.matches_plan(&part.plan, request.control)
                    && part.plan.fragments[0].placements.iter().any(|gear| {
                        gear.placement_id == queue.port().placement_id
                            && gear.implementation_id.as_str()
                                == conduit_std_offers::PATCHBAY_INTERACTION_IMPLEMENTATION
                    })
            })
        });
        let retained_interactions =
            std::array::from_fn(|index| interactions.get(index).map(|queue| (*queue).clone()));
        Ok(Self {
            kernel: Some(kernel),
            source_custody: None,
            interactions: retained_interactions,
            requires_patchbay_receiver,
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
        self.retire_interactions();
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
        for queue in self.interactions.iter().flatten() {
            queue.mark_play_started();
        }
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
        if self.requires_patchbay_receiver
            && fore_output
                .as_deref_mut()
                .and_then(|adapter| adapter.patchbay_interaction_host())
                .is_none()
        {
            return Err("funded live Fore requires an admitted Patchbay owner receiver".into());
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
        self.retire_interactions();
        if result.cleanup_failure.is_none() {
            self.release_reservations(host)?;
        }
        Ok(ResidentKernelTerminal {
            terminal: result.terminal,
            failure: result.failure,
            cleanup_failure: result.cleanup_failure,
        })
    }

    fn retire_interactions(&mut self) {
        for queue in self.interactions.iter_mut().filter_map(Option::take) {
            queue.mark_play_terminal();
        }
    }

    fn release_reservations(&mut self, host: &mut StdHost) -> Result<(), String> {
        while let Some(reservation) = self.reservations.last() {
            host.kernel_resources.release_borrowed(reservation)?;
            self.reservations.pop();
        }
        if let Some(custody) = self.source_custody.as_ref() {
            host.release_resident_source_custody(custody)?;
            self.source_custody = None;
        }
        Ok(())
    }
}

impl Drop for PreparedResidentKernel {
    fn drop(&mut self) {
        self.retire_interactions();
    }
}
