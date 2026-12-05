//! Diagnostic adapter proof only; no physical pointer or KMSDRM qualification.
use super::*;
use crate::selected_native_mask::{NativeMaskPreparation, NativeMaskPresentation};
use conduit_face::{Face, FaceBasis, FaceRole, FaceSubject, FaceText};
use conduitos::native_face_scene::NativeFaceScene;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize},
    Arc,
};
const PEAK: usize = 12 * 1024 * 1024;
const RETAINED: usize = 8 * 1024 * 1024;

fn diagnostic(
    test: impl FnOnce(&mut StdHost, &mut conduit_linux_display::Scanout<'_>, &sdl2::Sdl),
) {
    let _lock = SDL.lock().unwrap();
    assert!(sdl2::hint::set("SDL_VIDEODRIVER", "dummy"));
    let sdl = sdl2::init().unwrap();
    let video = sdl.video().unwrap();
    let window = video
        .window("funded native bridge diagnostic", 640, 480)
        .build()
        .unwrap();
    let mut canvas = window.into_canvas().software().build().unwrap();
    let textures = canvas.texture_creator();
    let mut output =
        conduit_linux_display::Scanout::prepare(&mut canvas, &textures, 640, 480).unwrap();
    let mut events = sdl.event_pump().unwrap();
    let mut ready = false;
    for _ in 0..8 {
        match output.prepare_input(&mut events, 64).unwrap() {
            conduit_linux_display::NativeInput::Idle => {
                ready = true;
                break;
            }
            conduit_linux_display::NativeInput::Pending => {}
            other => panic!("unexpected input during empty diagnostic preparation:{other:?}"),
        }
    }
    assert!(ready);
    let input = output.prepared_input().unwrap();
    let (config, selected, _, _) = fixture::equipment(FakePlaybackBehavior::Success, 67108864);
    let source=fixture::source(67108864).replace("  limits =",r#"  base = {kind: "display/scanout", implementation: "display/linear-framebuffer@1", initialization: {backend: "KMSDRM", width: 640, height: 480}}
  need = {id: "display/main", class: "face/surface", slots: 1, bytes: 1228800}
  need = {id: "display/show", class: "face.resource/show@1", slots: 1, bytes: 1}
  need = {id: "display/memory", class: "conduit.resource/runtime-memory@1", slots: 8388608, bytes: 8388608}
  need = {id: "display/input", class: "conduit.resource/conduitos-human-input@1", slots: 1, bytes: 1}
  limits ="#);
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let image = super::super::super::image(&source);
    let mut host = StdHost::from_native_mask_diagnostic_with_playback(
        config,
        &image,
        &catalog,
        &checked,
        conduit_linear_framebuffer_make::CheckedNativeMaskInitialization::from_configuration(
            &checked,
        )
        .unwrap(),
        &mut output,
        Some(input),
        &selected,
    )
    .unwrap();
    // This fixture injects admitted samples directly; release the singleton
    // pump before testing a second independently initialized display.
    drop(events);
    test(&mut host, &mut output, &sdl);
}
fn materialize(
    host: &conduit_core::HostAdvertisement,
    entry: &conduit_core::BaseProviderEntry,
    sequence: u64,
) -> Result<NativeMaskPresentation, String> {
    let _ = entry;
    let planned = conduit_conduitos_mask_offer::prepare_selected_host_native_stage_from_offer(host)
        .map_err(|_| "diagnostic native planning")?
        .planned_mask;
    let plan = &planned.plan;
    let face = Face::new(
        sequence,
        FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: Some(plan.source_document_id.clone()),
            checked_plot_id: Some(plan.checked_plot_id.clone()),
            expanded_plot_id: Some(plan.expanded_plot_id.clone()),
            plan_id: Some(plan.plan_id.clone()),
            active_play_id: None,
            sign_ids: vec![],
        },
        vec![FaceSubject {
            identity: "diagnostic/front".into(),
            role: FaceRole::Document,
            name: "Finite bridge reading".into(),
        }],
        vec![],
        vec![],
        vec![FaceText {
            subject: "diagnostic/front".into(),
            text: "Finite native reading.\n".repeat(40),
        }],
    )
    .map_err(|_| "diagnostic native Face")?;
    let mut scene =
        NativeFaceScene::prepare(face.clone(), 640, 480).map_err(|_| "diagnostic native Scene")?;
    scene.set_reading_settle_enabled(true);
    Ok(NativeMaskPresentation {
        planned,
        face,
        scene,
        expression: None,
        front_subject: "diagnostic/front".into(),
        sequence,
    })
}
fn preparation(sequence: u64) -> NativeMaskPreparation<'static> {
    // Named diagnostic model with a conservative test-only preparation ceiling.
    unsafe {
        NativeMaskPreparation::root_authorized(PEAK, RETAINED, move |host, entry| {
            materialize(host, entry, sequence)
        })
        .unwrap()
    }
}

#[test]
fn native_bridge_original_counter_and_context_drop_order() {
    diagnostic(|host, output, _| {
        let counter = host.kernel_resources.image_memory_observer();
        let baseline = counter.load(Ordering::Acquire);
        let called = AtomicBool::new(false);
        let preparation = unsafe {
            NativeMaskPreparation::root_authorized(usize::MAX, 64, |_, _| {
                called.store(true, Ordering::Release);
                Err("factory must not execute".into())
            })
            .unwrap()
        };
        assert!(host
            .present_selected_native_mask(preparation, output, |_| Ok(()))
            .is_err());
        assert!(!called.load(Ordering::Acquire));
        assert_eq!(counter.load(Ordering::Acquire), baseline);
        let foreign =
            crate::kernel_preparation::KernelResourceLedger::new(host.advertisement()).unwrap();
        let lease = host.kernel_resources.fund_tick_preparation(1024).unwrap();
        assert!(foreign.require_input_memory_owner(&lease).is_err());
        drop(lease);
        assert!(unsafe { host.prepare_native_context(0, 0, || Ok(())) }.is_err());
        assert!(unsafe { host.prepare_native_context(128, 256, || Ok(())) }.is_err());
        assert!(unsafe {
            host.prepare_native_context(usize::MAX, 64, || {
                called.store(true, Ordering::Release);
                Ok(())
            })
        }
        .is_err());
        assert!(!called.load(Ordering::Acquire));
        struct DropWitness {
            counter: Arc<AtomicUsize>,
            observed: Arc<AtomicBool>,
            charged: usize,
        }
        impl Drop for DropWitness {
            fn drop(&mut self) {
                self.observed.store(
                    self.counter.load(Ordering::Acquire) >= self.charged,
                    Ordering::Release,
                );
            }
        }
        let observed = Arc::new(AtomicBool::new(false));
        let context = unsafe {
            host.prepare_native_context(4096, 2048, || {
                Ok(DropWitness {
                    counter: counter.clone(),
                    observed: observed.clone(),
                    charged: baseline + 2048,
                })
            })
        }
        .unwrap();
        assert_eq!(counter.load(Ordering::Acquire), baseline + 2048);
        drop(context);
        assert!(observed.load(Ordering::Acquire));
        assert_eq!(counter.load(Ordering::Acquire), baseline);
    });
}

#[test]
fn native_bridge_batch_retains_original_owner_and_retirement_hands_off_evidence() {
    diagnostic(|host, output, _| {
        let counter = host.kernel_resources.image_memory_observer();
        let baseline = counter.load(Ordering::Acquire);
        let pointer = host.ready_selected_native_mask().unwrap() as *const _;
        let fixed = host.ready_selected_native_mask().unwrap().fixed_backing();
        assert!(!host.selected_native_mask_presented());
        host.present_selected_native_mask(preparation(1), output, |_| {
            panic!("initial Show has no predecessor")
        })
        .unwrap();
        let retained = counter.load(Ordering::Acquire);
        assert!(
            retained > baseline + RETAINED,
            "final ledger tables carry an ADDITIONAL original-counter charge"
        );
        let show = host
            .with_selected_native_mask(output, |mask| Ok(mask.show().unwrap().clone()))
            .unwrap();
        host.with_selected_native_mask(output, |mask| {
            for (x, pressed, edge, seq) in [
                (400, true, true, 10),
                (150, true, false, 11),
                (150, false, false, 12),
            ] {
                mask.pointer_sample(x, 100, pressed, edge, seq)
                    .map_err(|e| e.as_str())?;
            }
            assert!(mask.repaint_pending());
            mask.flush().map_err(|e| e.as_str())?;
            for _ in 0..8 {
                assert!(mask.advance_reading_settle().map_err(|e| e.as_str())?);
                mask.flush().map_err(|e| e.as_str())?;
            }
            assert!(!mask.reading_settle_pending());
            assert_eq!(mask.show(), Some(&show));
            Ok(())
        })
        .unwrap();
        assert_eq!(counter.load(Ordering::Acquire), retained);
        assert_eq!(
            host.ready_selected_native_mask().unwrap() as *const _,
            pointer
        );
        assert_eq!(
            host.ready_selected_native_mask().unwrap().fixed_backing(),
            fixed
        );
        let mut evidence_count = 0;
        unsafe {
            host.retire_selected_native_mask(PEAK, output, |evidence| {
                evidence_count += 1;
                assert_eq!(evidence.receipt.active_play_id, show.show.active_play_id);
                Ok(())
            })
        }
        .unwrap();
        assert_eq!(evidence_count, 1);
        assert!(!host.selected_native_mask_presented());
        assert!(host.with_selected_native_mask(output, |_| Ok(())).is_err());
        assert_eq!(counter.load(Ordering::Acquire), baseline);
        host.present_selected_native_mask(preparation(2), output, |_| {
            panic!("retired predecessor already transferred")
        })
        .unwrap();
        assert!(host.selected_native_mask_presented());
    });
}

#[test]
fn native_bridge_rejects_different_selected_output_and_revoked_input() {
    diagnostic(|host, output, sdl| {
        let video = sdl.video().unwrap();
        let window = video
            .window("different native output", 640, 480)
            .build()
            .unwrap();
        let mut canvas = window.into_canvas().software().build().unwrap();
        let textures = canvas.texture_creator();
        let mut other =
            conduit_linux_display::Scanout::prepare(&mut canvas, &textures, 640, 480).unwrap();
        let counter = host.kernel_resources.image_memory_observer();
        let baseline = counter.load(Ordering::Acquire);
        assert!(host
            .present_selected_native_mask(preparation(1), &mut other, |_| Ok(()))
            .is_err());
        assert_eq!(counter.load(Ordering::Acquire), baseline);
        assert!(!host.selected_native_mask_presented());
        host.present_selected_native_mask(preparation(1), output, |_| Ok(()))
            .unwrap();
        assert!(host
            .with_selected_native_mask(&mut other, |_| Ok(()))
            .is_err());
        assert!(host.selected_native_mask_supports_input());
        output.lose();
        assert!(!host.selected_native_mask_supports_input());
        assert!(!host.selected_native_mask_presented());
        assert!(host.with_selected_native_mask(output, |_| Ok(())).is_err());
    });
}

#[test]
fn native_bridge_changed_plan_drains_old_play_before_failed_admission_and_releases_only_its_tokens()
{
    diagnostic(|host, output, _| {
        let counter = host.kernel_resources.image_memory_observer();
        let baseline = counter.load(Ordering::Acquire);
        host.present_selected_native_mask(preparation(1), output, |_| Ok(()))
            .unwrap();
        let retained = counter.load(Ordering::Acquire);
        let old = host
            .with_selected_native_mask(output, |mask| Ok(mask.show().unwrap().clone()))
            .unwrap();
        let invalid = unsafe {
            NativeMaskPreparation::root_authorized(PEAK, RETAINED, |host, entry| {
                let mut prepared = materialize(host, entry, 2)?;
                prepared.planned.plan.plan_id = "invalid/changed-mask-plan".into();
                Ok(prepared)
            })
            .unwrap()
        };
        let mut transferred = false;
        assert!(host
            .present_selected_native_mask(invalid, output, |evidence| {
                transferred = true;
                assert_eq!(evidence.receipt.active_play_id, old.show.active_play_id);
                // Old execution/accounting is still retained while evidence moves.
                assert!(counter.load(Ordering::Acquire) >= retained + PEAK);
                Ok(())
            })
            .is_err());
        assert!(transferred);
        assert!(!host.selected_native_mask_presented());
        assert!(host.ready_selected_native_mask().is_none());
        assert_eq!(counter.load(Ordering::Acquire), baseline);
        // No old Show/input/resource token can keep the exact finite pool busy;
        // original physical Base backing remains held and is reused explicitly.
        host.present_selected_native_mask(preparation(3), output, |_| panic!("already drained"))
            .unwrap();
        assert!(host.selected_native_mask_presented());
    });
}
