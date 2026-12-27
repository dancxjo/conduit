//! Exact local simulated measurement authoring capabilities. These pure Backs
//! are selected only by the independently checked direct Tour Source; they are
//! not advertised in an ordinary admitted Body's membership inventory.
use super::factory::{validate_placement, BrowserInstallation};
use super::BrowserBack;
use conduit_core::{
    ArtifactId, Back, BackOfferBuilder, CapabilityId, CapabilityOffer, CheckedValueContract,
    ExecutionProfileId, ImplementationId, Kind, PlannedGear,
};
use conduit_kernel::{HostedValueStore, ValueStorage};

pub(super) const PROFILE_IMPLEMENTATION: &str = "browser/kernel-measurement-window-profile@1";
pub(super) const SINGLETON_IMPLEMENTATION: &str = "browser/kernel-measurement-sample-singleton@1";

pub(super) static PROFILE: BrowserInstallation = BrowserInstallation {
    implementation_id: PROFILE_IMPLEMENTATION,
    offer: profile_offer,
    prepare: prepare_profile,
    perform: None,
};
pub(super) static SINGLETON: BrowserInstallation = BrowserInstallation {
    implementation_id: SINGLETON_IMPLEMENTATION,
    offer: singleton_offer,
    prepare: prepare_singleton,
    perform: None,
};

fn measurement_sample_contract() -> CheckedValueContract {
    CheckedValueContract::new(
        conduit_data::measurement_sample_type()
            .profile()
            .expect("bounded measurement sample schema")
            .value_kind()
            .clone(),
        super::measurement_limits::SAMPLE.max(super::MAXIMUM_BROWSER_VALUE_BYTES) as u32,
        Vec::new(),
    )
    .expect("finite browser sample envelope")
}

pub(crate) fn install_catalogs(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), String> {
    conduit_data::install_measurement_window_profile_catalog(startup, profile)?;
    conduit_semantic_catalog::install_flow_singleton_configured_kind(
        &measurement_sample_contract(),
        &conduit_data::measurement_sample_type(),
        startup,
        profile,
    )
}

fn offer(kind: Kind, implementation: &str, artifact: &str) -> CapabilityOffer {
    super::measurement_limits::finish_offer(
        BackOfferBuilder::new(
            kind,
            Back {
                capability_id: CapabilityId::from(implementation),
                execution_profile_id: ExecutionProfileId::from(implementation),
                implementation_id: ImplementationId::from(implementation),
                artifact_id: ArtifactId::from(artifact),
                host_calls: vec![],
                resource_requirements: vec![],
                authority_requirements: vec![],
            },
        )
        .build(),
    )
}
fn profile_offer() -> CapabilityOffer {
    offer(
        conduit_data::measurement_window_profile_semantic_contract(),
        PROFILE_IMPLEMENTATION,
        "conduit.data/measurement-window-profile-source@1",
    )
}
fn singleton_offer() -> CapabilityOffer {
    offer(
        conduit_semantic_catalog::flow_singleton_configured_contract(
            &measurement_sample_contract(),
            &conduit_data::measurement_sample_type(),
        )
        .expect("exact finite measurement sample singleton"),
        SINGLETON_IMPLEMENTATION,
        "conduit-composite/flow-singleton@1",
    )
}

fn require_selected(placement: &PlannedGear, exact: &CapabilityOffer) -> Result<(), String> {
    validate_placement(placement, exact)?;
    if placement.capability_id != exact.capability_id
        || placement.limits != exact.limits
        || placement.base.is_some()
        || !placement.authority.is_empty()
        || !placement.pool_references.is_empty()
        || !placement.realization_characteristics.is_empty()
    {
        return Err(
            "measurement authoring placement differs from its exact local realization".into(),
        );
    }
    let [requirement] = exact.resource_requirements.as_slice() else {
        return Err("measurement authoring offer lacks finite memory requirement".into());
    };
    let [binding] = placement.resources.as_slice() else {
        return Err("measurement authoring placement lacks exact memory reservation".into());
    };
    if binding.class_id != requirement.class_id
        || binding.pool_id.as_str() != "browser/runtime-memory"
        || binding.units != requirement.units
        || binding.compute.is_some()
        || binding.protected.is_some()
        || binding.content.is_some()
    {
        return Err("measurement authoring memory reservation differs".into());
    }
    Ok(())
}
fn prepare_profile(
    placement: &PlannedGear,
    values: &mut HostedValueStore,
) -> Result<BrowserBack, String> {
    require_selected(placement, &profile_offer())?;
    let value = conduit_data::measurement_window_profile_value(&placement.configuration)?
        .canonical_bytes()
        .map_err(|error| format!("measurement profile canonical value: {error:?}"))?;
    if value.len() > conduit_data::measurement_window_profile_extent() as usize {
        return Err("measurement profile exceeds exact canonical extent".into());
    }
    let stored = values
        .store(&value)
        .map_err(|error| format!("prepare typed measurement profile storage: {error:?}"))?;
    Ok(BrowserBack::source(stored))
}
fn prepare_singleton(
    placement: &PlannedGear,
    _: &mut HostedValueStore,
) -> Result<BrowserBack, String> {
    let exact = singleton_offer();
    require_selected(placement, &exact)?;
    let [configuration] = placement.configuration.as_slice() else {
        return Err("measurement singleton requires one checked schema".into());
    };
    if configuration.value != exact.semantic_contract.configuration[0].default_value {
        return Err("measurement singleton schema differs from selected profile".into());
    }
    let schema = conduit_semantic_catalog::flow_singleton_configured_schema(configuration)?;
    let sample = measurement_sample_contract();
    let back = conduit_composite::FlowSingletonBack::prepare_for_contract(&schema, &sample)
        .map_err(|error| format!("prepare measurement sample singleton: {error:?}"))?;
    Ok(BrowserBack::installed_step(back))
}

/// Direct Tour only. Select an exact offer after actual checked expansion;
/// never introduce these offers into another Host's or a retained Body's
/// advertised inventory. Multiple Gears share one finite capability offer.
pub(crate) fn offers_for_checked_direct_plot(
    plot: &conduit_plot::ExpandedCanonicalPlot,
) -> Result<Vec<CapabilityOffer>, String> {
    let mut selected = Vec::new();
    for gear in &plot.gears {
        let exact = match gear.kind_id.as_str() {
            conduit_data::MEASUREMENT_WINDOW_PROFILE_KIND => {
                conduit_data::measurement_window_profile_from_configuration(&gear.configuration)?;
                profile_offer()
            }
            conduit_semantic_catalog::FLOW_SINGLETON_KIND => singleton_offer(),
            _ => continue,
        };
        if gear.semantic_contract != exact.semantic_contract
            || gear.inputs != exact.inputs
            || gear.outputs != exact.outputs
        {
            return Err(
                "checked measurement authoring Gear differs from its exact reviewed local offer"
                    .into(),
            );
        }
        if !selected
            .iter()
            .any(|offer: &CapabilityOffer| offer.capability_id == exact.capability_id)
        {
            selected.push(exact);
        }
    }
    Ok(selected)
}
