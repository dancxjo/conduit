//! Requested allocations to install an already lowered remote runtime.
use super::*;

impl InstalledRemoteFragment {
    #[cfg(test)]
    pub(crate) fn prove_ryan_provider_metadata(fragment: &PlanFragment, host: &crate::StdHost) {
        let lowered = lower_plan_fragment(fragment).unwrap();
        let probe = crate::allocation_probe::begin();
        let expected =
            output_storage::provider_placement_backing_bytes(fragment, &lowered).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        let probe = crate::allocation_probe::begin();
        let retained =
            output_storage::retain_provider_placements(fragment, &lowered, false).unwrap();
        assert_eq!(probe.finish_bytes(), expected);
        assert_eq!(retained.as_ref(), &fragment.placements);
        println!("Ryan checked provider placement table backing={expected}");
        host.kernel_resources.prove_funded_reservation_backing(
            host.advertisement(),
            fragment,
            &lowered,
        );
    }

    #[cfg(test)]
    pub(crate) fn prove_reply_committer_host_backing(fragment: &PlanFragment) {
        use super::super::generated_speech_commit_back;
        let probe = crate::allocation_probe::begin();
        let expected = generated_speech_commit_back::retained_reply_backing_bytes(fragment).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        assert!(expected > 0);
        let probe = crate::allocation_probe::begin();
        let hosts = generated_speech_commit_back::prepare_hosts(fragment).unwrap();
        assert_eq!(probe.finish_bytes(), expected);
        assert_eq!(hosts.iter().flatten().count(), 1);
        println!("Reply committer initial host backing={expected}");
    }

    #[cfg(test)]
    pub(crate) fn prove_mixed_provider_table_backing(fragment: &PlanFragment) {
        let lowered = lower_plan_fragment(fragment).unwrap();
        let probe = crate::allocation_probe::begin();
        let layout = output_storage::provider_placement_backing_bytes(fragment, &lowered).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        let probe = crate::allocation_probe::begin();
        let retained = output_storage::retain_provider_placements(fragment, &lowered, false).unwrap();
        assert_eq!(probe.finish_bytes(), layout);
        assert_eq!(retained.as_ref(), &fragment.placements);
    }

    #[cfg(test)]
    pub(crate) fn prove_provider_placement_backing(fragment: &PlanFragment) {
        let lowered = lower_plan_fragment(fragment).unwrap();
        let probe = crate::allocation_probe::begin();
        let layout = output_storage::provider_placement_backing_bytes(fragment, &lowered).unwrap();
        assert_eq!(probe.finish_bytes(), 0);

        let probe = crate::allocation_probe::begin();
        let retained = output_storage::retain_provider_placements(
            fragment,
            &lowered,
            output_storage::requires_worker_text(&lowered),
        ).unwrap();
        assert_eq!(probe.finish_bytes(), layout);
        assert_eq!(retained.as_ref(), &fragment.placements);

        let (text_bytes, model_bytes) = output_storage::output_buffer_sizes(&lowered);
        assert_eq!(model_bytes, conduit_ai::MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES as usize);
        let probe = crate::allocation_probe::begin();
        let (text, model) = output_storage::prepare_output_buffers(text_bytes, model_bytes);
        assert_eq!(probe.finish_bytes(), text_bytes + model_bytes);
        assert_eq!(text.capacity(), text_bytes);
        assert_eq!(model.capacity(), model_bytes);

        let mut values = conduit_kernel::HostedValueStore::new(1, 16, 16).unwrap();
        let probe = crate::allocation_probe::begin();
        let driver_bytes = preparation::ordinary_driver_preparation_bytes(fragment).unwrap();
        let driver = preparation::prepare_ordinary_operation(
            fragment,
            &fragment.placements[0].placement_id,
            &mut values,
        ).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        assert_eq!(driver_bytes, MAX_NODES * core::mem::size_of_val(&driver));

        let mut unsupported = fragment.clone();
        unsupported.placements[0].semantic_contract.laws.push(
            conduit_core::KindSemanticLaw::ResourcePorts(Vec::new()),
        );
        assert!(output_storage::provider_placement_backing_bytes(&unsupported, &lowered).is_err());
    }

    #[cfg(test)]
    pub(crate) fn prove_inline_whisper_driver_backing(fragment: &PlanFragment) {
        assert_eq!(fragment.placements.len(), 1);
        let placement = &fragment.placements[0];
        let mut values = conduit_kernel::HostedValueStore::new(1, 16, 16).unwrap();
        let probe = crate::allocation_probe::begin();
        let layout = preparation::ordinary_driver_preparation_bytes(fragment).unwrap();
        let driver =
            preparation::prepare_ordinary_operation(fragment, &placement.placement_id, &mut values)
                .unwrap();
        let requested = probe.finish_bytes();
        assert!(matches!(
            driver,
            super::super::back::InstalledBack::WhisperSpeech(_)
        ));
        assert_eq!(requested, 0);
        assert_eq!(
            layout,
            super::super::MAX_NODES * core::mem::size_of_val(&driver)
        );
    }

    #[cfg(test)]
    pub(crate) fn prove_sparse_whisper_language_storage(fragment: &PlanFragment) {
        use super::super::whisper_language::WhisperLanguages;
        use conduit_kernel::NodeId;

        // Isolate only the table preparation, using the authored recognizer
        // and a lowered identity with unrelated placements around it.
        let mut mixed = fragment.clone();
        let mut identity = lower_plan_fragment(fragment).unwrap().identity;
        identity.placements[0].0 = NodeId(3);
        for index in [0, 1, 2] {
            let mut unrelated = fragment.placements[0].clone();
            unrelated.kind_id = conduit_core::kind_id("fixture/unrelated");
            unrelated.placement_id = format!("fixture/unrelated/{index}").into();
            identity
                .placements
                .push((NodeId(index), unrelated.placement_id.clone()));
            mixed.placements.push(unrelated);
        }
        let languages = WhisperLanguages::prepare(&mixed, &identity).unwrap();
        assert_eq!(languages.entry_capacity(), 1);
        assert_eq!(
            WhisperLanguages::table_backing_bytes(&mixed).unwrap(),
            WhisperLanguages::table_backing_bytes(fragment).unwrap(),
        );
        assert!(languages.get(NodeId(3)).is_ok());
        assert!(languages.get(NodeId(0)).is_err());

        let mut duplicate = mixed;
        duplicate.placements[1] = fragment.placements[0].clone();
        assert_eq!(
            WhisperLanguages::prepare(&duplicate, &identity)
                .err()
                .as_deref(),
            Some("recognition Language node is duplicated"),
        );
    }

    /// Covers the ordinary drivers, scheduler, session bindings and retained
    /// metadata for the measured Tick profiles. Protected channel and transport
    /// ownership and pre-existing lowering have separate backing.
    #[allow(dead_code)] // The selected IMAGE reservation will consume this layout.
    pub(crate) fn runtime_preparation_bytes(
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        retention: RemoteSignRetention,
    ) -> Result<usize, String> {
        if lowered.identity.plan_id != fragment.plan_id
            || lowered.identity.fragment_id != fragment.fragment_id
        {
            return Err("remote runtime backing requires the exact lowered fragment".into());
        }
        validate_profile(lowered)?;
        let mut bytes = Self::scheduler_owned_backing_bytes(fragment, lowered, retention)?;
        let mut add = |amount: usize| {
            bytes = bytes
                .checked_add(amount)
                .ok_or("remote runtime backing overflow")?;
            Ok::<_, &str>(())
        };
        #[cfg(all(feature = "native-model-backing", target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
        add(ryan::session_table_backing_bytes(fragment).ok_or("Ryan session table backing overflow")?)?;
        add(preparation::ordinary_driver_preparation_bytes(fragment)?)?;
        add(Self::pcm_conversion_preparation_bytes(fragment, lowered)?)?;
        add(Self::whisper_output_preparation_bytes(fragment))?;
        add(super::super::whisper_language::WhisperLanguages::table_backing_bytes(fragment)?)?;
        add(
            super::super::whisper_language::WhisperLanguages::standing_request_backing_bytes(
                fragment,
            )?,
        )?;
        add(RemoteCordSessions::owned_layout(fragment, lowered)?.retained_owned_bytes)?;
        add(output_storage::provider_placement_backing_bytes(fragment, lowered)?)?;
        add(super::super::body_chat_prompt_back::retained_backing_bytes(fragment))?;
        add(super::super::generated_speech_commit_back::retained_reply_backing_bytes(fragment)?)?;
        add(super::super::generated_speech_commit_back::reply_work_backing_bytes(fragment)?)?;
        let (text_output_bytes, model_output_bytes) = output_storage::output_buffer_sizes(lowered);
        add(text_output_bytes)?;
        add(model_output_bytes)?;
        if lowered.host_calls.iter().any(|call| {
            call.contract_id.as_str() == conduit_std_offers::MODEL_RESULT_TO_TEXT_OPERATION
                && call.target_kind.as_ref().is_some_and(|kind| {
                    kind.as_str() == conduit_ai::MODEL_RESULT_FLOW_TO_TEXT_KIND
                })
        }) {
            add(reply_projection::backing_bytes())?;
        }
        // Worker Text and Vision adapters require separate preparation backing.
        add("value/text".len())?;
        // bind_active_play returns the digest and three owned identity strings.
        add(64)?;
        add(fragment.plan_id.as_str().len())?;
        add(fragment.host_id.as_str().len())?;
        add(fragment.boot_id.as_str().len())?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_plot::{
        ProfileCatalog, StartupCatalog, check_syntax_document, expand_canonical_plot,
        parse_syntax_document,
    };

    #[test]
    fn measured_tick_runtime_matches_post_lowering_layout() {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        conduit_time::install_time_every_catalog(&mut startup, &mut profile).unwrap();
        conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
        let source = include_str!("../../../../../plots/clock/main.conduit");
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let expanded = expand_canonical_plot(&checked, "clock-demo", &profile).unwrap();
        let mut host = crate::StdHost::new();
        let plan = host.plan_expanded_local(&expanded).unwrap();
        let fragment = &plan.fragments[0];
        let lowered = lower_plan_fragment(fragment).unwrap();
        let retention = RemoteSignRetention::default();
        let layout_probe = crate::allocation_probe::begin();
        let expected =
            InstalledRemoteFragment::runtime_preparation_bytes(fragment, &lowered, retention)
                .unwrap();
        assert_eq!(layout_probe.finish_bytes(), 0);
        let preparation_probe = crate::allocation_probe::begin();
        let runtime =
            InstalledRemoteFragment::prepare_lowered(fragment, lowered, 1, retention).unwrap();
        assert_eq!(preparation_probe.finish_bytes(), expected);
        drop(runtime);

        use conduit_body::{
            Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment,
            ResidentPlot,
        };
        use std::sync::atomic::Ordering;
        let plot = ResidentPlot::new(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
        );
        let body = Body::born_with_plots(
            BodyWorkset::from_plots([plot.clone()]).unwrap(),
            1,
            "born".into(),
        )
        .unwrap();
        let wake = body.wake(1, "woke".into()).unwrap().1;
        let plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
        let play = BodyPlayIdentity::bind(&plan, 1);
        host.kernel_resources
            .bind_image_bounds(&conduit_host_make::HostBounds {
                static_memory_bytes: 1,
                heap_arena_bytes: 64 * 1024 * 1024,
                queue_items: 4096,
                buffered_bytes: 16 * 1024 * 1024,
                active_instances: 512,
                operation_slots: 256,
                timer_slots: 128,
                line_sessions: 64,
                evidence_items: 4096,
            })
            .unwrap();
        let scope =
            PreparedBodyFragment::prepare_for_host(&wake, &plan, &play, host.advertisement())
                .unwrap();
        let observed = host.kernel_resources.image_memory_observer();
        let baseline = observed.load(Ordering::Acquire);
        let probe = crate::allocation_probe::begin();
        let admitted = host.prepare_funded_remote_fragment(scope).unwrap();
        assert!(probe.finish_bytes() <= observed.load(Ordering::Acquire) - baseline);
        assert!(admitted.identity().has_canonical_id());
        host.release_remote_fragment(admitted).unwrap();
        assert_eq!(observed.load(Ordering::Acquire), baseline);

        let mut member = host
            .prepare_member_fragments(&wake, &plan, &play, None, &mut crate::ThreadTimer)
            .unwrap();
        assert_eq!(member.receipt().fragments.len(), 1);
        assert!(observed.load(Ordering::Acquire) > baseline);
        host.release_member_fragment_preparation(&mut member)
            .unwrap();
        drop(member);
        assert_eq!(observed.load(Ordering::Acquire), baseline);
    }
}
