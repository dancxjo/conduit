//! Shared authored metric preparation; preserves exact Face, focus and actions.
use super::*;
// Ordinary typed author proposals exercise arbitrary sizes independently of
// Field resource registration; these are test values, never physical proof.
fn metric_proposal(body: u16, small: u16, leading: u16) -> conduit_face::LookInfo {
    metric_proposal_with_gap(body, small, leading, 4)
}
pub(super) fn metric_proposal_with_gap(
    body: u16,
    small: u16,
    leading: u16,
    gap: u16,
) -> conduit_face::LookInfo {
    metric_proposal_with_insets(body, small, leading, gap, 10, 7)
}
pub(super) fn metric_proposal_with_insets(
    body: u16,
    small: u16,
    leading: u16,
    gap: u16,
    inline: u16,
    block: u16,
) -> conduit_face::LookInfo {
    metric_proposal_with_panel(body, small, leading, gap, inline, block, 12)
}
pub(super) fn metric_proposal_with_panel(
    body: u16,
    small: u16,
    leading: u16,
    gap: u16,
    inline: u16,
    block: u16,
    panel: u16,
) -> conduit_face::LookInfo {
    metric_proposal_with_focus(body, small, leading, gap, (inline, block, panel), 3)
}
pub(super) fn metric_proposal_with_focus(
    body: u16,
    small: u16,
    leading: u16,
    gap: u16,
    insets: (u16, u16, u16),
    focus: u16,
) -> conduit_face::LookInfo {
    let (inline, block, panel) = insets;
    use conduit_face::*;
    let base = engineering_look().unwrap();
    let LookVisualFacetOption::Some(visual) = base.visual() else {
        panic!("visual")
    };
    let t = visual.tokens();
    let tokens = LookVisualTokensInfo::new(
        *t.background(),
        *t.bootstrap_surface(),
        *t.emphasis(),
        *t.failure(),
        *t.focus(),
        focus,
        leading,
        *t.muted(),
        *t.radius_control_px(),
        *t.radius_panel_px(),
        *t.reading_paper(),
        block,
        inline,
        panel,
        gap,
        *t.structure_primary(),
        *t.structure_secondary(),
        *t.success(),
        *t.surface(),
        *t.text_primary(),
        *t.text_secondary(),
        body,
        small,
        *t.warning(),
        *t.workbench_canvas(),
    )
    .unwrap();
    let id = alloc::format!(
        "test/native-metric-{body}-{small}-{leading}-{gap}-{inline}-{block}-{panel}-{focus}"
    );
    let expression = VisualExpressionInfo::new(
        VisualDensityPreference::Compact,
        id.clone(),
        VisualMotionPreference::None,
        VisualPalettePreference::Editorial,
        100,
        VisualTypographyPreference::Engineering,
        2,
    )
    .unwrap();
    LookInfo::new(
        base.generative().clone(),
        id,
        base.spoken().clone(),
        2,
        LookVisualFacetOption::some(expression, tokens).unwrap(),
    )
    .unwrap()
}
#[test]
fn authored_look_metrics_keep_exact_face_and_measure_all_graphical_text() {
    let face = tests::face(2);
    let focus = FaceFocusRequest {
        action_id: "edit".into(),
        argument_name: Some("value".into()),
    };
    for look in [
        conduit_face::engineering_look().unwrap(),
        conduit_face::field_instrument_day_look().unwrap(),
        conduit_face::field_instrument_night_look().unwrap(),
        metric_proposal(18, 16, 150),
        metric_proposal(20, 18, 160),
    ] {
        for scale in [100, 125, 200] {
            let admitted = conduit_face::admit_visual_look(
                &look,
                conduit_face::VisualUserConstraints {
                    forced_colors: false,
                    reduced_motion: true,
                    minimum_text_scale_percent: scale,
                    maximum_supported_text_scale_percent: 200,
                },
            )
            .unwrap();
            let mut scene =
                NativeFaceScene::prepare_visual_look(face.clone(), 800, 600, true, &admitted)
                    .unwrap();
            scene.focus_named(&focus).unwrap();
            assert_eq!(scene.focused_request(), Some(focus.clone()));
            assert_eq!(scene.face(), &face);
            for _ in 0..scene.pages() {
                for command in scene.frame().unwrap().scene.commands() {
                    if command.kind == conduit_face::GraphicsCommandKind::Text {
                        let measured = TextLayout::new_selected(
                            command.payload(),
                            scene.typography.style(command.text_role().into()),
                            command.bounds.width,
                            scale,
                        )
                        .unwrap()
                        .finish_height();
                        assert!(
                            measured <= u32::from(command.bounds.height),
                            "{}",
                            command.payload()
                        );
                    }
                }
                scene.turn_page(true);
            }
            assert_eq!(scene.face(), &face);
        }
    }
}
#[test]
fn authored_look_metrics_do_not_change_control_identity_or_reading_order() {
    let face = tests::face(2);
    let mut reference = None;
    for look in [
        conduit_face::engineering_look().unwrap(),
        conduit_face::field_instrument_day_look().unwrap(),
        conduit_face::field_instrument_night_look().unwrap(),
        metric_proposal(18, 16, 150),
        metric_proposal(20, 18, 160),
    ] {
        let admitted = conduit_face::admit_visual_look(
            &look,
            conduit_face::VisualUserConstraints {
                forced_colors: false,
                reduced_motion: true,
                minimum_text_scale_percent: 100,
                maximum_supported_text_scale_percent: 200,
            },
        )
        .unwrap();
        let mut scene =
            NativeFaceScene::prepare_visual_look(face.clone(), 800, 600, true, &admitted).unwrap();
        let mut controls = alloc::vec![];
        for _ in 0..scene.pages() {
            for hit in scene.frame().unwrap().hits {
                controls.push(hit.control);
            }
            scene.turn_page(true);
        }
        assert!(!controls.is_empty());
        if let Some(old) = &reference {
            assert_eq!(&controls, old);
        }
        reference = Some(controls);
        assert_eq!(scene.face(), &face);
    }
}

#[test]
fn selected_metrics_apply_to_checked_recipe_and_mechanical_layout() {
    let face = structured_source_tests::todo();
    let structure = structured_source_tests::structure(
        conduit_face::TODO_LAYOUT_MASK_SOURCE,
        "todo-component-grouped",
        &face,
    );
    let mut reference = None;
    for look in [
        conduit_face::field_instrument_day_look().unwrap(),
        conduit_face::field_instrument_night_look().unwrap(),
        metric_proposal(18, 16, 150),
        metric_proposal(20, 18, 160),
    ] {
        for scale in [100, 200] {
            let admitted = conduit_face::admit_visual_look(
                &look,
                conduit_face::VisualUserConstraints {
                    forced_colors: false,
                    reduced_motion: true,
                    minimum_text_scale_percent: scale,
                    maximum_supported_text_scale_percent: 200,
                },
            )
            .unwrap();
            let conduit_face::LookVisualFacetOption::Some(visual) = admitted.selected.visual()
            else {
                panic!("selected visual Look");
            };
            let expected = Typography::with_look_metrics(
                admitted.visual.expression.typography,
                visual.tokens(),
                200,
            )
            .unwrap();
            let configured = NativeFaceScene::prepare_configured_look(
                face.clone(),
                800,
                600,
                true,
                structure.recipe(),
                &admitted,
            )
            .unwrap();
            let structured =
                NativeFaceScene::prepare_structured_look(&structure, 800, 600, true, &admitted)
                    .unwrap();
            for mut scene in [configured, structured] {
                assert_eq!(scene.face(), &face);
                assert_eq!(scene.typography, expected);
                assert_eq!(scene.text_scale_percent, scale);
                let mut controls = alloc::vec![];
                for _ in 0..scene.pages() {
                    let frame = scene.frame().unwrap();
                    controls.extend(frame.hits.into_iter().map(|hit| hit.control));
                    for command in frame.scene.commands() {
                        if command.kind == conduit_face::GraphicsCommandKind::Text {
                            let height = TextLayout::new_selected(
                                command.payload(),
                                expected.style(command.text_role().into()),
                                command.bounds.width,
                                scale,
                            )
                            .unwrap()
                            .finish_height();
                            assert!(
                                height <= u32::from(command.bounds.height),
                                "{}",
                                command.payload()
                            );
                        }
                    }
                    scene.turn_page(true);
                }
                assert!(!controls.is_empty());
                if let Some(previous) = &reference {
                    assert_eq!(&controls, previous);
                }
                reference = Some(controls);
            }
        }
    }
}

std::thread_local! {
    pub(super) static READER_PASSES: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

#[test]
fn configured_looks_prepare_one_document_and_keep_exact_source_controls() {
    use conduit_face::*;
    for (source, component, face) in [
        (
            CRECHE_LAYOUT_MASK_SOURCE,
            "creche-component-columns",
            naming_acceptance_tests::actual_face(),
        ),
        (
            TODO_LAYOUT_MASK_SOURCE,
            "todo-component-grouped",
            structured_source_tests::todo(),
        ),
    ] {
        let structure = structured_source_tests::structure(source, component, &face);
        let mut reference = None;
        for look in [
            metric_proposal_with_insets(18, 16, 150, 4, 8, 4),
            metric_proposal_with_insets(20, 18, 160, 10, 16, 12),
        ] {
            let admitted = admit_visual_look(
                &look,
                VisualUserConstraints {
                    forced_colors: false,
                    reduced_motion: true,
                    minimum_text_scale_percent: 100,
                    maximum_supported_text_scale_percent: 200,
                },
            )
            .unwrap();
            READER_PASSES.with(|passes| passes.set(0));
            let mut scene = NativeFaceScene::prepare_configured_look(
                face.clone(),
                1280,
                800,
                true,
                structure.recipe(),
                &admitted,
            )
            .unwrap();
            assert_eq!(READER_PASSES.with(|passes| passes.get()), 1);
            assert_eq!(scene.face(), &face);
            let mut controls = Vec::new();
            let mut geometry = Vec::new();
            for page in 0..scene.pages() {
                scene.page = page;
                let frame = scene.frame().unwrap();
                assert!(frame.scene.commands().len() <= MAX_GRAPHICS_COMMANDS);
                for hit in &frame.hits {
                    let x = hit.bounds.x + (hit.bounds.width / 2) as i16;
                    let y = hit.bounds.y + (hit.bounds.height / 2) as i16;
                    let resolved = frame.hit_test(x, y).unwrap();
                    assert_eq!(resolved.control, hit.control);
                    assert_eq!(resolved.action, &face.actions[hit.control.action]);
                    controls.push(hit.control);
                    geometry.push(hit.bounds);
                }
            }
            assert!(!controls.is_empty());
            // Pagination can change the traversal of independent columns.
            // Compare every action and argument, including multiplicity.
            controls.sort_by_key(|control| (control.action, control.argument));
            if let Some((previous, bounds)) = &reference {
                assert_eq!(&controls, previous);
                assert_ne!(&geometry, bounds);
            }
            reference = Some((controls, geometry));
        }
    }
}
