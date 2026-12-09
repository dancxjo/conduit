//! The original initialized worker backs ordinary nonblocking resident turns.
use super::{ambient_plan, checked_image, initialized_host, Capture};
use crate::{
    body_execution::BodyRunRequest,
    installed_std::body_kernel::{
        funded::TickPreparationLayout, native_source::NativeBodySource, BodyKernel,
    },
    RunControl, ThreadTimer,
};
use conduit_core::TerminalDisposition;
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PROFILE;
use std::time::{Duration, Instant};

#[test]
fn scoped_ambient_kernel_repeats_faces_and_releases_the_original_source() {
    let (endpoint, weather, start) = super::super::weather_fixture_after_start();
    let (checked, image) = checked_image(endpoint);
    let mut host = initialized_host(&checked, &image, endpoint, false);
    let (wake, plan) = ambient_plan(&host, conduit_std_offers::AmbientFaceProjection::Home);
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
        let mut state = kernel.execution_state(None, None);
        let mut output = std::io::sink();
        start.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(12);
        let terminal = loop {
            // The original Host is usable each round while the kernel owns
            // the resident reservation and borrows the scoped provider.
            assert!(!host.kernel_resources.is_idle());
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
