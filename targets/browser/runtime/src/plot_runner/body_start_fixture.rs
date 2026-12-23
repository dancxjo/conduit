//! Checked plots and ordinary retained body lifecycle for browser execution tests.
use super::super::*;

pub(in crate::plot_runner) fn request() -> BodyStartRequest {
    request_from_sources(&[
        "plot first {\n text: text/literal(\"first\")\n show: face/text(\"Message\")\n text >> show\n}.\n",
        "plot second {\n text: text/literal(\"second\")\n show: face/text(\"Message\")\n text >> show\n}.\n",
    ])
}

pub(in crate::plot_runner) fn request_from_sources(sources: &[&str]) -> BodyStartRequest {
    with_output(sources, false)
}

pub(super) fn with_output(sources: &[&str], audio_output: bool) -> BodyStartRequest {
    let (startup, catalog) = crate::installed_browser::catalogs().unwrap();
    let hosts = [crate::installed_browser::advertisement(
        "body-host".into(),
        "body-boot".into(),
    )];
    let plans = sources
        .iter()
        .map(|source| {
            let checked = conduit_plot::check_syntax_document(
                &conduit_plot::parse_syntax_document(source),
                &startup,
            )
            .unwrap();
            let entry = if checked
                .plots
                .iter()
                .any(|plot| plot.name == "thermostat/main")
            {
                "thermostat/main".to_string()
            } else if checked.plots.len() == 1 {
                checked.plots[0].name.clone()
            } else {
                super::executable_entry(&checked).unwrap()
            };
            let authoring =
                conduit_plot::expand_canonical_plot_for_authoring(&checked, &entry, &catalog)
                    .unwrap();
            let plot = &authoring.expanded;
            let mut hosts = hosts.clone();
            hosts[0].capabilities.extend(
                crate::installed_browser::catalogs::offers_for_expanded_pure_expressions(plot)
                    .unwrap(),
            );
            let placements = default_expanded_placements(plot, &hosts).unwrap();
            let plan = |grants: &[conduit_core::AuthorityGrant]| {
                conduit_planner::plan_expanded_authoring_with_activations(
                    &checked,
                    &authoring,
                    &catalog,
                    &conduit_plot::CanonicalBackCatalog::new(),
                    &hosts,
                    &placements,
                    &local_bases(),
                    PlanningOptions {
                        connection_bases: &BTreeMap::new(),
                        line_candidates: &BTreeMap::new(),
                        connection_item_capacity: 1,
                        connection_byte_capacity:
                            crate::installed_browser::MAXIMUM_BROWSER_VALUE_BYTES as u32,
                        authority_grants: grants,
                        protected_resource_grants: &[],
                        line_offers: &[],
                    },
                    &crate::installed_browser::patchbay_owner_installation::fore_bounds(&authoring),
                )
            };
            if !audio_output {
                return plan(&[]).unwrap();
            }
            assert!(matches!(
                plan(&[]),
                Err(conduit_planner::PlannerError::AuthorityGrantMissing(_))
            ));
            let host = &hosts[0];
            let mut grants = Vec::new();
            for placement in placements.by_gear.values() {
                let offer = host
                    .capabilities
                    .iter()
                    .find(|c| c.capability_id == placement.capability_id)
                    .unwrap();
                for requirement in &offer.authority_requirements {
                    assert_eq!(
                        requirement.contract_id.as_str(),
                        crate::installed_browser::audio_io::PLAY_AUTHORITY
                    );
                    grants.push(conduit_core::authority_grant(
                        &format!("grant/test-output/{}", grants.len()),
                        requirement,
                        host.host_id.clone(),
                        host.boot_id.clone(),
                        offer.capability_id.clone(),
                    ));
                }
            }
            plan(&grants).unwrap()
        })
        .collect::<Vec<_>>();
    let body = conduit_body::Body::born(
        plans[0].source_document_id.clone(),
        plans[0].checked_plot_id.clone(),
        1,
        "sign/born".into(),
    )
    .unwrap();
    let mut history = conduit_body::BodyBiographyEvidence::born(
        body.clone(),
        conduit_body::BodyMembership::new(body.body_id.clone()).unwrap(),
        "Test Body".into(),
    )
    .unwrap();
    let mut body = body;
    for (index, plan) in plans.iter().enumerate().skip(1) {
        body = body
            .admit_plot(
                conduit_body::ResidentPlot::new(
                    plan.source_document_id.clone(),
                    plan.checked_plot_id.clone(),
                ),
                format!("sign/admit-{index}").into(),
            )
            .unwrap();
        history
            .append_body_workload_events(
                body.clone(),
                &[(
                    format!("sign/admit-{index}").into(),
                    history.records.last().unwrap().sequence + 1,
                )],
            )
            .unwrap();
    }
    let (body, wake) = body.wake(1, "sign/wake".into()).unwrap();
    history
        .append_wake(
            body,
            wake.clone(),
            history.records.last().unwrap().sequence + 1,
        )
        .unwrap();
    let plan = BodyPlan::seal(
        &wake,
        plans
            .into_iter()
            .map(|plan| conduit_body::BodyPlotPlan {
                plot: conduit_body::ResidentPlot::new(
                    plan.source_document_id.clone(),
                    plan.checked_plot_id.clone(),
                ),
                plan,
            })
            .collect(),
    )
    .unwrap();
    let host = crate::installed_browser::advertisement("body-host".into(), "body-boot".into());
    let observations = host
        .resources
        .iter()
        .enumerate()
        .map(|(index, pool)| ResourceObservation {
            host_id: host.host_id.clone(),
            boot_id: host.boot_id.clone(),
            offer_generation: host.offer_generation,
            pool_id: pool.pool_id.clone(),
            class_id: pool.class_id.clone(),
            health: conduit_core::ResourceHealth::Ready,
            unreserved_units: pool.capacity_units,
            utilized_units: 0,
            sign_id: format!("sign/observed-{index}").into(),
        })
        .collect();
    BodyStartRequest {
        owner_face_revision: None,
        foreground_checked_plot_id: plan.plots[0].plot.checked_plot_id.as_str().into(),
        source: String::new(),
        local_host_id: host.host_id.clone(),
        local_boot_id: host.boot_id.clone(),
        externally_managed_plan_ids: Vec::new(),
        wallpaper: None,
        wake,
        plan,
        play_sequence: 7,
        observations,
        body_evidence: Some(history),
    }
}
