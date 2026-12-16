//! Admission entrances for full and scoped Body kernel layouts.
use super::*;

impl TickPreparationLayout {
    pub(crate) fn prepare_delegated<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        global_play: &conduit_body::BodyPlayIdentity,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        selected_playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
    ) -> Result<Self, String> {
        let mut layout = Self::prepare_with_playback(
            request,
            host,
            ledger,
            timer,
            false,
            selected_playback,
            None,
            None,
        )?;
        let extra = crate::body_execution::delegated_preparation_backing_bytes(
            request.plan,
            global_play,
            host,
        )?;
        add(&mut layout.peak_bytes, extra)?;
        Ok(layout)
    }
    #[cfg(test)]
    pub(crate) fn prepare<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        has_output: bool,
    ) -> Result<Self, String> {
        Self::prepare_with_playback(request, host, ledger, timer, has_output, None, None, None)
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_with_playback<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        has_output: bool,
        playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: Option<&crate::selected_native_source::InitializedNativeSource>,
        interaction: Option<&BodyLiveForeQueue>,
    ) -> Result<Self, String> {
        Self::prepare_with_residence(
            request,
            host,
            ledger,
            timer,
            has_output,
            playback,
            [native, None],
            interaction.as_slice(),
            None,
            &[],
        )
    }
    /// Only dimensions and borrowed identities are read here. No Plan validation
    /// clone, lowering, timer observation, Fore payload or value slot is built.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_with_residence<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        has_output: bool,
        selected_playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: [Option<&crate::selected_native_source::InitializedNativeSource>; 2],
        interactions: &[&BodyLiveForeQueue],
        residence: Option<crate::body_execution::BodyExecutionResidence<'_>>,
        inputs: &[ExternalForeInput],
    ) -> Result<Self, String> {
        Self::prepare_local_plots(
            request,
            request.plan.plots.iter(),
            false,
            host,
            ledger,
            timer,
            has_output,
            selected_playback,
            native,
            interactions,
            residence,
            inputs,
        )
    }

    /// Size the resident Plots assigned to the exact current Host.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_resident_scope<T: TimerAdapter>(
        request: &BodyRunRequest<'_>,
        scope: conduit_body::PreparedBodyFragment<'_>,
        host: &HostAdvertisement,
        ledger: &KernelResourceLedger,
        timer: &T,
        playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: [Option<&crate::selected_native_source::InitializedNativeSource>; 2],
        interactions: &[&BodyLiveForeQueue],
    ) -> Result<Self, String> {
        let anchor = scope.fragment();
        if !core::ptr::eq(scope.plan(), request.plan)
            || request.plan.validate_for_borrowed(request.wake).is_err()
            || anchor.host_id != host.host_id
            || anchor.boot_id != host.boot_id
            || anchor.offer_generation != host.offer_generation
            || interactions.iter().any(|queue| {
                !scope
                    .single_fragment_residents()
                    .any(|part| queue.matches_plan(&part.plan, request.control))
            })
        {
            return Err("resident layout requires the original current Body scope".into());
        }
        Self::prepare_local_plots(
            request,
            scope.single_fragment_residents(),
            true,
            host,
            ledger,
            timer,
            false,
            playback,
            native,
            interactions,
            None,
            &[],
        )
    }
}
