//! Current admitted stores, actual scanout and one retained Show across phases.
use super::*;
use crate::{
    display::{DisplayError, DisplayFormat},
    native_face_scene::FaceSceneInput,
};
use conduit_face::{
    FaceAction, FaceActionAvailability, FaceBasis, FaceDisclosureLevel, FaceRole, FaceSubject,
    FaceText,
};
struct Display {
    writes: usize,
    commits: usize,
    fail_commit: bool,
}
impl PixelTarget for Display {
    fn format(&self) -> DisplayFormat {
        DisplayFormat {
            width: 640,
            height: 480,
            pitch: 2560,
            bits_per_pixel: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
        }
    }
    fn write_pixel(&mut self, _: u32, _: u32, _: u32) -> Result<(), DisplayError> {
        self.writes += 1;
        Ok(())
    }
    fn commit_frame(&mut self) -> Result<(), DisplayError> {
        self.commits += 1;
        if self.fail_commit {
            Err(DisplayError::Lost)
        } else {
            Ok(())
        }
    }
}
fn owner() -> PreparedNativeMask {
    let planned = crate::mask_control::prepare_stage(
        crate::mask_control::Adapter::Native,
        &"host/prepared".into(),
        &"boot/prepared".into(),
        1,
        None,
    )
    .unwrap()
    .planned_mask;
    let profile = NativeMaskStorageProfile::Standard;
    let kernel = UnboundNativeMaskStorage::prepare(
        profile,
        RetainedNativeMaskStorage::required_store_bytes(profile).unwrap(),
    )
    .unwrap();
    let raster = PreparedCompositorBacking::prepare(
        "surface/prepared",
        640,
        480,
        PreparedCompositorBacking::required_bytes(640, 480).unwrap(),
    )
    .unwrap();
    PreparedNativeMask::bind(
        planned,
        kernel,
        raster,
        profile,
        "surface/prepared".into(),
        "display/prepared".into(),
    )
    .unwrap()
}
fn face(owner: &PreparedNativeMask, revision: u64) -> Face {
    let p = &owner.plan().plan;
    Face::new_with_semantics(
        revision,
        FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: Some(p.source_document_id.clone()),
            checked_plot_id: Some(p.checked_plot_id.clone()),
            expanded_plot_id: Some(p.expanded_plot_id.clone()),
            plan_id: Some(p.plan_id.clone()),
            active_play_id: None,
            sign_ids: vec![],
        },
        vec![FaceSubject {
            identity: "front/prepared".into(),
            role: FaceRole::Document,
            name: "Prepared reading".into(),
        }],
        vec![],
        vec![],
        vec![FaceText {
            subject: "front/prepared".into(),
            text: "A finite reading page.\n".repeat(40),
        }],
        vec![FaceAction {
            identity: "finish".into(),
            intent: "test/finish".into(),
            target: "front/prepared".into(),
            name: "Finish".into(),
            arguments: vec![],
            disclosure: FaceDisclosureLevel::CurrentAction,
            availability: FaceActionAvailability::Available,
        }],
        vec![],
    )
    .unwrap()
}
fn present(
    owner: &mut PreparedNativeMask,
    revision: u64,
    display: &mut Display,
) -> Result<CompositionReceipt, Error> {
    owner.present_for_preparation(
        face(owner, revision),
        revision,
        "front/prepared",
        |face, w, h| {
            let mut scene = NativeFaceScene::prepare(face, w, h)?;
            scene.set_reading_settle_enabled(true);
            Ok(scene)
        },
        None,
        &mut NoNativeMaskImages,
        display,
        |_| Ok(()),
    )
}
#[test]
fn one_funded_raster_and_kernel_survive_local_batch_and_eight_settle_phases() {
    let mut owner = owner();
    let initial_kernel = owner.storage.as_ref().unwrap().backing();
    let pixels = owner.compositor.allocated_pixels();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    assert!(owner.show().is_none());
    present(&mut owner, 1, &mut display).unwrap();
    let show = owner.show().unwrap().clone();
    assert!(owner.scene().unwrap().pages() > 1);
    let commits = display.commits;
    for (x, pressed, edge, seq) in [
        (400, true, true, 10),
        (150, true, false, 11),
        (150, false, false, 12),
    ] {
        assert!(!matches!(
            owner.pointer_sample(x, 100, pressed, edge, seq).unwrap(),
            FaceSceneInput::Submitted { .. }
        ));
    }
    assert_eq!(
        display.commits, commits,
        "samples defer display work to the batch boundary"
    );
    owner.flush(&mut NoNativeMaskImages, &mut display).unwrap();
    assert_eq!(display.commits, commits + 1);
    assert_eq!(owner.scene().unwrap().page(), 1);
    for phase in 1..=8 {
        assert!(owner.advance_reading_settle().unwrap());
        owner.flush(&mut NoNativeMaskImages, &mut display).unwrap();
        assert_eq!(owner.reading_settle_pending(), phase != 8);
        assert_eq!(owner.show(), Some(&show));
        assert_eq!(owner.compositor.allocated_pixels(), pixels);
    }
    assert!(!owner.advance_reading_settle().unwrap());
    let (storage, evidence) = owner.session.take().unwrap().retire_retained().unwrap();
    assert_eq!(storage.backing(), initial_kernel);
    assert_eq!(evidence.receipt.active_play_id, show.show.active_play_id);
}
#[test]
fn failed_initial_commit_and_failed_local_commit_revoke_available_show() {
    let mut owner = owner();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: true,
    };
    assert!(present(&mut owner, 1, &mut display).is_err());
    assert!(owner.show().is_none());
    let mut owner = super::tests::owner();
    display.fail_commit = false;
    present(&mut owner, 1, &mut display).unwrap();
    owner.pointer_sample(400, 100, true, true, 1).unwrap();
    owner.pointer_sample(150, 100, true, false, 2).unwrap();
    display.fail_commit = true;
    assert!(owner.flush(&mut NoNativeMaskImages, &mut display).is_err());
    assert!(owner.show().is_none());
    assert!(owner.pointer_sample(150, 100, false, false, 3).is_err());
}
#[test]
fn refresh_transfers_retired_evidence_before_exposing_new_show_and_stale_submit_preserves_it() {
    let mut owner = owner();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    present(&mut owner, 1, &mut display).unwrap();
    let old_show = owner.show().unwrap().clone();
    let old_action = owner.scene().unwrap().face().actions[0].clone();
    let stale = conduit_face::FaceInteraction::new(
        owner.scene().unwrap().face(),
        &old_show,
        &old_action.identity,
        &old_action.target,
        vec![],
        1,
    )
    .unwrap();
    let mut evidence_count = 0;
    owner
        .present_for_preparation(
            face(&owner, 2),
            2,
            "front/prepared",
            NativeFaceScene::prepare,
            None,
            &mut NoNativeMaskImages,
            &mut display,
            |evidence| {
                assert_eq!(
                    evidence.receipt.active_play_id,
                    old_show.show.active_play_id
                );
                evidence_count += 1;
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(evidence_count, 1);
    let fresh = owner.show().unwrap().clone();
    assert_ne!(fresh.show_id, old_show.show_id);
    assert!(owner.submit(stale).is_err());
    assert_eq!(owner.show(), Some(&fresh));
}

#[test]
fn semantic_submission_keeps_drained_kernel_until_explicit_preparation() {
    let mut owner = owner();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    present(&mut owner, 1, &mut display).unwrap();
    let show = owner.show().unwrap().clone();
    let interaction = FaceInteraction::new(
        owner.scene().unwrap().face(),
        &show,
        "finish",
        "front/prepared",
        vec![],
        1,
    )
    .unwrap();
    owner.submit(interaction).unwrap();
    assert!(owner.show().is_none());
    assert!(owner.storage.is_none());
    assert!(
        owner.completed.is_some(),
        "submission retains drained original backing without rearming"
    );
    assert!(!owner.advance_reading_settle().unwrap());
    let pixels = owner.compositor.allocated_pixels();
    let mut transferred = false;
    owner
        .present_for_preparation(
            face(&owner, 2),
            2,
            "front/prepared",
            NativeFaceScene::prepare,
            None,
            &mut NoNativeMaskImages,
            &mut display,
            |evidence| {
                transferred = true;
                assert_eq!(evidence.receipt.active_play_id, show.show.active_play_id);
                Ok(())
            },
        )
        .unwrap();
    assert!(transferred);
    assert!(owner.show().is_some());
    assert_eq!(owner.compositor.allocated_pixels(), pixels);
}

#[test]
fn same_face_new_show_and_changed_face_keep_exact_original_raster_and_kernel() {
    let mut owner = owner();
    let kernel = owner.storage.as_ref().unwrap().backing_identity();
    let raster = owner.compositor.retained_buffer_identity(&owner.surface);
    let pixels = owner.compositor.allocated_pixels();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    let old_receipt = present(&mut owner, 1, &mut display).unwrap();
    let same = owner.scene().unwrap().face().clone();
    let old = owner.show().unwrap().clone();
    let stale = FaceInteraction::new(&same, &old, "finish", "front/prepared", vec![], 1).unwrap();
    let mut transferred = 0;
    owner
        .present_for_preparation(
            same.clone(),
            2,
            "front/prepared",
            NativeFaceScene::prepare,
            None,
            &mut NoNativeMaskImages,
            &mut display,
            |evidence| {
                transferred += 1;
                assert_eq!(evidence.receipt.active_play_id, old.show.active_play_id);
                Ok(())
            },
        )
        .unwrap();
    let fresh = owner.show().unwrap().clone();
    assert_eq!(fresh.face_id, old.face_id);
    assert_eq!(fresh.face_revision, old.face_revision);
    assert_ne!(fresh.show_id, old.show_id);
    assert_eq!(transferred, 1);
    assert_eq!(
        owner.compositor.retained_buffer_identity(&owner.surface),
        raster
    );
    assert_eq!(owner.compositor.allocated_pixels(), pixels);
    assert!(
        owner
            .compositor
            .scanout_acknowledgement(&old_receipt, 1)
            .is_none()
    );
    assert!(owner.submit(stale).is_err());
    assert_eq!(owner.show(), Some(&fresh));
    // A canonical old Show cannot withdraw the newer occurrence's binding.
    assert!(
        owner
            .compositor
            .retire_mask_binding(&same, &old, &owner.display_base)
            .is_err()
    );
    assert!(owner.keyboard_ready().unwrap());
    present(&mut owner, 3, &mut display).unwrap();
    assert_eq!(
        owner.compositor.retained_buffer_identity(&owner.surface),
        raster
    );
    assert_eq!(owner.compositor.allocated_pixels(), pixels);
    let (storage, _) = owner.session.take().unwrap().retire_retained().unwrap();
    assert_eq!(storage.backing_identity(), kernel);
}

#[test]
fn same_face_refresh_commit_failure_cannot_reuse_old_show_or_acknowledgement() {
    let mut owner = owner();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    let receipt = present(&mut owner, 1, &mut display).unwrap();
    let face = owner.scene().unwrap().face().clone();
    let old = owner.show().unwrap().clone();
    let raster = owner.compositor.retained_buffer_identity(&owner.surface);
    display.fail_commit = true;
    assert!(
        owner
            .present_for_preparation(
                face,
                2,
                "front/prepared",
                NativeFaceScene::prepare,
                None,
                &mut NoNativeMaskImages,
                &mut display,
                |_| Ok(())
            )
            .is_err()
    );
    assert!(owner.show().is_none());
    assert!(
        owner
            .compositor
            .scanout_acknowledgement(&receipt, 1)
            .is_none()
    );
    assert_eq!(
        owner.compositor.retained_buffer_identity(&owner.surface),
        raster
    );
    assert!(!matches!(
        owner.compositor.route_keyboard(&old.show.manifestation_id),
        Ok(crate::native_compositor::InputRoute::Delivered(_))
    ));
}

#[test]
fn failed_retirement_evidence_transfer_still_withdraws_old_pixel_input_authority() {
    let mut owner = owner();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    let receipt = present(&mut owner, 1, &mut display).unwrap();
    let old = owner.show().unwrap().clone();
    assert!(owner.retire_for_preparation(|_| Err(Error::Plan)).is_err());
    assert!(owner.show().is_none());
    assert!(
        owner
            .compositor
            .scanout_acknowledgement(&receipt, 1)
            .is_none()
    );
    assert!(!matches!(
        owner.compositor.route_keyboard(&old.show.manifestation_id),
        Ok(crate::native_compositor::InputRoute::Delivered(_))
    ));
}

#[test]
fn bounded_local_refusals_repaint_same_show_and_identity_failures_stay_distinct() {
    let mut owner = owner();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    present(&mut owner, 1, &mut display).unwrap();
    let show = owner.show().unwrap().clone();
    let face = owner.scene().unwrap().face().clone();
    for refusal in [
        FaceSceneError::UnavailableAction,
        FaceSceneError::UnsupportedInput,
        FaceSceneError::InputBound,
        FaceSceneError::IncompleteInput,
    ] {
        assert!(owner.present_local_refusal(refusal).unwrap());
        assert!(owner.repaint_pending());
        assert!(
            owner
                .flush(&mut NoNativeMaskImages, &mut display)
                .unwrap()
                .is_some()
        );
        assert_eq!(owner.show(), Some(&show));
        assert_eq!(owner.scene().unwrap().face(), &face);
    }
    assert!(
        !owner
            .present_local_refusal(FaceSceneError::StaleFace)
            .unwrap()
    );
    assert!(!owner.repaint_pending());
}

#[test]
fn hosted_repaint_draws_views_at_rest_and_opens_the_tray_during_settle() {
    #[derive(Default)]
    struct Readout {
        saw_handle: bool,
        saw_tray: bool,
    }
    impl PreparedNativeMaskImages for Readout {
        fn with_frame<R>(
            &mut self,
            _: &Face,
            _: &MaskShow,
            frame: &FaceFrame<'_>,
            render: impl FnOnce(Option<&dyn ImageResolver>) -> Result<R, NativeCompositorError>,
        ) -> Result<R, NativeCompositorError> {
            for command in frame.scene.commands() {
                self.saw_handle |= command.payload() == "Views";
                self.saw_tray |= command.payload() == "Reading views";
            }
            render(None)
        }
    }

    let mut owner = owner();
    let mut display = Display {
        writes: 0,
        commits: 0,
        fail_commit: false,
    };
    present(&mut owner, 1, &mut display).unwrap();
    owner.scene.as_mut().unwrap().enable_touch_reading_shelf();
    let show = owner.show().unwrap().clone();
    let mut readout = Readout::default();
    owner.dirty = true;
    owner.flush(&mut readout, &mut display).unwrap();
    assert!(readout.saw_handle);

    owner.pointer_sample(420, 200, true, true, 1).unwrap();
    owner.pointer_sample(200, 200, true, false, 2).unwrap();
    owner.pointer_sample(200, 200, false, false, 3).unwrap();
    assert!(owner.reading_settle_pending());
    owner.pointer_sample(376, 450, true, true, 4).unwrap();
    owner.pointer_sample(380, 406, false, false, 5).unwrap();
    assert!(!owner.reading_settle_pending());
    owner.flush(&mut readout, &mut display).unwrap();
    assert!(readout.saw_tray);
    assert_eq!(owner.show(), Some(&show));
}
