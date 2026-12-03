//! Real selected-IMAGE catalogue Current -> explicit Root envelope -> later
//! ordinary non-IMAGE BodyKernel Play in the same Body. Pending facts and Host
//! offers are CPU admission fixtures, not genuine chunk commits or producer ACK.
use super::{body, execution, fixture};
use conduit_core::*;
// The shared Source fixture also has reported-Current helpers. This proof uses
// actual Current instead, through the prepared composer below.
#[allow(dead_code)]
#[path = "../../../../bodies/environment/make/tests/catalogue_match/fixture.rs"]
pub(super) mod facts;
#[path = "matching/law.rs"]
pub(super) mod law;
#[path = "matching/play.rs"]
pub(super) mod play;

struct Published {
    root: tempfile::TempDir,
    body: conduit_body::Body,
    initial: Vec<u8>,
    committed: Vec<u8>,
}
fn published() -> Published {
    let root = fixture::directories();
    let (mut host, selected, session, compiled) = fixture::prepare(
        root.path(),
        "boot/catalogue-matching-publication",
        None,
        1,
        true,
    );
    let selected = selected.unwrap();
    let result = execution::run(
        &mut host,
        &session,
        &root.path().join("state"),
        Some(&selected),
        &[fixture::input(fixture::json(1))],
        2,
        2,
        false,
    );
    let report = result.report.unwrap();
    assert!(
        !matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    assert!(report.report().cleanup_failure.is_none());
    result.timer.assert_no_play_allocation();
    assert_eq!(result.output.values.len(), 2);
    for value in &result.output.values {
        assert_eq!(value.front_port_id.as_str(), "current");
        assert_eq!(value.track, ConnectionTrack::Payload);
    }
    // Actual delivery bytes, retained before their original run custody drops.
    let initial = result.output.values[0].bytes.as_ref().to_vec();
    let committed = result.output.values[1].bytes.as_ref().to_vec();
    assert_eq!(initial, execution::expected(&compiled, None));
    assert_eq!(
        committed,
        execution::expected(&compiled, Some(selected.reference()))
    );
    Published {
        root,
        body: body::retained(&session, report.report()),
        initial,
        committed,
    }
}
fn pending() -> facts::Pending {
    let mut pending = facts::Pending::new();
    pending.chunk = fixture::chunk(1);
    pending.catalogue = fixture::reference();
    pending
}
#[test]
fn actual_committed_catalogue_current_matches_original_pending_in_second_body_play() {
    let published = published();
    let law = law::compile();
    let pending = pending();
    let candidate = law::candidate(&law.program, &pending, &published.committed);
    let expected_body = published.body.body_id.clone();
    let (retained, matched) = play::run(&law, published.body, 2, candidate);
    assert_eq!(matched, facts::expected(&law.program, Some(&pending)));
    assert_eq!(retained.body_id, expected_body);
    assert!(published.root.path().join("state").is_dir());
}
#[test]
fn actual_initial_current_and_foreign_pending_catalogues_do_not_match_in_ordinary_body_plays() {
    let published = published();
    let law = law::compile();
    let mut pending = pending();
    let none = facts::expected(&law.program, None);
    let candidate = law::candidate(&law.program, &pending, &published.initial);
    let (mut retained, matched) = play::run(&law, published.body, 2, candidate);
    assert_eq!(matched, none);
    let mut alias = fixture::reference();
    alias.extent.bytes += 1;
    for (sequence, prospective) in [(3, alias), (4, fixture::chunk(88))] {
        pending.catalogue = prospective;
        let candidate = law::candidate(&law.program, &pending, &published.committed);
        let (next, matched) = play::run(&law, retained, sequence, candidate);
        assert_eq!(matched, none);
        retained = next;
    }
    assert!(published.root.path().join("state").is_dir());
}
