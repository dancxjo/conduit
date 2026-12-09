//! Real checked IMAGE/Body preparation and cancellation; no remote authority fixture.
use super::*;
use conduit_body::{Body, BodyPlotPlan, ResidentPlot};
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
    StartupCatalog,
};
pub(crate) fn timer_host(config: crate::StdHostConfig) -> StdHost {
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let source = include_str!("../../../profiles/raspberry-pi-3-tick-workset.host.conduit");
    let checked = check_host_configuration(
        parse_host_configuration_conduit(source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let image = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/delegated".into(),
            toolchain_available: true,
        },
    )
    .unwrap()
    .0;
    StdHost::from_selected_timer_image(config, &image, &catalog).unwrap()
}

pub(crate) fn tick_partition(host: &StdHost, label: &str) -> BodyPlotPlan {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_time::install_tick_catalog(&mut startup, &mut profile).unwrap();
    let source = format!("plot {label} {{\nclock: time/tick(count = 1, period-ms = 0)\n}}\n");
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let expanded = expand_canonical_plot(&checked, label, &profile).unwrap();
    let plan = host.plan_expanded_local(&expanded).unwrap();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    BodyPlotPlan {
        plot: resident,
        plan,
    }
}

fn fixture() -> (StdHost, Wake, BodyPlan) {
    let host = timer_host(crate::StdHostConfig {
        host_id: "fixture/member".into(),
        boot_id: "boot/member".into(),
        offer_generation: OfferGeneration(1),
    });
    let part = tick_partition(&host, "clock-demo");
    let body = Body::born(
        part.plot.source_document_id.clone(),
        part.plot.checked_plot_id.clone(),
        1,
        "sign/delegated-born".into(),
    )
    .unwrap();
    let wake = body.wake(1, "sign/delegated-wake".into()).unwrap().1;
    let plan = BodyPlan::seal(&wake, vec![part]).unwrap();
    (host, wake, plan)
}

#[test]
fn resident_and_member_kernels_advance_under_one_mixed_body_play() {
    use crate::installed_std::body_kernel::funded::TickPreparationLayout;
    use crate::MemberKernelTurn;
    use conduit_body::{BodyBiographyEvidence, BodyMembership};
    use conduit_kernel::scheduler::SchedulerStatus;
    use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PROFILE;
    let (mut host, _, single) = fixture();
    let mut remote = timer_host(crate::StdHostConfig {
        host_id: "fixture/remote".into(),
        boot_id: "boot/remote".into(),
        offer_generation: OfferGeneration(1),
    });
    let parts = vec![
        single.plots[0].clone(),
        tick_partition(&remote, "remote-clock"),
    ];
    let workset =
        conduit_body::BodyWorkset::from_plots(parts.iter().map(|part| part.plot.clone())).unwrap();
    let body = Body::born_with_plots(workset, 1, "sign/mixed-born".into()).unwrap();
    let (awake, wake) = body.wake(1, "sign/mixed-wake".into()).unwrap();
    let plan = BodyPlan::seal(&wake, parts).unwrap();
    let play = BodyPlayIdentity::bind(&plan, 8);
    let scope = conduit_body::PreparedBodyFragment::prepare_for_host(
        &wake,
        &plan,
        &play,
        &host.advertisement,
    )
    .unwrap();
    assert_eq!(scope.body_fragment_count(), 2);
    assert_eq!(scope.single_fragment_residents().count(), 1);
    let control = RunControl::default();
    let request = BodyRunRequest {
        wake: &wake,
        plan: &plan,
        control: &control,
        keyboard: None,
    };
    let layout = TickPreparationLayout::prepare_resident_scope(
        &request,
        scope,
        &host.advertisement,
        &host.kernel_resources,
        &crate::ThreadTimer,
        None,
        [None, None],
        None,
    )
    .unwrap();
    let memory = host
        .kernel_resources
        .fund_tick_preparation(layout.peak_bytes)
        .unwrap();
    let part = scope.single_fragment_residents().next().unwrap();
    let mut kernel = BodyKernel::prepare_funded(
        &[part],
        &play.active_play_id,
        false,
        &layout,
        &host.advertisement,
        None,
        None,
        None,
        &[],
        None,
    )
    .unwrap();
    kernel.require_supported_execution().unwrap();
    assert!(host
        .prepare_delegated_body(
            DelegatedBodyRequest {
                wake: &wake,
                plan: &plan,
                global_play: &play,
                control: &control
            },
            &mut crate::ThreadTimer,
        )
        .is_err());
    let mut timer = crate::ThreadTimer;
    let mut reservations = super::super::prepared::reserve_prepared_kernel(
        &mut kernel,
        &mut timer,
        &host.advertisement,
        &mut host.kernel_resources,
        &[(&part.plan, false)],
        0,
        layout.clock_identity_bytes,
        &memory,
        FIXED_KERNEL_STORAGE_PROFILE,
    )
    .unwrap();
    let mut member = remote
        .prepare_member_fragments(&wake, &plan, &play, None, &mut timer)
        .unwrap();
    assert_eq!(member.receipt().global_play, play);
    assert_eq!(member.receipt().fragments.len(), 1);
    let sign = |n| {
        bind_sign(
            &host.advertisement.host_id,
            &host.advertisement.boot_id,
            Some(&play.active_play_id),
            n,
        )
        .sign_id
    };
    let started = wake
        .body_plan_ready_borrowed(&plan, sign(0))
        .unwrap()
        .body_play_started_borrowed(&plan, &play, sign(1))
        .unwrap();
    let membership = BodyMembership::new(body.body_id.clone()).unwrap();
    let mut biography =
        BodyBiographyEvidence::born(body, membership, "mixed-fixture".into()).unwrap();
    let next = biography.records.last().unwrap().sequence + 1;
    biography.append_wake(awake, started, next).unwrap();
    let startup = CommittedBodyStartup::from_retained(&biography, &plan, &play).unwrap();
    kernel.bind_startup(Some(&startup)).unwrap();
    let mut active = remote
        .commit_member_fragment_preparation(&mut member, &plan, &startup)
        .unwrap();
    let remote_play = active[0].identity().clone();
    let mut state = kernel.execution_state(None, None);
    let mut output = Vec::new();
    let local_turn = |kernel: &mut BodyKernel<'_>,
                      state: &mut BodyExecutionState<'_>,
                      output: &mut Vec<u8>,
                      timer: &mut crate::ThreadTimer| {
        kernel.drive(
            state,
            output,
            timer,
            &mut None,
            &mut None,
            &control,
            &host.advertisement.host_id,
            &host.advertisement.boot_id,
            None,
            None,
            &mut None,
            &mut None,
            false,
            false,
            &|| false,
        )
    };
    assert!(local_turn(&mut kernel, &mut state, &mut output, &mut timer)
        .unwrap()
        .is_none());
    assert!(matches!(
        active
            .advance_member_kernel(&mut remote, &remote_play, &mut timer, &control)
            .unwrap(),
        MemberKernelTurn::Scheduler(SchedulerStatus::Progress { .. }) | MemberKernelTurn::HostWork,
    ));
    control
        .request_stop(crate::RunControlRequestId::new("fixture/mixed-stop").unwrap())
        .unwrap();
    assert!(matches!(
        active
            .advance_member_kernel(&mut remote, &remote_play, &mut timer, &control)
            .unwrap(),
        MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled),
    ));
    let terminal = (0..32)
        .find_map(|_| local_turn(&mut kernel, &mut state, &mut output, &mut timer).unwrap())
        .expect("resident kernel did not acknowledge Stop");
    let result = kernel.finish(
        state,
        Ok(terminal),
        &mut timer,
        &host.advertisement.host_id,
        &host.advertisement.boot_id,
        None,
        None,
        None,
    );
    assert!(matches!(
        result.terminal,
        TerminalDisposition::Cancelled { .. }
    ));
    assert!(result.failure.is_none());
    assert!(result.cleanup_failure.is_none());
    assert_eq!(result.partitions.len(), 1);
    assert_eq!(result.partitions[0].plan_id, part.plan.plan_id);
    remote
        .release_committed_member_fragments(&mut active)
        .unwrap();
    while let Some(reservation) = reservations.last() {
        host.kernel_resources.release_borrowed(reservation).unwrap();
        reservations.pop();
    }
    drop(memory);
    assert!(host.kernel_resources.is_idle());
    assert!(remote.kernel_resources.is_idle());
}
#[test]
fn complete_preparation_does_not_start_and_cancellation_drains_before_release() {
    let (mut host, wake, plan) = fixture();
    let global = BodyPlayIdentity::bind(&plan, 97);
    let control = RunControl::default();
    let sequence = host.next_kernel_play_sequence;
    let mut timer = crate::ThreadTimer;
    let mut ticket = host
        .prepare_delegated_body(
            DelegatedBodyRequest {
                wake: &wake,
                plan: &plan,
                global_play: &global,
                control: &control,
            },
            &mut timer,
        )
        .unwrap();
    assert_eq!(ticket.receipt().global_play, global);
    assert_ne!(
        ticket.receipt().member_play.active_play_id,
        global.active_play_id
    );
    assert_eq!(host.next_kernel_play_sequence, sequence);
    let mut output = Vec::new();
    assert_eq!(
        host.poll_delegated_body(&mut ticket, &mut output, &mut timer, &control)
            .unwrap(),
        DelegatedBodyProgress::Prepared
    );
    assert!(host.release_delegated_body(&mut ticket).is_err());
    host.cancel_delegated_body(&mut ticket).unwrap();
    for _ in 0..32 {
        if host
            .poll_delegated_body(&mut ticket, &mut output, &mut timer, &control)
            .unwrap()
            == DelegatedBodyProgress::Terminal
        {
            break;
        }
    }
    assert!(matches!(
        ticket.terminal_receipt().unwrap().terminal,
        TerminalDisposition::Cancelled { .. }
    ));
    assert!(output.is_empty());
    assert_eq!(host.next_kernel_play_sequence, sequence);
    host.release_delegated_body(&mut ticket).unwrap();
    assert!(host.kernel_resources.is_idle());
}
#[test]
fn foreign_global_identity_refuses_without_consuming_sequence_or_resources() {
    let (mut host, wake, plan) = fixture();
    let mut global = BodyPlayIdentity::bind(&plan, 97);
    global.wake_id = serde_json::from_str("\"wake/foreign\"").unwrap();
    let control = RunControl::default();
    let before = format!("{:?}", host.kernel_resources);
    let sequence = host.next_kernel_play_sequence;
    assert!(host
        .prepare_delegated_body(
            DelegatedBodyRequest {
                wake: &wake,
                plan: &plan,
                global_play: &global,
                control: &control
            },
            &mut crate::ThreadTimer
        )
        .is_err());
    assert_eq!(host.next_kernel_play_sequence, sequence);
    assert_eq!(format!("{:?}", host.kernel_resources), before);
}
#[test]
fn different_incarnation_cannot_cancel_or_release_original_preparation() {
    let (mut host, wake, plan) = fixture();
    let (mut other, _, _) = fixture();
    other.advertisement.boot_id = "boot/different".into();
    let global = BodyPlayIdentity::bind(&plan, 97);
    let control = RunControl::default();
    let mut ticket = host
        .prepare_delegated_body(
            DelegatedBodyRequest {
                wake: &wake,
                plan: &plan,
                global_play: &global,
                control: &control,
            },
            &mut crate::ThreadTimer,
        )
        .unwrap();
    assert!(other.cancel_delegated_body(&mut ticket).is_err());
    assert!(other.release_delegated_body(&mut ticket).is_err());
    assert!(!ticket.cancelled);
    assert!(ticket.terminal_receipt().is_none());
    host.cancel_delegated_body(&mut ticket).unwrap();
    let mut output = Vec::new();
    for _ in 0..32 {
        if host
            .poll_delegated_body(&mut ticket, &mut output, &mut crate::ThreadTimer, &control)
            .unwrap()
            == DelegatedBodyProgress::Terminal
        {
            break;
        }
    }
    host.release_delegated_body(&mut ticket).unwrap();
}

#[test]
fn authenticated_actual_preparation_advances_original_owner_once_without_local_kernel() {
    let (mut member, wake, plan) = fixture();
    let mut owner = StdHost::new_with_config(crate::StdHostConfig {
        host_id: "fixture/original-owner".into(),
        boot_id: "boot/original-owner".into(),
        offer_generation: OfferGeneration(1),
    });
    let global = owner.prospective_body_play(&wake, &plan).unwrap();
    let control = RunControl::default();
    let mut ticket = member
        .prepare_delegated_body(
            DelegatedBodyRequest {
                wake: &wake,
                plan: &plan,
                global_play: &global,
                control: &control,
            },
            &mut crate::ThreadTimer,
        )
        .unwrap();
    let owner_resources = format!("{:?}", owner.kernel_resources);
    let sequence = owner.next_kernel_play_sequence;
    let (play, started) = owner
        .acknowledge_delegated_body_preparation(&wake, &plan, ticket.receipt())
        .unwrap();
    assert_eq!(play, global);
    assert_eq!(owner.next_kernel_play_sequence, sequence + 1);
    let sign = |n| {
        bind_sign(
            &owner.advertisement.host_id,
            &owner.advertisement.boot_id,
            Some(&play.active_play_id),
            n,
        )
        .sign_id
    };
    let expected = wake
        .body_plan_ready_borrowed(&plan, sign(0))
        .unwrap()
        .body_play_started_borrowed(&plan, &play, sign(1))
        .unwrap();
    assert_eq!(started, expected);
    assert_eq!(format!("{:?}", owner.kernel_resources), owner_resources);
    assert!(owner
        .acknowledge_delegated_body_preparation(&wake, &plan, ticket.receipt())
        .is_err());
    assert_eq!(owner.next_kernel_play_sequence, sequence + 1);
    member.cancel_delegated_body(&mut ticket).unwrap();
    let mut output = Vec::new();
    for _ in 0..32 {
        if member
            .poll_delegated_body(&mut ticket, &mut output, &mut crate::ThreadTimer, &control)
            .unwrap()
            == DelegatedBodyProgress::Terminal
        {
            break;
        }
    }
    member.release_delegated_body(&mut ticket).unwrap();
}
