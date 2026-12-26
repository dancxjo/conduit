//! Actual Workspace byte ABI: conditional revision preparation cannot publish.
use super::*;

#[test]
fn reviewed_revision_seals_complete_private_plan_without_wake_or_adoption() {
    std::thread::spawn(|| {
        session::clear_for_test();
        let born = birth(831);
        session::attach_here("browser/creche", "browser-boot/creche", 832).unwrap();
        let host = crate::installed_browser::advertisement(
            "browser/creche".into(), "browser-boot/creche".into(),
        );
        assert_eq!(workspace(serde_json::json!({"action":"Arrive","advertisement":host})).0, 0);
        let old = workspace(serde_json::json!({"action":"Current"})).1;
        let durable = workspace(serde_json::json!({"action":"Durable"})).1;
        let new_source = "plot second {\n message: text/literal(\"independent checked value\")\n show: face/text(\"Message\")\n message >> show\n}";
        let bundle = |first: &str, second: &str| serde_json::json!({
            "schema":"conduit.creche/reviewed-plot-bundle@2",
            "plots":[{"slug":"hello-across","entry":"hello_across","source":first},
                     {"slug":"second","entry":"second","source":second}]
        }).to_string();
        let source = bundle(SEED, new_source);
        let inventory = crate::creche::initial_plots::reviewed_inventory(&source).unwrap();
        let next = inventory.plots.iter().find(|plot| plot.name == "second").unwrap();
        let plot = conduit_body::ResidentPlot::new(next.source_document_id.clone().into(), next.checked_plot_id.clone().into());
        let proposal = serde_json::json!({
            "action":"PrepareReviewedWorkset", "proposal": {
                "host_id":host.host_id,"boot_id":host.boot_id,
                "expected_revision":born.workload_revision,"plot":plot,
                "source":source,"edit":"Install"
            }
        });
        let unchanged = || {
            assert_eq!(workspace(serde_json::json!({"action":"Current"})).1, old);
            assert_eq!(workspace(serde_json::json!({"action":"Durable"})).1, durable);
            assert!(crate::plot_runner::workspace::require_empty().is_ok());
        };
        let mut wrong_boot = proposal.clone();
        wrong_boot["proposal"]["boot_id"] = "browser-boot/foreign".into();
        let mut stale = proposal.clone();
        stale["proposal"]["expected_revision"] = (born.workload_revision + 1).into();
        let mut changed_source = proposal.clone();
        changed_source["proposal"]["source"] = bundle(&SEED.replace("hello across one planned Cord", "substituted old Source"), new_source).into();
        let mut missing_new = proposal.clone();
        missing_new["proposal"]["source"] = bundle(SEED, &new_source.replace("independent checked value", "substituted new Source")).into();
        let mut oversized = proposal.clone();
        oversized["proposal"]["source"] = "x".repeat(24577).into();
        // A valid inner helper Plot is not the selected reviewed bundle entry.
        let compound = format!("{new_source}\nplot hidden {{\n value: text/literal(\"hidden\")\n show: face/text(\"Hidden\")\n value >> show\n}}");
        let (catalog, _) = crate::installed_browser::catalogs_for_face(crate::installed_browser::FaceProfile::Annotation).unwrap();
        let checked = conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(&compound), &catalog).unwrap();
        let hidden = checked.plots.iter().find(|plot| plot.name == "hidden").unwrap();
        let mut unselected = proposal.clone();
        unselected["proposal"]["source"] = bundle(SEED, &compound).into();
        unselected["proposal"]["plot"] = serde_json::to_value(conduit_body::ResidentPlot::new(checked.source_document_id.clone(), hidden.checked_plot_id.clone())).unwrap();
        for refused in [wrong_boot, stale, changed_source, missing_new, oversized, unselected] {
            let (status, evidence) = workspace(refused);
            assert_ne!(status, 0, "{evidence}");
            unchanged();
        }
        let (status, prepared) = workspace(proposal.clone());
        assert_eq!(status, 0, "{prepared}");
        assert_eq!(prepared["disposition"], "conditional-plan-only");
        assert_eq!(prepared["funded_preparation"], false);
        assert_eq!(prepared["published"], false);
        assert_eq!(prepared["candidate_revision"], born.workload_revision + 1);
        assert_eq!(prepared["candidate_workset"].as_array().unwrap().len(), 2);
        assert_eq!(prepared["prospective_plot_plans"].as_array().unwrap().len(), 2);
        assert!(prepared["prospective_body_plan_id"].as_str().is_some());
        assert!(prepared["prospective_wake_id"].as_str().is_some());
        unchanged();
        let stage = prepared["stage_id"].clone();
        assert_eq!(workspace(serde_json::json!({"action":"InspectPreparedWorkset","stage_id":stage})).1, prepared);
        assert_ne!(workspace(proposal.clone()).0, 0);
        let unknown = serde_json::json!(vec![0; 32]);
        assert_ne!(workspace(serde_json::json!({"action":"DiscardPreparedWorkset","stage_id":unknown})).0, 0);
        assert_eq!(workspace(serde_json::json!({"action":"InspectPreparedWorkset","stage_id":stage})).1, prepared);
        // There is no Commit/Publish action, and copying the preview cannot
        // invoke a new owner effect. Unknown request decoding refuses it.
        assert_ne!(workspace(serde_json::json!({"action":"CommitPreparedWorkset","stage_id":stage,"persisted":true})).0, 0);
        unchanged();
        assert_eq!(workspace(serde_json::json!({"action":"DiscardPreparedWorkset","stage_id":stage})).0, 0);
        assert_ne!(workspace(serde_json::json!({"action":"InspectPreparedWorkset","stage_id":stage})).0, 0);
        let (status, later) = workspace(proposal.clone());
        assert_eq!(status, 0, "{later}");
        assert_ne!(later["stage_id"], stage);
        assert_ne!(workspace(serde_json::json!({"action":"DiscardPreparedWorkset","stage_id":stage})).0, 0);
        // Ordinary lifecycle requests retire conditional preparation even if
        // the requested live selection was already current; never replay it.
        let selection = old["foreground"].clone();
        assert_eq!(workspace(serde_json::json!({"action":"SelectPlot","plot":selection})).0, 0);
        assert_ne!(workspace(serde_json::json!({"action":"InspectPreparedWorkset","stage_id":later["stage_id"]})).0, 0);
        unchanged();
        // Separate control in this disposable Body: the legacy reviewed edit
        // followed by its ordinary Propose must produce the exact same Plan.
        // Preparation itself never reached this live mutation or Wake.
        let mut ordinary = proposal["proposal"].clone();
        ordinary["action"] = "ChangeWorkset".into();
        assert_eq!(workspace(ordinary).0, 0);
        let (status, actual) = workspace(serde_json::json!({
            "action":"Propose","host_id":host.host_id,"boot_id":host.boot_id,
            "source":source,"joined_lines":[],"browser_audio_authority":false
        }));
        assert_eq!(status, 0, "{actual}");
        assert_eq!(actual["plan"]["plan_id"], later["prospective_body_plan_id"]);
        assert_eq!(actual["wake"]["wake_id"], later["prospective_wake_id"]);
        assert_eq!(actual["plan"]["plots"].as_array().unwrap().iter().map(|part| part["plan"]["plan_id"].clone()).collect::<Vec<_>>(), *later["prospective_plot_plans"].as_array().unwrap());
        assert!(crate::plot_runner::workspace::require_empty().is_ok());
    }).join().unwrap();
}

/// Characterization of the real native Workspace ABI, not a reservation,
/// WASM allocator high-water, or authority to publish authored Source.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn actual_greenhouse_reviewed_stage_requested_allocation_census() {
    use crate::owner_face_mask::full_profile_pool::allocation_probe::{
        live_requested_bytes, measure, measure_reviewed_workset,
    };
    use sha2::{Digest, Sha256};
    std::thread::spawn(|| {
        session::clear_for_test();
        let born = birth(841);
        session::attach_here("browser/creche", "browser-boot/creche", 842).unwrap();
        let host = crate::installed_browser::advertisement(
            "browser/creche".into(), "browser-boot/creche".into(),
        );
        assert_eq!(workspace(serde_json::json!({"action":"Arrive","advertisement":host})).0, 0);
        let (old, old_durable) = (
            workspace(serde_json::json!({"action":"Current"})).1,
            workspace(serde_json::json!({"action":"Durable"})).1,
        );
        let ((), baseline_peak, baseline_allocations) = measure(|| {
            drop(workspace(serde_json::json!({"action":"Current"})));
            drop(workspace(serde_json::json!({"action":"Durable"})));
        });
        let mut prior_plan = None;
        let mut prior_stage = None;
        for value in [500_000, 650_000] {
            // Actual checked greenhouse-shaped quantity readout, not an
            // external sensor/actuator or permission to control equipment.
            let authored = format!(r#"plot greenhouse-humidity {{
 input: scalar/literal(value = {value})
 map: math/map-quantity(source-minimum = 0, source-maximum = 1000000, target-minimum = 0, target-maximum = 100, target-granularity = 1, unit = %, range-policy = "clamp", quantization = "nearest")
 wrap: structured-info/wrap-quantity
 show: face/quantity("Greenhouse relative humidity setpoint")
 input.value >> map.in
 map.out >> wrap.in
 wrap.out >> show.input
}}."#);
            let source = serde_json::json!({
                "schema":"conduit.creche/reviewed-plot-bundle@2",
                "plots":[{"slug":"hello-across","entry":"hello_across","source":SEED},
                         {"slug":"greenhouse-humidity","entry":"greenhouse-humidity","face_profile":1,"source":authored}]
            }).to_string();
            let inventory = crate::creche::initial_plots::reviewed_inventory(&source).unwrap();
            let entry = inventory.plots.iter().find(|p| p.name == "greenhouse-humidity").unwrap();
            let plot = conduit_body::ResidentPlot::new(entry.source_document_id.clone().into(), entry.checked_plot_id.clone().into());
            let expected_digest: [u8; 32] = Sha256::digest(source.as_bytes()).into();
            let proposal = serde_json::json!({
                "action":"PrepareReviewedWorkset","proposal":{
                    "host_id":host.host_id,"boot_id":host.boot_id,
                    "expected_revision":born.workload_revision,"plot":plot,
                    "source":source,"edit":"Install"
                }
            });
            let input_bytes = serde_json::to_vec(&proposal).unwrap().len();
            let ((stage, plan, held, after_discard), peak, allocations, peak_occupied) = measure_reviewed_workset(|| {
                // Includes the actual byte ABI serialization/decoding, current
                // basis, catalog+AST, Plan+Mask, candidate and extent/summary.
                let (status, prepared) = workspace(proposal);
                assert_eq!(status, 0, "{prepared}");
                assert_eq!(prepared["source_digest"], serde_json::json!(expected_digest));
                assert_eq!(prepared["candidate_workset"].as_array().unwrap().len(), 2);
                assert_eq!(prepared["prospective_plot_plans"].as_array().unwrap().len(), 2);
                assert_eq!(prepared["funded_preparation"], false);
                assert_eq!(prepared["published"], false);
                let stage: [u8; 32] = serde_json::from_value(prepared["stage_id"].clone()).unwrap();
                let plan = prepared["prospective_body_plan_id"].as_str().unwrap().to_owned();
                drop(prepared);
                let held = live_requested_bytes();
                let (status, discarded) = workspace(serde_json::json!({"action":"DiscardPreparedWorkset","stage_id":stage}));
                assert_eq!(status, 0, "{discarded}");
                drop(discarded);
                let after_discard = live_requested_bytes();
                (stage, plan, held, after_discard)
            });
            assert!(allocations > 0 && peak >= held && held > after_discard);
            assert_ne!(prior_stage.as_ref(), Some(&stage));
            assert_ne!(prior_plan.as_ref(), Some(&plan));
            prior_stage = Some(stage);
            prior_plan = Some(plan);
            assert_eq!(workspace(serde_json::json!({"action":"Current"})).1, old);
            assert_eq!(workspace(serde_json::json!({"action":"Durable"})).1, old_durable);
            assert!(crate::plot_runner::workspace::require_empty().is_ok());
            eprintln!("GREENHOUSE_STAGE_REQUESTED_ALLOCATIONS value={value} source_bytes={} input_bytes={input_bytes} peak_bytes={peak} held_bytes={held} after_discard_bytes={after_discard} allocation_calls={allocations} peak_occupied={peak_occupied} current_durable_baseline_peak_bytes={baseline_peak} current_durable_baseline_calls={baseline_allocations}", source.len());
        }
    }).join().unwrap();
}
