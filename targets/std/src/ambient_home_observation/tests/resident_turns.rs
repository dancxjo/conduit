//! The original initialized worker backs ordinary nonblocking resident turns.
use super::{ambient_plan, checked_image, initialized_host, Capture};
use crate::{
    body_execution::{tick_partition, timer_host, BodyRunRequest, CommittedBodyStartup},
    installed_std::body_kernel::{
        funded::TickPreparationLayout, native_source::NativeBodySource, BodyKernel,
    },
    MemberKernelTurn, RunControl, StdHostConfig, ThreadTimer,
};
use conduit_body::{Body, BodyBiographyEvidence, BodyMembership, BodyPlan, BodyWorkset};
use conduit_core::{bind_sign, OfferGeneration, TerminalDisposition};
use conduit_kernel::scheduler::SchedulerStatus;
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PROFILE;
use std::time::{Duration, Instant};

#[test]
fn ambient_and_member_advance_under_one_body_play_and_retire_on_stop() {
    let (endpoint, weather, start) = super::super::weather_fixture_after_start();
    let (checked, image) = checked_image(endpoint);
    let mut host = initialized_host(&checked, &image, endpoint, false);
    let (_, mut ambient_plan) =
        ambient_plan(&host, conduit_std_offers::AmbientFaceProjection::Home);
    let mut remote = timer_host(StdHostConfig {
        host_id: "fixture/ambient-member".into(),
        boot_id: "boot/ambient-member".into(),
        offer_generation: OfferGeneration(1),
    });
    ambient_plan
        .plots
        .push(tick_partition(&remote, "remote-clock"));
    let workset =
        BodyWorkset::from_plots(ambient_plan.plots.iter().map(|part| part.plot.clone())).unwrap();
    let body = Body::born_with_plots(workset, 1, "sign/ambient-cohort-born".into()).unwrap();
    let (awake, wake) = body.wake(1, "sign/ambient-cohort-wake".into()).unwrap();
    let plan = BodyPlan::seal(&wake, ambient_plan.plots).unwrap();
    let play = host.prospective_body_play(&wake, &plan).unwrap();
    let control = RunControl::default();
    let mut observer = Capture {
        control: control.clone(),
        current: None,
        repeated: false,
    };
    host.with_resident_source_custody(|host, owners| {
        let scope = conduit_body::PreparedBodyFragment::prepare_for_host(
            &wake,
            &plan,
            &play,
            &host.advertisement,
        )
        .unwrap();
        let request = BodyRunRequest {
            wake: &wake,
            plan: &plan,
            control: &control,
            keyboard: None,
        };
        let [ambient, compiler] = owners;
        let mut timer = ThreadTimer;
        let layout = TickPreparationLayout::prepare_resident_scope(
            &request,
            scope,
            &host.advertisement,
            &host.kernel_resources,
            &timer,
            None,
            [ambient.as_deref(), compiler.as_deref()],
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
            Some(NativeBodySource {
                owners: [ambient, compiler],
                registry: &host.base_registry,
                host: &host.advertisement,
                wake: &wake,
                plan: &plan,
                play: &play,
            }),
            None,
            &[],
            None,
        )
        .unwrap();
        kernel
            .prepare_face_contribution_routes(&wake, &plan, &play, &host.advertisement, true)
            .unwrap();
        kernel.require_supported_execution().unwrap();
        let receipt = kernel
            .prepare_memory(
                &mut timer,
                &host.advertisement.host_id,
                &host.advertisement.boot_id,
                0,
                layout.clock_identity_bytes,
            )
            .unwrap();
        let reservations = host
            .kernel_resources
            .reserve_funded_body(
                &host.advertisement,
                &[(&part.plan, false)],
                &receipt,
                &memory,
                FIXED_KERNEL_STORAGE_PROFILE,
            )
            .unwrap();
        kernel.attach_image_memory(&memory);
        let mut prepared_member = remote
            .prepare_member_fragments(&wake, &plan, &play, None, &mut timer)
            .unwrap();
        assert_eq!(prepared_member.receipt().global_play, play);
        let sign = |sequence| {
            bind_sign(
                &host.advertisement.host_id,
                &host.advertisement.boot_id,
                Some(&play.active_play_id),
                sequence,
            )
            .sign_id
        };
        let started = wake
            .body_plan_ready_borrowed(&plan, sign(0))
            .unwrap()
            .body_play_started_borrowed(&plan, &play, sign(1))
            .unwrap();
        let membership = BodyMembership::new(body.body_id.clone()).unwrap();
        let mut history =
            BodyBiographyEvidence::born(body, membership, "ambient-mixed-fixture".into()).unwrap();
        let next = history.records.last().unwrap().sequence + 1;
        history.append_wake(awake, started, next).unwrap();
        let startup = CommittedBodyStartup::from_retained(&history, &plan, &play).unwrap();
        kernel.bind_startup(Some(&startup)).unwrap();
        let mut member = remote
            .commit_member_fragment_preparation(&mut prepared_member, &plan, &startup)
            .unwrap();
        assert_eq!(member.len(), 1);
        let member_play = member[0].identity().clone();
        let mut member_progressed = false;
        let mut member_cancelled = false;
        let mut state = kernel.execution_state(None, None);
        let mut output = std::io::sink();
        start.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(12);
        let terminal = loop {
            // The original Host is usable each round while the kernel owns
            // the resident reservation and borrows the scoped provider.
            assert!(!host.kernel_resources.is_idle());
            if !member_cancelled {
                let status = member
                    .advance_member_kernel(&mut remote, &member_play, &mut timer, &control)
                    .unwrap();
                member_progressed |= matches!(
                    status,
                    MemberKernelTurn::HostWork
                        | MemberKernelTurn::Scheduler(SchedulerStatus::Progress { .. })
                );
                member_cancelled = matches!(
                    status,
                    MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled)
                );
            }
            if let Some(terminal) = kernel
                .drive(
                    &mut state,
                    &mut output,
                    &mut timer,
                    &mut None,
                    &mut Some(&mut observer),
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
                .unwrap()
            {
                break terminal;
            }
            assert!(Instant::now() < deadline, "resident Source did not retire");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(member_progressed);
        if !member_cancelled {
            assert!(matches!(
                member
                    .advance_member_kernel(&mut remote, &member_play, &mut timer, &control)
                    .unwrap(),
                MemberKernelTurn::Scheduler(SchedulerStatus::Cancelled),
            ));
        }
        remote
            .release_committed_member_fragments(&mut member)
            .unwrap();
        assert!(remote.kernel_resources.is_idle());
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
        for reservation in reservations.into_iter().rev() {
            host.kernel_resources.release(reservation).unwrap();
        }
    });
    assert!(observer.repeated);
    let current = observer.current.take().unwrap();
    assert_eq!(current.scope().body_play(), &play);
    assert!(current.scope().is_retired());
    assert!(
        host.native_source_worker_inspection()
            .unwrap()
            .idle_backing_is_reserved
    );
    weather.join().unwrap();
}
