use super::*;
#[test]
fn ceilings_and_unsupported_names_refuse_before_advertisement() {
    use std::os::unix::ffi::OsStrExt;
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    fs::write(dir.join("abcd"), b"").unwrap();
    fs::write(dir.join("efgh"), b"").unwrap();
    let mut owner = StdHost::new();
    let before = owner.advertisement().clone();
    let mut attempt = |limits| install_list(&mut owner, File::open(dir).unwrap(), limits);
    assert!(matches!(
        attempt(ListLimits {
            entries: 1,
            ..limits()
        }),
        Err(ListError::Directory(NamespaceRefusal::EntryBound))
    ));
    assert!(matches!(
        attempt(ListLimits {
            name_bytes: 7,
            ..limits()
        }),
        Err(ListError::Directory(NamespaceRefusal::NameBound))
    ));
    assert!(matches!(
        attempt(ListLimits {
            worker_bytes: 1,
            ..limits()
        }),
        Err(ListError::InvalidLimits)
    ));
    fs::write(dir.join("a\\b"), b"").unwrap();
    assert!(matches!(attempt(limits()), Err(ListError::InvalidName)));
    fs::write(dir.join(std::ffi::OsStr::from_bytes(b"\xff")), b"").unwrap();
    assert!(matches!(
        attempt(limits()),
        Err(ListError::Directory(NamespaceRefusal::UnsupportedName))
    ));
    assert_eq!(owner.advertisement(), &before);
    assert!(owner.native_source_worker_inspection().is_none());
}

#[test]
fn downstream_refusal_and_cancellation_publish_no_partial_listing() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("note"), b"private").unwrap();
    let mut host = StdHost::new();
    let selection = install_list(&mut host, File::open(folder.path()).unwrap(), limits()).unwrap();
    let observation = host.native_source_worker_inspection().unwrap();
    assert!(observation.idle_backing_is_reserved);
    println!("reserved worker {observation:?}");
    let plot = checked();
    let grant = host.native_source_planning_grant().unwrap().clone();
    let request = selection.request;
    let selected = plan(
        &host,
        &plot,
        &[grant],
        request.len() as u32,
        selection.result_bytes,
    )
    .unwrap();
    let control = RunControl::default();
    control
        .request_stop(RunControlRequestId::new("list-stop").unwrap())
        .unwrap();
    let mut refused = Capture {
        full: true,
        ..Default::default()
    };
    let report = host
        .run_external_plot_controlled_to(
            selected.fragments[0].clone(),
            &[ExternalForeInput {
                front_port_id: "request".into(),
                track: ConnectionTrack::Payload,
                bytes: request.to_vec(),
            }],
            &mut refused,
            &mut std::io::sink(),
            &mut ThreadTimer,
            &control,
        )
        .unwrap();
    assert!(report
        .kernel
        .unwrap()
        .kernel_sign
        .iter()
        .all(|e| e.kind != conduit_kernel::KernelEventKind::HostCallRequested));
    assert!(refused.committed.is_none());
    let Err(reason) = run(&mut host, &selected, &request, &mut refused) else {
        panic!("consumer pressure acknowledged")
    };
    assert!(reason.contains("listing consumer full"), "{reason}");
    assert!(refused.committed.is_none());
    retire(&mut host);
}

#[test]
fn short_fore_cannot_publish_a_partial_listing() {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..8 {
        fs::create_dir(tmp.path().join(format!("{i}{}", "x".repeat(254)))).unwrap();
    }
    let mut owner = StdHost::new();
    let listing = install_list(
        &mut owner,
        File::open(tmp.path()).unwrap(),
        ListLimits {
            name_bytes: 2040,
            ..limits()
        },
    )
    .unwrap();
    let grant = owner.native_source_planning_grant().unwrap().clone();
    let plot = checked();
    let input = listing.request.len() as u32;
    let bytes = listing.result_bytes;
    let mut sink = Capture::default();
    let short = plan(
        &owner,
        &plot,
        std::slice::from_ref(&grant),
        input,
        bytes - 1,
    )
    .and_then(|p| run(&mut owner, &p, &listing.request, &mut sink).map(|_| ()));
    assert!(sink.committed.is_none());
    println!(
        "eight 255-byte names, result={bytes}, short Fore refusal={}",
        short.unwrap_err()
    );
    let exact = plan(&owner, &plot, &[grant], input, bytes).unwrap();
    run(&mut owner, &exact, &listing.request, &mut sink).unwrap();
    assert_eq!(sink.committed.unwrap().1.bytes.len(), bytes as usize);
    retire(&mut owner);
}

#[test]
fn syntactically_valid_traversal_is_never_a_selector() {
    let temp = tempfile::tempdir().unwrap();
    let mut owner = StdHost::new();
    let listing = install_list(&mut owner, File::open(temp.path()).unwrap(), limits()).unwrap();
    let grant = owner.native_source_planning_grant().unwrap().clone();
    let selected = plan(
        &owner,
        &checked(),
        &[grant],
        listing.request.len() as u32,
        listing.result_bytes,
    )
    .unwrap();
    let mut request = listing.request;
    let value = StructuredInfoValue::from_canonical_bytes(&request).unwrap();
    let scope = text(&value, "scope").as_bytes();
    let index = request
        .windows(scope.len())
        .position(|w| w == scope)
        .unwrap();
    request[index..index + 3].copy_from_slice(b"../");
    let changed = StructuredInfoValue::from_canonical_bytes(&request).unwrap();
    assert!(text(&changed, "scope").starts_with("../"));
    let mut sink = Capture::default();
    let Err(reason) = run(&mut owner, &selected, &request, &mut sink) else {
        panic!("traversal accepted")
    };
    assert!(reason.contains("Provider"), "{reason}");
    println!("selector traversal: {reason}");
    assert!(sink.committed.is_none());
    retire(&mut owner);
}
