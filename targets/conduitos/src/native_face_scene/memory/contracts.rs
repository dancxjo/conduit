//! Inspectable value contracts and the native editor's bounded text argument.
use super::*;
use conduit_core::{CheckedValueContract, ValueConstraint};
use conduit_face::{FaceActionArgument, FaceInteractionArgument, MAX_FACE_ID_BYTES};

pub(super) struct Wording {
    pub bytes: usize,
    pub scratch: usize,
}

pub(super) fn wording(contract: &CheckedValueContract) -> Result<Wording> {
    let mut bytes = "no additional value constraint".len();
    let mut member_tables = 0;
    for constraint in &contract.constraints {
        let bound = match constraint {
            ValueConstraint::ByteLength { .. } => "between  and  bytes".len() + 2 * 10,
            ValueConstraint::UnsignedRange { .. } | ValueConstraint::SignedRange { .. } => 128,
            ValueConstraint::CanonicalMembership { members, .. } => {
                member_tables = add(member_tables, vector_peak::<String>(members.len())?)?;
                members.iter().try_fold(32, |total, member| {
                    // Debug escapes up to six bytes per UTF-8 input byte,
                    // or a canonical hex representation, plus delimiters.
                    add(total, add(mul(member.len(), 6)?, 4)?)
                })?
            }
            _ => return Err(NativeSceneMemoryRefusal::Unsupported),
        };
        bytes = sum([bytes, bound, "; ".len()])?;
    }
    let scratch = sum([
        // Member strings, joined membership, constraint strings and final join.
        string_capacity(mul(bytes, 4)?, conduit_core::MAX_MEMBERSHIP_VALUES)?,
        vector_peak::<String>(contract.constraints.len())?,
        member_tables,
    ])?;
    Ok(Wording { bytes, scratch })
}

pub(super) fn argument_input(argument: &FaceActionArgument) -> Result<usize> {
    let maximum = argument.contract.maximum_bytes as usize;
    if argument.contract.value_kind.as_str() != conduit_face::UTF8_TEXT_VALUE_KIND
        || maximum > MAX_FACE_ID_BYTES
    {
        return Err(NativeSceneMemoryRefusal::Unsupported);
    }
    let one_edit = add(maximum, conduit_human::KEYMAP_MAXIMUM_TEXT_BYTES)?;
    // Draft, moving growth with the keymap fragment, and submitted copy.
    // The argument and the next-focus request also own their field names.
    sum([
        size_of::<Option<Vec<u8>>>(),
        size_of::<FaceInteractionArgument>(),
        mul(one_edit, 5)?,
        3 * MAX_FACE_ID_BYTES,
    ])
}
