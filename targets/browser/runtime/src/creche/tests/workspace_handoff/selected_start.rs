//! Ordinary complete selected Workspace proposal through its actual byte ABI.
use super::*;

#[test]
fn selected_workspace_start_refuses_substituted_or_short_prepare_and_retries_exact_workset() {
    std::thread::spawn(|| {
        session::clear_for_test();
        let born = birth(791);
        session::attach_here("browser/creche", "browser-boot/creche", 792).unwrap();
        let host = crate::installed_browser::advertisement(
            "browser/creche".into(),
            "browser-boot/creche".into(),
        );
        let (status, _) =
            workspace(serde_json::json!({"action":"Arrive","advertisement":host}));
        assert_eq!(status, 0);
        let second = "plot second {\n message: text/literal(\"another checked value\")\n show: face/text(\"Message\")\n message >> show\n}";
        let source = serde_json::json!({
            "schema":"conduit.creche/reviewed-plot-bundle@2",
            "plots":[{"slug":"hello-across", "entry":"hello_across", "source":SEED},
                     {"slug":"second", "entry":"second", "source":second}]
        }).to_string();
        let inventory = crate::creche::initial_plots::reviewed_inventory(&source).unwrap();
        let next = inventory.plots.iter().find(|p| p.name == "second").unwrap();
        let plot = conduit_body::ResidentPlot::new(
            next.source_document_id.clone().into(),
            next.checked_plot_id.clone().into(),
        );
        let (status, installed) = workspace(serde_json::json!({
            "action":"ChangeWorkset", "host_id":host.host_id, "boot_id":host.boot_id,
            "expected_revision":born.workload_revision,"plot":plot,"source":source,"edit":"Install"
        }));
        assert_eq!(status, 0, "{installed}");
        let (status, proposal) = workspace(serde_json::json!({
            "action":"Propose", "host_id":host.host_id, "boot_id":host.boot_id,
            "source":source,"joined_lines":[],"browser_audio_authority":false
        }));
        assert_eq!(status, 0, "{proposal}");
        let plan: conduit_body::BodyPlan = serde_json::from_value(proposal["plan"].clone()).unwrap();
        let wake: conduit_body::Wake = serde_json::from_value(proposal["wake"].clone()).unwrap();
        assert_eq!(plan.plots.len(), 2);
        plan.verify_seal().unwrap();
        let mut demand = std::collections::BTreeMap::new();
        for binding in plan.plots.iter().flat_map(|p| &p.plan.fragments)
            .flat_map(|f| &f.placements).flat_map(|p| &p.resources) {
            *demand.entry((binding.pool_id.clone(), binding.class_id.clone())).or_insert(0_u32) += binding.units;
        }
        let observations = demand.into_iter().enumerate().map(|(index, ((pool_id, class_id), required))| {
            let pool = host.resources.iter().find(|p| p.pool_id == pool_id && p.class_id == class_id).unwrap();
            assert!(pool.capacity_units >= required);
            conduit_core::ResourceObservation {
                host_id: host.host_id.clone(), boot_id: host.boot_id.clone(), offer_generation: host.offer_generation,
                pool_id, class_id, health: conduit_core::ResourceHealth::Ready,
                unreserved_units: pool.capacity_units, utilized_units: 0,
                sign_id: format!("sign/workspace-selected-observed-{index}").into(),
            }
        }).collect::<Vec<_>>();
        assert!(!observations.is_empty());
        let request = serde_json::json!({
            "wake":wake, "plan":plan, "play_sequence":1,
            "local_host_id":host.host_id,"local_boot_id":host.boot_id,
            "observations":observations, "body_evidence":proposal["body_evidence"],
            "source":source,"foreground_checked_plot_id":plan.plots[1].plot.checked_plot_id,
        });
        let before_current = workspace(serde_json::json!({"action":"Current"})).1;
        let before_durable = workspace(serde_json::json!({"action":"Durable"})).1;
        let play = conduit_body::BodyPlayIdentity::bind(&plan, 1);
        let mut alternate_source = request.clone();
        // Identical checked bundle semantics but different exact selected bytes.
        alternate_source["source"] = format!("{source}\n").into();
        let mut foreign = request.clone();
        foreign["local_boot_id"] = "browser-boot/foreign".into();
        let mut stale = request.clone();
        stale["body_evidence"]["friendly_name"] = "other Body history".into();
        let mut short = request.clone();
        short["observations"][0]["unreserved_units"] = 0.into();

        // This is a valid new seal over a changed literal, retaining the old
        // checked identity. It must not replace the actual selected Plan.
        let mut substituted = request.clone();
        let mut plots = plan.plots.clone();
        let original = &plots[0].plan;
        let mut fragments = original.fragments.clone();
        let gear = fragments[0].placements.iter_mut().find(|g| g.kind_id.as_str() == "text/literal").unwrap();
        let value = gear.configuration.iter_mut().find(|e| matches!(&e.value, conduit_core::ConfigurationValue::Text(_))).unwrap();
        value.value = conduit_core::ConfigurationValue::Text("substituted value".into());
        let resealed = conduit_core::seal_plan_with_activation_entries(
            conduit_core::PlotIdentity {
                source_document_id:original.source_document_id.clone(),
                checked_plot_id:original.checked_plot_id.clone(),
                expanded_plot_id:original.expanded_plot_id.clone(),
            },
            original.completion_policy,
            original.realization_backs.clone(),
            original.activations.clone(),
            fragments,
        );
        assert!(conduit_core::verify_plan(&resealed));
        assert_ne!(resealed.plan_id, original.plan_id);
        plots[0].plan = resealed;
        assert!(plan.body_time_requirement.is_none());
        let alternate = conduit_body::BodyPlan::seal_with_masks(
            &wake, plots, plan.mask_topologies.clone(),
        ).unwrap();
        alternate.verify_seal().unwrap();
        substituted["plan"] = serde_json::to_value(alternate).unwrap();

        for (candidate, message) in [
            (alternate_source, "exact selected proposal"),
            (foreign, "exact selected proposal"),
            (stale, "exact selected proposal"),
            (substituted, "exact selected proposal"),
            (short, "Overcommitted"),
        ] {
            let (status, refusal) = start_browser_body(candidate);
            assert_ne!(status, 0, "{refusal}");
            assert!(refusal.to_string().contains(message), "{refusal}");
            assert_eq!(workspace(serde_json::json!({"action":"Current"})).1, before_current);
            assert_eq!(workspace(serde_json::json!({"action":"Durable"})).1, before_durable);
            assert!(crate::plot_runner::workspace::require_empty().is_ok());
            assert!(crate::plot_runner::workspace::require_started(&play).is_err());
        }
        // A refused preparation has not consumed the exact checked selection.
        let (status, started) = start_browser_body(request.clone());
        assert_eq!(status, 0, "{started}");
        assert_eq!(started["play"], serde_json::to_value(&play).unwrap());
        let (status, accepted) = workspace(serde_json::json!({
            "action":"Started","host_id":host.host_id,"boot_id":host.boot_id,
            "play":started["play"],"wake_at_start":started["wake_at_start"]
        }));
        assert_eq!(status, 0, "{accepted}");
        use crate::plot_runner::abi::conduit_tour_complete;
        assert_eq!(conduit_tour_complete(), 0);
        assert_eq!(conduit_tour_complete(), 0);
        assert!(crate::plot_runner::workspace::require_empty().is_ok());
        let (status, lulled) = workspace(serde_json::json!({
            "action":"Lull", "host_id":host.host_id,"boot_id":host.boot_id,"terminated_play":play
        }));
        assert_eq!(status,0,"{lulled}");
        assert_eq!(lulled["evidence"]["body"]["state"],"Lulled");
        let (status, stale) = start_browser_body(request);
        assert_ne!(status,0,"{stale}");
        assert!(stale.to_string().contains("no current selected start proposal"), "{stale}");
        assert_eq!(workspace(serde_json::json!({"action":"Current"})).1, lulled);
    }).join().unwrap();
}
