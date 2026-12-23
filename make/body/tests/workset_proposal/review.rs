//! Feed committed S2 packets into ordinary conditional workset expressions.
use super::*;
use conduit_planner::*;
use conduit_std_host::{source_check::*, *};
use std::collections::BTreeMap;
#[path = "../source_check_call/support.rs"]
mod support;
use support::{bounds, Capture};

fn checked_packet(source: &str, entry: &str) -> (Vec<u8>, SourceCheckInfoV1) {
    let (mut owner, mut request) = support::owner(source, 7);
    request.entry = entry.into();
    let reference = owner.project(&request).unwrap();
    let checker = PreparedSourceChecker::prepare(
        &mut [SourceCheckPreparation {
            owner: &mut owner,
            request: &request,
        }],
        bounds(),
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    checker
        .install_authoring(&mut startup, &mut profiles)
        .unwrap();
    let source = include_str!("../source_check_call/check.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "check-source", &profiles).unwrap();
    let mut host = StdHost::new();
    let definition = support::definition(host.advertisement(), &checker);
    let grant = definition.grant.clone();
    // SAFETY: this fixture owns the exact immutable input and prepared bounded provider.
    unsafe { host.install_immediate_native_source(definition, Box::new(checker.into_provider())) }
        .unwrap_or_else(|(_, _, reason)| panic!("{reason}"));
    let plan = support::plan(&host, &authored, &[grant], bounds()).unwrap();
    let schema = SourceCheckNativeSchema::prepare().unwrap();
    let mut capture = Capture {
        bytes: Vec::with_capacity(bounds().report_bytes as usize),
        calls: 0,
    };
    let report = host
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &[ExternalForeInput {
                front_port_id: "request".into(),
                track: ConnectionTrack::Payload,
                bytes: schema
                    .encode_request(&request, bounds().request_bytes as usize)
                    .unwrap(),
            }],
            &mut capture,
            &mut std::io::sink(),
            &mut ThreadTimer,
        )
        .unwrap();
    assert!(report
        .kernel
        .unwrap()
        .kernel_sign
        .iter()
        .any(|event| event.kind == conduit_kernel::KernelEventKind::HostCallCompleted));
    assert_eq!(capture.calls, 1);
    assert_eq!(
        capture.bytes,
        schema
            .encode_reply(
                SourceCheckReply::Checked(&reference),
                bounds().report_bytes as usize
            )
            .unwrap()
    );
    (capture.bytes, reference)
}

const HELLO: &str = include_str!("../../../../plots/hello/main.conduit");

pub(super) fn review(packet: &[u8], expected: &str) -> StructuredInfoValue {
    SourceCheckNativeSchema::prepare()
        .unwrap()
        .admit_reply(packet, bounds().report_bytes as usize)
        .unwrap();
    let program = program("review-checked-source");
    let bytes = program.evaluate(packet).unwrap();
    let declaration = declaration();
    let admission = native::admission(&declaration, "WorksetReview", &bytes);
    let value =
        StructuredInfoValue::from_canonical_bytes(admission.admitted().unwrap().canonical_bytes())
            .unwrap();
    let StructuredInfoValueShape::Variant { tag, payload } = value.shape() else {
        panic!("review outcome")
    };
    assert_eq!(tag, expected);
    payload.clone()
}

#[test]
fn committed_check_drives_conditional_add_and_replace() {
    let (packet, checked) = checked_packet(HELLO, "hello");
    let selected = review(&packet, "selected");
    let a = resident(&report("first"));
    let b = resident(&checked);
    let current = body(&a, 1);
    let before = current.clone();
    let declaration = declaration();
    for (entry, plots) in [
        ("propose-add", vec![a.clone(), b.clone()]),
        ("propose-replace", vec![b.clone()]),
    ] {
        let proposal = program(entry);
        let input = reviewed_input(&proposal, &current, &a, selected.clone());
        let bytes = proposal.evaluate(&input).unwrap();
        let admitted = native::admission(&declaration, "WorksetProposalInfo", &bytes);
        let normalized = propose_admitted_workset(
            &current,
            &declaration,
            &admitted.admitted().unwrap(),
            Some(candidate(&checked)),
        )
        .unwrap();
        let expected = propose_checked_workset(
            &current,
            &current.body_id,
            current.workload_revision,
            plots,
            Some(candidate(&checked)),
        )
        .unwrap();
        assert_eq!(normalized, expected);
        assert_eq!(current, before);
    }
}

#[test]
fn absence_refusal_and_rejection_are_never_removal() {
    review(&checked_packet(HELLO, "missing").0, "missing_entry");
    review(
        &checked_packet("plot hello {\n bad: unknown/kind\n}\n", "hello").0,
        "rejected",
    );
    let schema = SourceCheckNativeSchema::prepare().unwrap();
    let encode = |reply| {
        schema
            .encode_reply(reply, bounds().report_bytes as usize)
            .unwrap()
    };
    review(&encode(SourceCheckReply::NotPrepared), "not_prepared");
    let refused = review(
        &encode(SourceCheckReply::Refused(SourceCheckRefusal::StaleSource)),
        "refused",
    );
    assert!(
        matches!(refused.shape(), StructuredInfoValueShape::Variant { tag, .. } if tag == "stale_source")
    );
}
