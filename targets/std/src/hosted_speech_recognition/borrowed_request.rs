//! A checked view of the canonical Language request used during admission.
use conduit_core::{validate_canonical_structured_value, ValidatedCanonicalStructuredValue};
use conduit_language::LanguageCoverageRefusal;

use super::HostedLanguageRefusal;

pub(super) struct BorrowedLanguageRequest<'a> {
    pub(super) language: &'a str,
    pub(super) variety: Option<&'a str>,
    pub(super) exact_variety: bool,
}

impl<'a> BorrowedLanguageRequest<'a> {
    pub(super) fn parse(
        bytes: &'a [u8],
        expected_type: [u8; 32],
    ) -> Result<Self, HostedLanguageRefusal> {
        let request = validate_canonical_structured_value(bytes).map_err(configuration)?;
        if request.type_semantic_digest() != expected_type {
            return Err(HostedLanguageRefusal::Configuration);
        }
        let request = request.representation().map_err(configuration)?;
        let language = text(field(request, "language")?, 32)?;
        let variety = field(request, "variety")?;
        let variety = match variety.variant_payload("some").map_err(configuration)? {
            Some(variety) => {
                let variety = variety.representation().map_err(configuration)?;
                if text(field(variety, "language")?, 32)? != language {
                    return Err(HostedLanguageRefusal::Coverage(
                        LanguageCoverageRefusal::VarietyLanguage,
                    ));
                }
                Some(text(field(variety, "identity")?, 64)?)
            }
            None => None,
        };
        let policy = field(request, "variety_policy")?
            .representation()
            .map_err(configuration)?;
        let exact_variety = policy
            .variant_payload("exact_variety")
            .map_err(configuration)?
            .is_some();
        if exact_variety && variety.is_none() {
            return Err(HostedLanguageRefusal::Coverage(
                LanguageCoverageRefusal::MissingVariety,
            ));
        }
        Ok(Self {
            language,
            variety,
            exact_variety,
        })
    }
}

impl BorrowedLanguageRequest<'_> {
    pub(super) fn provider_argument<'provider>(
        &self,
        coverage: &'provider conduit_language::LanguageCoverage,
    ) -> Result<&'provider str, HostedLanguageRefusal> {
        let refusal = HostedLanguageRefusal::Coverage;
        if coverage.languages().is_empty() {
            return Err(refusal(LanguageCoverageRefusal::Undeclared));
        }
        if !coverage
            .languages()
            .as_slice()
            .iter()
            .any(|language| language.get().as_str() == self.language)
        {
            return Err(refusal(LanguageCoverageRefusal::Language));
        }
        let variety = if self.exact_variety || *coverage.variety_sensitive() {
            let wanted = self
                .variety
                .ok_or(refusal(LanguageCoverageRefusal::MissingVariety))?;
            Some(
                coverage
                    .varieties()
                    .as_slice()
                    .iter()
                    .find(|variety| {
                        variety.identity().get().as_str() == wanted
                            && variety.language().get().as_str() == self.language
                    })
                    .ok_or(refusal(LanguageCoverageRefusal::Variety))?,
            )
        } else {
            None
        };
        let mut mappings = coverage.mappings().as_slice().iter().filter(|mapping| {
            mapping.language().get().as_str() == self.language
                && mapping.variety().as_ref() == variety
        });
        let argument = mappings.next().ok_or(HostedLanguageRefusal::Mapping)?;
        if mappings.next().is_some() {
            return Err(HostedLanguageRefusal::Mapping);
        }
        Ok(argument.external().name().as_str())
    }
}

fn field<'a>(
    record: ValidatedCanonicalStructuredValue<'a>,
    name: &str,
) -> Result<ValidatedCanonicalStructuredValue<'a>, HostedLanguageRefusal> {
    record
        .record_field(name)
        .map_err(configuration)?
        .ok_or(HostedLanguageRefusal::Configuration)
}

fn text(
    value: ValidatedCanonicalStructuredValue<'_>,
    max: usize,
) -> Result<&str, HostedLanguageRefusal> {
    let bytes = value
        .primitive_representation_bytes("value/text")
        .map_err(configuration)?;
    if bytes.is_empty() || bytes.len() > max {
        return Err(HostedLanguageRefusal::Configuration);
    }
    core::str::from_utf8(bytes).map_err(configuration)
}

fn configuration<T>(_: T) -> HostedLanguageRefusal {
    HostedLanguageRefusal::Configuration
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_language::{
        LanguageId, LanguageRequest, LanguageVariety, LanguageVarietyPolicy, VarietyId,
    };
    use conduit_plot::rust_binding::NativeRustBinding;

    #[test]
    fn exact_variety_accepts_matching_language_and_refuses_invalid_requests() {
        let english = LanguageId::new("language/english".into()).unwrap();
        let french = LanguageId::new("language/french".into()).unwrap();
        let variety = LanguageVariety::new(
            VarietyId::new("variety/british-english".into()).unwrap(),
            english.clone(),
        )
        .unwrap();
        let digest = LanguageRequest::semantic_type()
            .unwrap()
            .semantic_digest()
            .unwrap();
        let accepted = LanguageRequest::new(
            english.clone(),
            Some(variety.clone()),
            LanguageVarietyPolicy::ExactVariety,
        )
        .unwrap()
        .encode()
        .unwrap();
        let request = BorrowedLanguageRequest::parse(&accepted, digest).unwrap();
        assert_eq!(request.language, "language/english");
        assert_eq!(request.variety, Some("variety/british-english"));
        assert!(request.exact_variety);
        let missing = LanguageRequest::new(english, None, LanguageVarietyPolicy::ExactVariety)
            .unwrap()
            .encode()
            .unwrap();
        assert!(matches!(
            BorrowedLanguageRequest::parse(&missing, digest),
            Err(HostedLanguageRefusal::Coverage(
                LanguageCoverageRefusal::MissingVariety
            ))
        ));
        let foreign = LanguageRequest::new(
            french,
            Some(variety),
            LanguageVarietyPolicy::LanguageSufficient,
        )
        .unwrap()
        .encode()
        .unwrap();
        assert!(matches!(
            BorrowedLanguageRequest::parse(&foreign, digest),
            Err(HostedLanguageRefusal::Coverage(
                LanguageCoverageRefusal::VarietyLanguage
            ))
        ));
        let mut foreign_type = digest;
        foreign_type[0] ^= 1;
        assert!(matches!(
            BorrowedLanguageRequest::parse(&accepted, foreign_type),
            Err(HostedLanguageRefusal::Configuration)
        ));
    }
}
