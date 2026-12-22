//! Bind the selected encounter expression before receiving speech. Its three
//! Boolean inputs have eight possible valuations. Keep only their decisions.
use super::SpokenFaceRefusal::{self, InvalidValue};
use conduit_core::{StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue};
use conduit_plot::{PortableExpressionProgram, PreparedPortableExpressionEvaluator};
use conduit_text::AddressSet;

pub struct PreparedSpokenEncounter {
    decisions: [bool; 8],
}

fn index(addressed: bool, follow_up: bool, user_event: bool) -> usize {
    usize::from(addressed) | (usize::from(follow_up) << 1) | (usize::from(user_event) << 2)
}

impl PreparedSpokenEncounter {
    /// The caller selects the checked expression and retains its provenance.
    pub fn prepare(program: &PortableExpressionProgram) -> Result<Self, SpokenFaceRefusal> {
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            return Err(InvalidValue);
        };
        if !matches!(program.output_type.shape(), StructuredInfoTypeShape::Leaf(k) if k.as_str()=="value/bool")
            || fields.len() != 3
            || !["addressed", "current_follow_up", "user_event"]
                .iter()
                .all(|name| {
                    fields.iter().any(|field| {
                        field.name() == *name && field.value_type() == &program.output_type
                    })
                })
        {
            return Err(InvalidValue);
        }
        let mut evaluator =
            PreparedPortableExpressionEvaluator::new(program).map_err(|_| InvalidValue)?;
        let mut decisions = [false; 8];
        for (bits, decision) in decisions.iter_mut().enumerate() {
            let mut values = Vec::with_capacity(3);
            for field in fields {
                let mask = match field.name() {
                    "addressed" => index(true, false, false),
                    "current_follow_up" => index(false, true, false),
                    "user_event" => index(false, false, true),
                    _ => return Err(InvalidValue),
                };
                let value = StructuredInfoValue::leaf(
                    field.value_type().clone(),
                    vec![u8::from(bits & mask != 0)],
                )
                .map_err(|_| InvalidValue)?;
                values.push(
                    StructuredFieldValue::new(field.name(), value).map_err(|_| InvalidValue)?,
                );
            }
            let input = StructuredInfoValue::record(program.input_type.clone(), values)
                .and_then(|value| value.canonical_bytes())
                .map_err(|_| InvalidValue)?;
            *decision = match evaluator.evaluate(&input).map_err(|_| InvalidValue)? {
                [0] => false,
                [1] => true,
                _ => return Err(InvalidValue),
            };
            // A Plot may narrow admission but cannot manufacture a user event.
            if bits & index(false, false, true) == 0 && *decision {
                return Err(InvalidValue);
            }
        }
        Ok(Self { decisions })
    }

    pub(crate) fn accepts(&self, addressed: bool, follow_up: bool) -> bool {
        self.decisions[index(addressed, follow_up, true)]
    }
}

/// Follow-up status belongs to the current owner encounter, never to the Mask.
pub struct SpokenEncounterTurn<'a> {
    pub policy: &'a PreparedSpokenEncounter,
    pub addresses: &'a AddressSet,
    pub current_follow_up: bool,
}
