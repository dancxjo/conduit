//! The owner supplies separate descriptors for List, Open, Create and re-open.
use super::{inputs, play, resident, Body, BodyPlanningSession, TextDocument};
use conduit_core::*;
use conduit_planner::*;
use conduit_plot::*;
use conduit_std_host::{scoped_namespace::documents::*, *};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::Path,
};
#[path = "../document_list/fixture.rs"]
mod fixture;
use fixture::{checked, field, limits, retire, text, Capture};

fn list(host: &mut StdHost, root: &Path) -> (InstalledListing, StructuredInfoValue) {
    let listing = install_list(host, File::open(root).unwrap(), limits()).unwrap();
    let grant = host.native_source_planning_grant().unwrap();
    let p = fixture::plan(
        host,
        &checked(),
        std::slice::from_ref(grant),
        listing.request.len() as u32,
        listing.result_bytes,
    )
    .unwrap();
    let mut sink = Capture::default();
    let report = listing
        .run_checked(host, &p, &mut sink, &RunControl::default())
        .unwrap();
    let (identity, delivery) = sink.committed.unwrap();
    assert_eq!(
        identity.active_play_id,
        report.kernel.unwrap().active_play_id
    );
    let value = StructuredInfoValue::from_canonical_bytes(&delivery.bytes).unwrap();
    println!(
        "list plan={} play={} scope={} revision={}",
        p.plan_id.as_str(),
        identity.active_play_id.as_str(),
        text(&value, "scope"),
        text(&value, "revision")
    );
    (listing, value)
}

fn open(host: &mut StdHost, root: &Path, name: &str) -> OpenedDocument {
    let (listing, v) = list(host, root);
    let StructuredInfoValueShape::Collection(rows) = field(&v, "members").shape() else {
        panic!()
    };
    let row = rows.iter().find(|row| text(row, "name") == name).unwrap();
    let selected = Selection {
        scope: text(&v, "scope"),
        revision: text(&v, "revision"),
        entry: text(row, "entry"),
        name,
    };
    println!("selected {name} entry={}", selected.entry);
    let mut reader = install_open(
        host,
        &listing,
        selected,
        File::open(root.join(name)).unwrap(),
        OpenLimits {
            text_bytes: 256,
            worker_bytes: limits().worker_bytes,
            reference_bytes: 116,
        },
    )
    .unwrap();
    let plan = reader.plan(host).unwrap();
    let opened = reader.run(host, &plan, &RunControl::default()).unwrap();
    println!(
        "open plan={} play={} document={}",
        plan.plan_id.as_str(),
        opened
            .report
            .kernel
            .as_ref()
            .unwrap()
            .active_play_id
            .as_str(),
        opened.document_id
    );
    retire(host);
    opened
}

#[test]
fn selected_open_through_notebook_to_new_name_and_fresh_host() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let bytes = "résumé 🦀".as_bytes();
    fs::write(root.join("original"), bytes).unwrap();
    fs::write(root.join("other"), b"leave alone").unwrap();
    let mut source = StdHost::new();
    let opened = open(&mut source, root, "original");
    let initial = TextDocument::decode(opened.document()).unwrap();
    assert_eq!(initial.text, bytes);
    let mut editor = StdHost::new();
    editor.set_initial_kernel_play_sequence(1).unwrap();
    let plan = super::plan(&editor);
    let body = Body::born(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
        1,
        "sign/notebook/born".into(),
    )
    .unwrap();
    let mut session = BodyPlanningSession::prepare(
        &body,
        1,
        "sign/notebook/wake/1".into(),
        vec![resident(&plan)],
    )
    .unwrap();
    let mut empty = [0; 264];
    let len = TextDocument {
        revision: 0,
        text: b"",
    }
    .encode_into(&mut empty)
    .unwrap();
    let (edit, output) = play(
        &mut editor,
        &mut session,
        &inputs(&empty[..len], 0, initial.text),
    );
    assert_eq!(edit.terminal, TerminalDisposition::Completed);
    assert_eq!(output.len(), 1);
    let current = &output[0].bytes;
    assert_eq!(
        TextDocument::decode(current).unwrap(),
        TextDocument {
            revision: 1,
            text: bytes
        }
    );
    println!(
        "editor body={} terminal={:?}",
        body.body_id.as_str(),
        edit.terminal_sign.sign_id
    );

    let mut host = StdHost::new();
    let (listing, v) = list(&mut host, root);
    let mut create = install_create(
        &mut host,
        &listing,
        CreateGrant {
            parent: File::open(root).unwrap(),
            name: "copy",
            origin: body.body_id.as_str(),
            expected: current,
            text_bytes: bytes.len() as u32,
            reference_bytes: 116,
            worker_bytes: limits().worker_bytes,
            maximum_handles: 6,
        },
    )
    .unwrap();
    let p = create.plan(&host).unwrap();
    assert!(!format!("{p:?}").contains(root.to_str().unwrap()));
    let saved = create
        .run(&mut host, &p, current, &RunControl::default())
        .unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.destination.origin, body.body_id.as_str());
    assert_eq!(saved.destination.name, "copy");
    assert_eq!(saved.destination.scope.0, text(&v, "scope"));
    assert_eq!(saved.destination.listing_revision.0, text(&v, "revision"));
    let k = saved.report.kernel.as_ref().unwrap();
    assert_eq!(k.active_play.plan_id, p.plan_id);
    let terminal = saved
        .report
        .observations
        .iter()
        .find(|o| {
            o.active_play_id.as_ref() == Some(&k.active_play_id)
                && matches!(
                    o.kind,
                    ObservationKind::PlanTerminal {
                        disposition: TerminalDisposition::Completed
                    }
                )
        })
        .unwrap();
    for kind in [
        conduit_kernel::KernelEventKind::HostCallRequested,
        conduit_kernel::KernelEventKind::HostCallCompleted,
    ] {
        assert_eq!(k.kernel_sign.iter().filter(|e| e.kind == kind).count(), 1);
    }
    retire(&mut host);
    let readback = fs::read(root.join("copy")).unwrap();
    assert_eq!(Sha256::digest(&readback), Sha256::digest(initial.text));
    assert_eq!(readback, bytes);
    assert_eq!(fs::read(root.join("original")).unwrap(), bytes);
    assert_eq!(fs::read(root.join("other")).unwrap(), b"leave alone");
    println!("create source={} checked={} expanded={} plan={} play={} boot={} terminal={:?} destination={:?} document={} reference={:?} bytes={} sha256={:x}",p.source_document_id.as_str(),p.checked_plot_id.as_str(),p.expanded_plot_id.as_str(),p.plan_id.as_str(),k.active_play_id.as_str(),k.active_play.boot_id.as_str(),terminal.sign_id,saved.destination,saved.document_id,saved.reference,readback.len(),Sha256::digest(&readback));
    let mut fresh = StdHost::new();
    assert_ne!(fresh.advertisement().boot_id, k.active_play.boot_id);
    let copy = open(&mut fresh, root, "copy");
    assert!(saved.matches_reopened(&copy));
    assert_ne!(saved.document_id, copy.document_id);
    assert_ne!(
        saved.reference.reference().lifetime.version,
        copy.reference.reference().lifetime.version
    );
}
