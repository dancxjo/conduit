//! Decode the admitted chat state settings shared by installed Hosts and Masks.

use conduit_core::{ConfigurationEntry, ConfigurationValue};

use crate::{ChatFaceConfiguration, ChatStateRefusal};

impl ChatFaceConfiguration {
    /// Read the canonical configuration of a selected chat state Back.
    pub fn from_plan_configuration(
        entries: &[ConfigurationEntry],
    ) -> Result<Self, ChatStateRefusal> {
        let invalid = || ChatStateRefusal::InvalidConfiguration;
        let value = |key: &str| {
            entries
                .iter()
                .find(|entry| entry.key.as_str() == key)
                .map(|entry| &entry.value)
                .ok_or_else(invalid)
        };
        let text = |key| match value(key)? {
            ConfigurationValue::Text(value) => Ok(value.clone()),
            _ => Err(invalid()),
        };
        let count = |key| match value(key)? {
            ConfigurationValue::U64(value) => Ok(*value),
            _ => Err(invalid()),
        };
        let configuration = Self {
            title: text("title")?,
            history_label: text("history-label")?,
            input_label: text("input-label")?,
            submit_label: text("submit-label")?,
            status_label: text("status-label")?,
            maximum_history_items: usize::try_from(count("maximum-history-items")?)
                .map_err(|_| invalid())?,
            maximum_message_bytes: u32::try_from(count("maximum-message-bytes")?)
                .map_err(|_| invalid())?,
        };
        configuration.validate()?;
        Ok(configuration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_state_plan_counts_cannot_truncate_to_an_admissible_budget() {
        let mut entries = [
            ("title", ConfigurationValue::Text("Chat".into())),
            ("history-label", ConfigurationValue::Text("History".into())),
            ("input-label", ConfigurationValue::Text("Message".into())),
            ("submit-label", ConfigurationValue::Text("Send".into())),
            (
                "status-label",
                ConfigurationValue::Text("Connection".into()),
            ),
            ("maximum-history-items", ConfigurationValue::U64(16)),
            ("maximum-message-bytes", ConfigurationValue::U64(256)),
        ]
        .map(|(key, value)| ConfigurationEntry {
            key: key.into(),
            value,
        });

        let config = ChatFaceConfiguration::from_plan_configuration(&entries).unwrap();
        assert_eq!(config.maximum_history_items, 16);
        assert_eq!(config.maximum_message_bytes, 256);
        entries[6].value = ConfigurationValue::U64(u64::from(u32::MAX) + 2);
        assert!(matches!(
            ChatFaceConfiguration::from_plan_configuration(&entries),
            Err(ChatStateRefusal::InvalidConfiguration)
        ));
    }
}
