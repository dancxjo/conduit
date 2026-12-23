//! Checked owner IMAGE and the ordinary Source-check Plot share one Boot.
use super::*;
#[path = "inspection.rs"]
mod inspection;
use conduit::source_check_worker::{prepare_provider, SelectedSourceCheckScope};
use conduit_body::{
    Body, BodyBiographyEvidence, BodyMembership, BodyPlan, BodyPlotPlan, ResidentPlot,
};
use conduit_core::{AuthorityGrant, ConnectionTrack, OfferGeneration, PortDirection};
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, BodyRunRequest, CommittedBodyStartup},
    source_check::PreparedSourceChecker,
    ExternalForeDelivery, ExternalForeInput, ImageImmediateSource, RunControl, StdHost,
    StdHostConfig, ThreadTimer,
};
use conduit_std_offers::{ambient_clock_source_offer, SOURCE_CHECK_KIND};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
};

const CHECK: &str = include_str!("../../../../make/body/tests/source_check_call/check.conduit");
const REQUEST: u32 = 16384;
const REPLY: u32 = 65536;

struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn configuration() -> String {
    let exe = env!("CARGO_BIN_EXE_conduit");
    let digest = format!("{:x}", Sha256::digest(fs::read(exe).unwrap()));
    include_str!("../../../../targets/std/profiles/linux-ambient-clock.host.conduit")
    .replace("heap_arena_bytes: 134217728","heap_arena_bytes: 805306368")
    .replace("  limits =", &format!(r#"  base = {{kind: "language/source-compiler", implementation: "std/bounded-source-check@1", initialization: {{executable: "{exe}", executable_sha256: "{digest}", maximum_executable_bytes: 536870912, address_space_bytes: 536870912, cpu_seconds: 10, deadline_milliseconds: 20000, maximum_startup_bytes: 1048576, preparation_bytes: 553648128, retained_bytes: 1048576, request_bytes: {REQUEST}, reply_bytes: {REPLY}}}}}
  capability = {{kind: "language/source-check", pinned_implementation: "std/bounded-source-check@1"}}
  need = {{id: "compiler/results", class: "language/prepared-source-check@1", slots: 1, bytes: 1048576}}
  need = {{id: "compiler/preparation", class: "conduit.resource/runtime-memory@1", slots: 553648128, bytes: 553648128}}
  limits ="#))
}

fn authored() -> ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    PreparedSourceChecker::install_authoring_declaration(
        &mut startup,
        &mut profiles,
        REQUEST,
        REPLY,
    )
    .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(CHECK), &startup).unwrap();
    expand_canonical_plot_for_authoring(&checked, "check-source", &profiles).unwrap()
}

struct Capture(Option<ExternalForeDelivery>);
impl BodyForeOutputAdapter for Capture {
    fn deliver(&mut self, value: &ExternalForeDelivery) -> Result<(), String> {
        assert!(self.0.is_none());
        assert_eq!(value.front_port_id.as_str(), "reply");
        assert_eq!(value.sequence, 0);
        self.0 = Some(value.clone());
        Ok(())
    }
}

#[test]
fn owner_image_checks_immutable_source_without_adopting_it() {
    let source = configuration();
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &conduit_workspace_make::package_set(),
        &BuildInputs {
            source_identity: "fixture/owner-source-check".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let plot = authored();
    for (index, (candidate, outcome)) in [
        (
            include_str!("../../../../plots/hello/main.conduit"),
            CheckOutcome::Accepted,
        ),
        (
            "plot hello {\n bad: unavailable/kind\n}\n",
            CheckOutcome::Rejected,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (command, mut reference) = input(candidate);
        let expected = reference.project(&command.request).unwrap();
        assert_eq!(expected.check, outcome);
        let config = StdHostConfig {
            host_id: "fixture/source-host".into(),
            boot_id: format!("boot/{index}").into(),
            offer_generation: OfferGeneration(1),
        };
        let body = Body::born(
            plot.expanded.source_document_id.clone(),
            plot.expanded.checked_plot_id.clone(),
            1,
            "sign/birth".into(),
        )
        .unwrap();
        let path =
            std::env::temp_dir().join(format!("source-owner-{}-{index}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let root = Root(path);
        let file = root.0.join("selected.conduit");
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&file)
            .unwrap()
            .write_all(candidate.as_bytes())
            .unwrap();
        let policy = root.0.join("source-check-selection.json");
        let release = format!("sha256:{:x}", Sha256::digest(b"fixture/release"));
        let read_scope = || {
            SelectedSourceCheckScope::read(
                &root.0,
                &config.host_id,
                body.body_id.as_str(),
                &release,
                checked.configuration_id(),
            )
        };
        assert!(read_scope().is_err());
        let policy_bytes = |capture_bytes: u64| {
            serde_json::to_vec(&serde_json::json!({
                "host_id": config.host_id.as_str(),
                "configuration_id": checked.configuration_id(),
                "release_bundle_sha256": release,
                "expected": {"body_id": body.body_id},
                "file": file,
                "snapshot": command.request.snapshot,
                "entries": ["hello"],
                "maximum_source_bytes": 16384,
                "capture_preparation_bytes": capture_bytes
            }))
            .unwrap()
        };
        let selected =
            conduit_workspace_make::CheckedSourceCheckInitialization::from_configuration(&checked)
                .unwrap();
        let available = selected.preparation_bytes
            - selected.address_space_bytes
            - selected.maximum_startup_bytes
            - selected.retained_bytes
            - selected.reply_bytes
            - 4096;
        let bytes = policy_bytes(available);
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&policy)
            .unwrap()
            .write_all(&policy_bytes(available + 1))
            .unwrap();
        let refusal = prepare_provider(&config, &image, &checked, read_scope().unwrap())
            .err()
            .expect("one byte over budget");
        assert!(refusal.contains("omits Source capture"), "{refusal}");
        fs::write(&policy, &bytes).unwrap();
        let (definition, budget, preparation_pool, prepare) =
            prepare_provider(&config, &image, &checked, read_scope().unwrap()).unwrap();
        let grant = definition.grant.clone();
        let compiler = ImageImmediateSource {
            definition,
            budget,
            preparation_pool,
            prepare: Box::new(prepare),
        };
        let clock = ambient_clock_source_offer().unwrap();
        let requirement = &clock.authority_requirements[0];
        let clock_grant = AuthorityGrant {
            grant_id: "grant/fixture-clock".into(),
            contract_id: requirement.contract_id.clone(),
            host_call_contract_id: requirement.host_call_contract_id.clone(),
            subject_kind: clock.kind_id,
            host_id: config.host_id.clone(),
            boot_id: config.boot_id.clone(),
            capability_id: clock.capability_id,
        };
        // SAFETY: private immutable input and pinned product child under the
        // selected limits. No clock request or photograph acquisition is run.
        let mut host = unsafe {
            StdHost::from_selected_ambient_owner_image(
                config,
                &image,
                &catalog,
                &checked,
                None,
                clock_grant,
                || panic!("unexpected photos"),
                Some(compiler),
                None,
                None,
            )
        }
        .unwrap();
        assert!(host.native_source_planning_grants().any(|g| g == &grant));
        execute(
            &mut host,
            &body,
            &plot,
            &grant,
            &command.request,
            &expected,
            &mut reference,
        );
        assert_eq!(fs::read(&policy).unwrap(), bytes);
        assert_eq!(fs::read(&file).unwrap(), candidate.as_bytes());
    }
}

fn execute(
    host: &mut StdHost,
    body: &Body,
    plot: &ExpandedAuthoringPlot,
    grant: &AuthorityGrant,
    request: &SourceCheckRequest,
    expected: &SourceCheckInfoV1,
    reference: &mut SourceCheckProjection,
) {
    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "request", REQUEST),
        (PortDirection::Output, "reply", REPLY),
    ]
    .into_iter()
    .map(|(direction, name, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan_with = |authority_grants: &[AuthorityGrant]| {
        plan_expanded_authoring_with_options(
            plot,
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: REPLY,
                authority_grants,
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundaries,
        )
    };
    assert!(plan_with(&[]).is_err());
    let mut stale = grant.clone();
    stale.boot_id = "boot/retired".into();
    assert!(plan_with(&[stale]).is_err());
    // A descriptive grant can satisfy the planner but cannot manufacture
    // the installed owner's private authorization.
    let mut copied = grant.clone();
    copied.grant_id = "fixture/copied".into();
    let unauthorized = plan_with(&[copied]).unwrap();
    let plan = plan_with(std::slice::from_ref(grant)).unwrap();
    assert_eq!(plan.fragments.len(), 1);
    let fragment = &plan.fragments[0];
    assert_eq!(fragment.host_id, grant.host_id);
    assert_eq!(fragment.boot_id, grant.boot_id);
    let checker = fragment
        .placements
        .iter()
        .find(|g| g.kind_id.as_str() == SOURCE_CHECK_KIND)
        .unwrap();
    assert!(checker
        .authority
        .iter()
        .any(|a| a.grant_id == grant.grant_id));
    assert!(checker.base.is_some());
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let (awake, wake) = body.wake(1, "sign/wake".into()).unwrap();
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();
    let membership = BodyMembership::new(body.body_id.clone()).unwrap();
    let mut evidence =
        BodyBiographyEvidence::born(body.clone(), membership, "source-check".into()).unwrap();
    let schema = SourceCheckNativeSchema::prepare().unwrap();
    let input = ExternalForeInput {
        front_port_id: "request".into(),
        track: ConnectionTrack::Payload,
        bytes: schema.encode_request(request, REQUEST as usize).unwrap(),
    };
    let mut capture = Capture(None);
    let unauthorized = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: plan.plots[0].plot.clone(),
            plan: unauthorized,
        }],
    )
    .unwrap();
    let mut refuse = |target: &BodyPlan, values: &[ExternalForeInput], reason: &str| {
        let refusal = host
            .run_selected_image_body_plan_with_committed_startup_to(
                BodyRunRequest {
                    wake: &wake,
                    plan: target,
                    control: &RunControl::default(),
                    keyboard: None,
                },
                values,
                &mut std::io::sink(),
                &mut ThreadTimer,
                Some(&mut capture),
                |_, _| panic!("out-of-scope request reached Start: {reason}"),
            )
            .err()
            .expect("unselected input accepted");
        assert!(refusal.contains(reason), "{refusal}");
        assert!(capture.0.is_none());
    };
    refuse(
        &unauthorized,
        std::slice::from_ref(&input),
        "independently installed grant",
    );
    for (name, bytes, reason) in [
        (
            "request",
            vec![0; REQUEST as usize + 1],
            "funded Source check",
        ),
        ("unselected", input.bytes.clone(), "funded Source check"),
        ("request", vec![0xff], "differs from its contract"),
        (
            "request",
            schema
                .encode_reply(SourceCheckReply::NotPrepared, REQUEST as usize)
                .unwrap(),
            "differs from its contract",
        ),
    ] {
        refuse(
            &plan,
            &[ExternalForeInput {
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
                bytes,
            }],
            reason,
        );
    }
    let mut started = None;
    let result = host
        .run_selected_image_body_plan_with_committed_startup_to(
            BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &RunControl::default(),
                keyboard: None,
            },
            &[input],
            &mut std::io::sink(),
            &mut ThreadTimer,
            Some(&mut capture),
            |play, w| {
                assert!(started.replace(play.clone()).is_none());
                let seq = evidence.records.last().unwrap().sequence + 1;
                evidence.append_wake(awake.clone(), w.clone(), seq).unwrap();
                CommittedBodyStartup::from_retained(&evidence, &plan, play)
            },
        )
        .unwrap();
    let report = result.report();
    assert_eq!(
        report.terminal,
        conduit_core::TerminalDisposition::Completed,
        "{:?}",
        report.failure
    );
    assert!(report.cleanup_failure.is_none());
    assert_eq!(Some(&report.play), started.as_ref());
    assert_eq!(report.play.plan_id, plan.plan_id);
    assert_eq!(report.play.body_id, body.body_id);
    assert_eq!(report.wake_at_start.workset, body.workset);
    assert_eq!(
        report.wake_at_start.workload_revision,
        body.workload_revision
    );
    assert_eq!(report.wake_at_start.plans.len(), 1);
    assert_ne!(
        plan.plots[0].plot.source_document_id.as_str(),
        request.snapshot.source_document_id
    );
    assert_eq!(report.partitions.len(), 1);
    let map = &report.partitions[0];
    assert_eq!(map.fragment_id, plan.plots[0].plan.fragments[0].fragment_id);
    assert_eq!(map.plan_id, plan.plots[0].plan.plan_id);
    assert_eq!(map.host_calls.len(), 1);
    assert_eq!(map.host_calls[0].2, grant.host_call_contract_id);
    assert_eq!(report.requests.len(), 1);
    assert_eq!(report.requests[0].node, map.host_calls[0].0);
    assert_eq!(report.requests[0].call, map.host_calls[0].1);
    use conduit_kernel::KernelEventKind::{HostCallCompleted, HostCallRequested};
    for kind in [HostCallRequested, HostCallCompleted] {
        assert_eq!(
            report
                .kernel_events
                .iter()
                .filter(|event| event.kind == kind)
                .count(),
            1
        );
    }
    let bytes = schema
        .encode_reply(SourceCheckReply::Checked(expected), REPLY as usize)
        .unwrap();
    let delivered = capture.0.unwrap();
    assert_eq!(delivered.bytes.as_ref(), bytes);
    inspection::inspect(
        &plan,
        plot,
        reference,
        request,
        delivered.bytes.as_ref(),
        expected.check,
    );
}
