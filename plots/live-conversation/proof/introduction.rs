//! Controlled inputs for the checked introduction Plot.
use conduit_core::{
    encode_count, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
};
pub struct Evidence<'a> {
    pub action: &'a str,
    pub owner_current: bool,
    pub session_current: bool,
    pub private_view: bool,
    pub participant_bound: bool,
    pub name_valid: bool,
    pub same_proposal: bool,
    pub entry_revision: u64,
    pub interaction_revision: u64,
}
impl Evidence<'_> {
    pub fn input(&self, program: &conduit_plot::PortableExpressionProgram) -> Vec<u8> {
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            panic!()
        };
        let values = fields
            .iter()
            .map(|field| {
                let ty = field.value_type();
                let value = if field.name() == "action" {
                    let StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
                        panic!()
                    };
                    let case = cases.iter().find(|case| case.tag() == self.action).unwrap();
                    let payload =
                        StructuredInfoValue::leaf(case.payload_type().clone(), vec![]).unwrap();
                    StructuredInfoValue::variant(ty.clone(), case.tag(), payload).unwrap()
                } else {
                    let bytes = match field.name() {
                        "entry_revision" => encode_count(self.entry_revision).to_vec(),
                        "interaction_revision" => encode_count(self.interaction_revision).to_vec(),
                        name => vec![u8::from(match name {
                            "owner_current" => self.owner_current,
                            "session_current" => self.session_current,
                            "private_view" => self.private_view,
                            "participant_bound" => self.participant_bound,
                            "name_valid" => self.name_valid,
                            "same_proposal" => self.same_proposal,
                            _ => panic!("unexpected introduction field {name}"),
                        })],
                    };
                    StructuredInfoValue::leaf(ty.clone(), bytes).unwrap()
                };
                StructuredFieldValue::new(field.name(), value).unwrap()
            })
            .collect();
        StructuredInfoValue::record(program.input_type.clone(), values)
            .unwrap()
            .canonical_bytes()
            .unwrap()
    }
}
