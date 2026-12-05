//! Browser implementations of the composed Ambient Home source and presentation.
use super::*;
use conduit_core::{
    kind_id, present_host_call_requirement, resource_requirement, Back, BackOfferBuilder,
    CapabilityOffer, HostCallRequirement, Kind, ResourceRequirement, FACE_RESOURCE_CLASS,
    RUNTIME_MEMORY_RESOURCE_CLASS,
};
use conduit_semantic_catalog as catalog;

pub(super) const HOME_PREPARATION_BYTES: u32 = 96 * 1024;

fn offer(
    kind: Kind,
    implementation: &str,
    host_call: HostCallRequirement,
    resources: Vec<ResourceRequirement>,
) -> CapabilityOffer {
    BackOfferBuilder::new(
        kind,
        Back {
            capability_id: implementation.into(),
            execution_profile_id: implementation.into(),
            implementation_id: implementation.into(),
            artifact_id: implementation.into(),
            host_calls: vec![host_call],
            resource_requirements: resources,
            authority_requirements: vec![],
        },
    )
    .build()
}

pub(super) static SOURCE: super::factory::BrowserInstallation =
    super::factory::BrowserInstallation {
        implementation_id: "browser/ambient-home-observation@1",
        offer: source_offer,
        prepare: missing_deck,
        perform: None,
    };

pub(super) static FACE: super::factory::BrowserInstallation = super::factory::BrowserInstallation {
    implementation_id: "browser/face-ambient-home@1",
    offer: face_offer,
    prepare: prepare_face,
    perform: Some(present),
};

fn source_offer() -> CapabilityOffer {
    offer(
        catalog::ambient_home_observation_kind().unwrap(),
        SOURCE.implementation_id,
        HostCallRequirement {
            contract_id: crate::browser_civil_clock::CIVIL_CLOCK_OPERATION.into(),
            target_kind: Some(kind_id(catalog::AMBIENT_HOME_OBSERVE_KIND)),
            maximum_in_flight: 1,
            maximum_input_bytes: 0,
            maximum_output_bytes: crate::browser_civil_clock::CIVIL_CLOCK_REPLY_BYTES as u32,
        },
        vec![
            resource_requirement(crate::browser_civil_clock::CIVIL_CLOCK_RESOURCE, 1),
            resource_requirement(ambient_wallpaper::RESOURCE, 1),
            resource_requirement(RUNTIME_MEMORY_RESOURCE_CLASS, HOME_PREPARATION_BYTES),
        ],
    )
}

fn face_offer() -> CapabilityOffer {
    offer(
        catalog::ambient_home_face_kind().unwrap(),
        FACE.implementation_id,
        present_host_call_requirement(
            kind_id(catalog::AMBIENT_HOME_FACE_KIND),
            catalog::AMBIENT_HOME_OBSERVATION_BYTES,
        ),
        vec![resource_requirement(FACE_RESOURCE_CLASS, 1)],
    )
}

fn missing_deck(
    _: &conduit_core::PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<BrowserBack, String> {
    Err("browser Ambient Home requires its prepared Body Host resource".into())
}

pub(crate) fn funds_sample(
    fragment: &conduit_core::PlanFragment,
    face: &conduit_core::PlacementId,
) -> bool {
    fragment.connections.iter().any(|cord| {
        &cord.sink_placement_id == face
            && cord.source_port_id.as_str() == "observation"
            && cord.sink_port_id.as_str() == "observation"
            && fragment.placements.iter().any(|source| {
                source.placement_id == cord.source_placement_id
                    && source.implementation_id.as_str() == SOURCE.implementation_id
                    && source.resources.iter().any(|binding| {
                        binding.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS
                            && binding.units == HOME_PREPARATION_BYTES
                    })
            })
    })
}

pub(crate) fn prepare_for_body(
    placement: &conduit_core::PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
    deck: Option<&ambient_wallpaper::PreparedWallpaper>,
) -> Result<Option<BrowserBack>, String> {
    if placement.implementation_id.as_str() != SOURCE.implementation_id {
        return Ok(None);
    }
    super::factory::validate_placement(placement, &source_offer())?;
    let wallpaper = deck
        .and_then(|deck| deck.observation_for(&placement.placement_id))
        .ok_or("Ambient Home wallpaper preparation differs from the selected placement")?;
    ambient_clock::prepare_home(
        placement,
        values,
        wallpaper,
        (HOME_PREPARATION_BYTES - catalog::AMBIENT_HOME_OBSERVATION_BYTES) as usize,
    )
    .map(Some)
}

fn prepare_face(
    placement: &conduit_core::PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<BrowserBack, String> {
    super::factory::validate_placement(placement, &face_offer())?;
    Ok(BrowserBack::face(
        catalog::AMBIENT_HOME_OBSERVATION_BYTES,
        1,
    ))
}

pub(crate) fn decode(
    bytes: &[u8],
) -> Result<
    (
        String,
        String,
        ambient_wallpaper_face::WallpaperPresentation,
    ),
    String,
> {
    if bytes.len() > catalog::AMBIENT_HOME_OBSERVATION_BYTES as usize {
        return Err("browser Ambient Home manifestation exceeds its extent".into());
    }
    let decode_error = |error| format!("decode browser Ambient Home manifestation: {error:?}");
    let observation =
        conduit_core::validate_canonical_structured_value(bytes).map_err(decode_error)?;
    let field = |name| {
        observation
            .record_field(name)
            .map_err(decode_error)?
            .ok_or_else(|| format!("missing browser Ambient Home field {name}"))
    };
    let (time, clock) = ambient_clock_face::observation_readout(field("clock_weather")?)?;
    let wallpaper = field("wallpaper")?;
    let mut canonical =
        Vec::with_capacity(wallpaper.type_bytes().len() + wallpaper.value_node().len());
    canonical.extend_from_slice(wallpaper.type_bytes());
    canonical.extend_from_slice(wallpaper.value_node());
    Ok((time, clock, ambient_wallpaper_face::decode(&canonical)?))
}

fn present(
    placement: &conduit_core::PlannedGear,
    bytes: &[u8],
) -> Result<super::factory::BrowserHostResult, String> {
    Ok(super::factory::BrowserHostResult {
        output: None,
        manifestation: Some(BrowserManifestation {
            kind_id: catalog::AMBIENT_HOME_FACE_KIND,
            canonical_value: bytes.to_vec(),
            data_label: super::factory::manifestation_label(placement)?,
        }),
    })
}
