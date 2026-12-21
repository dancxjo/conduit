//! Product-catalog proof of a conditional resident replacement. No owner writes.
use super::*;
use conduit_body::{Body, BodyWorkset, ResidentPlot};
use conduit_body_make::{propose_checked_workset, CheckedWorksetCandidate, WorksetProposalRefusal};

fn checked(source: &str, entry: &str) -> (ResidentPlot, SourceCheckInfoV1) {
    let (command, mut projection) = selected_input(source, entry, &format!("fixture/{entry}"));
    let info = projection.project(&command.request).unwrap();
    assert_eq!(info.check, CheckOutcome::Accepted, "{entry}: {info:?}");
    let expected = SourceCheckNativeSchema::prepare()
        .unwrap()
        .encode_reply(SourceCheckReply::Checked(&info), 64 * 1024)
        .unwrap();
    let result = child(&serde_json::to_vec(&command).unwrap(), 512 * 1024 * 1024);
    assert!(
        result.status.success(),
        "{entry}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, expected, "{entry}");
    let plot = ResidentPlot::new(
        info.snapshot.source_document_id.as_str().into(),
        info.candidate.checked_plot_id.as_deref().unwrap().into(),
    );
    (plot, info)
}

#[test]
fn checked_chat_replacement_preserves_clock_and_patchbay_without_adoption() {
    let (clock, _) = checked(
        include_str!("../../../../plots/ambient-home/main.conduit"),
        "ambient-resident",
    );
    let (patchbay, _) = checked(
        include_str!("../../../../plots/patchbay/main.conduit"),
        "patchbay",
    );
    // A finite greeting stands in for a previously installed resident. Its
    // historic catalog need not be reloaded to propose its removal.
    let (previous, _) = checked(
        include_str!("../../../../plots/hello/main.conduit"),
        "hello",
    );
    let (chat, report) = checked(
        include_str!("../../../../plots/live-conversation/main.conduit"),
        "resident-chat-turns",
    );
    let observed = Body::born(
        clock.source_document_id.clone(),
        clock.checked_plot_id.clone(),
        1,
        "sign/birth".into(),
    )
    .unwrap()
    .admit_plot(patchbay.clone(), "sign/patchbay".into())
    .unwrap()
    .admit_plot(previous, "sign/previous".into())
    .unwrap();
    let before = observed.clone();
    let proposed = vec![clock, patchbay, chat];
    let propose = |revision| {
        propose_checked_workset(
            &observed,
            &observed.body_id,
            revision,
            proposed.clone(),
            Some(CheckedWorksetCandidate {
                snapshot: &report.snapshot,
                context: &report.context,
                report: &report,
            }),
        )
    };
    assert_eq!(
        propose(observed.workload_revision - 1),
        Err(WorksetProposalRefusal::StaleWorkset)
    );
    let proposal = propose(observed.workload_revision).unwrap();
    assert_eq!(
        proposal.proposed_workset,
        BodyWorkset::from_plots(proposed).unwrap()
    );
    // Independently check the selected successor on the owner side. The
    // displaced Plot is absent from this catalog operation.
    let (command, mut selected) = selected_input(
        include_str!("../../../../plots/live-conversation/main.conduit"),
        "resident-chat-turns",
        "fixture/resident-chat-turns",
    );
    let current = selected.project(&command.request).unwrap();
    let candidate = || CheckedWorksetCandidate {
        snapshot: &command.request.snapshot,
        context: &command.request.context,
        report: &current,
    };
    proposal
        .verify_current(&observed, Some(candidate()))
        .unwrap();
    let mut drifted = proposal.clone();
    drifted
        .candidate_source
        .as_mut()
        .unwrap()
        .snapshot
        .generation += 1;
    assert_eq!(
        drifted.verify_current(&observed, Some(candidate())),
        Err(WorksetProposalRefusal::StaleSource)
    );
    assert_eq!(proposal.candidate_source.unwrap().snapshot, report.snapshot);
    assert_eq!(observed, before);
}
