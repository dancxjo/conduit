//! Checked recording selectors and reported context; no IO or authority issuance.
use conduit_core::BoundedResourceRef;
use conduit_host_make::CheckedHostConfiguration;
use conduit_std_offers::{
    ENVIRONMENT_RECORDING_HISTORY_BASE, ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION,
    ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE, ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION,
};
use std::path::Path;

pub struct CheckedEnvironmentRecordingHistory<'a> {
    pub source_pool: &'a str,
    pub memory_pool: &'a str,
    /// None means independently retained selections must be supplied to the
    /// unsafe external-binding initializer; it grants no implicit file access.
    pub directory: Option<&'a str>,
    pub reference: Option<BoundedResourceRef>,
    pub producer: [&'a str; 4],
    /// Temperature, relative humidity; source identity/name, channel identity/name.
    pub channels: [[&'a str; 4]; 2],
}
impl<'a> CheckedEnvironmentRecordingHistory<'a> {
    pub fn from_configuration(checked: &'a CheckedHostConfiguration) -> Result<Self, String> {
        let values = base_values(
            checked,
            ENVIRONMENT_RECORDING_HISTORY_BASE,
            ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION,
        )?;
        const KEYS: [&str; 15] = [
            "source_pool",
            "memory_pool",
            "capture_access",
            "directory",
            "reference",
            "producer_host",
            "producer_boot",
            "producer_plan",
            "producer_play",
            "temperature_source",
            "temperature_channel",
            "temperature_name",
            "humidity_source",
            "humidity_channel",
            "humidity_name",
        ];
        if values.len() != KEYS.len() || values.keys().any(|key| !KEYS.contains(&key.as_str())) {
            return Err(
                "environment recording Source requires its fifteen exact initialization fields"
                    .into(),
            );
        }
        let pools = pools(values)?;
        Self::parse_recording(values, pools)
    }

    fn parse_recording(
        values: &'a Values,
        [source_pool, memory_pool]: [&'a str; 2],
    ) -> Result<Self, String> {
        let nonempty = |key: &str| {
            text(values, key, 128).and_then(|value| {
                if value.is_empty() {
                    Err(format!(
                        "environment recording Source requires nonempty {key}"
                    ))
                } else {
                    Ok(value)
                }
            })
        };
        let producer = [
            nonempty("producer_host")?,
            nonempty("producer_boot")?,
            nonempty("producer_plan")?,
            nonempty("producer_play")?,
        ];
        let channels = [
            [
                nonempty("temperature_source")?,
                nonempty("temperature_name")?,
                nonempty("temperature_channel")?,
                nonempty("temperature_name")?,
            ],
            [
                nonempty("humidity_source")?,
                nonempty("humidity_name")?,
                nonempty("humidity_channel")?,
                nonempty("humidity_name")?,
            ],
        ];
        let identities = [
            channels[0][0],
            channels[0][2],
            channels[1][0],
            channels[1][2],
        ];
        for (index, identity) in identities.iter().enumerate() {
            if identities[..index].contains(identity) {
                return Err(
                    "environment recording Source/channel identities must be distinct".into(),
                );
            }
        }
        let (directory, reference) = parse_reference(
            text(values, "directory", 1024)?,
            text(values, "reference", 1024)?,
        )?;
        Ok(Self {
            source_pool,
            memory_pool,
            directory,
            reference,
            producer,
            channels,
        })
    }
}

/// Two exact originals sharing the worker pools. The nested metadata is
/// decoded in preparation and does not acquire a read grant.
pub struct CheckedEnvironmentRecordingPairHistory<'a> {
    pools: [&'a str; 2],
    recordings: [CheckedRecordingSelection<'a>; 2],
}

struct CheckedRecordingSelection<'a> {
    directory: &'a str,
    reference: BoundedResourceRef,
    producer: [String; 4],
    channels: [[String; 4]; 2],
}

impl<'a> CheckedEnvironmentRecordingPairHistory<'a> {
    pub fn from_configuration(checked: &'a CheckedHostConfiguration) -> Result<Self, String> {
        let values = base_values(
            checked,
            ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE,
            ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION,
        )?;
        if values.len() != 11 {
            return Err(
                "paired environment recording Source requires 11 exact initialization fields"
                    .into(),
            );
        }
        let pools = pools(values)?;
        let first = CheckedRecordingSelection::parse(values, "first_")?;
        let second = CheckedRecordingSelection::parse(values, "second_")?;
        if first.producer[0] == second.producer[0]
            || (first.reference.identity, first.reference.lifetime.version)
                == (second.reference.identity, second.reference.lifetime.version)
        {
            return Err(
                "paired environment recording requires distinct producers and originals".into(),
            );
        }
        if first
            .identities()
            .iter()
            .any(|id| second.identities().contains(id))
        {
            return Err("paired environment recording requires distinct channel identities".into());
        }
        Ok(Self {
            pools,
            recordings: [first, second],
        })
    }

    pub(crate) fn preparation_backing_bytes(&self) -> Option<usize> {
        let metadata = self
            .recordings
            .iter()
            .flat_map(|record| {
                record
                    .producer
                    .iter()
                    .chain(record.channels.iter().flatten())
            })
            .try_fold(0usize, |bytes, field| bytes.checked_add(field.capacity()))?;
        // Two owned references and two borrowed-selection reference clones.
        // Each original enters through a bounded canonical reference field.
        metadata
            .checked_add(4 * 1024)?
            .checked_add(core::mem::size_of::<Self>())
    }

    pub fn recordings(&self) -> [CheckedEnvironmentRecordingHistory<'_>; 2] {
        self.recordings
            .each_ref()
            .map(|selection| CheckedEnvironmentRecordingHistory {
                source_pool: self.pools[0],
                memory_pool: self.pools[1],
                directory: Some(selection.directory),
                reference: Some(selection.reference.clone()),
                producer: selection.producer.each_ref().map(String::as_str),
                channels: selection
                    .channels
                    .each_ref()
                    .map(|row| row.each_ref().map(String::as_str)),
            })
    }
}

impl<'a> CheckedRecordingSelection<'a> {
    fn parse(values: &'a Values, prefix: &str) -> Result<Self, String> {
        let (Some(directory), Some(reference)) = parse_reference(
            text(values, &format!("{prefix}directory"), 1024)?,
            text(values, &format!("{prefix}reference"), 1024)?,
        )?
        else {
            return Err(
                "paired environment recording requires an explicit directory and reference".into(),
            );
        };
        let producer: [String; 4] =
            serde_json::from_str(text(values, &format!("{prefix}producer"), 1040)?)
                .map_err(|_| "paired environment recording requires four producer fields")?;
        let channels: [[String; 4]; 2] =
            serde_json::from_str(text(values, &format!("{prefix}channels"), 2080)?).map_err(
                |_| "paired environment recording requires two exact channel definitions",
            )?;
        if producer
            .iter()
            .chain(channels.iter().flatten())
            .any(|value| {
                value.is_empty() || value.len() > 128 || value.chars().any(char::is_control)
            })
        {
            return Err("paired environment recording requires bounded nonempty metadata".into());
        }
        let selection = Self {
            directory,
            reference,
            producer,
            channels,
        };
        let ids = selection.identities();
        if ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
            return Err(
                "paired environment recording Source/channel identities must be distinct".into(),
            );
        }
        Ok(selection)
    }

    fn identities(&self) -> [&str; 4] {
        [
            &self.channels[0][0],
            &self.channels[0][2],
            &self.channels[1][0],
            &self.channels[1][2],
        ]
    }
}

fn parse_reference<'a>(
    directory: &'a str,
    selector: &str,
) -> Result<(Option<&'a str>, Option<BoundedResourceRef>), String> {
    if directory.is_empty() && selector.is_empty() {
        return Ok((None, None));
    }
    if !Path::new(directory).is_absolute() || selector.is_empty() {
        return Err(
            "environment recording selectors require an absolute directory and canonical reference"
                .into(),
        );
    }
    let bytes = conduit_data::bytes_literal::decode_hex(selector)
        .map_err(|why| format!("environment recording reference hex: {why:?}"))?;
    let reference = BoundedResourceRef::decode(&bytes)
        .map_err(|why| format!("environment recording reference: {why:?}"))?;
    if reference
        .encode()
        .map_err(|why| format!("environment recording canonical reference: {why:?}"))?
        != bytes
        || reference.content_profile.as_str() != "text/json-utf8@1"
        || reference.access_class.as_str() != "resource/snapshot@1"
        || !(1..=4096).contains(&reference.extent.bytes)
        || reference.extent.items != Some(1)
        || reference.lifetime.expires_at.is_some()
    {
        return Err(
            "environment recording reference differs from the exact immutable JSON profile".into(),
        );
    }
    Ok((Some(directory), Some(reference)))
}

type Values = std::collections::BTreeMap<String, serde_json::Value>;

fn base_values<'a>(
    checked: &'a CheckedHostConfiguration,
    base_kind: &str,
    implementation: &str,
) -> Result<&'a Values, String> {
    let mut bases = checked
        .configuration()
        .bases
        .iter()
        .filter(|base| base.kind == base_kind);
    let base = bases
        .next()
        .ok_or("environment recording Source Base is missing")?;
    if bases.next().is_some()
        || base.implementation.as_deref() != Some(implementation)
        || !checked
            .resolved_bases()
            .iter()
            .any(|(kind, selected)| kind == base_kind && selected == implementation)
    {
        return Err("environment recording Source Base is ambiguous or unsupported".into());
    }
    Ok(&base
        .initialization
        .as_ref()
        .ok_or("environment recording Source initialization is missing")?
        .values)
}

fn text<'a>(values: &'a Values, key: &str, maximum: usize) -> Result<&'a str, String> {
    values
        .get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|value| value.len() <= maximum && !value.chars().any(char::is_control))
        .ok_or_else(|| format!("environment recording Source requires bounded text {key}"))
}

fn pools(values: &Values) -> Result<[&str; 2], String> {
    let source = text(values, "source_pool", 128)?;
    let memory = text(values, "memory_pool", 128)?;
    if !conduit_core::valid_data_label(source)
        || !conduit_core::valid_data_label(memory)
        || source == memory
    {
        return Err("environment recording Source requires distinct exact named pools".into());
    }
    if text(values, "capture_access", 32)? != "operator-admitted" {
        return Err("environment recording Source requires explicit operator read intent".into());
    }
    Ok([source, memory])
}

#[cfg(test)]
#[path = "configuration_tests.rs"]
mod tests;
