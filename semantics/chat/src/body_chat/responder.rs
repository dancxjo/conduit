//! Checked responder configuration for finite conversational Plots.

pub const RESPONDER_NAME_KEY: &str = "responder-name";

#[cfg(feature = "plot-catalog")]
pub(super) fn startup_parameter() -> conduit_plot::StartupParameterSignature {
    conduit_plot::StartupParameterSignature {
        name: RESPONDER_NAME_KEY.into(),
        value_type: "Text".into(),
        default: Some("\"\"".into()),
    }
}

#[cfg(feature = "plot-catalog")]
pub(super) fn configure(kind: &mut conduit_core::Kind) {
    use conduit_core::{
        ConfigurationValue, FrontStartupParameter, KindConfigurationField, KindConfigurationRule,
    };
    kind.startup_parameters.push(FrontStartupParameter {
        name: RESPONDER_NAME_KEY.into(),
        value_type: conduit_text::TEXT_VALUE_KIND.into(),
        has_default: true,
    });
    kind.configuration.push(KindConfigurationField {
        key: RESPONDER_NAME_KEY.into(),
        default_value: ConfigurationValue::Text("".into()),
        rule: KindConfigurationRule::TextBytes {
            maximum: conduit_text::MAX_ADDRESS_NAME_BYTES as u32,
        },
    });
}
