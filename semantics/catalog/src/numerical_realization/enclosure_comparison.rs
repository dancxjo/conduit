//! Checked ordinary Fore for two enclosures and their original Values.
use super::*;

pub const ENCLOSURE_COMPARE_KIND: &str = "math/compare-enclosures";
pub const ENCLOSURE_COMPARE_INPUTS: [&str; 4] = ["left", "left-source", "right", "right-source"];
/// Fixed reservation per result route. Frames may be smaller, but a receiver
/// must reserve this whole extent for any outcome before Play starts.
pub const ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES: u32 = 512;
const REQUEST_MAX_BYTES: u32 = 4096;
const REQUEST_TYPE: &str = "EnclosureComparisonRequest";
const MODE_TYPE: &str = "EnclosureComparisonMode";
const RESULT_TYPE: &str = "EnclosureComparisonResult";
pub const ENCLOSURE_COMPARE_RESULTS: [&str; 7] = [
    "identical-source-bytes",
    "different-source-bytes",
    "proved-equal",
    "proved-different",
    "within-tolerance",
    "outside-tolerance",
    "indeterminate",
];

fn empty() -> StructuredInfoType {
    StructuredInfoType::leaf(kind_id(EMPTY_INFO_ID)).unwrap()
}

fn mathematical() -> StructuredInfoType {
    StructuredInfoType::leaf(kind_id(MATHEMATICAL_VALUE_ID)).unwrap()
}

fn boolean() -> StructuredInfoType {
    StructuredInfoType::leaf(kind_id("value/bool")).unwrap()
}

fn mode_type() -> StructuredInfoType {
    StructuredInfoType::variant(
        kind_id("numeric/enclosure-comparison-mode@1"),
        vec![
            StructuredVariantCase::new("source-byte-identity", empty()).unwrap(),
            StructuredVariantCase::new("mathematical-equality", boolean()).unwrap(),
            StructuredVariantCase::new(
                "within-absolute-tolerance",
                StructuredInfoType::record(
                    kind_id("numeric/enclosure-tolerance-policy@1"),
                    vec![
                        StructuredFieldType::new("same-source", boolean()).unwrap(),
                        StructuredFieldType::new("tolerance", mathematical()).unwrap(),
                    ],
                )
                .unwrap(),
            )
            .unwrap(),
        ],
    )
    .unwrap()
}

fn request_type() -> StructuredInfoType {
    StructuredInfoType::record(
        kind_id("numeric/enclosure-comparison-request@1"),
        vec![
            StructuredFieldType::new("left-maximum-width", mathematical()).unwrap(),
            StructuredFieldType::new("right-maximum-width", mathematical()).unwrap(),
            StructuredFieldType::new("mode", mode_type()).unwrap(),
        ],
    )
    .unwrap()
}

pub fn enclosure_comparison_result_type() -> StructuredInfoType {
    StructuredInfoType::variant(
        kind_id("numeric/enclosure-comparison-result@1"),
        ENCLOSURE_COMPARE_RESULTS
            .into_iter()
            .map(|tag| StructuredVariantCase::new(tag, empty()).unwrap())
            .collect(),
    )
    .unwrap()
}

fn default_request(request: StructuredInfoType) -> StructuredConfigurationValue {
    let result = StructuredInfoValue::record(
        request.clone(),
        vec![
            StructuredFieldValue::new("left-maximum-width", zero()).unwrap(),
            StructuredFieldValue::new("right-maximum-width", zero()).unwrap(),
            StructuredFieldValue::new(
                "mode",
                StructuredInfoValue::variant(
                    mode_type(),
                    "mathematical-equality",
                    StructuredInfoValue::leaf(boolean(), vec![0]).unwrap(),
                )
                .unwrap(),
            )
            .unwrap(),
        ],
    )
    .unwrap();
    StructuredConfigurationValue::new(
        request.profile().unwrap().value_kind().clone(),
        result.canonical_bytes().unwrap(),
    )
    .unwrap()
}

fn zero() -> StructuredInfoValue {
    super::math(
        mathematical(),
        &MathematicalValue::rational(ExactRational::ZERO),
    )
    .unwrap()
}

pub fn enclosure_comparison_contract() -> Kind {
    let request = request_type();
    let request_kind = request.profile().unwrap().value_kind().clone();
    let enclosure = super::enclosure::mathematical_enclosure_type()
        .profile()
        .unwrap()
        .value_kind()
        .clone();
    let result = enclosure_comparison_result_type()
        .profile()
        .unwrap()
        .value_kind()
        .clone();
    let value_contract = |location, kind, bytes| FrontValueContract {
        location,
        contract: CheckedValueContract::new(kind, bytes, vec![]).unwrap(),
    };
    let mut contracts = vec![value_contract(
        FrontValueLocation::Startup("request".into()),
        request_kind.clone(),
        REQUEST_MAX_BYTES,
    )];
    let inputs = ENCLOSURE_COMPARE_INPUTS
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let (kind, maximum) = if index % 2 == 0 {
                (
                    enclosure.clone(),
                    super::enclosure::MATHEMATICAL_ENCLOSE_MAX_BYTES,
                )
            } else {
                (
                    kind_id(MATHEMATICAL_VALUE_ID),
                    MATHEMATICAL_VALUE_MAX_ENCODED_BYTES as u32,
                )
            };
            let port_id = port_id(name);
            contracts.push(value_contract(
                FrontValueLocation::Input(port_id.clone()),
                kind.clone(),
                maximum,
            ));
            PortDescriptor {
                port_id,
                value_kind: kind,
                direction: PortDirection::Input,
                temporal: PortTemporal::Value,
                abnormal_kind: None,
            }
        })
        .collect();
    contracts.push(value_contract(
        FrontValueLocation::Output(port_id("result")),
        result.clone(),
        ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES,
    ));
    Kind {
        kind_id: kind_id(ENCLOSURE_COMPARE_KIND),
        kind_contract_revision: "numeric/enclosure-comparison@1".into(),
        startup_parameters: vec![FrontStartupParameter {
            name: "request".into(),
            value_type: request_kind.clone(),
            has_default: false,
        }],
        shorthand: None,
        inputs,
        outputs: vec![PortDescriptor {
            port_id: port_id("result"),
            value_kind: result,
            direction: PortDirection::Output,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        configuration: vec![KindConfigurationField {
            key: "request".into(),
            default_value: ConfigurationValue::Structured(default_request(request)),
            rule: KindConfigurationRule::Structured {
                profile: request_kind.clone(),
            },
        }],
        semantic_laws: vec![
            KindSemanticLaw::ExactRealizationProperty(ExactRealizationProperty {
                property_profile: request_kind,
                configuration_key: "request".into(),
            }),
            KindSemanticLaw::Terminal(
                KindTerminalBehavior::EmitsOneDecisionOrCompletesWhenDecisionBecomesImpossible,
            ),
            KindSemanticLaw::ValueContracts(contracts),
        ],
        limits: CapabilityLimits {
            max_active_instances: 32,
            max_queue_items: 1,
            max_queue_bytes: super::enclosure::MATHEMATICAL_ENCLOSE_MAX_BYTES,
        },
    }
}

pub struct EnclosureComparisonRequest {
    pub maximum_widths: [ExactRational; 2],
    pub comparison: EnclosureComparisonPolicy,
}

pub fn enclosure_comparison_request(
    configuration: &[ConfigurationEntry],
) -> Result<EnclosureComparisonRequest, String> {
    let [entry] = configuration else {
        return Err("enclosure comparison needs one request".into());
    };
    let ("request", ConfigurationValue::Structured(request)) = (entry.key.as_str(), &entry.value)
    else {
        return Err("enclosure comparison request must have the checked Type".into());
    };
    let ty = request_type();
    let schema = ty.canonical_bytes().map_err(|why| format!("{why:?}"))?;
    if request.canonical_value().len() > REQUEST_MAX_BYTES as usize
        || !request.canonical_value().starts_with(&schema)
        || request.profile() != ty.profile().unwrap().value_kind()
    {
        return Err("enclosure comparison request Type or extent differs".into());
    }
    let value = validate_canonical_structured_value(request.canonical_value())
        .map_err(|why| format!("{why:?}"))?;
    let mut work = ExactNumericWork::new(4 * MATHEMATICAL_VALUE_VALIDATION_WORK);
    let mut rational = |value: ValidatedCanonicalStructuredValue<'_>| {
        let bytes = value
            .primitive_bytes(MATHEMATICAL_VALUE_ID)
            .map_err(|why| format!("{why:?}"))?;
        let number = MathematicalValueView::decode(bytes, &mut work)
            .and_then(|number| number.as_rational(&mut work))
            .map_err(|why| format!("{why:?}"))?
            .ok_or("enclosure comparison requires a rational width or tolerance")?;
        if number.is_negative() {
            return Err("enclosure comparison width or tolerance is negative".into());
        }
        Ok::<_, String>(number)
    };
    let maximum_widths = [
        rational(field(value, "left-maximum-width")?)?,
        rational(field(value, "right-maximum-width")?)?,
    ];
    let mode = field(value, "mode")?;
    let tag = mode.variant_tag().map_err(|why| format!("{why:?}"))?;
    let payload = mode
        .variant_payload(tag)
        .map_err(|why| format!("{why:?}"))?
        .ok_or("enclosure comparison mode has no payload")?;
    let comparison = match tag {
        "source-byte-identity" => EnclosureComparisonPolicy::SourceByteIdentity,
        "mathematical-equality" => {
            EnclosureComparisonPolicy::MathematicalEquality(correlation(payload)?)
        }
        "within-absolute-tolerance" => EnclosureComparisonPolicy::WithinAbsoluteTolerance {
            tolerance: rational(field(payload, "tolerance")?)?,
            correlation: correlation(field(payload, "same-source")?)?,
        },
        _ => return Err("unknown enclosure comparison mode".into()),
    };
    Ok(EnclosureComparisonRequest {
        maximum_widths,
        comparison,
    })
}

fn field<'a>(
    record: ValidatedCanonicalStructuredValue<'a>,
    name: &str,
) -> Result<ValidatedCanonicalStructuredValue<'a>, String> {
    record
        .record_field(name)
        .map_err(|why| format!("{why:?}"))?
        .ok_or_else(|| format!("missing enclosure comparison field {name}"))
}
fn correlation(
    value: ValidatedCanonicalStructuredValue<'_>,
) -> Result<EnclosureCorrelation, String> {
    match value
        .primitive_bytes("value/bool")
        .map_err(|why| format!("{why:?}"))?
    {
        [0] => Ok(EnclosureCorrelation::Independent),
        [1] => Ok(EnclosureCorrelation::SameCanonicalSource),
        _ => Err("invalid enclosure comparison correlation".into()),
    }
}

pub(super) fn install(
    startup: &mut StartupCatalog,
    profiles: &mut ProfileCatalog,
) -> Result<(), String> {
    startup.insert_structured_type(REQUEST_TYPE, request_type())?;
    startup.insert_structured_type(MODE_TYPE, mode_type())?;
    startup.insert_structured_type(RESULT_TYPE, enclosure_comparison_result_type())?;
    let kind = enclosure_comparison_contract();
    startup
        .insert(conduit_plot::KindSignature {
            kind: ENCLOSURE_COMPARE_KIND.into(),
            startup_parameters: vec![conduit_plot::StartupParameterSignature {
                name: "request".into(),
                value_type: REQUEST_TYPE.into(),
                default: None,
            }],
        })
        .map_err(|why| why.to_string())?;
    startup.insert_fore(ENCLOSURE_COMPARE_KIND, kind.checked_front())?;
    profiles.insert_kind(kind).map_err(|why| why.to_string())?;
    Ok(())
}
