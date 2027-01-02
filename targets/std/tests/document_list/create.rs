use super::fixture::plan_for;
use super::*;
use conduit_semantic_catalog::TextDocument;
use std::path::Path;

fn draft(revision: u64, text: &[u8]) -> Vec<u8> {
    let mut buf = vec![0; 264];
    let n = TextDocument { revision, text }
        .encode_into(&mut buf)
        .unwrap();
    buf.truncate(n);
    buf
}
fn grant<'a>(root: &Path, name: &'a str, expected: &'a [u8]) -> CreateGrant<'a> {
    CreateGrant {
        parent: File::open(root).unwrap(),
        name,
        origin: "ac1234",
        expected,
        text_bytes: 256,
        reference_bytes: 116,
        maximum_handles: 12,
        worker_bytes: limits().worker_bytes,
    }
}
fn setup(root: &Path) -> (StdHost, InstalledListing) {
    let mut host = StdHost::new();
    let list = install_list(&mut host, File::open(root).unwrap(), limits()).unwrap();
    let grant = host.native_source_planning_grant().unwrap();
    let selected = plan(
        &host,
        &checked(),
        std::slice::from_ref(grant),
        list.request.len() as u32,
        list.result_bytes,
    )
    .unwrap();
    let mut sink = Capture::default();
    list.run_checked(&mut host, &selected, &mut sink, &RunControl::default())
        .unwrap();
    assert!(sink.committed.is_some());
    (host, list)
}
fn plot() -> ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    startup
        .insert_value_kind_alias("Text", kind_id("value/text"))
        .unwrap();
    let mut profiles = ProfileCatalog::new();
    declare(&mut startup, &mut profiles).unwrap();
    let doc = check_syntax_document(
        &parse_syntax_document(include_str!(
            "../../../../proof/fixtures/plots/document-create.conduit"
        )),
        &startup,
    )
    .unwrap();
    expand_canonical_plot_for_authoring(&doc, "document-create", &profiles).unwrap()
}

#[test]
fn no_create_authority_from_listing_or_stale_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    fs::create_dir(&root).unwrap();
    let outside = tmp.path().join("untouched");
    fs::write(&outside, b"private").unwrap();
    fs::write(root.join("taken"), b"original").unwrap();
    symlink(&outside, root.join("link")).unwrap();
    let (mut host, l) = setup(&root);
    let before = host.advertisement().clone();
    let list_grant = host.native_source_planning_grant().unwrap().clone();
    assert!(plan_for(&host, &plot(), &[list_grant], 1536, 116, "created").is_err());
    let expected = draft(3, b"hello");
    for name in [
        "",
        ".",
        "..",
        "../untouched",
        "/root",
        "a/b",
        "a\\b",
        "nul\0",
        "bad\n",
        &"x".repeat(256),
    ] {
        assert!(matches!(
            install_create(&mut host, &l, grant(&root, name, &expected)),
            Err(OpenError::Create(CreateRefusal::InvalidName))
        ));
    }
    for name in ["taken", "link"] {
        assert!(matches!(
            install_create(&mut host, &l, grant(&root, name, &expected)),
            Err(OpenError::Create(CreateRefusal::Exists))
        ));
    }
    assert!(matches!(
        install_create(&mut host, &l, grant(tmp.path(), "copy", &expected)),
        Err(OpenError::Create(CreateRefusal::WrongRoot))
    ));
    let valid = || grant(&root, "copy", &expected);
    assert!(matches!(
        install_create(
            &mut host,
            &l,
            CreateGrant {
                maximum_handles: 5,
                ..valid()
            }
        ),
        Err(OpenError::Limit)
    ));
    assert!(matches!(
        install_create(
            &mut host,
            &l,
            CreateGrant {
                text_bytes: 4,
                ..valid()
            }
        ),
        Err(OpenError::Limit)
    ));
    assert!(matches!(
        install_create(
            &mut host,
            &l,
            CreateGrant {
                reference_bytes: 115,
                ..valid()
            }
        ),
        Err(OpenError::Pressure)
    ));
    assert!(matches!(
        install_create(
            &mut host,
            &l,
            CreateGrant {
                worker_bytes: 1,
                ..valid()
            }
        ),
        Err(OpenError::Limit)
    ));
    fs::write(root.join("change"), b"other").unwrap();
    assert!(matches!(
        install_create(&mut host, &l, valid()),
        Err(OpenError::Create(CreateRefusal::StaleScope))
    ));
    assert_eq!(&before, host.advertisement());
    retire(&mut host);
    assert!(matches!(
        install_create(&mut host, &l, valid()),
        Err(OpenError::Withdrawn)
    ));
    assert_eq!(fs::read(&outside).unwrap(), b"private");
    assert_eq!(fs::read(root.join("taken")).unwrap(), b"original");
    assert_eq!(fs::read_link(root.join("link")).unwrap(), outside);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
    assert!(!tmp.path().join("copy").exists());
}

#[test]
fn exact_revision_grant_and_full_fore_precede_any_effect() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (mut host, l) = setup(root);
    let draft_bytes = draft(2, b"today");
    let previous = host.native_source_planning_grant().unwrap().clone();
    let mut create = install_create(
        &mut host,
        &l,
        CreateGrant {
            text_bytes: 5,
            maximum_handles: 4,
            ..grant(root, "copy", &draft_bytes)
        },
    )
    .unwrap();
    let grant = host.native_source_planning_grant().unwrap().clone();
    assert_eq!(grant.host_call_contract_id.as_str(), CREATE_CALL);
    assert_ne!(previous.grant_id, grant.grant_id);
    let input = create.request().len() as u32;
    let plot = plot();
    assert!(plan_for(&host, &plot, &[], input, 116, "created").is_err());
    let mut wrong = grant.clone();
    wrong.grant_id = previous.grant_id;
    let forged = plan_for(&host, &plot, &[wrong], input, 116, "created").unwrap();
    let control = RunControl::default();
    assert!(matches!(
        create.run(&mut host, &forged, &draft_bytes, &control),
        Err(OpenError::Permission)
    ));
    for (i, o) in [(input - 1, 116), (input, 115)] {
        let short = plan_for(&host, &plot, std::slice::from_ref(&grant), i, o, "created").unwrap();
        assert!(matches!(
            create.run(&mut host, &short, &draft_bytes, &control),
            Err(OpenError::Pressure)
        ));
    }
    let plan = create.plan(&host).unwrap();
    for stale in [draft(1, b"today"), draft(2, b"other")] {
        assert!(matches!(
            create.run(&mut host, &plan, &stale, &control),
            Err(OpenError::Create(CreateRefusal::StaleEdit))
        ));
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    let saved = create
        .run(&mut host, &plan, &draft_bytes, &control)
        .unwrap();
    assert_eq!(saved.reference.encode().unwrap().len(), 116);
    assert_eq!(saved.reference.reference().extent.bytes, 5);
    assert_eq!(fs::read(root.join("copy")).unwrap(), b"today");
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    assert!(matches!(
        create.run(&mut host, &plan, &draft_bytes, &control),
        Err(OpenError::Replay)
    ));
    println!("request={input} reference=116 text=5; one-short request/result, wrong revision, wrong bytes and forged grant before effect; exact succeeded once");
    retire(&mut host);
}

#[test]
fn cancellation_replay_revocation_stale_root_and_raw_call_do_not_publish() {
    let expected = draft(1, b"example");
    for case in [
        "pre-cancel",
        "revoked",
        "raw",
        "competitor",
        "symlink",
        "scope",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        fs::create_dir(&root).unwrap();
        let outside = tmp.path().join("outside");
        fs::write(&outside, b"secret").unwrap();
        let target = root.join("copy");
        let (mut host, l) = setup(&root);
        let mut creator = install_create(&mut host, &l, grant(&root, "copy", &expected)).unwrap();
        let plan = creator.plan(&host).unwrap();
        let control = RunControl::default();
        match case {
            "revoked" => retire(&mut host),
            "raw" => {
                let mut sink = Capture::default();
                assert!(run(&mut host, &plan, creator.request(), &mut sink).is_err());
                assert!(sink.committed.is_none());
                retire(&mut host);
            }
            "pre-cancel" => {
                control
                    .request_stop(RunControlRequestId::new("stop-create").unwrap())
                    .unwrap();
            }
            "competitor" => fs::write(&target, b"competitor").unwrap(),
            "symlink" => symlink(&outside, &target).unwrap(),
            "scope" => fs::write(root.join("changed"), b"other").unwrap(),
            _ => unreachable!(),
        }
        let Err(reason) = creator.run(&mut host, &plan, &expected, &control) else {
            panic!("published: {case}")
        };
        println!("{case} => {reason:?}");
        match case {
            "pre-cancel" => assert!(matches!(reason, OpenError::Cancelled)),
            "revoked" | "raw" => assert!(matches!(reason, OpenError::Withdrawn)),
            _ => assert!(matches!(
                reason,
                OpenError::Create(CreateRefusal::StaleScope | CreateRefusal::Exists)
            )),
        }
        if host.native_source_planning_grant().is_some() {
            retire(&mut host)
        }
        match case {
            "competitor" => assert_eq!(fs::read(&target).unwrap(), b"competitor"),
            "symlink" => assert_eq!(fs::read_link(&target).unwrap(), outside),
            _ => assert!(!target.exists()),
        }
        assert_eq!(fs::read(&outside).unwrap(), b"secret");
        assert_eq!(
            fs::read_dir(&root).unwrap().count(),
            usize::from(matches!(case, "competitor" | "symlink" | "scope"))
        );
    }
}

#[test]
fn maximum_name_and_editor_text_are_one_atomic_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (mut host, l) = setup(root);
    let text = "é".repeat(128);
    let name = "d".repeat(255);
    let expected = draft(u64::MAX, text.as_bytes());
    let origin = "d".repeat(64);
    let mut create = install_create(
        &mut host,
        &l,
        CreateGrant {
            origin: &origin,
            ..grant(root, &name, &expected)
        },
    )
    .unwrap();
    let plan = create.plan(&host).unwrap();
    let saved = create
        .run(&mut host, &plan, &expected, &RunControl::default())
        .unwrap();
    assert_eq!(fs::read(root.join(&name)).unwrap(), text.as_bytes());
    assert_eq!(saved.revision, u64::MAX);
    println!(
        "max bounds: name=255 content=256 canonical request={}",
        create.request().len()
    );
    retire(&mut host);
}

#[test]
fn current_owner_and_generation_are_required_even_for_the_same_root() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let expected = draft(1, b"today");
    let (mut a, first) = setup(root);
    let (mut b, second) = setup(root);
    let issue = || grant(root, "copy", &expected);
    assert!(matches!(
        install_create(&mut b, &first, issue()),
        Err(OpenError::Withdrawn)
    ));
    let mut create = install_create(&mut a, &first, issue()).unwrap();
    let stale = create.plan(&a).unwrap();
    let mut other = install_create(&mut b, &second, issue()).unwrap();
    let control = RunControl::default();
    assert!(matches!(
        create.run(&mut b, &stale, &expected, &control),
        Err(OpenError::Withdrawn)
    ));
    assert!(other.run(&mut b, &stale, &expected, &control).is_err());
    assert!(!root.join("copy").exists());
    retire(&mut a);
    retire(&mut b);
}
