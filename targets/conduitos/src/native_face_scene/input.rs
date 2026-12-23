//! Mask-local replacement buffers. No current value is inferred from Face prose.
use super::*;
use alloc::{boxed::Box, string::String, vec};
use conduit_face::{ManifestationLifecycle, UTF8_TEXT_VALUE_KIND};
use conduit_human::{KeyEvent, KeyModifiers, KeyTransition, PreparedKeymap};

/// A navigation wish, resolved afresh after the producer accepts an interaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceFocusRequest {
    pub action_id: String,
    pub argument_name: Option<String>,
}

#[derive(Debug)]
pub enum FaceSceneInput {
    Unchanged,
    Changed,
    Submitted {
        interaction: Box<FaceInteraction>,
        next_focus: Option<FaceFocusRequest>,
    },
}

#[derive(Default)]
pub(super) struct InputState {
    keymap: PreparedKeymap,
    action: Option<usize>,
    values: Vec<Option<Vec<u8>>>,
    pub(super) submitted: bool,
    pub(super) shelf_open: bool,
    pub(super) pointer: Option<super::pointer_gesture::PendingGesture>,
}

#[path = "input/preview.rs"]
mod preview;

impl InputState {
    pub(super) fn has_pending_input(&self) -> bool {
        self.action.is_some() || self.submitted
    }
}

#[path = "input/command_draft.rs"]
mod command_draft;

impl NativeFaceScene {
    pub(crate) fn disable_local_input(&mut self) {
        self.cancel_pointer_gesture();
        self.focus = None;
        self.local_input_available = false;
        self.interaction_admitted = false;
    }

    /// Resolve a named navigation request against this fresh Face, not an old
    /// action index. A missing/removed/unavailable target refuses explicitly.
    pub fn focus_named(&mut self, request: &FaceFocusRequest) -> Result<(), FaceSceneError> {
        self.cancel_pointer_gesture();
        if !self.interaction_admitted {
            return Err(FaceSceneError::InputUnavailable);
        }
        let (action_index, action) = self
            .face
            .actions
            .iter()
            .enumerate()
            .find(|(_, action)| action.identity == request.action_id)
            .ok_or(FaceSceneError::UnknownControl)?;
        let argument = request
            .argument_name
            .as_ref()
            .map(|name| {
                action
                    .arguments
                    .iter()
                    .position(|argument| &argument.name == name)
                    .ok_or(FaceSceneError::UnknownControl)
            })
            .transpose()?;
        let mut control = FaceControl {
            action: action_index,
            argument,
        };
        self.resolve(&self.face.identity, self.face.revision, control)?;
        if super::boolean_choice::applies(&self.face, control) {
            control.argument = None;
        }
        let primary = self.primary.iter().find(|row| row.control == Some(control));
        let page = primary
            .or_else(|| self.details.iter().find(|row| row.control == Some(control)))
            .ok_or(FaceSceneError::UnknownControl)?
            .page;
        if let Some(reading) = self.graph_reading.as_mut() {
            reading.active = false;
        }
        self.showing_details = primary.is_none();
        self.showing_diagram = false;
        self.focus = Some(control);
        self.page = page;
        Ok(())
    }

    /// Pointer coordinates use the exact currently displayed page. Clicking a
    /// field focuses it; clicking an argument-free action submits it. Dirty
    /// free text commits before changing focus. Finite choices and command
    /// arguments require explicit submission and cancel on leaving the action.
    pub fn pointer(
        &mut self,
        x: i16,
        y: i16,
        show: &MaskShow,
        sequence: u64,
    ) -> Result<FaceSceneInput, FaceSceneError> {
        if !self.local_input_available {
            return Err(FaceSceneError::UnsupportedInput);
        }
        self.check_show(show)?;
        if self.page_drag_offset() != 0 || self.reading_settle_pending() {
            self.cancel_pointer_gesture();
            return Ok(FaceSceneInput::Changed);
        }
        if self.shelf_hit(x, y).is_some() || self.input.shelf_open {
            return Ok(self.activate_shelf(x, y));
        }
        if let Some(changed) = self.pointer_page(x, y)? {
            return Ok(if changed {
                FaceSceneInput::Changed
            } else {
                FaceSceneInput::Unchanged
            });
        }
        if self.showing_diagram {
            let mut drawing = GraphicsScene::empty();
            let hits = diagram::append(
                &mut drawing,
                &self.face,
                self.screen,
                self.page,
                self.look_corners.map(|c| c.panel),
            )?;
            let selected = hits.hit_test(x, y).map(String::from);
            if let Some(identity) = selected {
                self.inspect_subject(&self.face.identity.clone(), self.face.revision, &identity)?;
                return Ok(FaceSceneInput::Changed);
            }
            return Ok(FaceSceneInput::Unchanged);
        }
        if !self.interaction_admitted {
            return Ok(FaceSceneInput::Unchanged);
        }
        let control = self.frame()?.hit_test(x, y).map(|hit| hit.control);
        let cancelled = self.discard_command_draft_for(control);
        let Some(control) = control else {
            return if self.commit_on_navigation() {
                self.commit(show, sequence, None)
            } else {
                Ok(if cancelled {
                    FaceSceneInput::Changed
                } else {
                    FaceSceneInput::Unchanged
                })
            };
        };
        if self.commit_on_navigation()
            && self.focus != Some(control)
            && !(self.input.action == Some(control.action)
                && self.input.values.iter().any(Option::is_none))
        {
            return self.commit(show, sequence, Some(self.focus_request(control)));
        }
        if let Some(reading) = self.graph_reading.as_mut() {
            reading.active = false;
        }
        self.focus = Some(control);
        if super::boolean_choice::applies(&self.face, control) && self.input.action.is_none() {
            return self.toggle_boolean(control, show, sequence);
        }
        if control.argument.is_none() && self.face.actions[control.action].arguments.is_empty() {
            self.commit(show, sequence, None)
        } else {
            Ok(FaceSceneInput::Changed)
        }
    }

    pub fn key(
        &mut self,
        event: KeyEvent,
        show: &MaskShow,
        sequence: u64,
    ) -> Result<FaceSceneInput, FaceSceneError> {
        let cancelled = self.cancel_pointer_gesture();
        match self.key_event(event, show, sequence)? {
            FaceSceneInput::Unchanged if cancelled => Ok(FaceSceneInput::Changed),
            result => Ok(result),
        }
    }

    fn key_event(
        &mut self,
        event: KeyEvent,
        show: &MaskShow,
        sequence: u64,
    ) -> Result<FaceSceneInput, FaceSceneError> {
        if !self.local_input_available {
            return Err(FaceSceneError::UnsupportedInput);
        }
        self.check_show(show)?;
        if self.input.shelf_open {
            if event.transition() == KeyTransition::Pressed && event.usage() == 41 {
                self.input.shelf_open = false;
                return Ok(FaceSceneInput::Changed);
            }
            return Ok(FaceSceneInput::Unchanged);
        }
        if let Some(result) = self.graph_key(event)? {
            return Ok(result);
        }
        if !self.interaction_admitted {
            if event.transition() != KeyTransition::Pressed {
                return Ok(FaceSceneInput::Unchanged);
            }
            match event.usage() {
                59 => self.show_details(self.showing_diagram || !self.showing_details),
                60 => self.show_diagram(!self.showing_diagram),
                75 | 78 => self.turn_page(event.usage() == 78),
                _ => return Ok(FaceSceneInput::Unchanged),
            }
            return Ok(FaceSceneInput::Changed);
        }
        if event.transition() != KeyTransition::Pressed {
            let _ = self.input.keymap.apply(event);
            return Ok(FaceSceneInput::Unchanged);
        }
        if !self.input.keymap.is_composing() {
            match event.usage() {
                41 => {
                    self.input = InputState::default();
                    return Ok(FaceSceneInput::Changed);
                }
                43 => {
                    let forward = event.modifiers_after().bits()
                        & (KeyModifiers::LEFT_SHIFT.bits() | KeyModifiers::RIGHT_SHIFT.bits())
                        == 0;
                    let old = self.focus;
                    let old_page = self.page;
                    let next = self
                        .focus_next(forward)
                        .map(|control| self.focus_request(control));
                    if self.commit_on_navigation()
                        && !(self
                            .focus
                            .is_some_and(|control| self.input.action == Some(control.action))
                            && self.input.values.iter().any(Option::is_none))
                    {
                        self.focus = old;
                        self.page = old_page;
                        return self.commit(show, sequence, next);
                    }
                    self.discard_command_draft_for(self.focus);
                    self.input.keymap.reset();
                    return Ok(FaceSceneInput::Changed);
                }
                59 | 60 | 75 | 78 => {
                    if self.commit_on_navigation() {
                        return self.commit(show, sequence, None);
                    }
                    self.discard_command_draft_for(None);
                    if event.usage() == 59 {
                        self.show_details(self.showing_diagram || !self.showing_details);
                    } else if event.usage() == 60 {
                        self.show_diagram(!self.showing_diagram);
                    } else {
                        self.turn_page(event.usage() == 78);
                    }
                    return Ok(FaceSceneInput::Changed);
                }
                40 | 44
                    if self.input.action.is_none()
                        && self.focus.is_some_and(|control| {
                            super::boolean_choice::applies(&self.face, control)
                        }) =>
                {
                    return self.toggle_boolean(self.focus.unwrap(), show, sequence);
                }
                40 if self.focus.is_some() => return self.commit(show, sequence, None),
                79 | 80 => {
                    if let Some(control) = self.focus
                        && self
                            .input
                            .action
                            .is_none_or(|action| action == control.action)
                        && self.face.actions[control.action]
                            .availability
                            .is_available()
                        && let Some(choice) = super::text_field::adjacent(
                            &self.face,
                            control.action,
                            self.input.values.first().and_then(Option::as_deref),
                            event.usage() == 79,
                        )
                    {
                        self.input.action = Some(control.action);
                        self.input.values = vec![Some(choice.as_bytes().to_vec())];
                        self.focus = Some(FaceControl {
                            action: control.action,
                            argument: Some(0),
                        });
                        return Ok(FaceSceneInput::Changed);
                    }
                }
                _ => {}
            }
        }
        // Modifier reports have no text payload. They must remain harmless
        // even while an argument-free action owns focus.
        if (224..=231).contains(&event.usage()) {
            let _ = self.input.keymap.apply(event);
            return Ok(FaceSceneInput::Unchanged);
        }
        let Some(control) = self.focus else {
            return Ok(FaceSceneInput::Unchanged);
        };
        let action = &self.face.actions[control.action];
        let argument_index = control
            .argument
            .or_else(|| (action.arguments.len() == 1).then_some(0))
            .ok_or(FaceSceneError::UnsupportedInput)?;
        let argument = &action.arguments[argument_index];
        let kind = argument.contract.value_kind.as_str();
        if !matches!(kind, UTF8_TEXT_VALUE_KIND | "value/bool") {
            return Err(FaceSceneError::UnsupportedInput);
        }
        let composing = self.input.keymap.is_composing();
        let disposition = self.input.keymap.apply(event);
        let mut value = if self.input.action == Some(control.action) {
            self.input
                .values
                .get(argument_index)
                .and_then(Clone::clone)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if event.usage() == 42 && kind == UTF8_TEXT_VALUE_KIND && !composing {
            let text =
                core::str::from_utf8(&value).map_err(|_| FaceSceneError::UnsupportedInput)?;
            let end = text.char_indices().last().map_or(0, |(index, _)| index);
            value.truncate(end);
        } else if let Ok(Some(fragment)) = disposition {
            if kind == "value/bool" {
                value = match fragment.as_slice() {
                    b"0" => vec![0],
                    b"1" => vec![1],
                    _ => return Err(FaceSceneError::UnsupportedInput),
                };
            } else {
                value.extend_from_slice(fragment.as_slice());
            }
        } else {
            return match disposition {
                Err(_) => Err(FaceSceneError::UnsupportedInput),
                _ => Ok(FaceSceneInput::Unchanged),
            };
        }
        if value.len() > argument.contract.maximum_bytes as usize {
            return Err(FaceSceneError::InputBound);
        }
        if self.input.action != Some(control.action) {
            self.input.action = Some(control.action);
            self.input.values = vec![None; action.arguments.len()];
        }
        let total = self
            .input
            .values
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != argument_index)
            .map(|(_, value)| value.as_ref().map_or(0, Vec::len))
            .sum::<usize>()
            + value.len();
        if total > conduit_face::MAX_FACE_INTERACTION_BYTES {
            return Err(FaceSceneError::InputBound);
        }
        self.input.values[argument_index] = Some(value);
        self.focus = Some(FaceControl {
            action: control.action,
            argument: Some(argument_index),
        });
        Ok(FaceSceneInput::Changed)
    }

    fn toggle_boolean(
        &mut self,
        control: FaceControl,
        show: &MaskShow,
        sequence: u64,
    ) -> Result<FaceSceneInput, FaceSceneError> {
        let selected = super::boolean_choice::selected(&self.face, control.action)
            .ok_or(FaceSceneError::UnsupportedInput)?;
        let action = &self.face.actions[control.action];
        let interaction = self.interaction(
            &self.face.identity,
            self.face.revision,
            control,
            show,
            vec![FaceInteractionArgument {
                name: action.arguments[0].name.clone(),
                value_kind: action.arguments[0].contract.value_kind.as_str().into(),
                value: vec![u8::from(!selected)],
            }],
            sequence,
        )?;
        self.input.submitted = true;
        Ok(FaceSceneInput::Submitted {
            interaction: Box::new(interaction),
            next_focus: Some(FaceFocusRequest {
                action_id: action.identity.clone(),
                argument_name: None,
            }),
        })
    }

    fn commit(
        &mut self,
        show: &MaskShow,
        sequence: u64,
        next_focus: Option<FaceFocusRequest>,
    ) -> Result<FaceSceneInput, FaceSceneError> {
        let control = self.focus.ok_or(FaceSceneError::UnknownControl)?;
        let action = &self.face.actions[control.action];
        let arguments = action
            .arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| {
                if self.input.action != Some(control.action) {
                    return Err(FaceSceneError::IncompleteInput);
                }
                Ok(FaceInteractionArgument {
                    name: argument.name.clone(),
                    value_kind: argument.contract.value_kind.as_str().into(),
                    value: self
                        .input
                        .values
                        .get(index)
                        .and_then(Clone::clone)
                        .ok_or(FaceSceneError::IncompleteInput)?,
                })
            })
            .collect::<Result<Vec<_>, FaceSceneError>>()?;
        let interaction = self.interaction(
            &self.face.identity,
            self.face.revision,
            control,
            show,
            arguments,
            sequence,
        )?;
        // A submitted occurrence must be accepted/refused by the producer and
        // receive a fresh acknowledged Show before any further inward action.
        self.input.submitted = true;
        Ok(FaceSceneInput::Submitted {
            interaction: Box::new(interaction),
            next_focus,
        })
    }

    pub(super) fn check_show(&self, show: &MaskShow) -> Result<(), FaceSceneError> {
        if self.input.submitted || show.show.lifecycle != ManifestationLifecycle::Available {
            return Err(FaceSceneError::StaleFace);
        }
        self.face
            .validate_show(show)
            .map_err(|_| FaceSceneError::StaleFace)
    }

    fn focus_request(&self, control: FaceControl) -> FaceFocusRequest {
        let action = &self.face.actions[control.action];
        FaceFocusRequest {
            action_id: action.identity.clone(),
            argument_name: control
                .argument
                .map(|index| action.arguments[index].name.clone()),
        }
    }
}

#[cfg(test)]
#[path = "input_preview_tests.rs"]
mod preview_tests;
