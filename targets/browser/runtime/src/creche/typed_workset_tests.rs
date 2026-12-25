//! Reviewed face profiles select existing exact typed realizations in one body.
use super::{initial_plots, session};

fn bundle() -> String {
    serde_json::json!({
        "schema": "conduit.creche/reviewed-plot-bundle@2",
        "plots": [
            {"slug": "memory-lantern", "entry": "memory_lantern", "source": include_str!("../../../../../plots/memory-lantern/main.conduit")},
            {"slug": "secret-knock", "entry": "secret-knock-demo", "face_profile": 3, "source": include_str!("../../../../../plots/secret-knock/main.conduit")}
        ]
    }).to_string()
}

#[test]
fn canonical_theremin_uses_installed_play_state_back() {
    let source = serde_json::json!({
        "schema": "conduit.creche/reviewed-plot-bundle@2",
        "plots": [{
            "slug": "pocket-theremin",
            "entry": "pocket-theremin",
            "face_profile": 1,
            "source": include_str!("../../../../../plots/pocket-theremin/main.conduit"),
        }],
    })
    .to_string();
    let inventory = initial_plots::reviewed_inventory(&source).unwrap();
    assert_eq!(inventory.plots.len(), 1);
    assert!(inventory.plots[0]
        .required_kinds
        .contains(&"audio/continuous-tone".to_owned()));
    assert!(inventory.plots[0]
        .required_kinds
        .contains(&"audio/apply-gain".to_owned()));
    let host =
        initial_plots::reviewed_browser_host(&source, "host/typed".into(), "boot/typed".into())
            .unwrap();
    assert!(!host
        .capabilities
        .iter()
        .any(|offer| offer.kind_id.as_str() == "state/latest"));
    assert!(host
        .capabilities
        .iter()
        .any(|offer| offer.kind_id.as_str() == conduit_core::STATE_VALUE_KIND));
}

#[test]
fn phone_theremin_checks_with_exact_two_axis_browser_realizations() {
    let document = conduit_plot::parse_syntax_document(include_str!(
        "../../../../../plots/pocket-theremin/main.conduit"
    ));
    for name in ["pocket-theremin", "phone-two-axis-controller"] {
        let plot = document
            .plots
            .iter()
            .find(|plot| plot.name.text == name)
            .unwrap();
        assert_eq!(plot.completion, conduit_plot::PlotCompletionPolicy::Live);
    }
    let source = serde_json::json!({
        "schema": "conduit.creche/reviewed-plot-bundle@2",
        "plots": [{
            "slug": "pocket-theremin",
            "entry": "phone-two-axis-controller",
            "face_profile": 1,
            "source": include_str!("../../../../../plots/pocket-theremin/main.conduit"),
        }],
    })
    .to_string();
    let inventory = initial_plots::reviewed_inventory(&source).unwrap();
    let required = &inventory.plots[0].required_kinds;
    for kind in [
        "input/pointer-source",
        "audio/buffered-continuous-play",
        "pocket-theremin",
    ] {
        assert!(required.iter().any(|required| required == kind), "{kind}");
    }
    let host = initial_plots::reviewed_browser_host(
        &source,
        "host/theremin".into(),
        "boot/theremin".into(),
    )
    .unwrap();
    for implementation in [
        "browser/plot-pointer-source@1",
        "browser/kernel-audio-tone@1",
        "browser/kernel-audio-apply-gain@1",
    ] {
        assert!(
            host.capabilities
                .iter()
                .any(|offer| { offer.implementation.implementation_id.as_str() == implementation }),
            "{implementation}"
        );
    }
    let (startup, mut profile) = crate::installed_browser::catalogs_for_face(
        crate::installed_browser::FaceProfile::Quantity,
    )
    .unwrap();
    let checked = initial_plots::check_source_with_catalogs(
        include_str!("../../../../../plots/pocket-theremin/main.conduit"),
        &startup,
        &profile,
    )
    .unwrap();
    crate::installed_browser::catalogs::install_checked_structured_selectors(
        &checked,
        &mut profile,
    )
    .unwrap();
    let backs = crate::installed_browser::backs(&startup, &profile).unwrap();
    let expanded = conduit_plot::expand_canonical_plot_with_backs(
        &checked,
        "phone-two-axis-controller",
        &profile,
        &backs,
    )
    .unwrap();
    let scoped = crate::installed_browser::audio_io::buffered_playback_offer();
    assert!(host.capabilities.contains(&scoped));
    let ordinary =
        crate::installed_browser::advertisement(host.host_id.clone(), host.boot_id.clone());
    assert!(!ordinary.capabilities.contains(&scoped));
    assert!(
        !ordinary
            .resources
            .iter()
            .any(|r| r.class_id.as_str()
                == crate::installed_browser::audio_io::BUFFERED_PLAY_RESOURCE)
    );
    let mut without_audio = ordinary.clone();
    without_audio
        .capabilities
        .retain(|c| c.kind_id.as_str() != conduit_semantic_catalog::AUDIO_CONTINUOUS_PLAY_KIND);
    assert!(
        crate::installed_browser::audio_io::admit_buffered_render_for_expanded(
            &mut without_audio,
            &expanded
        )
        .is_err()
    );
    let mut local = ordinary;
    crate::installed_browser::audio_io::admit_buffered_render_for_expanded(&mut local, &expanded)
        .unwrap();
    let once = local.clone();
    crate::installed_browser::audio_io::admit_buffered_render_for_expanded(&mut local, &expanded)
        .unwrap();
    assert_eq!(local, once);
    let hosts = [host.clone()];
    let placements = conduit_planner::default_expanded_placements(&expanded, &hosts).unwrap();
    super::review::queue_plan::plan(
        &expanded,
        &hosts,
        &placements,
        &crate::installed_browser::local_bases(),
        &[],
        super::PlanningAuthority {
            browser_audio: crate::creche::BrowserAudioAuthority::Duplex,
        },
    )
    .unwrap();
    assert!(!required.iter().any(
        |kind| kind == "math/map-distance-frequency" || kind == "math/map-normalized-distance"
    ));
    let gain = host
        .capabilities
        .iter()
        .find(|offer| {
            offer.implementation.implementation_id.as_str() == "browser/kernel-audio-apply-gain@1"
        })
        .unwrap();
    assert!(gain
        .host_calls
        .windows(2)
        .all(|pair| pair[0].contract_id < pair[1].contract_id));
}

#[test]
fn typed_inventory_accepts_canonical_default_aliases() {
    let source = bundle();
    let entries = initial_plots::reviewed_inventory(&source).unwrap();
    let selection: Vec<_> = entries
        .plots
        .iter()
        .map(|entry| initial_plots::InitialPlotSelection {
            name: entry.name.clone(),
            source_document_id: entry.source_document_id.clone(),
            checked_plot_id: entry.checked_plot_id.clone(),
        })
        .collect();
    let host =
        initial_plots::reviewed_browser_host(&source, "host/typed".into(), "boot/typed".into())
            .unwrap();
    assert!(super::review::review(
        &source,
        &serde_json::to_string(&selection).unwrap(),
        &[host],
        &crate::installed_browser::local_bases()
    )
    .is_ok());
    let inventory = initial_plots::reviewed_inventory(&source).unwrap();
    assert_eq!(inventory.plots.len(), 2);
    assert!(inventory
        .plots
        .iter()
        .all(|entry| !entry.required_kinds.is_empty()));
}

#[test]
fn text_and_pattern_faces_plan_together_under_one_body() {
    session::clear_for_test();
    let source = bundle();
    let inventory = initial_plots::reviewed_inventory(&source).unwrap();
    let selected: Vec<_> = inventory
        .plots
        .iter()
        .map(|plot| initial_plots::InitialPlotSelection {
            name: plot.name.clone(),
            source_document_id: plot.source_document_id.clone(),
            checked_plot_id: plot.checked_plot_id.clone(),
        })
        .collect();
    let interaction = crate::source_interaction::admit_source(source.as_bytes(), 2260).unwrap();
    let receipt = session::birth(
        "browser/typed-workset",
        "boot/typed-workset",
        "Many voices",
        &serde_json::to_string(&selected).unwrap(),
        &source,
        2260,
        interaction,
    )
    .unwrap();
    assert_eq!(receipt.initial_plots.len(), 2);
    #[cfg(feature = "plot-runner")]
    {
        let observed = super::initial_plots::reviewed_browser_host(
            &source,
            "browser/typed-workset".into(),
            "boot/typed-workset".into(),
        )
        .unwrap();
        let plans = super::workspace::plan_workspace_plots(
            &session::biography().unwrap(),
            &source,
            &[observed],
            &"browser/typed-workset".into(),
            &"boot/typed-workset".into(),
            &[],
            super::PlanningAuthority::default(),
        )
        .unwrap();
        assert_eq!(plans.len(), 2);
        // Native structured profiles must fit the combined admitted arena, not
        // merely pass each Plot's independent lowering.
        use conduit_plan_lowering::fragment_set::{lower_local_fragment_set, FragmentSetBounds};
        let fragments: Vec<_> = plans.iter().flat_map(|part| &part.plan.fragments).collect();
        let limits = crate::installed_browser::envelope_limits();
        let bounds = FragmentSetBounds {
            fragments: conduit_body::MAX_BODY_PLOTS as u16,
            nodes: limits.maximum_gears as u16,
            cords: limits.maximum_cords as u16,
            queue_slots: limits.queue_slots as u16,
            value_bytes: limits.total_value_bytes,
            sign_items: limits.sign_items,
            sign_bytes: u32::from(limits.sign_items)
                * core::mem::size_of::<conduit_kernel::KernelEvent>() as u32,
        };
        assert!(fragments
            .iter()
            .flat_map(|fragment| &fragment.states)
            .any(|state| { state.lifetime == conduit_core::StateLifetime::Body }));
        assert!(matches!(
            lower_local_fragment_set(
                &fragments,
                conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PROFILE,
                bounds,
            ),
            Err(
                conduit_plan_lowering::fragment_set::FragmentSetError::Fragment(
                    conduit_plan_lowering::lowering::LoweringError::UnsupportedState(_)
                )
            )
        ));
        let profile = crate::installed_browser::typed_state::storage_profile();
        let lowered = lower_local_fragment_set(&fragments, profile, bounds).unwrap();
        assert!(lowered.state_slots > 0);
        let page_profile: serde_json::Value =
            serde_json::from_str(include_str!("../../../profiles/browser-page.profile.json"))
                .unwrap();
        assert!(
            u64::from(limits.total_value_bytes)
                < page_profile["bounds"]["heap_arena_bytes"].as_u64().unwrap()
        );
        let too_small = FragmentSetBounds {
            value_bytes: lowered.value_bytes - 1,
            ..bounds
        };
        let refusal = lower_local_fragment_set(&fragments, profile, too_small).unwrap_err();
        assert!(matches!(
            refusal,
            conduit_plan_lowering::fragment_set::FragmentSetError::Capacity(_)
        ));

        let selector = plans
            .iter()
            .flat_map(|part| &part.plan.fragments)
            .flat_map(|fragment| &fragment.placements)
            .find(|gear| {
                gear.implementation_id.as_str()
                    == crate::installed_browser::structured_selector::IMPLEMENTATION
            })
            .unwrap();
        let installed =
            crate::installed_browser::structured_selector::offer_for_placement(selector)
                .unwrap()
                .unwrap();
        assert_eq!(installed.capability_id, selector.capability_id);
        let mut substituted = selector.clone();
        substituted.capability_id = "selector/substituted".into();
        assert!(
            crate::installed_browser::structured_selector::offer_for_placement(&substituted)
                .is_err()
        );
        substituted = selector.clone();
        substituted.outputs.clear();
        assert!(
            crate::installed_browser::structured_selector::offer_for_placement(&substituted)
                .is_err()
        );
        substituted = selector.clone();
        substituted.configuration.clear();
        assert!(
            crate::installed_browser::structured_selector::offer_for_placement(&substituted)
                .is_err()
        );

        for (plan, plot) in plans.iter().zip(receipt.raw_body.workset.plots()) {
            assert_eq!(&plan.plot, plot);
            assert!(plan
                .plan
                .fragments
                .iter()
                .all(|fragment| fragment.host_id.as_str() == "browser/typed-workset"));
        }
    }
    session::clear_for_test();
}

#[test]
fn retained_state_installs_without_an_incidental_pure_expression() {
    let source = serde_json::json!({
        "schema": "conduit.creche/reviewed-plot-bundle@2",
        "plots": [{"slug": "retained", "entry": "retained", "face_profile": 1,
            "source": "plot retained {\n frequency: keep Frequency(440Hz) for this play\n}\n"}],
    })
    .to_string();
    let host = initial_plots::reviewed_browser_host(
        &source,
        "host/retained".into(),
        "boot/retained".into(),
    )
    .unwrap();
    assert!(host
        .capabilities
        .iter()
        .any(|offer| { offer.kind_id.as_str() == conduit_core::STATE_VALUE_KIND }));
}
