//! Fixed pair of exact reported generations. Each original recording retains
//! its own identity and clock; validating the value grants no recording authority.
use super::ReportedRecordingGeneration;
use super::{ObservationContract, PreparedReportedRecordingGenerationInput, Refusal};
use alloc::vec::Vec;
use conduit_core::{
    validate_canonical_structured_value, PreparedStructuredComposer,
    PreparedStructuredValueValidator, StructuredInfoType,
};

pub fn value_type() -> Result<StructuredInfoType, Refusal> {
    Ok(StructuredInfoType::collection(
        super::value_type()?,
        Some(2),
    )?)
}

pub fn maximum_canonical_bytes() -> Result<u32, Refusal> {
    let child_schema = super::value_type()?.canonical_bytes()?.len();
    let child_node = (super::maximum_canonical_bytes()? as usize)
        .checked_sub(child_schema)
        .ok_or(Refusal::Capacity)?;
    let length = value_type()?.canonical_bytes()?.len() + 5 + 2 * child_node;
    u32::try_from(length).map_err(|_| Refusal::Capacity)
}

pub struct PreparedReportedRecordingPairInput {
    child: PreparedReportedRecordingGenerationInput,
    validator: PreparedStructuredValueValidator,
}

impl PreparedReportedRecordingPairInput {
    pub fn prepare() -> Result<Self, Refusal> {
        let validator = PreparedStructuredValueValidator::new(
            &value_type()?,
            maximum_canonical_bytes()? as usize,
        )?;
        Ok(Self {
            child: PreparedReportedRecordingGenerationInput::prepare()?,
            validator,
        })
    }

    pub fn retained_backing_bytes(&self) -> Option<usize> {
        self.child
            .retained_backing_bytes()?
            .checked_add(self.validator.retained_backing_bytes()?)
    }

    pub fn decode(
        &self,
        bytes: &[u8],
        contract: &ObservationContract,
    ) -> Result<[ReportedRecordingGeneration; 2], Refusal> {
        self.validator.validate(bytes)?;
        let pair = validate_canonical_structured_value(bytes)?;
        // Validation above requires two children of the exact reported Type.
        let left = pair.collection_index(0)?.ok_or(Refusal::Encoding)?;
        let right = pair.collection_index(1)?.ok_or(Refusal::Encoding)?;
        let left = self.child.decode_value(left, contract)?;
        let right = self.child.decode_value(right, contract)?;
        validate_independence(&left, &right)?;
        Ok([left, right])
    }
}

/// Requested preparation backing for packing two checked originals. The
/// caller separately retains the two input payloads and ObservationContract.
pub fn encoding_preparation_backing_bound(contract: &ObservationContract) -> Option<usize> {
    let ty = value_type().ok()?;
    let maximum = maximum_canonical_bytes().ok()? as usize;
    let composer = PreparedStructuredComposer::new(&ty, maximum).ok()?;
    PreparedReportedRecordingGenerationInput::decoding_backing_bound(contract)?
        .checked_mul(2)?
        .checked_add(ty.retained_backing_bytes()?.checked_mul(3)?)?
        .checked_add(composer.prepared_heap_bytes())?
        // The output Vec and its boxed replacement may coexist with the composer.
        .checked_add(maximum.checked_mul(2)?)
}

/// Compose two independently prepared, fully checked originals before Play.
pub fn encode(bytes: [&[u8]; 2], contract: &ObservationContract) -> Result<Vec<u8>, Refusal> {
    let child = PreparedReportedRecordingGenerationInput::prepare()?;
    let left = child.decode(bytes[0], contract)?;
    let right = child.decode(bytes[1], contract)?;
    validate_independence(&left, &right)?;
    let originals = [
        validate_canonical_structured_value(bytes[0])?,
        validate_canonical_structured_value(bytes[1])?,
    ];
    let mut composer =
        PreparedStructuredComposer::new(&value_type()?, maximum_canonical_bytes()? as usize)?;
    Ok(composer.collection(&originals)?.to_vec())
}

fn validate_independence(
    left: &ReportedRecordingGeneration,
    right: &ReportedRecordingGeneration,
) -> Result<(), Refusal> {
    if left.producer()[0] == right.producer()[0] {
        return Err(Refusal::Identity);
    }
    for index in 0..2 {
        let a = left.channel(index).ok_or(Refusal::Identity)?;
        for index in 0..2 {
            let b = right.channel(index).ok_or(Refusal::Identity)?;
            if [b.source_identity, b.channel_identity]
                .iter()
                .any(|id| *id == a.source_identity || *id == a.channel_identity)
            {
                return Err(Refusal::Identity);
            }
        }
    }
    Ok(())
}
