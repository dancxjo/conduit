//! Linux installed List through the actual checked Plot and native Source slot.
#![cfg(target_os = "linux")]
use conduit_core::*;
use conduit_planner::*;
use conduit_plot::*;
use conduit_std_host::{
    scoped_namespace::{documents::*, NamespaceRefusal, LIST_CALL},
    *,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    os::unix::fs::{symlink, PermissionsExt},
    time::{Duration, Instant},
};

const SOURCE: &str = include_str!("../../../plots/document-list/main.conduit");
fn limits() -> ListLimits {
    ListLimits {
        entries: 8,
        name_bytes: 256,
        result_bytes: MAX_OUTPUT,
        worker_bytes: 3 * 1024 * 1024,
    }
}
fn checked() -> ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    declare(&mut startup, &mut profiles).unwrap();
    let doc = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    expand_canonical_plot_for_authoring(&doc, "document-list", &profiles).unwrap()
}
fn plan(
    host: &StdHost,
    plot: &ExpandedAuthoringPlot,
    grants: &[AuthorityGrant],
    input: u32,
    output: u32,
) -> Result<Plan, String> {
    let hosts = [host.advertisement().clone()];
    let placements =
        default_expanded_placements(&plot.expanded, &hosts).map_err(|e| format!("{e:?}"))?;
    let limits = [
        (PortDirection::Input, "request", input),
        (PortDirection::Output, "listing", output),
    ]
    .into_iter()
    .map(|(direction, id, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: id.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    plan_expanded_authoring_with_options(
        plot,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: input.max(output),
            authority_grants: grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .map_err(|e| format!("{e:?}"))
}
#[derive(Default)]
struct Capture {
    committed: Option<(ActivePlayIdentity, ExternalForeDelivery)>,
    full: bool,
}
impl ExternalForeOutputAdapter for Capture {
    fn deliver(&mut self, _: ExternalForeDelivery) -> Result<(), String> {
        panic!("missing commit witness")
    }
    fn deliver_committed(
        &mut self,
        w: CommittedForeValue<'_>,
        v: ExternalForeDelivery,
    ) -> Result<(), String> {
        if self.full {
            return Err("listing consumer full".into());
        }
        assert_eq!(v.front_port_id.as_str(), "listing");
        assert_eq!(w.sequence(), 0);
        assert_eq!(w.bytes(), v.bytes.as_ref());
        assert_eq!(w.scope().fore.front_port_id, v.front_port_id);
        assert!(self
            .committed
            .replace((w.scope().play.clone(), v))
            .is_none());
        Ok(())
    }
}
fn run(
    host: &mut StdHost,
    plan: &Plan,
    request: &[u8],
    capture: &mut Capture,
) -> Result<StdRunReport, String> {
    host.run_external_plot_to(
        plan.fragments[0].clone(),
        &[ExternalForeInput {
            front_port_id: "request".into(),
            track: ConnectionTrack::Payload,
            bytes: request.to_vec(),
        }],
        capture,
        &mut std::io::sink(),
        &mut ThreadTimer,
    )
}
fn field<'a>(v: &'a StructuredInfoValue, key: &str) -> &'a StructuredInfoValue {
    let StructuredInfoValueShape::Record(fields) = v.shape() else {
        panic!("expected record")
    };
    fields.iter().find(|f| f.name() == key).unwrap().value()
}
fn text<'a>(v: &'a StructuredInfoValue, key: &str) -> &'a str {
    let StructuredInfoValueShape::Leaf(bytes) = field(v, key).shape() else {
        panic!("expected text")
    };
    std::str::from_utf8(bytes).unwrap()
}
fn retire(host: &mut StdHost) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match host.retire_native_source_worker() {
            Ok(source) => {
                assert!(source.provider.is_some());
                break;
            }
            Err(e) => {
                assert!(Instant::now() < deadline, "{e}");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    assert!(host.native_source_planning_grant().is_none());
    assert!(host.native_source_worker_inspection().is_none());
}
#[test]
fn selected_metadata_reaches_a_committed_fore_and_withdrawal_revokes_old_plans() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("selected");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("zeta"), "private-synthetic-content").unwrap();

    fs::write(root.join("alpha"), "alpha-bytes").unwrap();
    let outside = tmp.path().join("outside");
    fs::write(&outside, "outside-secret").unwrap();
    symlink(&outside, root.join("escape")).unwrap();
    let unreadable = root.join("zeta");
    // Register while readable. Linux checks read permission when adding a
    // watch, which stays attached to the inode after chmod and rename.
    let mut watch = watch_files(&[unreadable.clone(), root.join("alpha"), outside.clone()]);
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    // The ordinary unprivileged runner can see metadata but cannot read contents.
    // SAFETY: geteuid has no pointer or memory arguments.
    if unsafe { libc::geteuid() } != 0 {
        assert_eq!(
            File::open(&unreadable).unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
    let fd = File::open(&root).unwrap();
    let moved = tmp.path().join("moved");
    fs::rename(&root, &moved).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("decoy"), "not selected").unwrap();
    let mut host = StdHost::new();
    let plot = checked();
    assert!(plan(&host, &plot, &[], 1536, MAX_OUTPUT).is_err());
    let listing = install_list(&mut host, fd, limits()).unwrap();
    let installed = host.advertisement().clone();
    assert!(matches!(
        install_list(&mut host, File::open(&root).unwrap(), limits()),
        Err(ListError::Installation(_))
    ));
    assert_eq!(host.advertisement(), &installed);
    let bytes = listing.result_bytes;
    let input = listing.request.len() as u32;
    let grant = host.native_source_planning_grant().unwrap().clone();
    let other = StdHost::new_with_config(StdHostConfig {
        host_id: "host/no-documents".into(),
        boot_id: "boot/no-documents".into(),
        offer_generation: OfferGeneration(1),
    });
    assert!(other.native_source_planning_grant().is_none());
    let absent = plan(&other, &plot, std::slice::from_ref(&grant), input, bytes).unwrap_err();
    assert!(absent.contains("UnknownCapability"), "{absent}");
    assert_eq!(grant.host_call_contract_id.as_str(), LIST_CALL);
    assert!(plan(&host, &plot, &[], input, bytes).is_err());
    let mut forged = grant.clone();
    forged.grant_id = "wrong-owner".into();
    let unowned = plan(&host, &plot, &[forged], input, bytes).unwrap();
    let mut sink = Capture::default();
    let Err(reason) = run(&mut host, &unowned, &listing.request, &mut sink) else {
        panic!("forged grant accepted")
    };
    println!("wrong grant: {reason}");
    assert!(reason.contains("grant"));
    assert!(sink.committed.is_none());
    let current = plan(&host, &plot, std::slice::from_ref(&grant), input, bytes).unwrap();
    assert!(verify_plan(&current));
    assert!(!format!("{current:?}").contains(tmp.path().to_str().unwrap()));
    let report = listing
        .run_checked(&mut host, &current, &mut sink, &RunControl::default())
        .unwrap();
    let (play, delivery) = sink.committed.unwrap();
    let kernel = report.kernel.unwrap();
    assert_eq!(play, kernel.active_play);
    assert_eq!(play.plan_id, current.plan_id);
    assert_eq!(
        kernel.value_allocation_capacity_before,
        kernel.value_allocation_capacity_after
    );
    for kind in [
        conduit_kernel::KernelEventKind::HostCallRequested,
        conduit_kernel::KernelEventKind::HostCallCompleted,
    ] {
        assert!(kernel.kernel_sign.iter().any(|e| e.kind == kind));
    }
    let terminal = report
        .observations
        .iter()
        .find(|o| {
            matches!(
                o.kind,
                ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Completed
                }
            )
        })
        .unwrap();
    assert_eq!(terminal.active_play_id.as_ref(), Some(&play.active_play_id));
    let wire: &[u8] = delivery.bytes.as_ref();
    assert_eq!(wire.len(), bytes as usize);
    for secret in [
        tmp.path().to_str().unwrap(),
        "private-synthetic-content",
        "alpha-bytes",
        "outside-secret",
        "decoy",
    ] {
        assert!(!wire.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }
    let mut again = Capture::default();
    run(&mut host, &current, &listing.request, &mut again).unwrap();
    let (next_play, repeated) = again.committed.unwrap();
    assert_ne!(next_play.active_play_id, play.active_play_id);
    assert_eq!(repeated.bytes.as_ref(), wire);
    println!(
        "expanded={} repeat_play={} same wire, capacity={:?} events={:?}",
        current.expanded_plot_id.as_str(),
        next_play.active_play_id.as_str(),
        kernel.value_allocation_capacity_after,
        kernel.kernel_sign
    );
    let value = StructuredInfoValue::from_canonical_bytes(wire).unwrap();
    let request = StructuredInfoValue::from_canonical_bytes(&listing.request).unwrap();
    for key in ["scope", "revision"] {
        assert_eq!(text(&value, key), text(&request, key));
    }
    assert_ne!(text(&value, "scope"), text(&value, "revision"));
    let StructuredInfoValueShape::Collection(members) = field(&value, "members").shape() else {
        panic!("entries")
    };
    let rows: Vec<_> = members
        .iter()
        .map(|entry| {
            let StructuredInfoValueShape::Variant { tag, .. } = field(entry, "observed").shape()
            else {
                panic!("kind")
            };
            (text(entry, "name"), tag, text(entry, "entry"))
        })
        .collect();
    assert_eq!(
        rows.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(),
        [
            ("alpha", "regular"),
            ("escape", "link"),
            ("zeta", "regular")
        ]
    );
    assert!(rows
        .iter()
        .enumerate()
        .all(|(i, r)| !r.2.is_empty() && rows[..i].iter().all(|p| p.2 != r.2)));
    println!("source={} checked={} plan={} play={} sign={} host={} boot={} scope={} revision={} bytes={bytes} rows={rows:?}",current.source_document_id.as_str(),current.checked_plot_id.as_str(),current.plan_id.as_str(),play.active_play_id.as_str(),terminal.sign_id.as_str(),play.host_id.as_str(),play.boot_id.as_str(),text(&value,"scope"),text(&value,"revision"));
    retire(&mut host);
    assert!(host.advertisement().offer_generation.0 > installed.offer_generation.0);
    assert!(plan(&host, &plot, &[grant], input, bytes).is_err());
    let mut refused = Capture::default();
    assert!(matches!(
        listing.run_checked(&mut host, &current, &mut refused, &RunControl::default()),
        Err(ListError::Unavailable)
    ));
    assert!(refused.committed.is_none());
    let mut next_boot = StdHost::new_with_config(StdHostConfig {
        host_id: play.host_id.clone(),
        boot_id: "boot/document-list-next".into(),
        offer_generation: OfferGeneration(1),
    });
    assert_ne!(next_boot.advertisement().boot_id, play.boot_id);
    let next_listing = install_list(&mut next_boot, File::open(&moved).unwrap(), limits()).unwrap();
    assert!(matches!(
        listing.run_checked(
            &mut next_boot,
            &current,
            &mut refused,
            &RunControl::default()
        ),
        Err(ListError::Unavailable)
    ));
    assert!(matches!(
        next_listing.run_checked(
            &mut next_boot,
            &current,
            &mut refused,
            &RunControl::default()
        ),
        Err(ListError::InvalidPlan)
    ));
    assert!(refused.committed.is_none());
    retire(&mut next_boot);
    let short = ListLimits {
        result_bytes: bytes - 1,
        ..limits()
    };
    assert!(matches!(
        install_list(&mut host, File::open(&moved).unwrap(), short),
        Err(ListError::ByteBound)
    ));
    assert!(host.native_source_planning_grant().is_none());
    let fresh = install_list(
        &mut host,
        File::open(&moved).unwrap(),
        ListLimits {
            result_bytes: bytes,
            ..limits()
        },
    )
    .unwrap();
    assert_ne!(fresh.request, listing.request);
    assert_eq!(fresh.result_bytes, bytes);
    let new = plan(
        &host,
        &plot,
        &[host.native_source_planning_grant().unwrap().clone()],
        input,
        bytes,
    )
    .unwrap();
    assert!(run(&mut host, &current, &listing.request, &mut refused).is_err());
    let mut accepted = Capture::default();
    run(&mut host, &new, &fresh.request, &mut accepted).unwrap();
    assert_eq!(accepted.committed.unwrap().1.bytes.len(), bytes as usize);
    let Err(reason) = run(&mut host, &new, &listing.request, &mut refused) else {
        panic!("previous request accepted")
    };
    assert!(reason.contains("Provider"), "{reason}");
    println!("stale request: {reason}");
    assert!(refused.committed.is_none());
    retire(&mut host);
    use std::io::Read;
    let mut events = [0; 512];
    assert_eq!(
        watch.read(&mut events).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(fs::read(outside).unwrap(), b"outside-secret");
    assert!(watch.read(&mut events).unwrap() > 0);
    println!("child opens/accesses=0 including symlink target, positive watch control passed. exact={bytes}, refused={}, fresh generation committed, stale Plan and request refused",bytes-1);
}

// Observe opens as well as reads, including a follow of the outside link.
// O_PATH identity acquisition does not open an inode for content access.
fn watch_files(files: &[std::path::PathBuf]) -> File {
    use std::os::fd::FromRawFd;
    // SAFETY: on success the fresh descriptor is transferred once to File.
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    assert!(fd >= 0);
    let watch = unsafe { File::from_raw_fd(fd) };
    for path in files {
        let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: watch owns fd and name is a valid C string for the call.
        assert!(
            unsafe { libc::inotify_add_watch(fd, name.as_ptr(), libc::IN_OPEN | libc::IN_ACCESS) }
                >= 0
        );
    }
    watch
}

#[path = "document_list/refusals.rs"]
mod refusals;
