//! Finite admission for a closing Flow with a visible overflow disposition.
use alloc::vec;
use conduit_core::{
    kind_id, port_id, CapabilityLimits, CheckedValueContract, ConfigurationValue,
    FrontStartupParameter, FrontValueContract, FrontValueLocation, Kind, KindConfigurationField,
    KindConfigurationRule, KindSemanticLaw, PortDescriptor, PortDirection, PortTemporal,
    EMPTY_INFO_ID,
};

pub const FLOW_ADMISSION_KIND: &str = "flow/admit-finite";
pub const FLOW_ADMISSION_REVISION: &str = "conduit.flow/admit-finite@1";
pub const FLOW_ADMISSION_LIMIT_KEY: &str = "maximum-admitted";

/// Forward the first configured number of items and emit one Empty value on
/// `exhausted` atomically with the last admission. Each later item emits an
/// Empty value on `refused`. Pressure leaves the item and the count unchanged.
/// Input closure closes both output Flows after their last admitted values.
pub fn flow_admission_contract(item: &CheckedValueContract) -> Result<Kind, &'static str> {
    if item.maximum_bytes == 0 && item.value_kind.as_str() != EMPTY_INFO_ID {
        return Err("finite admission requires a bounded item contract");
    }
    let empty = CheckedValueContract::new(kind_id(EMPTY_INFO_ID), 0, vec![])
        .map_err(|_| "invalid Empty value contract")?;
    let port = |name, value: &CheckedValueContract, direction, temporal| PortDescriptor {
        port_id: port_id(name),
        value_kind: value.value_kind.clone(),
        direction,
        temporal,
        abnormal_kind: None,
    };
    let flow = PortTemporal::Flow { closes: true };
    Ok(Kind {
        startup_parameters: vec![FrontStartupParameter {
            name: FLOW_ADMISSION_LIMIT_KEY.into(),
            value_type: kind_id(conduit_core::COUNT_INFO_ID),
            has_default: false,
        }],
        shorthand: None,
        kind_id: kind_id(FLOW_ADMISSION_KIND),
        kind_contract_revision: FLOW_ADMISSION_REVISION.into(),
        inputs: vec![port("offered", item, PortDirection::Input, flow)],
        outputs: vec![
            port("admitted", item, PortDirection::Output, flow),
            port("refused", &empty, PortDirection::Output, flow),
            port(
                "exhausted",
                &empty,
                PortDirection::Output,
                PortTemporal::Value,
            ),
        ],
        configuration: vec![KindConfigurationField {
            key: FLOW_ADMISSION_LIMIT_KEY.into(),
            default_value: ConfigurationValue::U64(1),
            rule: KindConfigurationRule::U64Range {
                minimum: 1,
                maximum: u64::from(u16::MAX),
            },
        }],
        semantic_laws: vec![KindSemanticLaw::ValueContracts(vec![
            FrontValueContract {
                location: FrontValueLocation::Input(port_id("offered")),
                contract: item.clone(),
            },
            FrontValueContract {
                location: FrontValueLocation::Output(port_id("admitted")),
                contract: item.clone(),
            },
            FrontValueContract {
                location: FrontValueLocation::Output(port_id("refused")),
                contract: empty.clone(),
            },
            FrontValueContract {
                location: FrontValueLocation::Output(port_id("exhausted")),
                contract: empty,
            },
        ])],
        limits: CapabilityLimits {
            max_active_instances: 8,
            max_queue_items: 4,
            max_queue_bytes: item
                .maximum_bytes
                .checked_mul(2)
                .ok_or("finite admission queue envelope overflows")?,
        },
    })
}

#[cfg(feature = "plot-catalog")]
pub fn install_flow_admission_kind(
    item: &CheckedValueContract,
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    use alloc::string::ToString;
    let kind = flow_admission_contract(item).map_err(str::to_string)?;
    startup.insert(conduit_plot::KindSignature {
        kind: FLOW_ADMISSION_KIND.into(),
        startup_parameters: vec![conduit_plot::StartupParameterSignature {
            name: FLOW_ADMISSION_LIMIT_KEY.into(),
            value_type: "Count".into(),
            default: None,
        }],
    })?;
    startup.insert_fore(FLOW_ADMISSION_KIND, kind.checked_front())?;
    profile.insert_kind(kind).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_admission_preserves_item_envelope_and_has_typed_dispositions() {
        let item = CheckedValueContract::new(kind_id("value/text"), 4096, vec![]).unwrap();
        let kind = flow_admission_contract(&item).unwrap();
        kind.validate().unwrap();
        assert_eq!(kind.inputs[0].value_kind, item.value_kind);
        assert_eq!(kind.outputs[0].value_kind, item.value_kind);
        assert_eq!(kind.outputs[1].value_kind.as_str(), EMPTY_INFO_ID);
        assert_eq!(
            kind.outputs[1].temporal,
            PortTemporal::Flow { closes: true }
        );
        assert_eq!(kind.outputs[2].value_kind.as_str(), EMPTY_INFO_ID);
        assert_eq!(kind.outputs[2].temporal, PortTemporal::Value);
    }
}
