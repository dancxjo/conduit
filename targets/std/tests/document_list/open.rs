use super::fixture::plan_for;
use super::*;
use conduit_semantic_catalog::TextDocument;
use conduit_std_host::scoped_namespace::OPEN_CALL;
use std::io::Read;

const NOTE: &str = "résumé 🦀";
struct Listed {
    tmp: tempfile::TempDir,
    host: StdHost,
    list: InstalledListing,
    value: StructuredInfoValue,
    grant: AuthorityGrant,
}
impl Listed {
    fn new() -> Self {
        Self::with_content(NOTE.as_bytes())
    }
    fn with_content(content: &[u8]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("note"), content).unwrap();
        fs::write(root.join("other"), "private").unwrap();
        fs::write(tmp.path().join("outside"), "outside").unwrap();
        symlink(tmp.path().join("outside"), root.join("link")).unwrap();
        let mut host = StdHost::new();
        let list = install_list(&mut host, File::open(&root).unwrap(), limits()).unwrap();
        let grant = host.native_source_planning_grant().unwrap().clone();
        let selected = plan(
            &host,
            &checked(),
            std::slice::from_ref(&grant),
            list.request.len() as u32,
            list.result_bytes,
        )
        .unwrap();
        let mut sink = Capture::default();
        list.run_checked(&mut host, &selected, &mut sink, &RunControl::default())
            .unwrap();
        let (play, delivery) = sink.committed.unwrap();
        let value = StructuredInfoValue::from_canonical_bytes(&delivery.bytes).unwrap();
        println!(
            "List plan={} play={} scope={} revision={}",
            selected.plan_id.as_str(),
            play.active_play_id.as_str(),
            text(&value, "scope"),
            text(&value, "revision")
        );
        Self {
            tmp,
            host,
            list,
            value,
            grant,
        }
    }
    fn path(&self) -> std::path::PathBuf {
        self.tmp.path().join("root/note")
    }
    fn authorize(&mut self) -> InstalledOpen {
        let file = File::open(self.path()).unwrap();
        install_open(
            &mut self.host,
            &self.list,
            selection(&self.value, "note"),
            file,
            bounds(),
        )
        .unwrap()
    }
}
fn bounds() -> OpenLimits {
    OpenLimits {
        text_bytes: NOTE.len() as u32,
        worker_bytes: limits().worker_bytes,
        reference_bytes: 116,
    }
}
fn selection<'a>(value: &'a StructuredInfoValue, name: &'a str) -> Selection<'a> {
    let StructuredInfoValueShape::Collection(members) = field(value, "members").shape() else {
        panic!()
    };
    let member = members.iter().find(|m| text(m, "name") == name).unwrap();
    Selection {
        scope: text(value, "scope"),
        revision: text(value, "revision"),
        entry: text(member, "entry"),
        name,
    }
}
fn open_plot() -> ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    startup
        .insert_value_kind_alias("Text", kind_id("value/text"))
        .unwrap();
    let mut profiles = ProfileCatalog::new();
    declare(&mut startup, &mut profiles).unwrap();
    let doc = check_syntax_document(
        &parse_syntax_document(include_str!(
            "../../../../proof/fixtures/plots/document-open.conduit"
        )),
        &startup,
    )
    .unwrap();
    expand_canonical_plot_for_authoring(&doc, "document-open", &profiles).unwrap()
}
fn selected(host: &StdHost, open: &InstalledOpen) -> Plan {
    plan_for(
        host,
        &open_plot(),
        &[host.native_source_planning_grant().unwrap().clone()],
        open.request().len() as u32,
        open.reference_bytes(),
        "opened",
    )
    .unwrap()
}
fn quiet(watch: &mut File) {
    assert_eq!(
        watch.read(&mut [0; 512]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn selected_entry_commits_one_immutable_editor_generation() {
    let mut l = Listed::new();
    assert!(plan_for(
        &l.host,
        &open_plot(),
        std::slice::from_ref(&l.grant),
        1536,
        116,
        "opened"
    )
    .is_err());
    let mut open = l.authorize();
    let grant = l.host.native_source_planning_grant().unwrap().clone();
    assert_ne!(grant.grant_id, l.grant.grant_id);
    assert_eq!(grant.host_call_contract_id.as_str(), OPEN_CALL);
    let input = open.request().len() as u32;
    let output = open.reference_bytes();
    let mut watch = watch_files(&[l.path()]);
    let control = RunControl::default();
    assert!(plan_for(&l.host, &open_plot(), &[], input, output, "opened").is_err());
    let mut wrong = grant.clone();
    wrong.grant_id = l.grant.grant_id.clone();
    let forged = plan_for(&l.host, &open_plot(), &[wrong], input, output, "opened").unwrap();
    assert!(matches!(
        open.run(&mut l.host, &forged, &control),
        Err(OpenError::Permission)
    ));
    let short = plan_for(&l.host, &open_plot(), &[grant], input, output - 1, "opened").unwrap();
    assert!(matches!(
        open.run(&mut l.host, &short, &control),
        Err(OpenError::Pressure)
    ));
    quiet(&mut watch);
    let p = selected(&l.host, &open);
    assert!(!format!("{p:?}").contains(l.tmp.path().to_str().unwrap()));
    let opened = open.run(&mut l.host, &p, &control).unwrap();
    println!(
        "document={} initial={NOTE:?} terminal={:?}",
        opened.document_id,
        opened
            .report
            .observations
            .iter()
            .find(|o| matches!(o.kind, ObservationKind::PlanTerminal { .. }))
            .unwrap()
            .sign_id
    );
    let kernel = opened.report.kernel.as_ref().unwrap();
    assert_eq!(kernel.active_play.plan_id, p.plan_id);
    for kind in [
        conduit_kernel::KernelEventKind::HostCallRequested,
        conduit_kernel::KernelEventKind::HostCallCompleted,
    ] {
        assert_eq!(
            kernel.kernel_sign.iter().filter(|e| e.kind == kind).count(),
            1
        )
    }
    assert_eq!(opened.reference.encode().unwrap().len(), output as usize);
    assert_eq!(opened.reference.reference().extent.bytes, NOTE.len() as u64);
    assert!(watch.read(&mut [0; 512]).unwrap() > 0);
    assert!(matches!(
        open.run(&mut l.host, &p, &control),
        Err(OpenError::Replay)
    ));
    quiet(&mut watch);
    println!("Open entry={} source={} checked={} expanded={} plan={} play={} host={} boot={} short={} exact={} DATA={:?} events={:?}",selection(&l.value,"note").entry,p.source_document_id.as_str(),p.checked_plot_id.as_str(),p.expanded_plot_id.as_str(),p.plan_id.as_str(),kernel.active_play_id.as_str(),kernel.active_play.host_id.as_str(),kernel.active_play.boot_id.as_str(),output-1,output,opened.reference,kernel.kernel_sign);
    retire(&mut l.host);
    assert!(matches!(
        open.run(&mut l.host, &p, &control),
        Err(OpenError::Withdrawn)
    ));
    fs::write(l.path(), "later").unwrap();
    assert_eq!(
        TextDocument::decode(opened.document()).unwrap().text,
        NOTE.as_bytes()
    );
}
#[test]
fn permission_generation_name_and_capacity_fail_closed() {
    use std::os::unix::fs::OpenOptionsExt;
    let mut l = Listed::new();
    let path = l.path();
    let file = File::open(&path).unwrap();
    let wrong = File::open(l.tmp.path().join("outside")).unwrap();
    let identity = File::options()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(&path)
        .unwrap();
    let mut watch = watch_files(&[path, l.tmp.path().join("outside")]);
    let pick = || selection(&l.value, "note");
    let mut attempt = |s, f, b| install_open(&mut l.host, &l.list, s, f, b);
    let fd = || file.try_clone().unwrap();
    assert!(matches!(
        attempt(pick(), identity, bounds()),
        Err(OpenError::Permission)
    ));
    assert!(matches!(
        attempt(pick(), wrong, bounds()),
        Err(OpenError::Membership(NamespaceRefusal::ChangedEntry))
    ));
    assert!(matches!(
        attempt(
            Selection {
                revision: "foreign",
                ..pick()
            },
            fd(),
            bounds()
        ),
        Err(OpenError::ForeignGeneration)
    ));
    assert!(matches!(
        attempt(
            Selection {
                scope: "other",
                ..pick()
            },
            fd(),
            bounds()
        ),
        Err(OpenError::ForeignGeneration)
    ));
    assert!(matches!(
        attempt(
            Selection {
                entry: "missing",
                ..pick()
            },
            fd(),
            bounds()
        ),
        Err(OpenError::UnknownEntry)
    ));
    for name in ["other", "../outside", "/outside", ""] {
        assert!(matches!(
            attempt(Selection { name, ..pick() }, fd(), bounds()),
            Err(OpenError::WrongName)
        ));
    }
    assert!(matches!(
        attempt(selection(&l.value, "link"), fd(), bounds()),
        Err(OpenError::Membership(NamespaceRefusal::NotRegularFile))
    ));
    assert!(matches!(
        attempt(
            pick(),
            fd(),
            OpenLimits {
                text_bytes: NOTE.len() as u32 - 1,
                ..bounds()
            }
        ),
        Err(OpenError::Limit)
    ));
    assert!(matches!(
        attempt(
            pick(),
            fd(),
            OpenLimits {
                worker_bytes: 1,
                ..bounds()
            }
        ),
        Err(OpenError::Limit)
    ));
    assert!(matches!(
        attempt(
            pick(),
            fd(),
            OpenLimits {
                reference_bytes: 115,
                ..bounds()
            }
        ),
        Err(OpenError::Pressure)
    ));
    assert_eq!(l.host.native_source_planning_grant(), Some(&l.grant));
    retire(&mut l.host);
    assert!(matches!(
        install_open(&mut l.host, &l.list, pick(), fd(), bounds()),
        Err(OpenError::Withdrawn)
    ));
    quiet(&mut watch);
    println!("O_PATH, wrong readable inode, foreign revision/scope, entry, name, link, owner byte/worker/reference limits and retired List refused without content access");
}

#[test]
fn changed_between_grant_and_dispatch_never_reads_either_file() {
    for mutation in [
        "rename",
        "replacement",
        "unlink",
        "symlink",
        "same-size",
        "hard-link",
    ] {
        let mut l = Listed::new();
        let mut open = l.authorize();
        let p = open.plan(&l.host).unwrap();
        let path = l.path();
        let outside = l.tmp.path().join("outside");
        let mut watch = watch_files(&[path.clone(), outside.clone(), path.with_file_name("other")]);
        let other = l.tmp.path().join("moved");
        match mutation {
            "rename" => fs::rename(&path, other).unwrap(),
            "replacement" => fs::rename(path.with_file_name("other"), &path).unwrap(),
            "unlink" => fs::remove_file(&path).unwrap(),
            "symlink" => {
                fs::remove_file(&path).unwrap();
                symlink(&outside, &path).unwrap();
            }
            "same-size" => {
                // Force a distinct mtime without opening another descriptor for reading.
                let file = File::options().write(true).open(&path).unwrap();
                std::os::unix::fs::FileExt::write_all_at(&file, &[120; NOTE.len()], 0).unwrap();
                file.set_modified(std::time::SystemTime::UNIX_EPOCH)
                    .unwrap();
                assert!(watch.read(&mut [0; 512]).unwrap() > 0);
            }
            "hard-link" => fs::hard_link(&path, other).unwrap(),
            _ => unreachable!(),
        }
        assert!(
            matches!(
                open.run(&mut l.host, &p, &RunControl::default()),
                Err(OpenError::Changed)
            ),
            "{mutation}"
        );
        quiet(&mut watch);
        retire(&mut l.host);
        println!("after grant {mutation} => Changed, no content access");
    }
}

#[test]
fn pre_cancel_and_withdrawal_do_not_read() {
    for cancel in [true, false] {
        let mut l = Listed::new();
        let mut open = l.authorize();
        let plan = open.plan(&l.host).unwrap();
        let control = RunControl::default();
        let mut watch = watch_files(&[l.path()]);
        if cancel {
            control
                .request_stop(RunControlRequestId::new("cancel-open").unwrap())
                .unwrap();
            let Err(reason) = open.run(&mut l.host, &plan, &control) else {
                panic!("cancelled Open committed")
            };
            println!("pre-cancel {reason:?}");
            assert!(matches!(reason, OpenError::Cancelled));
        }
        retire(&mut l.host);
        assert!(matches!(
            open.run(&mut l.host, &plan, &control),
            Err(OpenError::Withdrawn)
        ));
        quiet(&mut watch);
    }
}

#[test]
fn invalid_text_publishes_nothing_and_imports_have_distinct_versions() {
    let mut invalid = Listed::with_content(&[0xff]);
    let mut open = invalid.authorize();
    let plan = open.plan(&invalid.host).unwrap();
    assert!(matches!(
        open.run(&mut invalid.host, &plan, &RunControl::default()),
        Err(OpenError::InvalidText)
    ));
    retire(&mut invalid.host);
    let import = || {
        let mut l = Listed::new();
        let mut open = l.authorize();
        let plan = open.plan(&l.host).unwrap();
        let result = open
            .run(&mut l.host, &plan, &RunControl::default())
            .unwrap();
        retire(&mut l.host);
        result
    };
    let first = import();
    let second = import();
    assert_ne!(first.document_id, second.document_id);
    let a = first.reference.reference();
    let b = second.reference.reference();
    assert_eq!(a.identity, b.identity);
    assert_ne!(a.lifetime.version, b.lifetime.version);
    println!(
        "equal text, distinct import IDs and DATA versions: {:?}, {:?}",
        first.document_id, second.document_id
    );
}

#[test]
fn exact_plan_and_request_cannot_arm_the_reader() {
    let mut l = Listed::new();
    let open = l.authorize();
    let plan = open.plan(&l.host).unwrap();
    let mut watch = watch_files(&[l.path()]);
    let mut sink = Capture::default();
    let Err(error) = run(&mut l.host, &plan, open.request(), &mut sink) else {
        panic!("raw dispatch armed the reader")
    };
    assert!(error.contains("Provider"), "{error}");
    assert!(sink.committed.is_none());
    quiet(&mut watch);
    retire(&mut l.host);
}

#[test]
fn another_live_owner_cannot_install_or_dispatch_the_selection() {
    let mut a = Listed::new();
    let mut b = Listed::new();
    let file = File::open(a.path()).unwrap();
    let mut watch = watch_files(&[a.path(), b.path()]);
    assert!(matches!(
        install_open(
            &mut b.host,
            &a.list,
            selection(&a.value, "note"),
            file,
            bounds()
        ),
        Err(OpenError::Withdrawn)
    ));
    assert_eq!(b.host.native_source_planning_grant(), Some(&b.grant));
    quiet(&mut watch);
    let mut open = a.authorize();
    let other = b.authorize();
    let plan = open.plan(&a.host).unwrap();
    assert!(other.plan(&a.host).is_err());
    let mut dispatch_watch = watch_files(&[a.path(), b.path()]);
    assert!(matches!(
        open.run(&mut b.host, &plan, &RunControl::default()),
        Err(OpenError::Withdrawn)
    ));
    quiet(&mut dispatch_watch);
    retire(&mut a.host);
    retire(&mut b.host);
}
