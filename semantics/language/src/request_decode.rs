//! Decode a checked request representation without building an owned Info tree.
use crate::{LanguageId, LanguageRequest, LanguageVariety, LanguageVarietyPolicy, VarietyId};
use conduit_core::{
    validate_canonical_structured_value, StructuredInfoRefusal,
    ValidatedCanonicalStructuredValue as Value,
};
use conduit_plot::rust_binding::NativeBindingRefusal;

pub fn decode_language_request(bytes: &[u8]) -> Result<LanguageRequest, NativeBindingRefusal> {
    let value =
        validate_canonical_structured_value(bytes).map_err(NativeBindingRefusal::InvalidValue)?;
    if value.type_bytes() != crate::generated::LANGUAGEREQUEST_SEMANTIC_TYPE {
        return Err(invalid_type());
    }
    let language = LanguageId::new(text(field(value, "language")?)?.into())?;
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
            Some(LanguageVariety::new(
                VarietyId::new(text(field(variety, "identity")?)?.into())?,
                LanguageId::new(text(field(variety, "language")?)?.into())?,
            )?)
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
    LanguageRequest::new(language, variety, policy)
}

fn field<'a>(value: Value<'a>, name: &str) -> Result<Value<'a>, NativeBindingRefusal> {
    value
        .record_field(name)
        .map_err(NativeBindingRefusal::InvalidValue)?
        .ok_or_else(invalid_type)
}

fn text(value: Value<'_>) -> Result<&str, NativeBindingRefusal> {
    let bytes = value
        .primitive_representation_bytes("value/text")
        .map_err(NativeBindingRefusal::InvalidValue)?;
    core::str::from_utf8(bytes).map_err(|_| {
        NativeBindingRefusal::InvalidValue(StructuredInfoRefusal::MalformedCanonicalEncoding)
    })
}

fn invalid_type() -> NativeBindingRefusal {
    NativeBindingRefusal::InvalidValue(StructuredInfoRefusal::WrongType)
}
