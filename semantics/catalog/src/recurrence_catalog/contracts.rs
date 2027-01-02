//! Both recurrence Kinds take one checked startup value and emit one finite batch.
use super::{
    default_recurrence_request, recurrence_result_type, RECURRENCE_KIND,
    RECURRENCE_MAXIMUM_RESULTS, RECURRENCE_REVISION,
};
use alloc::{
    string::{String, ToString},
    vec,
};
use conduit_core::{
    kind_id, port_id, CapabilityLimits, ConfigurationValue, FrontStartupParameter, Kind,
    KindIdentity, PortDescriptor, PortDirection, PortTemporal, StructuredInfoType,
    StructuredInfoValue, MAXIMUM_STRUCTURED_CANONICAL_BYTES,
};
use conduit_plot::{rust_binding::NativeRustBinding, KindSignature, StartupParameterSignature};
use conduit_time::{AnnualBatch, AnnualBoundary, AnnualRequest, CalendarDateIntent};
pub const ANNUAL_KIND: &str = "time/resolve-annual";

pub fn annual_semantic_contract() -> Kind {
    let label = CalendarDateIntent::new(
        "gregorian".into(),
        1,
        "01".into(),
        "gregorian/v1".into(),
        2000,
    )
    .expect("valid Gregorian label");
    let default = AnnualRequest::new(AnnualBoundary::DateOnly, 1, 0, 0, 1, label)
        .and_then(NativeRustBinding::into_structured)
        .expect("valid annual request");
    contract(
        ANNUAL_KIND,
        "time/resolve-annual@1",
        default,
        AnnualBatch::semantic_type().expect("checked annual batch"),
    )
}

pub(super) fn install_annual(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), String> {
    startup
        .insert_structured_type(
            "AnnualRequest",
            AnnualRequest::semantic_type().expect("checked annual request"),
        )
        .map_err(|e| e.to_string())?;
    startup
        .insert(KindSignature {
            kind: ANNUAL_KIND.into(),
            startup_parameters: vec![StartupParameterSignature {
                name: "request".into(),
                value_type: "AnnualRequest".into(),
                default: None,
            }],
        })
        .map_err(|e| e.to_string())?;
    profile
        .insert_kind(annual_semantic_contract())
        .map_err(|e| e.to_string())
}

pub fn recurrence_semantic_contract() -> Kind {
    contract(
        RECURRENCE_KIND,
        RECURRENCE_REVISION,
        default_recurrence_request().expect("reviewed default recurrence request is valid"),
        recurrence_result_type(),
    )
}

fn contract(
    kind: &str,
    revision: &str,
    default: StructuredInfoValue,
    result: StructuredInfoType,
) -> Kind {
    let request_profile = default
        .value_type()
        .profile()
        .expect("reviewed recurrence request is bounded");
    Kind {
        startup_parameters: vec![FrontStartupParameter {
            name: "request".into(),
            value_type: request_profile.value_kind().clone(),
            has_default: false,
        }],
        shorthand: None,
        kind_id: kind_id(kind),
        kind_contract_revision: KindIdentity::from(revision),
        inputs: vec![],
        outputs: vec![PortDescriptor {
            port_id: port_id("occurrences"),
            value_kind: result
                .profile()
                .expect("reviewed recurrence result is bounded")
                .value_kind()
                .clone(),
            direction: PortDirection::Output,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        configuration: vec![conduit_core::KindConfigurationField {
            key: "request".into(),
            default_value: ConfigurationValue::Structured(
                conduit_core::StructuredConfigurationValue::new(
                    request_profile.value_kind().clone(),
                    default
                        .canonical_bytes()
                        .expect("reviewed default recurrence request encodes"),
                )
                .expect("reviewed default recurrence configuration is valid"),
            ),
            rule: conduit_core::KindConfigurationRule::Structured {
                profile: request_profile.value_kind().clone(),
            },
        }],
        semantic_laws: Default::default(),
        limits: CapabilityLimits {
            max_active_instances: 4,
            max_queue_items: RECURRENCE_MAXIMUM_RESULTS,
            max_queue_bytes: (MAXIMUM_STRUCTURED_CANONICAL_BYTES
                * usize::from(RECURRENCE_MAXIMUM_RESULTS)) as u32,
        },
    }
}
