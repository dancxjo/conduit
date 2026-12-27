//! Render the installed owner's captured Presentation only. Never recover a
//! missing Face effect from a neighbouring retained result.
use conduit_ai::{
    fixed_numeric_catalog::fixed_numeric_type, fixed_numeric_codec::FixedF32VectorCodec,
};
use conduit_core::{bind_face, Observation, ObservationKind, Plan};

pub(super) fn render(plan: &Plan, sign: &Observation) -> Result<Option<(usize, String)>, String> {
    let ObservationKind::ValuePresented { label, value } = &sign.kind else {
        return Ok(None);
    };
    let [part] = plan.fragments.as_slice() else {
        return Ok(None);
    };
    let Some(region) = part.execution_regions.first() else {
        return Ok(None);
    };
    if !part
        .placements
        .iter()
        .any(|p| p.kind_id.as_str() == "structured-info/result")
    {
        return Ok(None);
    }
    let (sequence, p) = part
        .placements
        .iter()
        .filter(|p| p.is_local_presentation_sink())
        .enumerate()
        .find(|(_, p)| Some(&p.placement_id) == sign.placement_id.as_ref())
        .ok_or("unknown presentation client")?;
    let play = sign
        .active_play_id
        .as_ref()
        .ok_or("missing presentation Play")?;
    let face = bind_face(play, &p.placement_id, sequence as u64);
    let cord = part
        .connections
        .iter()
        .find(|c| {
            Some(&c.connection_id) == sign.connection_id.as_ref()
                && c.sink_placement_id == p.placement_id
                && c.sink_port_id.as_str() == "input"
        })
        .ok_or("missing presentation Cord")?;
    let ty = fixed_numeric_type("NumericF32Vector322")?;
    let offer = conduit_std_offers::structured_face_std_offer("NumericF32Vector322", &ty);
    if sign.plan_id.as_ref() != Some(&plan.plan_id)
        || sign.host_id != part.host_id
        || sign.boot_id != part.boot_id
        || sign.face_id.as_ref() != Some(&face.face_id)
        || !region.admitted_placements.contains(&p.placement_id)
        || p.capability_id != offer.capability_id
        || p.implementation_id != offer.implementation.implementation_id
        || p.kind_id != offer.kind_id
        || p.kind_contract_revision != offer.kind_contract_revision
        || p.artifact_id != offer.implementation.artifact_id
        || p.execution_profile_id != offer.implementation.execution_profile_id
        || p.inputs != offer.inputs
        || p.host_calls != offer.host_calls
        || p.semantic_contract != offer.semantic_contract
        || cord.value_kind != value.value_kind
        || value.value_kind != p.inputs[0].value_kind
        || conduit_semantic_catalog::face_data_label(&p.configuration)? != label
    {
        return Err("mismatched presentation receipt".into());
    }
    let mut bins = [0.; 322];
    let mut codec = FixedF32VectorCodec::<322>::prepare(&ty).map_err(|e| format!("{e:?}"))?;
    codec
        .decode(&value.encoded, &mut bins)
        .map_err(|e| format!("invalid presentation: {e:?}"))?;
    if codec.encode(&bins).map_err(|e| format!("{e:?}"))? != value.encoded {
        return Err("noncanonical presentation".into());
    }
    Ok(Some((sequence, format!("{label}: {bins:?}\n"))))
}
