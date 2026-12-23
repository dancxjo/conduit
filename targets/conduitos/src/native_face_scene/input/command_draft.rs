//! Finite choices and command arguments require explicit submission.
use super::*;

impl NativeFaceScene {
    // Free text retains its established blur commit. A finite membership
    // remains a choice even when it exceeds the compact renderer’s limits.
    // Neither moving its highlight nor leaving the control is a selection.
    pub(super) fn commit_on_navigation(&self) -> bool {
        self.input
            .action
            .and_then(|index| self.face.actions.get(index))
            .is_some_and(|action| {
                !action.arguments.iter().any(|argument| {
                    argument.contract.constraints.iter().any(|constraint| {
                        matches!(
                            constraint,
                            conduit_core::ValueConstraint::CanonicalMembership {
                                negated: false,
                                ..
                            }
                        )
                    })
                }) && self.face.subjects.iter().any(|subject| {
                    subject.identity == action.target
                        && subject.role == conduit_face::FaceRole::TextEntry
                })
            })
    }
    pub(super) fn discard_command_draft_for(&mut self, next: Option<FaceControl>) -> bool {
        let discard = self.input.action.is_some()
            && !self.commit_on_navigation()
            && next.map(|control| control.action) != self.input.action;
        if discard {
            self.input = InputState::default();
        }
        discard
    }
}
