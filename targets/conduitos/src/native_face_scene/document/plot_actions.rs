//! Present current Plot selection controls when their subject groups are contextual.
use super::*;

pub(super) fn promoted(action: &conduit_face::FaceAction, interaction_admitted: bool) -> bool {
    interaction_admitted
        && action.intent == "patchbay/select-plot@1"
        && action.availability.is_available()
        && action.arguments.is_empty()
}

pub(super) fn append(primary: &mut Vec<Item>, face: &Face, interaction_admitted: bool) {
    // Plot selection is an existing exact Face action, even when its target
    // belongs to a contextual rather than primary subject group.
    for (index, action) in face
        .actions
        .iter()
        .enumerate()
        .filter(|(_, action)| promoted(action, interaction_admitted))
    {
        let mut control = item(action.name.clone(), GraphicsTextRole::Action);
        control.part = layout::NativePart::Control;
        control.paint = GraphicsPaintRole::Accent;
        control.control = Some(FaceControl {
            action: index,
            argument: None,
        });
        primary.push(control);
    }
}
