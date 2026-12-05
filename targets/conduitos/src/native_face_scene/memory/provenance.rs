//! Fixed generated utterance provenance constructor scratch, not Face storage.
use super::*;
pub(super) fn workspace() -> Result<usize> {
    // Freeze the audited structural schema. Schema or refinement-contract
    // changes need a new inventory; the identity alone does not freeze contracts.
    if conduit_face::FACEUTTERANCEPROVENANCE_SEMANTIC_TYPE_IDENTITY
        != "type/FaceUtteranceProvenance@51402803a71680ac61661cd0286c7b43f8f811aa983f4a2223ab06fecca96b03"
    {
        return Err(NativeSceneMemoryRefusal::Unsupported);
    }
    let encoded = conduit_face::FACEUTTERANCEPROVENANCE_SEMANTIC_TYPE.len();
    // Each decoded node/field/case consumes at least one encoded byte. Charge
    // each possible owning class for every byte; names together consume <=E.
    // Atomic schema clones share these immutable compound owners.
    let schema = mul(
        encoded,
        sum([
            conduit_core::StructuredInfoType::compound_backing_bytes(),
            size_of::<conduit_core::StructuredFieldType>(),
            size_of::<conduit_core::StructuredVariantCase>(),
        ])?,
    )?;
    // Current constructor: one leaf, one record, one variant box; Vec's initial
    // field backing has four cells. Canonical self-check has its existing cap.
    let value = sum([
        4 * size_of::<conduit_core::StructuredFieldValue>(),
        3 * size_of::<conduit_core::StructuredInfoValue>(),
        conduit_core::MAXIMUM_STRUCTURED_CANONICAL_BYTES,
        4 * conduit_face::MAX_FACE_ID_BYTES,
    ])?;
    // The generated family has exactly five string refinements, each with a
    // one-element constraint/membership table. Empty member payloads allocate0.
    let refinements = mul(
        5,
        sum([
            size_of::<conduit_plot::NativeTypeValueContract>(),
            size_of::<conduit_core::ValueConstraint>(),
            size_of::<Vec<u8>>(),
            "|action_argument.action_identity".len(),
            "value/text".len(),
        ])?,
    )?;
    sum([schema, 4 * encoded, value, refinements])
}
