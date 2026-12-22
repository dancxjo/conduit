//! Finite text-level address detection independent of speech or model machinery.

use alloc::{string::String, vec::Vec};
use conduit_plot::rust_binding::BoundedSequence;
use serde::{Deserialize, Serialize};

use crate::{
    AddressConfigurationError, AddressDetection, AddressDetectionRefusal, AddressName,
    AddressNames, AddressSet, AddressValueError, MAX_TEXT_BYTES,
};

pub const MAX_ADDRESS_NAMES: usize = 8;
pub const MAX_ADDRESS_NAME_BYTES: usize = 64;
pub const MAX_ADDRESS_SET_VALUE_BYTES: usize = 1_024;
pub const MAX_ADDRESS_DETECTION_VALUE_BYTES: usize = 1_024;

const ADDRESS_SET_SCHEMA: &str = "conduit.text/address-set-value@1";
const ADDRESS_DETECTION_SCHEMA: &str = "conduit.text/address-detection-value@1";

#[derive(Serialize, Deserialize)]
struct AddressSetValue {
    schema: String,
    names: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct AddressDetectionValue {
    schema: String,
    status: String,
    matched_name_index: Option<u8>,
    utterance: Option<String>,
}

impl AddressSet {
    /// Prepare names for one encounter without guessing a given name from
    /// display order. A single-name identity occupies only the primary slot.
    /// Explicit aliases follow the primary and any distinct full name.
    pub fn for_person(
        given: &str,
        full: &str,
        aliases: &[&str],
    ) -> Result<Self, AddressConfigurationError> {
        let distinct = !given.eq_ignore_ascii_case(full);
        let count = 1 + usize::from(distinct);
        if aliases.len() > MAX_ADDRESS_NAMES - count {
            return Err(AddressConfigurationError::TooManyNames);
        }
        let mut names = [""; MAX_ADDRESS_NAMES];
        names[0] = given;
        if distinct {
            names[1] = full;
        }
        names[count..count + aliases.len()].copy_from_slice(aliases);
        Self::new(&names[..count + aliases.len()])
    }

    pub fn new(names: &[&str]) -> Result<Self, AddressConfigurationError> {
        if names.is_empty() {
            return Err(AddressConfigurationError::Empty);
        }
        if names.len() > MAX_ADDRESS_NAMES {
            return Err(AddressConfigurationError::TooManyNames);
        }
        let mut admitted = Vec::with_capacity(names.len());
        for name in names {
            if name.is_empty() {
                return Err(AddressConfigurationError::EmptyName);
            }
            if name.len() > MAX_ADDRESS_NAME_BYTES {
                return Err(AddressConfigurationError::NameTooLarge);
            }
            if name.trim() != *name
                || name
                    .chars()
                    .any(|character| character.is_control() || matches!(character, ',' | ':' | ';'))
            {
                return Err(AddressConfigurationError::InvalidName);
            }
            if admitted
                .iter()
                .any(|prior: &AddressName| prior.get().eq_ignore_ascii_case(name))
            {
                return Err(AddressConfigurationError::DuplicateName);
            }
            admitted.push(
                AddressName::new(String::from(*name))
                    .map_err(|_| AddressConfigurationError::NameTooLarge)?,
            );
        }
        let admitted = BoundedSequence::try_from_iter(admitted)
            .map_err(|_| AddressConfigurationError::TooManyNames)?;
        Self::new_native(
            AddressNames::new(admitted).map_err(|_| AddressConfigurationError::TooManyNames)?,
        )
        .map_err(|_| AddressConfigurationError::Empty)
    }

    pub fn detect(&self, recognized: &str) -> Result<AddressDetection, AddressDetectionRefusal> {
        let Some((index, utterance)) = self.detect_borrowed(recognized)? else {
            return Ok(AddressDetection::NotAddressed);
        };
        Ok(AddressDetection::addressed(index, String::from(utterance))
            .expect("address detection already checked native bounds"))
    }

    /// Match without copying the transcript. The returned index is the
    /// configured address position and the slice is the remaining request.
    pub fn detect_borrowed<'a>(
        &self,
        recognized: &'a str,
    ) -> Result<Option<(u8, &'a str)>, AddressDetectionRefusal> {
        self.detect_prefix(recognized, false)
    }

    /// A recognizer may insert a vocative comma before the space in a
    /// configured multiword address. Preserve the original request slice.
    pub fn detect_spoken_borrowed<'a>(
        &self,
        recognized: &'a str,
    ) -> Result<Option<(u8, &'a str)>, AddressDetectionRefusal> {
        self.detect_prefix(recognized, true)
    }

    fn detect_prefix<'a>(
        &self,
        recognized: &'a str,
        spoken: bool,
    ) -> Result<Option<(u8, &'a str)>, AddressDetectionRefusal> {
        if recognized.len() > MAX_TEXT_BYTES as usize {
            return Err(AddressDetectionRefusal::RecognizedTextTooLarge);
        }
        let candidate = recognized.trim_start();
        // Keep configured indices stable even when the given name comes first.
        let mut longest = None;
        for (index, name) in self.names().get().iter().enumerate() {
            let Some(consumed) = matching_prefix_bytes(candidate, name.get(), spoken) else {
                continue;
            };
            let remainder = &candidate[consumed..];
            if remainder
                .chars()
                .next()
                .is_some_and(|character| !is_address_boundary(character))
            {
                continue;
            }
            if longest.is_none_or(|(_, prior)| consumed > prior) {
                longest = Some((index, consumed));
            }
        }
        Ok(longest.map(|(index, consumed)| {
            (
                index as u8,
                candidate[consumed..].trim_start_matches(is_address_boundary),
            )
        }))
    }
}

pub fn encode_address_set(addresses: &AddressSet) -> Result<Vec<u8>, AddressValueError> {
    encode_bounded(
        &AddressSetValue {
            schema: ADDRESS_SET_SCHEMA.into(),
            names: addresses
                .names()
                .get()
                .iter()
                .map(|name| name.get().clone())
                .collect(),
        },
        MAX_ADDRESS_SET_VALUE_BYTES,
    )
}

pub fn decode_address_set(bytes: &[u8]) -> Result<AddressSet, AddressValueError> {
    let value: AddressSetValue = decode_canonical(bytes, MAX_ADDRESS_SET_VALUE_BYTES)?;
    if value.schema != ADDRESS_SET_SCHEMA {
        return Err(AddressValueError::InvalidValue);
    }
    let names = value.names.iter().map(String::as_str).collect::<Vec<_>>();
    AddressSet::new(&names).map_err(|_| AddressValueError::InvalidValue)
}

pub fn encode_address_detection(
    detection: &AddressDetection,
) -> Result<Vec<u8>, AddressValueError> {
    let (status, matched_name_index, utterance) = match detection {
        AddressDetection::NotAddressed => ("not-addressed", None, None),
        AddressDetection::Addressed(payload) => (
            "addressed",
            Some(*payload.matched_name_index()),
            Some(payload.utterance().clone()),
        ),
    };
    encode_bounded(
        &AddressDetectionValue {
            schema: ADDRESS_DETECTION_SCHEMA.into(),
            status: status.into(),
            matched_name_index,
            utterance,
        },
        MAX_ADDRESS_DETECTION_VALUE_BYTES,
    )
}

pub fn decode_address_detection(bytes: &[u8]) -> Result<AddressDetection, AddressValueError> {
    let value: AddressDetectionValue = decode_canonical(bytes, MAX_ADDRESS_DETECTION_VALUE_BYTES)?;
    if value.schema != ADDRESS_DETECTION_SCHEMA {
        return Err(AddressValueError::InvalidValue);
    }
    match (
        value.status.as_str(),
        value.matched_name_index,
        value.utterance,
    ) {
        ("not-addressed", None, None) => Ok(AddressDetection::NotAddressed),
        ("addressed", Some(matched_name_index), Some(utterance))
            if usize::from(matched_name_index) < MAX_ADDRESS_NAMES
                && utterance.len() <= MAX_TEXT_BYTES as usize =>
        {
            AddressDetection::addressed(matched_name_index, utterance)
                .map_err(|_| AddressValueError::InvalidValue)
        }
        _ => Err(AddressValueError::InvalidValue),
    }
}

fn encode_bounded<T: Serialize>(value: &T, maximum: usize) -> Result<Vec<u8>, AddressValueError> {
    let bytes = serde_json::to_vec(value).map_err(|_| AddressValueError::Malformed)?;
    if bytes.len() > maximum {
        return Err(AddressValueError::BoundExceeded);
    }
    Ok(bytes)
}

fn decode_canonical<T>(bytes: &[u8], maximum: usize) -> Result<T, AddressValueError>
where
    T: Serialize + for<'de> Deserialize<'de>,
{
    if bytes.len() > maximum {
        return Err(AddressValueError::BoundExceeded);
    }
    let value = serde_json::from_slice(bytes).map_err(|_| AddressValueError::Malformed)?;
    if encode_bounded(&value, maximum)? != bytes {
        return Err(AddressValueError::NonCanonical);
    }
    Ok(value)
}

fn matching_prefix_bytes(text: &str, name: &str, spoken: bool) -> Option<usize> {
    let mut text_characters = text.char_indices();
    let mut consumed = 0;
    for expected in name.chars() {
        let mut pair = text_characters.next()?;
        if spoken && expected == ' ' && pair.1 == ',' {
            pair = text_characters.next()?;
        }
        let (offset, actual) = pair;
        if actual != expected && !actual.eq_ignore_ascii_case(&expected) {
            return None;
        }
        consumed = offset + actual.len_utf8();
    }
    Some(consumed)
}

fn is_address_boundary(character: char) -> bool {
    character.is_whitespace() || matches!(character, ',' | ':' | ';' | '-' | '—' | '.' | '!' | '?')
}

#[test]
fn spoken_comma_needs_a_configured_phrase_and_preserves_the_request() {
    let names = AddressSet::new(&["Pete", "Hey Pete"]).unwrap();
    let text = "Hey, Pete, read A, B and C.";
    assert_eq!(names.detect_borrowed(text).unwrap(), None);
    assert_eq!(
        names.detect_spoken_borrowed(text).unwrap(),
        Some((1, "read A, B and C."))
    );
    for other in [
        "Hey, Peter",
        "Hey,Pete",
        "Hey. Pete",
        "Hi, Pete",
        "Hey,, Pete",
    ] {
        assert_eq!(names.detect_spoken_borrowed(other).unwrap(), None);
    }
}
