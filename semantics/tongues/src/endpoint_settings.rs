//! The checked endpoint contract and its preparation share one set of bounds.
use conduit_core::{
    kind_id, ConfigurationEntry, ConfigurationValue, FrontStartupParameter, Kind,
    KindConfigurationField, KindConfigurationRule,
};

pub const TRAILING_SILENCE_FRAMES: &str = "trailing-silence-frames";
pub const DEFAULT_TRAILING_SILENCE_FRAMES: u64 = 40;
pub const MIN_TRAILING_SILENCE_FRAMES: u64 = 40;
pub const MAX_TRAILING_SILENCE_FRAMES: u64 = 120;

const SETTINGS: [(&str, u64, u64, u64); 3] = [
    (
        TRAILING_SILENCE_FRAMES,
        DEFAULT_TRAILING_SILENCE_FRAMES,
        MIN_TRAILING_SILENCE_FRAMES,
        MAX_TRAILING_SILENCE_FRAMES,
    ),
    ("minimum-rms-millionths", 20_000, 1_000, 1_000_000),
    ("onset-window-frames", 3, 3, 24),
];

pub(crate) fn declare(kind: &mut Kind) {
    for (key, default, minimum, maximum) in SETTINGS {
        kind.startup_parameters.push(FrontStartupParameter {
            name: key.into(),
            value_type: kind_id("value/count"),
            has_default: true,
        });
        kind.configuration.push(KindConfigurationField {
            key: key.into(),
            default_value: ConfigurationValue::U64(default),
            rule: KindConfigurationRule::U64Range { minimum, maximum },
        });
    }
}

#[derive(Clone, Copy)]
pub struct EndpointSettings {
    pub(crate) trailing: usize,
    pub(crate) minimum_rms: f32,
    pub(crate) onset_mask: u32,
}

impl EndpointSettings {
    pub fn from_configuration(fields: &[ConfigurationEntry]) -> Option<Self> {
        let mut values = SETTINGS.map(|(_, default, _, _)| default);
        let mut seen = [false; SETTINGS.len()];
        for field in fields {
            let index = SETTINGS.iter().position(|(key, ..)| *key == field.key)?;
            let (_, _, minimum, maximum) = SETTINGS[index];
            let ConfigurationValue::U64(value) = field.value else {
                return None;
            };
            if seen[index] || !(minimum..=maximum).contains(&value) {
                return None;
            }
            values[index] = value;
            seen[index] = true;
        }
        let [trailing, rms, onset] = values;
        Some(Self {
            trailing: trailing as usize,
            minimum_rms: rms as f32 / 1_000_000.0,
            onset_mask: (1u32 << onset) - 1,
        })
    }
}
