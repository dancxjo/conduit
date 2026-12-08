//! Bounded tap/swipe arbitration over one exact Show, without device history.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Control(FaceControl),
    Subject(usize),
    Page(bool),
    Shelf(reading_shelf::ShelfControl),
}

pub(super) struct PendingGesture {
    target: Option<Target>,
    swipe: bool,
    horizontal: bool,
    shelf_start: bool,
    vertical: bool,
    offset: i16,
    x: i16,
    y: i16,
    show: [u8; 32],
    context: (usize, bool, bool),
}

impl NativeFaceScene {
    /// Local presentation offset; never changes the semantic Face or Show.
    pub fn page_drag_offset(&self) -> i16 {
        self.input
            .pointer
            .as_ref()
            .map_or(0, |gesture| gesture.offset)
    }

    pub(crate) fn page_drag_bounds(&self) -> LayoutRect {
        LayoutRect {
            x: self.page_drag_offset(),
            ..self.screen
        }
    }

    pub(crate) fn pressed_control(&self) -> Option<FaceControl> {
        self.input
            .pointer
            .as_ref()
            .and_then(|tap| match tap.target {
                Some(Target::Control(control)) => Some(control),
                _ => None,
            })
    }

    pub(super) fn pressed_page(&self) -> Option<bool> {
        self.input
            .pointer
            .as_ref()
            .and_then(|tap| match tap.target {
                Some(Target::Page(forward)) => Some(forward),
                _ => None,
            })
    }

    pub fn cancel_pointer_gesture(&mut self) -> bool {
        self.input.pointer.take().is_some() | self.cancel_reading_settle()
    }

    /// A tap permanently loses its target after eight logical pixels or leaving
    /// its hit. A page swipe may continue, but completes only on release with
    /// horizontal travel of at least max(48, width/5). The first dominant axis
    /// beyond tap slop locks reading intent; vertical starts cannot become page
    /// swipes. Both interpretations retain one exact Show/view basis.
    pub fn pointer_sample(
        &mut self,
        x: i16,
        y: i16,
        pressed: bool,
        press_edge: bool,
        show: &MaskShow,
        sequence: u64,
    ) -> Result<FaceSceneInput, FaceSceneError> {
        if !self.local_input_available {
            self.cancel_pointer_gesture();
            return Err(FaceSceneError::UnsupportedInput);
        }
        if let Err(error) = self.check_show(show) {
            self.cancel_pointer_gesture();
            return Err(error);
        }
        if x < 0 || y < 0 || x as u16 >= self.screen.width || y as u16 >= self.screen.height {
            return Ok(if self.cancel_pointer_gesture() {
                FaceSceneInput::Changed
            } else {
                FaceSceneInput::Unchanged
            });
        }
        if self.reading_settle_pending() {
            self.cancel_pointer_gesture();
            return Ok(FaceSceneInput::Changed);
        }
        if !press_edge && self.input.pointer.is_none() {
            return Ok(FaceSceneInput::Unchanged);
        }
        let target = if press_edge
            || self
                .input
                .pointer
                .as_ref()
                .is_some_and(|tap| tap.target.is_some())
        {
            self.pointer_target(x, y)?
        } else {
            None
        };
        if press_edge {
            let swipe = !self.input.shelf_open && self.page_controls()?.is_some();
            let shelf_start = target == Some(Target::Shelf(reading_shelf::ShelfControl::Handle));
            self.input.pointer = (target.is_some() || swipe).then_some(PendingGesture {
                target,
                swipe,
                horizontal: false,
                shelf_start,
                vertical: false,
                offset: 0,
                x,
                y,
                show: Sha256::digest(show.show_id.as_str().as_bytes()).into(),
                context: (self.page, self.showing_details, self.showing_diagram),
            });
            return Ok(if self.input.pointer.is_some() {
                FaceSceneInput::Changed
            } else {
                FaceSceneInput::Unchanged
            });
        }
        let Some(tap) = self.input.pointer.as_ref() else {
            return Ok(FaceSceneInput::Unchanged);
        };
        if tap.show != <[u8; 32]>::from(Sha256::digest(show.show_id.as_str().as_bytes()))
            || tap.context != (self.page, self.showing_details, self.showing_diagram)
        {
            self.cancel_pointer_gesture();
            return Ok(FaceSceneInput::Changed);
        }
        let dx = i32::from(x) - i32::from(tap.x);
        let dy = y.abs_diff(tap.y);
        let lost_target =
            tap.target.is_some() && (target != tap.target || dx.unsigned_abs() > 8 || dy > 8);
        let controls = self.page_controls()?;
        let tap = self.input.pointer.as_mut().unwrap();
        let previous_offset = tap.offset;
        if lost_target {
            tap.target = None;
        }
        if !tap.horizontal && !tap.vertical {
            if dy > 8 && u32::from(dy) >= dx.unsigned_abs() {
                tap.vertical = true;
                tap.swipe = false;
            } else if dx.unsigned_abs() > 8 && dx.unsigned_abs() > u32::from(dy) {
                tap.horizontal = true;
            }
        }
        tap.offset = if tap.swipe && tap.horizontal {
            let available = controls.is_some_and(|controls| {
                if dx < 0 {
                    controls.can_next
                } else {
                    controls.can_previous
                }
            });
            let travel = if available { dx } else { dx / 4 };
            let limit = i32::from(self.screen.width.saturating_sub(1)).min(i32::from(i16::MAX));
            travel.clamp(-limit, limit) as i16
        } else {
            0
        };
        if pressed {
            return Ok(if lost_target || previous_offset != tap.offset {
                FaceSceneInput::Changed
            } else {
                FaceSceneInput::Unchanged
            });
        }
        let tap = self.input.pointer.take().unwrap();
        if tap.shelf_start
            && tap.vertical
            && !tap.horizontal
            && i32::from(tap.y) - i32::from(y) >= 40
            && self.shelf_available()
        {
            self.input.shelf_open = true;
            return Ok(FaceSceneInput::Changed);
        }
        if tap.swipe
            && tap.horizontal
            && dx.unsigned_abs() >= u32::from((self.screen.width / 5).max(48))
            && self.page_controls()?.is_some()
        {
            let before = self.page;
            self.turn_page(dx < 0);
            self.begin_reading_settle(before, tap.offset, tap.show);
            return Ok(
                if self.page != before || tap.offset != 0 || previous_offset != 0 {
                    FaceSceneInput::Changed
                } else {
                    FaceSceneInput::Unchanged
                },
            );
        }
        if tap.target.is_some() {
            // Only a completed tap enters the existing semantic input path.
            self.pointer(x, y, show, sequence)
        } else {
            self.begin_reading_settle(self.page, tap.offset, tap.show);
            Ok(if lost_target || tap.offset != 0 || previous_offset != 0 {
                FaceSceneInput::Changed
            } else {
                FaceSceneInput::Unchanged
            })
        }
    }

    fn pointer_target(&self, x: i16, y: i16) -> Result<Option<Target>, FaceSceneError> {
        if let Some(control) = self.shelf_hit(x, y) {
            return Ok(Some(Target::Shelf(control)));
        }
        if self.input.shelf_open {
            return Ok(None);
        }
        if let Some((forward, available)) = self.page_target(x, y)? {
            return Ok(available.then_some(Target::Page(forward)));
        }
        if self.showing_diagram {
            let mut drawing = GraphicsScene::empty();
            let hits = diagram::append(
                &mut drawing,
                &self.face,
                self.screen,
                self.page,
                self.look_corners.map(|corners| corners.panel),
            )?;
            return Ok(hits
                .hit_test(x, y)
                .and_then(|identity| {
                    self.face
                        .subjects
                        .iter()
                        .position(|subject| subject.identity == identity)
                })
                .map(Target::Subject));
        }
        Ok(self
            .frame()?
            .hit_test(x, y)
            .map(|hit| Target::Control(hit.control)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_preserves_admitted_extent_and_cancellation_restores_origin() {
        let face = super::super::tests::face(7);
        let show = super::super::tests::fixture::show(&face);
        let mut scene = NativeFaceScene::prepare(face, 320, 240).unwrap();
        scene.show_details(true);
        assert!(scene.page_controls().unwrap().is_some());
        scene
            .pointer_sample(200, 100, true, true, &show, 1)
            .unwrap();
        scene
            .pointer_sample(120, 100, true, false, &show, 2)
            .unwrap();
        assert_eq!(scene.page_drag_offset(), -80);
        assert_eq!(
            scene.page_drag_bounds(),
            LayoutRect {
                x: -80,
                y: 0,
                width: 320,
                height: 240,
            }
        );
        assert!(scene.cancel_pointer_gesture());
        assert_eq!(scene.page_drag_offset(), 0);
        assert_eq!(scene.page_drag_bounds(), scene.screen);
    }

    #[test]
    fn wrapped_control_reuses_one_admitted_marker() {
        let mut face = super::super::tests::face(7);
        for action in &mut face.actions {
            action.name =
                "A deliberately long label for a control that wraps across several measured rows "
                    .repeat(4);
        }
        let face = Face::new_with_semantics(
            face.revision,
            face.basis,
            face.subjects,
            face.relationships,
            face.properties,
            face.text,
            face.actions,
            face.disclosures,
        )
        .unwrap();
        let show = super::super::tests::fixture::show(&face);
        let mut scene = NativeFaceScene::prepare(face, 320, 480).unwrap();
        scene
            .focus_named(&FaceFocusRequest {
                action_id: "finish".into(),
                argument_name: None,
            })
            .unwrap();
        let control = scene.focused().unwrap();
        assert!(
            scene
                .rows()
                .iter()
                .filter(|row| row.page == scene.page() && row.control == Some(control))
                .count()
                > 1
        );
        let frame = scene.frame().unwrap();
        let count = frame.scene.commands().len();
        let hit = frame
            .hits
            .iter()
            .find(|hit| hit.control == control)
            .unwrap();
        let (x, y) = (hit.bounds.x + 4, hit.bounds.y + 4);
        scene.pointer_sample(x, y, true, true, &show, 1).unwrap();
        assert_eq!(scene.focused(), Some(control));
        assert_eq!(
            scene.frame().unwrap().scene.commands().len(),
            count,
            "wrapped rows must share the original single focus-marker budget"
        );
    }
}
