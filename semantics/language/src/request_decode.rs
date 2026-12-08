// Decode checked request fields without building an owned Info tree.
use super::{LanguageId, LanguageRequest, LanguageVariety, LanguageVarietyPolicy, VarietyId};
use conduit_core::{
    validate_canonical_structured_value, StructuredInfoRefusal,
    ValidatedCanonicalStructuredValue as Value,
};
use conduit_plot::rust_binding::NativeBindingRefusal;

struct CheckedRequest<'a> {
    language: &'a str,
    variety: Option<(&'a str, &'a str)>,
    policy: LanguageVarietyPolicy,
}

/// Count the retained names before constructing the typed request.
pub fn language_request_backing_bytes(bytes: &[u8]) -> Result<usize, NativeBindingRefusal> {
    let request = checked_request(bytes)?;
    Ok(request.language.len()
        + request
            .variety
            .map_or(0, |(name, language)| name.len() + language.len()))
}

pub fn decode_language_request(bytes: &[u8]) -> Result<LanguageRequest, NativeBindingRefusal> {
    let request = checked_request(bytes)?;
    // This module is inside the generated binding module. Only construct
    // the binding after its exact schema and constrained fields were checked.
    Ok(LanguageRequest {
        language: LanguageId(request.language.into()),
        variety: request.variety.map(|(name, language)| LanguageVariety {
            identity: VarietyId(name.into()),
            language: LanguageId(language.into()),
        }),
        variety_policy: request.policy,
    })
}

fn checked_request(bytes: &[u8]) -> Result<CheckedRequest<'_>, NativeBindingRefusal> {
    let value =
        validate_canonical_structured_value(bytes).map_err(NativeBindingRefusal::InvalidValue)?;
    if value.type_bytes() != crate::generated::LANGUAGEREQUEST_SEMANTIC_TYPE {
        return Err(invalid_type());
    }
    let language = text(field(value, "language")?, LanguageId::MAXIMUM_BYTES)?;
    let variety = field(value, "variety")?;
    let variety = match variety
        .variant_tag()
        .map_err(NativeBindingRefusal::InvalidValue)?
    {
        "none" => None,
        "some" => {
            let variety = variety
                .variant_payload("some")
                .map_err(NativeBindingRefusal::InvalidValue)?
                .ok_or_else(invalid_type)?;
            Some((
                text(field(variety, "identity")?, VarietyId::MAXIMUM_BYTES)?,
                text(field(variety, "language")?, LanguageId::MAXIMUM_BYTES)?,
            ))
        }
        _ => return Err(invalid_type()),
    };
    let policy = match field(value, "variety_policy")?
        .variant_tag()
        .map_err(NativeBindingRefusal::InvalidValue)?
    {
        "language_sufficient" => LanguageVarietyPolicy::LanguageSufficient,
        "exact_variety" => LanguageVarietyPolicy::ExactVariety,
        _ => return Err(invalid_type()),
    };
    Ok(CheckedRequest {
        language,
        variety,
        policy,
    })
}

fn field<'a>(value: Value<'a>, name: &str) -> Result<Value<'a>, NativeBindingRefusal> {
    value
        .record_field(name)
        .map_err(NativeBindingRefusal::InvalidValue)?
        .ok_or_else(invalid_type)
}

fn text(value: Value<'_>, maximum: usize) -> Result<&str, NativeBindingRefusal> {
    let bytes = value
        .primitive_representation_bytes("value/text")
        .map_err(NativeBindingRefusal::InvalidValue)?;
    if bytes.is_empty() || bytes.len() > maximum {
        return Err(invalid_type());
    }
    core::str::from_utf8(bytes).map_err(|_| {
        NativeBindingRefusal::InvalidValue(StructuredInfoRefusal::MalformedCanonicalEncoding)
    })
}

fn invalid_type() -> NativeBindingRefusal {
    NativeBindingRefusal::InvalidValue(StructuredInfoRefusal::WrongType)
}
