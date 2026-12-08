//! Mask-local view controls. These never submit a Face interaction.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ShelfControl {
    Handle,
    Reading,
    Details,
    Graph,
    Close,
}

fn contains(bounds: LayoutRect, x: i16, y: i16) -> bool {
    let dx = i32::from(x) - i32::from(bounds.x);
    let dy = i32::from(y) - i32::from(bounds.y);
    (0..i32::from(bounds.width)).contains(&dx) && (0..i32::from(bounds.height)).contains(&dy)
}

impl NativeFaceScene {
    /// Select the touch reading affordance for an interactive native surface.
    pub fn enable_touch_reading_shelf(&mut self) {
        self.touch_shelf_enabled = true;
    }

    pub(super) fn shelf_available(&self) -> bool {
        self.touch_shelf_enabled && self.local_input_available && !self.has_pending_input()
    }

    fn shelf_handle(&self) -> LayoutRect {
        LayoutRect {
            x: (self.screen.width / 2 - 32) as i16,
            y: (self.screen.height - 26) as i16,
            width: 64,
            height: 26,
        }
    }

    fn shelf_buttons(&self) -> impl Iterator<Item = (ShelfControl, &'static str, LayoutRect)> + '_ {
        [
            (ShelfControl::Reading, "Reading"),
            (ShelfControl::Details, "Details"),
            (ShelfControl::Graph, "Graph"),
            (ShelfControl::Close, "Close"),
        ]
        .into_iter()
        .filter(|(control, _)| *control != ShelfControl::Graph || self.has_diagram())
        .enumerate()
        .map(move |(index, (control, name))| {
            let columns = if self.has_diagram() { 4 } else { 3 };
            let width = (self.screen.width - 32) / columns;
            let bounds = LayoutRect {
                x: (16 + index as u16 * width) as i16,
                y: (self.screen.height - 78) as i16,
                width: width - 6,
                height: 56,
            };
            (control, name, bounds)
        })
    }

    pub(super) fn shelf_hit(&self, x: i16, y: i16) -> Option<ShelfControl> {
        if !self.shelf_available() {
            return None;
        }
        if self.input.shelf_open {
            return self
                .shelf_buttons()
                .find_map(|(control, _, bounds)| contains(bounds, x, y).then_some(control));
        }
        contains(self.shelf_handle(), x, y).then_some(ShelfControl::Handle)
    }

    pub(super) fn activate_shelf(&mut self, x: i16, y: i16) -> FaceSceneInput {
        let Some(control) = self.shelf_hit(x, y) else {
            return FaceSceneInput::Unchanged;
        };
        self.input.shelf_open = control == ShelfControl::Handle;
        match control {
            ShelfControl::Reading => self.show_details(false),
            ShelfControl::Details => self.show_details(true),
            ShelfControl::Graph => self.show_diagram(true),
            ShelfControl::Handle | ShelfControl::Close => {}
        }
        FaceSceneInput::Changed
    }

    pub(super) fn append_shelf_handle(
        &self,
        scene: &mut GraphicsScene,
    ) -> Result<(), FaceSceneError> {
        if scene.commands().len() == conduit_face::MAX_GRAPHICS_COMMANDS {
            return Ok(());
        }
        push(
            scene,
            GraphicsCommand::text(
                self.shelf_handle(),
                self.screen,
                GraphicsPaintRole::Accent,
                "Views",
            )
            .and_then(|command| command.with_text_role(GraphicsTextRole::Label)),
        )
    }

    pub(super) fn shelf_frame(&self) -> Result<FaceFrame<'_>, FaceSceneError> {
        let mut scene = self.frame_at_page(self.page)?.scene;
        let shelf = LayoutRect {
            x: 0,
            y: (self.screen.height - 144) as i16,
            width: self.screen.width,
            height: 144,
        };
        // The shelf owns at most ten commands. When a full document cannot
        // share that space, paint its modal surface on a separate frame.
        let bounds = if scene.commands().len() + 11 <= conduit_face::MAX_GRAPHICS_COMMANDS {
            shelf
        } else {
            scene = GraphicsScene::empty();
            self.screen
        };
        push(
            &mut scene,
            GraphicsCommand::rect(
                bounds,
                self.screen,
                GraphicsPaintRole::Background,
                GraphicsShapeStyle::Fill,
            ),
        )?;
        push(
            &mut scene,
            GraphicsCommand::rect(
                LayoutRect { height: 1, ..shelf },
                self.screen,
                GraphicsPaintRole::Accent,
                GraphicsShapeStyle::Fill,
            ),
        )?;
        let heading = LayoutRect {
            x: 20,
            y: (self.screen.height - 127) as i16,
            width: self.screen.width - 40,
            height: 36,
        };
        push(
            &mut scene,
            GraphicsCommand::text(
                heading,
                self.screen,
                GraphicsPaintRole::Accent,
                "Reading views",
            )
            .and_then(|command| command.with_text_role(GraphicsTextRole::Heading)),
        )?;
        for (_, name, bounds) in self.shelf_buttons() {
            push(
                &mut scene,
                GraphicsCommand::rect(
                    bounds,
                    self.screen,
                    GraphicsPaintRole::Accent,
                    GraphicsShapeStyle::RoundedStroke,
                ),
            )?;
            let label = LayoutRect {
                x: bounds.x + 8,
                y: bounds.y + 15,
                width: bounds.width - 16,
                height: 30,
            };
            push(
                &mut scene,
                GraphicsCommand::text(label, self.screen, GraphicsPaintRole::Foreground, name)
                    .and_then(|command| command.with_text_role(GraphicsTextRole::Label)),
            )?;
        }
        Ok(FaceFrame {
            continuation: None,
            scene,
            face_id: &self.face.identity,
            revision: self.face.revision,
            page: self.page,
            pages: self.pages(),
            hits: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_opens_graph_and_reads_the_same_subject_across_show_renewal() {
        let face: Face = serde_json::from_str(include_str!(
            "../../../../proof/conformance/face-waist/domain-derived/patchbay-face.json"
        ))
        .unwrap();
        let show = super::super::tests::fixture::show(&face);
        let mut scene = NativeFaceScene::prepare(face.clone(), 1024, 600).unwrap();
        scene.enable_touch_reading_shelf();
        let tap = |scene: &mut NativeFaceScene, x, y| {
            scene.pointer_sample(x, y, true, true, &show, 1).unwrap();
            assert!(matches!(
                scene.pointer_sample(x, y, false, false, &show, 1).unwrap(),
                FaceSceneInput::Changed
            ));
        };
        scene
            .pointer_sample(512, 592, true, true, &show, 1)
            .unwrap();
        scene
            .pointer_sample(512, 530, true, false, &show, 1)
            .unwrap();
        scene
            .pointer_sample(512, 500, false, false, &show, 1)
            .unwrap();
        assert!(scene.input.shelf_open);
        assert_eq!(scene.page(), 0);
        assert!(scene.frame().unwrap().hits.is_empty());
        tap(&mut scene, 550, 547);
        assert!(scene.showing_diagram());
        let mut drawing = GraphicsScene::empty();
        let hits = diagram::append(&mut drawing, &face, scene.screen, 0, None).unwrap();
        let (bounds, identity) = hits.gears[0].unwrap();
        tap(&mut scene, bounds.x + 8, bounds.y + 8);
        let position = scene.reading_position().unwrap();
        let mut renewed = NativeFaceScene::prepare(face.clone(), 1024, 600).unwrap();
        renewed.enable_touch_reading_shelf();
        assert!(renewed.restore_reading_position(position));
        let graph = renewed.graph_projection().unwrap();
        assert_eq!(graph.cursor.focus.as_deref(), Some(identity));
        let linear = conduit_face::render_linear_navigation(
            &face,
            &graph.navigation,
            &graph.projection,
            &graph.cursor,
        )
        .unwrap();
        assert!(linear.lines.iter().any(|line| line.contains(identity)));
        let spoken = conduit_face::plan_navigation_utterances(
            &face,
            &graph.navigation,
            &graph.projection,
            &graph.cursor,
        )
        .unwrap();
        let subject = face
            .subjects
            .iter()
            .find(|subject| subject.identity == identity)
            .unwrap();
        assert!(
            spoken
                .clauses
                .iter()
                .any(|clause| clause.text.contains(&subject.name))
        );
    }
}
