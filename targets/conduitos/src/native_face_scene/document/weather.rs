//! A viewer-local expression of a typed weather observation. The complete
//! owner wording and typed facts remain available to the Details reader.
use alloc::{format, string::String};
use conduit_core::{TEMPERATURE_INFO_ID, Unit};
use conduit_face::{
    Face, FacePropertyValue, FaceRole, FaceSubject, TemperatureDisplayUnit, TemperatureReading,
};

fn property<'a>(
    face: &'a Face,
    subject: &FaceSubject,
    name: &str,
) -> Option<&'a FacePropertyValue> {
    face.properties
        .iter()
        .find(|p| p.subject == subject.identity && p.name == name)
        .map(|p| &p.value)
}

pub(super) fn text_fact<'a>(face: &'a Face, subject: &FaceSubject, name: &str) -> Option<&'a str> {
    match property(face, subject, name)? {
        FacePropertyValue::Text(value) => Some(value),
        _ => None,
    }
}

fn selected_temperature(
    face: &Face,
    subject: &FaceSubject,
    unit: TemperatureDisplayUnit,
    precision: u8,
) -> Option<TemperatureReading> {
    let FacePropertyValue::TypedValue { contract, bytes } = property(face, subject, "temperature")?
    else {
        return None;
    };
    if contract.value_kind.as_str() != TEMPERATURE_INFO_ID {
        return None;
    }
    TemperatureReading::from_property(contract, bytes, unit, precision).ok()
}

pub(super) fn summary(face: &Face, subject: &FaceSubject, unit: Option<Unit>) -> Option<String> {
    if !matches!(&subject.role, FaceRole::Semantic(kind) if kind.as_str() == "weather/conditions") {
        return None;
    }
    let state = text_fact(face, subject, "availability")?;
    let location = text_fact(face, subject, "location")?;
    let conditions = text_fact(face, subject, "conditions")?;
    let unit = TemperatureDisplayUnit::from_unit(unit?)?;
    let reading = selected_temperature(face, subject, unit, unit.decimal_places())?;
    match state {
        "fresh" => Some(format!("{location}: {reading}, {conditions}.")),
        "stale" => Some(format!(
            "Last reported for {location}: {reading}, {conditions}. Weather is out of date."
        )),
        _ => None,
    }
}

pub(super) fn overlay(face: &Face, subject: &FaceSubject, unit: Option<Unit>) -> Option<String> {
    match text_fact(face, subject, "availability")? {
        "stale" => Some("Weather out of date".into()),
        "fresh" => {
            let condition = text_fact(face, subject, "conditions")
                .filter(|text| !text.trim().is_empty() && !text.chars().any(char::is_control));
            let temperature = unit
                .and_then(TemperatureDisplayUnit::from_unit)
                .and_then(|unit| selected_temperature(face, subject, unit, 0))
                .map(|reading| format!("{}{}", reading.coordinate(), reading.symbol()));
            let limit = conduit_face::MAX_GRAPHICS_TEXT_BYTES;
            match (temperature, condition) {
                (Some(value), Some(condition))
                    if value.len() + " · ".len() + condition.len() <= limit =>
                {
                    Some(format!("{value} · {condition}"))
                }
                (Some(value), _) => Some(value),
                (None, Some(condition)) if condition.len() <= limit => Some(condition.into()),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "weather/tests.rs"]
mod tests;
