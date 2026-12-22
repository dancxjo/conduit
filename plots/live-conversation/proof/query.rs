//! Synthetic inputs for checking both portable expression realizations.
use conduit_core::{
    encode_count, StructuredFieldValue, StructuredInfoTypeShape, StructuredInfoValue,
};
pub fn evaluate(
    program: &conduit_plot::PortableExpressionProgram,
    same_manifest: bool,
    consent: u64,
    indexed: u64,
    profiles: u64,
    samples: u64,
) -> bool {
    let bytes = input(program, same_manifest, consent, indexed, profiles, samples);
    let mut prepared = conduit_plot::PreparedPortableExpressionEvaluator::new(program).unwrap();
    let result = prepared.evaluate(&bytes).unwrap();
    assert_eq!(result, program.evaluate(&bytes).unwrap());
    result == [1]
}

pub fn input(
    program: &conduit_plot::PortableExpressionProgram,
    same_manifest: bool,
    consent: u64,
    indexed: u64,
    profiles: u64,
    samples: u64,
) -> Vec<u8> {
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!()
    };

    let values = fields
        .iter()
        .map(|field| {
            let bytes = match field.name() {
                "current_manifest" => vec![u8::from(same_manifest)],
                "consenting_profiles" => encode_count(profiles).to_vec(),
                "indexed_samples" => encode_count(samples).to_vec(),
                "consent_revision" => encode_count(consent).to_vec(),
                "indexed_consent_revision" => encode_count(indexed).to_vec(),
                _ => panic!(),
            };
            let value = StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap();
            StructuredFieldValue::new(field.name(), value).unwrap()
        })
        .collect();
    StructuredInfoValue::record(program.input_type.clone(), values)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}
