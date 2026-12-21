//! Requested allocations to install an already lowered remote runtime.
use super::*;

impl InstalledRemoteFragment {
    /// Covers the ordinary drivers, scheduler, session bindings and retained
    /// metadata for the measured Tick and Body context profiles. Protected channel and transport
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
        add(preparation::ordinary_driver_preparation_bytes(fragment)?)?;
        add(super::super::whisper_language::WhisperLanguages::retained_backing_bytes(fragment)?)?;
        add(super::super::speech_recognition_adapter_back::window_hosts_backing_bytes(fragment)?)?;
        add(super::super::speech_endpoint_back::owned_backing_bytes(
            fragment,
        )?)?;
        add(super::super::speech_recognition_adapter_back::result_hosts_backing_bytes(fragment)?)?;
        add(super::super::recognized_turn_commit_back::owned_backing_bytes(fragment)?)?;
        add(RemoteCordSessions::owned_layout(fragment, lowered)?.retained_owned_bytes)?;
        // The measured profiles do not prepare provider placement copies,
        // optional output adapters, or a durable Text-generation store.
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
        check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
        StartupCatalog,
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
        let host = crate::StdHost::new();
        let plan = host.plan_expanded_local(&expanded).unwrap();
        check_layout(host, plan);
    }

    #[test]
    fn measured_context_runtime_matches_post_lowering_layout() {
        use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        conduit_chat::install_body_chat_catalog(&mut startup, &mut profile).unwrap();
        let source = "plot snapshot (\n    current: $BodyConversationContext >>\n) {\n    context: body/conversation-context\n    context.context >> current\n}\n";
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let plot =
            conduit_plot::expand_canonical_plot_for_authoring(&checked, "snapshot", &profile)
                .unwrap();
        let mut ad = crate::StdHost::new().advertisement().clone();
        ad.capabilities
            .push(conduit_std_offers::body_conversation_context_std_offer());
        ad.capabilities
            .sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
        let mut host = crate::StdHost::from_advertisement(ad).unwrap();
        let hosts = std::slice::from_ref(host.advertisement());
        let placements =
            conduit_planner::default_expanded_placements(&plot.expanded, hosts).unwrap();
        let bytes = conduit_body::MAXIMUM_BODY_CONVERSATION_CONTEXT_BYTES as u32;
        let boundaries = [(
            ForeBoundaryKey {
                direction: conduit_core::PortDirection::Output,
                front_port_id: conduit_core::port_id("current"),
                track: conduit_core::ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: bytes,
            },
        )]
        .into_iter()
        .collect();
        let plan = conduit_planner::plan_expanded_authoring_with_options(
            &plot,
            hosts,
            &placements,
            &[conduit_core::BaseImplementationId::from(
                "conduit.base/local@1",
            )],
            PlanningOptions {
                connection_bases: &Default::default(),
                line_candidates: &Default::default(),
                connection_item_capacity: 1,
                connection_byte_capacity: bytes,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundaries,
        )
        .unwrap();
        let body = conduit_body::Body::born(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
            1,
            "born".into(),
        )
        .unwrap();
        host.prepare_body_conversation_context(&body.body_id)
            .unwrap();
        let mut changed = plan.fragments[0].clone();
        changed.placements[0].host_calls[0].maximum_output_bytes -= 1;
        assert!(preparation::ordinary_driver_preparation_bytes(&changed).is_err());
        let mut changed = plan.fragments[0].clone();
        changed.placements[0].outputs[0].port_id = conduit_core::port_id("different");
        assert!(preparation::ordinary_driver_preparation_bytes(&changed).is_err());
        check_layout(host, plan);
    }

    fn check_layout(mut host: crate::StdHost, plan: conduit_core::Plan) {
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
            InstalledRemoteFragment::prepare_lowered(fragment, lowered, 1, retention, None)
                .unwrap();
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
        let held = host
            .kernel_resources
            .fund_tick_preparation(64 * 1024 * 1024 - baseline - 1)
            .unwrap();
        assert!(host.prepare_funded_remote_fragment(scope).is_err());
        drop(held);
        assert_eq!(observed.load(Ordering::Acquire), baseline);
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
