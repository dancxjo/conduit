use super::*;
impl<'a> BodyKernel<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_funded(
        partitions: &[BodyPlotPlan],
        parent_play: &conduit_core::ActivePlayId,
        has_output: bool,
        funding: &TickPreparationLayout,
        advertisement: &HostAdvertisement,
        selected_playback: Option<&crate::hosted_audio::HostedPlaybackSelection>,
        native: Option<native_source::NativeBodySource<'a, '_>>,
        interaction: &[&BodyLiveForeQueue],
        inputs: &'a [ExternalForeInput],
        context: Option<&'a crate::BodyConversationContextSource>,
        model: Option<(
            &'a [BodyPlotPlan],
            &'a mut (dyn crate::hosted_local_model::HostedLocalModelAdapter + 'static),
        )>,
        residence: Option<crate::body_execution::residence::ResidenceContext<'a, '_>>,
    ) -> Result<Self, String> {
        if partitions
            .iter()
            .flat_map(|part| &part.plan.fragments)
            .any(|fragment| {
                fragment.host_id != advertisement.host_id
                    || fragment.boot_id != advertisement.boot_id
                    || fragment.offer_generation != advertisement.offer_generation
            })
        {
            return Err("funded kernel differs from current Host/Boot/offer".into());
        }
        let mut kernel = Self::prepare_with_live(
            partitions,
            false,
            parent_play,
            inputs,
            false,
            has_output,
            interaction,
            None,
            context,
            #[cfg(target_os = "linux")]
            None,
            Some(funding),
            native,
            residence,
        )?;
        if let Some((selected, adapter)) = model {
            if !std::ptr::eq(selected, partitions) {
                return Err("selected generation differs from the funded Body plots".into());
            }
            kernel.generation = generation::Generation::prepare(
                selected,
                &kernel.partitions,
                parent_play,
                Some(adapter),
            )?;
        }
        if kernel.generation.is_none()
            && kernel.operations.iter().any(|operation| {
                operation.contract_id.as_str() == conduit_ai::LOCAL_MODEL_OPERATION
            })
        {
            return Err("funded Body has no exact generation route".into());
        }
        kernel.speech_commit =
            speech_commit::SpeechCommit::prepare(partitions, &kernel.partitions)?;
        if kernel.speech_commit.is_none() && kernel.operations.iter().any(speech_commit::handles) {
            return Err("funded Body has no exact speech commitment route".into());
        }
        kernel.chat_prompt =
            chat_prompt::ChatPrompt::prepare(partitions, &kernel.partitions, context)?;
        if kernel.chat_prompt.is_none() && kernel.operations.iter().any(chat_prompt::handles) {
            return Err("funded Body has no exact Chat prompt route".into());
        }
        kernel.prepare_startup_outputs(partitions, selected_playback)?;
        Ok(kernel)
    }
}
