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
                "current_source":SEED,"candidate_source":source,"edit":"Install"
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
        changed_source["proposal"]["current_source"] = SEED.replace("hello across one planned Cord", "substituted old Source").into();
        let mut missing_new = proposal.clone();
        missing_new["proposal"]["candidate_source"] = bundle(SEED, &new_source.replace("independent checked value", "substituted new Source")).into();
        let mut oversized = proposal.clone();
        oversized["proposal"]["candidate_source"] = "x".repeat(24577).into();
        // A valid inner helper Plot is not the selected reviewed bundle entry.
        let compound = format!("{new_source}\nplot hidden {{\n value: text/literal(\"hidden\")\n show: face/text(\"Hidden\")\n value >> show\n}}");
        let (catalog, _) = crate::installed_browser::catalogs_for_face(crate::installed_browser::FaceProfile::Annotation).unwrap();
        let checked = conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(&compound), &catalog).unwrap();
        let hidden = checked.plots.iter().find(|plot| plot.name == "hidden").unwrap();
        let mut unselected = proposal.clone();
        unselected["proposal"]["candidate_source"] = bundle(SEED, &compound).into();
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
        let fields = ordinary.as_object_mut().unwrap();
        fields.remove("current_source");
        let candidate_source = fields.remove("candidate_source").unwrap();
        fields.insert("source".into(), candidate_source);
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

fn greenhouse_humidity_source(value: u32) -> String {
    format!(
        r#"plot greenhouse-humidity {{
 input: scalar/literal(value = {value})
 map: math/map-quantity(source-minimum = 0, source-maximum = 1000000, target-minimum = 0, target-maximum = 100, target-granularity = 1, unit = %, range-policy = "clamp", quantization = "nearest")
 wrap: structured-info/wrap-quantity
 show: face/quantity("Greenhouse relative humidity setpoint")
 input.value >> map.in
 map.out >> wrap.in
 wrap.out >> show.input
}}."#
    )
}

/// Characterization of the real native Workspace ABI, not a reservation,
/// WASM allocator high-water, or authority to publish authored Source.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn actual_greenhouse_reviewed_stage_requested_allocation_census() {
    use crate::owner_face_mask::full_profile_pool::allocation_probe::{
        live_requested_bytes, measure, measure_reviewed_workset, report_workset_phases,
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
            let authored = greenhouse_humidity_source(value);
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
                    "current_source":SEED,"candidate_source":source,"edit":"Install"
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
            report_workset_phases(if value == 500_000 { "greenhouse-install-50" } else { "greenhouse-install-65" });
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

#[test]
fn exact_checked_primitive_workset_matches_full_back_reference_plan_bytes() {
    use crate::creche::{
        catalog_preparation::CatalogPreparation, workspace::plan_workspace_plots_full_reference,
    };
    use crate::installed_browser::FaceProfile;
    std::thread::spawn(|| {
        session::clear_for_test();
        let born = birth(851);
        session::attach_here("browser/creche", "browser-boot/creche", 852).unwrap();
        let host = crate::installed_browser::advertisement(
            "browser/creche".into(), "browser-boot/creche".into(),
        );
        assert_eq!(workspace(serde_json::json!({"action":"Arrive","advertisement":host})).0,0);
        let old = workspace(serde_json::json!({"action":"Current"})).1;
        let mut candidate = conduit_body::BodyLifecycleSession::open(
            serde_json::from_value(old["evidence"].clone()).unwrap()
        ).unwrap();
        let source = serde_json::json!({
            "schema":"conduit.creche/reviewed-plot-bundle@2",
            "plots":[{"slug":"hello-across","entry":"hello_across","source":SEED},
                     {"slug":"greenhouse-humidity","entry":"greenhouse-humidity","face_profile":1,"source":greenhouse_humidity_source(500_000)}]
        }).to_string();
        let inventory = crate::creche::initial_plots::reviewed_inventory(&source).unwrap();
        let entry = inventory.plots.iter().find(|p| p.name == "greenhouse-humidity").unwrap();
        let plot = conduit_body::ResidentPlot::new(entry.source_document_id.clone().into(), entry.checked_plot_id.clone().into());
        candidate.admit_plot(born.workload_revision,plot,&host.host_id,&host.boot_id).unwrap();

        // Both documents actually take the negative checked-Back proof; the
        // same immutable installed profile is borrowed, no selector overlay.
        for (text,face,name) in [
            (SEED.to_owned(),FaceProfile::Annotation,"hello_across"),
            (greenhouse_humidity_source(500_000),FaceProfile::Quantity,"greenhouse-humidity"),
        ] {
            let mut catalogs = CatalogPreparation::default();
            let (startup,profile) = catalogs.get(face).unwrap();
            let document = crate::creche::initial_plots::check_source_with_catalogs(&text,startup,profile).unwrap();
            let full = crate::installed_browser::backs(startup,profile).unwrap();
            let full_expanded = conduit_plot::expand_canonical_plot_with_backs(&document,name,profile,&full).unwrap();
            drop(full);
            let selected = catalogs.get_for_document(face,&document).unwrap();
            assert!(matches!(selected.profile,std::borrow::Cow::Borrowed(_)));
            assert!(matches!(selected.backs,std::borrow::Cow::Owned(_)));
            assert!(selected.backs.checked_definition(&conduit_core::kind_id(conduit_text::TEXT_MORSE_KIND)).is_none());
            let expanded = conduit_plot::expand_canonical_plot_with_backs(&document,name,&selected.profile,&selected.backs).unwrap();
            assert_eq!(expanded,full_expanded);
        }

        let actual = crate::creche::plan_workspace_plots(
            candidate.evidence(),&source,std::slice::from_ref(&host),&host.host_id,&host.boot_id,&[],crate::creche::PlanningAuthority::default()
        ).unwrap();
        let reference = plan_workspace_plots_full_reference(
            candidate.evidence(),&source,std::slice::from_ref(&host),&host.host_id,&host.boot_id,&[],crate::creche::PlanningAuthority::default()
        ).unwrap();
        assert_eq!(actual.len(),2);
        assert_eq!(serde_json::to_vec(&actual).unwrap(),serde_json::to_vec(&reference).unwrap());
        assert_eq!(actual.iter().map(|part| &part.plan.plan_id).collect::<Vec<_>>(),reference.iter().map(|part| &part.plan.plan_id).collect::<Vec<_>>());
        assert_eq!(workspace(serde_json::json!({"action":"Current"})).1,old);
        assert!(crate::plot_runner::workspace::require_empty().is_ok());
    }).join().unwrap();
}

/// Actual same-name authored replacement, retaining the candidate Source bytes
/// without publishing them or granting a caller authority to restore/adopt.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn same_entry_greenhouse_revision_retains_exact_source_for_private_recovery() {
    use crate::owner_face_mask::full_profile_pool::allocation_probe::{
        live_requested_bytes, measure_reviewed_workset, report_workset_phases,
    };
    use crate::workspace_runtime::{plan_decoded_candidate_for_test, prepared_generation_for_test};
    use sha2::{Digest, Sha256};
    std::thread::spawn(|| {
        session::clear_for_test();
        let bundle = |value| serde_json::json!({
            "schema":"conduit.creche/reviewed-plot-bundle@2",
            "plots":[{"slug":"hello-across","entry":"hello_across","source":SEED},
                     {"slug":"greenhouse-humidity","entry":"greenhouse-humidity","face_profile":1,"source":greenhouse_humidity_source(value)}]
        }).to_string();
        let current_source = bundle(500_000);
        let candidate_source = bundle(650_000);
        let selected_plot = |source: &str| {
            let inventory = crate::creche::initial_plots::reviewed_inventory(source).unwrap();
            let entry = inventory.plots.iter().find(|p| p.name == "greenhouse-humidity").unwrap();
            conduit_body::ResidentPlot::new(entry.source_document_id.clone().into(),entry.checked_plot_id.clone().into())
        };
        let previous = selected_plot(&current_source);
        let next = selected_plot(&candidate_source);
        assert_ne!(previous.source_document_id,next.source_document_id);
        assert_ne!(previous.checked_plot_id,next.checked_plot_id);
        let interaction = crate::source_interaction::admit_source(current_source.as_bytes(), 861).unwrap();
        let born = session::birth(
            "browser/creche","browser-boot/creche","Greenhouse",
            &super::super::selection(&current_source,&["hello_across","greenhouse-humidity"]),
            &current_source,861,interaction
        ).unwrap();
        session::attach_here("browser/creche","browser-boot/creche",862).unwrap();
        let host=crate::installed_browser::advertisement("browser/creche".into(),"browser-boot/creche".into());
        assert_eq!(workspace(serde_json::json!({"action":"Arrive","advertisement":host})).0,0);
        let old=workspace(serde_json::json!({"action":"Current"})).1;
        let durable=workspace(serde_json::json!({"action":"Durable"})).1;
        let unchanged = || {
            assert_eq!(workspace(serde_json::json!({"action":"Current"})).1,old);
            assert_eq!(workspace(serde_json::json!({"action":"Durable"})).1,durable);
            assert!(crate::plot_runner::workspace::require_empty().is_ok());
        };
        let proposal=serde_json::json!({"action":"PrepareReviewedWorkset","proposal":{
            "host_id":host.host_id,"boot_id":host.boot_id,"expected_revision":born.workload_revision,
            "plot":next,"current_source":current_source,"candidate_source":candidate_source,
            "edit":{"Replace":{"previous":previous}}
        }});
        let mut stale=proposal.clone();
        stale["proposal"]["expected_revision"]=(born.workload_revision+1).into();
        let mut wrong_old=proposal.clone();
        wrong_old["proposal"]["current_source"]=candidate_source.clone().into();
        let mut wrong_new=proposal.clone();
        wrong_new["proposal"]["candidate_source"]=current_source.clone().into();
        let extra = |source: &str| {
            let mut bundle:serde_json::Value=serde_json::from_str(source).unwrap();
            bundle["plots"].as_array_mut().unwrap().push(serde_json::json!({
                "slug":"extra","entry":"extra","source":r#"plot extra {
 message: text/literal("not resident")
 show: face/text("Extra")
 message >> show
}"#
            }));
            bundle.to_string()
        };
        let missing = |source: &str| {
            let mut bundle:serde_json::Value=serde_json::from_str(source).unwrap();
            bundle["plots"].as_array_mut().unwrap().remove(0);
            bundle.to_string()
        };
        let mut extra_old=proposal.clone();
        extra_old["proposal"]["current_source"]=extra(&current_source).into();
        let mut extra_new=proposal.clone();
        extra_new["proposal"]["candidate_source"]=extra(&candidate_source).into();
        let mut missing_old=proposal.clone();
        missing_old["proposal"]["current_source"]=missing(&current_source).into();
        let mut missing_new=proposal.clone();
        missing_new["proposal"]["candidate_source"]=missing(&candidate_source).into();
        for wrong in [stale,wrong_old,wrong_new,extra_old,extra_new,missing_old,missing_new] {
            let (status,error)=workspace(wrong);
            assert_ne!(status,0,"{error}");
            unchanged();
        }

        let ((prepared, held), peak, calls, peak_occupied)=measure_reviewed_workset(|| {
            let (status,prepared)=workspace(proposal);
            assert_eq!(status,0,"{prepared}");
            let held=live_requested_bytes();
            (prepared,held)
        });
        report_workset_phases("greenhouse-same-entry-50-to-65");
        eprintln!("GREENHOUSE_SAME_ENTRY_REPLACE_REQUESTED_ALLOCATIONS old_source_bytes={} candidate_source_bytes={} peak_bytes={peak} held_including_returned_summary_bytes={held} allocation_calls={calls} peak_occupied={peak_occupied}",current_source.len(),candidate_source.len());
        assert_eq!(prepared["disposition"],"conditional-plan-only");
        assert_eq!(prepared["candidate_revision"],born.workload_revision+2);
        assert_eq!(prepared["candidate_workset"].as_array().unwrap().len(),2);
        assert!(prepared["candidate_workset"].as_array().unwrap().contains(&serde_json::to_value(&next).unwrap()));
        assert!(!prepared["candidate_workset"].as_array().unwrap().contains(&serde_json::to_value(&previous).unwrap()));
        assert_eq!(prepared["current_source_digest"],serde_json::json!(<[u8;32]>::from(Sha256::digest(current_source.as_bytes()))));
        assert_eq!(prepared["source_digest"],serde_json::json!(<[u8;32]>::from(Sha256::digest(candidate_source.as_bytes()))));
        let stage:[u8;32]=serde_json::from_value(prepared["stage_id"].clone()).unwrap();
        let bytes=prepared_generation_for_test(stage).unwrap();
        let record:serde_json::Value=serde_json::from_slice(&bytes).unwrap();
        assert_eq!(record["retained_source"]["exact_source"],candidate_source);
        assert_eq!(record["retained_source"]["workload_revision"],prepared["candidate_revision"]);
        assert_eq!(record["schema"],"conduit.workspace/authored-body-candidate@1");
        unchanged();

        // Decode the actual retained candidate bytes and independently use
        // this same ordinary planning path, then compare the normal checked
        // reference Plan including Body/Mask sealing at the same Boot.
        let (recovered,plans,sealed)=plan_decoded_candidate_for_test(&bytes,&host.host_id,&host.boot_id,std::slice::from_ref(&host),false).unwrap();
        let (reference, reference_peak, reference_calls, reference_pointers) = measure_reviewed_workset(|| {
            crate::creche::plan_workspace_plots(recovered.evidence(),&candidate_source,std::slice::from_ref(&host),&host.host_id,&host.boot_id,&[],crate::creche::PlanningAuthority::default()).unwrap()
        });
        report_workset_phases("greenhouse-independent-normal-plan");
        eprintln!("GREENHOUSE_ORDINARY_REFERENCE_PLAN_REQUESTED_ALLOCATIONS peak_bytes={reference_peak} allocation_calls={reference_calls} peak_pointers={reference_pointers}");
        assert_eq!(serde_json::to_vec(&plans).unwrap(),serde_json::to_vec(&reference).unwrap());
        assert_eq!(sealed.plan_id.as_str(),prepared["prospective_body_plan_id"].as_str().unwrap());

        let rewrite_source = |source: String| {
            let mut altered=record.clone();
            altered["retained_source"]["exact_source"]=source.clone().into();
            altered["retained_source"]["source_digest"]=serde_json::json!(<[u8;32]>::from(Sha256::digest(source.as_bytes())));
            altered
        };
        let mut bad_digest=record.clone();
        bad_digest["retained_source"]["source_digest"]=serde_json::json!(vec![0u8;32]);
        let mut bad_revision=record.clone();
        bad_revision["retained_source"]["workload_revision"]=(born.workload_revision+1).into();
        let mut bad_body=record.clone();
        bad_body["retained_source"]["body_id"]="body/foreign".into();
        let mut altered_schema=record.clone();
        altered_schema["retained_source"]["schema"]="conduit.workspace/retained-authored-source@9".into();
        for wrong in [bad_digest,bad_revision,bad_body,altered_schema,rewrite_source(current_source.clone()),rewrite_source(extra(&candidate_source)),rewrite_source(missing(&candidate_source))] {
            let invalid=serde_json::to_vec(&wrong).unwrap();
            assert!(plan_decoded_candidate_for_test(&invalid,&host.host_id,&host.boot_id,std::slice::from_ref(&host),false).is_err());
            unchanged();
        }
        // A separate disposable cold Boot cannot reuse the previous Plan;
        // it rechecks exact retained Source against its newly observed offer.
        let fresh=crate::installed_browser::advertisement(host.host_id.clone(),"browser-boot/creche-revision-recovery".into());
        let (cold,plans,cold_sealed)=plan_decoded_candidate_for_test(&bytes,&fresh.host_id,&fresh.boot_id,std::slice::from_ref(&fresh),true).unwrap();
        assert_eq!(cold.evidence().body_id.as_str(),prepared["body_id"].as_str().unwrap());
        assert_eq!(cold.evidence().body.workload_revision,prepared["candidate_revision"].as_u64().unwrap());
        assert!(cold.realization().is_none());
        assert_eq!(plans.len(),2);
        assert_ne!(cold_sealed.plan_id,sealed.plan_id);
        assert!(plans.iter().flat_map(|part| &part.plan.fragments).all(|fragment| fragment.boot_id==fresh.boot_id));
        // Public Restore and naked Commit do not accept the candidate schema.
        assert_ne!(workspace(serde_json::json!({"action":"Restore","candidate":record})).0,0);
        assert_ne!(workspace(serde_json::json!({"action":"CommitPreparedWorkset","stage_id":stage,"persisted":true})).0,0);
        unchanged();
        assert_eq!(workspace(serde_json::json!({"action":"DiscardPreparedWorkset","stage_id":stage})).0,0);
        unchanged();
    }).join().unwrap();
}
