//! Resident Body regression for the committed text consumed by speech synthesis.
use conduit_body::{Body, BodyPlan, BodyPlotPlan, ResidentPlot};
use conduit_core::{BaseImplementationId, ConnectionTrack, OfferGeneration, PortDirection};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, BodyRunRequest},
    ExternalForeDelivery, ExternalForeInput, RunControl, StdHost, StdHostComposition,
    StdHostConfig, ThreadTimer,
};
use std::collections::BTreeMap;

#[test]
fn resident_body_commits_two_generated_sentences_in_order() {
    std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(check)
        .unwrap()
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

fn check() {
    let source = "plot speech_commit (
        >> text: Text...| <= 1024B
        parts: SpeakableText...| >>
    ) {
        commit: speech/commit-generated-text
        text >> commit.generated
        commit.segments >> parts
    }";
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profiles).unwrap();
    startup
        .insert_value_kind_alias(
            "SpeakableText",
            conduit_core::kind_id(conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND),
        )
        .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authoring =
        expand_canonical_plot_for_authoring(&checked, "speech_commit", &profiles).unwrap();

    let mut advertisement = StdHost::new_with_composition(
        StdHostConfig {
            host_id: "host/turn-fixture".into(),
            boot_id: "boot/turn-fixture".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
    )
    .advertisement()
    .clone();
    advertisement
        .capabilities
        .push(conduit_std_offers::generated_speech_commit_offer());
    let hosts = [advertisement.clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authoring.expanded, &hosts).unwrap();
    let limits = BTreeMap::from([
        boundary(PortDirection::Input, "text", 1024),
        boundary(PortDirection::Output, "parts", 2048),
    ]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .unwrap();

    let body = Body::born(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
        1,
        "sign/turn-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(2, "sign/turn-woke".into()).unwrap();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body_plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();

    let input = ExternalForeInput {
        front_port_id: "text".into(),
        track: ConnectionTrack::Payload,
        bytes: b"Pete is ready to listen. I can tell you when I do not know.".to_vec(),
    };
    let mut host = StdHost::from_advertisement(advertisement).unwrap();
    let mut output = Capture::default();
    let report = host
        .run_body_plan_with_fore_to_with_start(
            BodyRunRequest {
                wake: &wake,
                plan: &body_plan,
                control: &RunControl::default(),
                keyboard: None,
            },
            &[input],
            false,
            &mut output,
            &mut std::io::sink(),
            &mut ThreadTimer,
            |_, _| Ok(()),
        )
        .unwrap();
    assert_eq!(
        report.terminal,
        conduit_core::TerminalDisposition::Completed,
        "{:?}",
        report.failure
    );
    assert_eq!(output.0.len(), 2);
    for (index, (delivery, expected)) in output
        .0
        .iter()
        .zip([
            "Pete is ready to listen.",
            "I can tell you when I do not know.",
        ])
        .enumerate()
    {
        assert_eq!(delivery.front_port_id.as_str(), "parts");
        let segment = conduit_tongues::decode_speakable_segment(&delivery.bytes).unwrap();
        assert_eq!(segment.sequence, index as u32);
        assert_eq!(segment.text.trim(), expected);
    }
    println!(
        "Body Play {} committed both generated sentences",
        report.play.active_play_id.as_str()
    );
}

#[derive(Default)]
struct Capture(Vec<ExternalForeDelivery>);

impl BodyForeOutputAdapter for Capture {
    fn deliver(&mut self, delivery: &ExternalForeDelivery) -> Result<(), String> {
        self.0.push(delivery.clone());
        Ok(())
    }
}

fn boundary(
    direction: PortDirection,
    name: &str,
    bytes: usize,
) -> (ForeBoundaryKey, ConnectionQueueLimits) {
    (
        ForeBoundaryKey {
            direction,
            front_port_id: name.into(),
            track: ConnectionTrack::Payload,
        },
        ConnectionQueueLimits {
            item_capacity: if direction == PortDirection::Output {
                2
            } else {
                1
            },
            byte_capacity: bytes.try_into().unwrap(),
        },
    )
}
