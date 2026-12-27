//! Closed, opt-in revisions. No changes to the standard literal, DSP Flow
//! or Face offers. Values must come from checked startup configuration.
use super::*;
use conduit_ai::fixed_numeric_dsp_catalog::{pure_dft320_contract, pure_dft320_offer};
use conduit_plot::{KindSignature, StartupParameterSignature};

pub(super) const LITERAL: &str = "conduit.std/structured-literal/finite-f32-320@1";
pub(super) const RESULT: &str = "conduit.std/structured-result/finite-f32-322@1";
pub(super) const RESULT_REVISION: &str = "structured-info/result/finite-f32-322@1";
pub(super) const RESULT_KIND: &str = "structured-info/result";
pub(super) const INPUT_TYPE: &str = "NumericF32Vector320";
pub(super) const OUTPUT_TYPE: &str = "NumericF32Vector322";

fn offer(
    mut kind: Kind,
    identity: &str,
    ty: &StructuredInfoType,
) -> Result<CapabilityOffer, String> {
    let (location, port) = if let [port] = kind.outputs.as_slice() {
        (FrontValueLocation::Output(port.port_id.clone()), port)
    } else {
        let [port] = kind.inputs.as_slice() else {
            return Err("expected one result input".into());
        };
        (FrontValueLocation::Input(port.port_id.clone()), port)
    };
    let contract = CheckedValueContract::new(
        port.value_kind.clone(),
        conduit_plot::maximum_prepared_canonical_value_bytes(ty).map_err(|e| format!("{e:?}"))?,
        vec![],
    )
    .map_err(|e| format!("{e:?}"))?;
    kind.semantic_laws = conduit_plot::pure_expression_semantic_laws();
    kind.semantic_laws
        .push(KindSemanticLaw::ValueContracts(vec![FrontValueContract {
            location,
            contract,
        }]));
    Ok(BackOfferBuilder::new(
        kind,
        Back {
            implementation_id: identity.into(),
            capability_id: identity.into(),
            execution_profile_id: identity.into(),
            artifact_id: identity.into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build())
}

pub(super) fn install(
    startup: &mut StartupCatalog,
    profile: &mut ProfileCatalog,
) -> Result<Vec<CapabilityOffer>, String> {
    let input = fixed_numeric_type(INPUT_TYPE)?;
    let output = fixed_numeric_type(OUTPUT_TYPE)?;
    let mut codec = FixedF32VectorCodec::<320>::prepare(&input).map_err(|e| format!("{e:?}"))?;
    let zero = StructuredInfoValue::from_canonical_bytes(
        codec.encode(&[0.; 320]).map_err(|e| format!("{e:?}"))?,
    )
    .map_err(|e| format!("{e:?}"))?;
    // The schema's default describes storage. Startup still requires a value.
    let mut literal =
        conduit_semantic_catalog::structured_literal_semantic_contract(INPUT_TYPE, &input, &zero)?;
    literal.kind_contract_revision = "structured-info/literal/finite-f32-320@1".into();
    literal.limits.max_queue_bytes = CORD_BYTES;
    let result = Kind {
        kind_id: kind_id(RESULT_KIND),
        kind_contract_revision: RESULT_REVISION.into(),
        inputs: vec![PortDescriptor {
            port_id: port_id("value"),
            direction: PortDirection::Input,
            temporal: PortTemporal::Value,
            value_kind: output
                .profile()
                .map_err(|e| format!("{e:?}"))?
                .value_kind()
                .clone(),
            abnormal_kind: None,
        }],
        outputs: vec![],
        limits: literal.limits.clone(),
        startup_parameters: vec![],
        configuration: vec![],
        shorthand: None,
        semantic_laws: vec![],
    };
    startup
        .insert_structured_type(INPUT_TYPE, input.clone())
        .map_err(|e| e.to_string())?;
    let mut capabilities = vec![];
    for (mut kind, id, ty) in [(literal, LITERAL, &input), (result, RESULT, &output)] {
        let capability = offer(kind.clone(), id, ty)?;
        kind.semantic_laws = capability.semantic_contract.laws.clone();
        startup
            .insert(KindSignature {
                kind: kind.kind_id.as_str().into(),
                startup_parameters: if id == LITERAL {
                    vec![StartupParameterSignature {
                        name: "value".into(),
                        value_type: INPUT_TYPE.into(),
                        default: None,
                    }]
                } else {
                    vec![]
                },
            })
            .map_err(|e| e.to_string())?;
        profile.insert_kind(kind).map_err(|e| e.to_string())?;
        capabilities.push(capability);
    }
    startup
        .insert(KindSignature {
            kind: conduit_semantic_catalog::STRUCTURED_FACE_KIND.into(),
            startup_parameters: conduit_semantic_catalog::data_label_startup_signature(),
        })
        .map_err(|e| e.to_string())?;
    profile
        .insert_kind(conduit_semantic_catalog::structured_face_semantic_contract(
            OUTPUT_TYPE,
            &output,
        ))
        .map_err(|e| e.to_string())?;
    capabilities.push(conduit_std_offers::structured_face_std_offer(
        OUTPUT_TYPE,
        &output,
    ));
    let dft = pure_dft320_contract()?;
    startup
        .insert(KindSignature {
            kind: dft.kind_id.as_str().into(),
            startup_parameters: vec![],
        })
        .map_err(|e| e.to_string())?;
    profile.insert_kind(dft).map_err(|e| e.to_string())?;
    capabilities.push(pure_dft320_offer()?);
    capabilities.sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
    Ok(capabilities)
}
