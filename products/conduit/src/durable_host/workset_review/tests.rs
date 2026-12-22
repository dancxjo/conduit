use super::*;
use crate::cli::{BodyCommand, Cli, Command};
use clap::Parser;
use conduit_body::BodyWorkset;

fn parse(extra: &[&str]) -> Result<WorksetCommand, clap::Error> {
    let args = [
        "conduit",
        "body",
        "propose-workset",
        "--state-dir",
        "/unused",
        "--expected-body",
        "observed",
        "--expected-workload-revision",
        "1",
    ];
    let cli = Cli::try_parse_from(args.into_iter().chain(extra.iter().copied()))?;
    let Some(Command::Body {
        command: Some(BodyCommand::Workset(workset)),
    }) = cli.command
    else {
        panic!("expected workset command")
    };
    Ok(workset)
}

#[test]
fn proposal_requires_a_change_and_complete_source_selection() {
    for extra in [
        &[][..],
        &["--source", "x"],
        &["--entry", "test", "--remove-checked-plot", "old"],
    ] {
        assert!(parse(extra).is_err());
    }
    assert!(parse(&["--remove-checked-plot", "old"]).is_ok());
    Cli::try_parse_from([
        "conduit",
        "body",
        "migrate-ambient-workset",
        "--state-dir",
        "/unused",
        "--expected-body",
        "observed",
        "--expected-workload-revision",
        "1",
        "--prepare-only",
    ])
    .unwrap();
}

#[test]
fn review_rechecks_basis_before_reading_and_keeps_other_residents() {
    let retain = ResidentPlot::new("source/retained".into(), "checked/retained".into());
    let prior = ResidentPlot::new("source/previous".into(), "checked/previous".into());
    let body = Body::born_with_plots(
        BodyWorkset::from_plots([retain.clone(), prior.clone()]).unwrap(),
        1,
        "born".into(),
    )
    .unwrap();
    let before = body.clone();
    let WorksetCommand::ProposeWorkset(mut request) = parse(&[
        "--source",
        "/unused",
        "--source-owner",
        "fixture/current",
        "--source-generation",
        "7",
        "--entry",
        "resident-chat-turns",
        "--remove-checked-plot",
        "checked/previous",
    ])
    .unwrap() else {
        unreachable!()
    };
    assert!(request.review(&body).unwrap_err().contains("WrongBody"));
    request.expected_body = body.body_id.as_str().into();
    request.expected_workload_revision = body.workload_revision + 1;
    assert!(request.review(&body).unwrap_err().contains("StaleWorkset"));
    request.expected_workload_revision = body.workload_revision;
    request.remove_checked_plot = Some("missing".into());
    assert!(request.review(&body).unwrap_err().contains("absent"));
    request.remove_checked_plot = Some(prior.checked_plot_id.as_str().into());
    request.source = Some(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../plots/live-conversation/main.conduit"),
    );
    let proposal = request.review(&body).unwrap();
    let selected = proposal.candidate_source.as_ref().unwrap();
    assert_eq!(selected.entry, "resident-chat-turns");
    assert_eq!(selected.snapshot.generation, 7);
    assert_eq!(
        proposal.proposed_workset,
        BodyWorkset::from_plots([retain.clone(), selected.plot.clone()]).unwrap()
    );
    request.entry = Some("missing-entry".into());
    assert!(request.review(&body).is_err());
    request.source = None;
    let removal = request.review(&body).unwrap();
    assert!(removal.candidate_source.is_none());
    assert_eq!(removal.proposed_workset, BodyWorkset::one(retain).unwrap());
    assert_eq!(before, body);
}

#[test]
fn historical_review_cannot_make_obsolete_equipment_current_or_use_unbound_bytes() {
    use crate::durable_host::{digest, fresh_identity, INSTALL_SCHEMA};
    use conduit_body::{BodyBiographyEvidence, BodyMembership};
    use std::fs;
    let root = std::env::temp_dir().join(fresh_identity("review-workset", "test"));
    fs::create_dir_all(root.join("body")).unwrap();
    let root = root.canonicalize().unwrap();
    let body = Body::born("source/a".into(), "checked/a".into(), 1, "born".into()).unwrap();
    let evidence = BodyBiographyEvidence::born(
        body.clone(),
        BodyMembership::new(body.body_id.clone()).unwrap(),
        "Example".into(),
    )
    .unwrap();
    let bytes = serde_json::to_vec(&evidence).unwrap();
    let biography = root.join("body/biography.json");
    let path = root.join("installation.json");
    fs::write(&biography, &bytes).unwrap();
    let mut envelope = serde_json::json!({
        "schema": INSTALL_SCHEMA, "host_id":"host/review", "release_source_identity":"fixture",
        "release_bundle_sha256":digest(b"bundle"), "product_executable":"fixture",
        "body_state":{"body_id":body.body_id,"biography_sha256":digest(&bytes),"biography_path":biography},
        "selected_host_configuration":{"source":"obsolete equipment", "configuration_id":"old"}
    });
    let write =
        |value: &serde_json::Value| fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
    write(&envelope);
    let before = fs::read(&path).unwrap();
    assert!(installation_read::read_installation(&path).is_err());
    assert_eq!(
        installation_read::retained_body_for_review(&root).unwrap(),
        body
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read(&biography).unwrap(), bytes);
    assert!(installation_read::read_installation(&path).is_err());
    fs::write(&biography, b"changed").unwrap();
    assert!(installation_read::retained_body_for_review(&root).is_err());
    fs::write(&biography, &bytes).unwrap();
    envelope["body_state"]["body_id"] = "other".into();
    write(&envelope);
    assert!(installation_read::retained_body_for_review(&root).is_err());
    envelope["body_state"]["body_id"] = body.body_id.as_str().into();
    fs::write(root.join("copy"), &bytes).unwrap();
    envelope["body_state"]["biography_path"] = serde_json::json!(root.join("copy"));
    write(&envelope);
    assert!(installation_read::retained_body_for_review(&root).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn workset_snapshot_checks_each_plot_and_refuses_repeated_hosts() {
    assert!(parse(&[
        "--remove-checked-plot",
        "old",
        "--placement-snapshot",
        "host.json"
    ])
    .is_err());
    let root = std::env::temp_dir().join(crate::durable_host::fresh_identity(
        "review-snapshot",
        "test",
    ));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("host.json");
    let paths = std::slice::from_ref(&path);
    let mut host = conduit_std_host::StdHost::new().advertisement().clone();
    let source = crate::plot_source::parse("plot first {\n show: face/text(\"First\")\n \"one\" >> show\n}\nplot second {\n show: face/text(\"Second\")\n \"two\" >> show\n}.").unwrap();
    let plots =
        ["first", "second"].map(|name| source.expand_named_for_authoring(name).unwrap().expanded);
    std::fs::write(&path, serde_json::to_vec(&host).unwrap()).unwrap();
    check_snapshots(paths, &plots).unwrap();
    assert!(check_snapshots(&[path.clone(), path.clone()], &plots)
        .unwrap_err()
        .contains("duplicate Host"));
    host.capabilities.clear();
    std::fs::write(&path, serde_json::to_vec(&host).unwrap()).unwrap();
    let error = check_snapshots(paths, &plots).unwrap_err();
    assert!(
        error.contains("first") && error.contains("second") && error.contains("UnknownCapability"),
        "{error}"
    );
    std::fs::write(&path, b"{}").unwrap();
    assert!(check_snapshots(paths, &plots)
        .unwrap_err()
        .contains("invalid placement snapshot"));
    assert!(
        check_snapshots(&vec![path; conduit_body::MAX_BODY_PARTS + 1], &plots)
            .unwrap_err()
            .contains("count")
    );
    std::fs::remove_dir_all(root).unwrap();
}
