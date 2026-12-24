//! Explicit per-declaration installation in the ordinary kernel registry.
//! No ambient provider or default sensor is selected by this operation.
//!
//! # Explicit composition
//!
//! Call `conduit_std_host::hosted_measurement::observation::DistanceFactory::install`
//! on the caller’s startup and profile catalogs before checking and expanding
//! a Plot using `data/double-declared-distance`. Construct one factory with
//! [DistanceFactory::new] for one declared metre sample, its gain-two,
//! zero-translation calibration and a separate numerical error limit.
//! This declaration provides no evidence of physical sensor calibration.
//!
//! Advertise [DistanceFactory::offer] on the selected Host, plan the expanded
//! Plot and use `KernelCompositeDefinition::from_canonical_export`. Copy
//! [DistanceFactory::declaration] before moving the factory into
//! `KernelOperationRegistry::install`. Prepare and start `KernelCompositeHost`,
//! admit that declaration on `sample` at sequence zero and close the input.
//! Acknowledge the single `result` by its output sequence and require normal
//! closure and the planned node’s BackCompleted Sign. Use [PreparedDistance::verify]
//! with the original input and limit to check the delivered bytes independently.
//! The conduit integration test `observation_uncertainty/route.rs` shows this
//! composition. The default CLI catalogs remain unchanged.
use conduit_composite::{KernelOperationBudget, KernelOperationFactory};
use conduit_core::*;
use conduit_data::observation_uncertainty::*;
use conduit_kernel::{scheduler::StepBack, HostedValueStore};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE as PORTS;
use std::sync::Arc;
mod step;

const KIND: &str = "data/double-declared-distance";
const IMPLEMENTATION: &str = "std/declared-distance-binary32@1";
const PARAMETERS: [&str; 4] = ["half-width", "limit", "reading", "resolution"];

#[derive(Clone)]
pub struct DistanceFactory {
    implementation: ImplementationId,
    admitted: Arc<PreparedDistance>,
    expected: [Quantity; 4],
}
impl DistanceFactory {
    pub fn new(input: DistanceInput<'_>, limit: Quantity) -> Result<Self, Refusal> {
        Ok(Self {
            implementation: IMPLEMENTATION.into(),
            admitted: Arc::new(PreparedDistance::new(input, limit)?),
            expected: [
                input.sample.uncertainty.ok_or(Refusal::MissingBound)?,
                limit,
                input.sample.value,
                input.resolution,
            ],
        })
    }
    pub fn declaration(&self) -> &[u8] {
        self.admitted.declaration()
    }
    fn contract() -> Kind {
        let port = |name: &str, id: &str, direction| PortDescriptor {
            port_id: port_id(name),
            value_kind: kind_id(id),
            direction,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        };
        let bound = |location, id: &str, max: usize| FrontValueContract {
            location,
            contract: CheckedValueContract::new(kind_id(id), max as u32, vec![])
                .expect("bounded observation frame"),
        };
        Kind {
            kind_id: kind_id(KIND),
            kind_contract_revision: DOUBLE_DISTANCE.into(),
            startup_parameters: PARAMETERS
                .iter()
                .map(|&name| FrontStartupParameter {
                    name: name.into(),
                    value_type: kind_id(QUANTITY_INFO_ID),
                    has_default: false,
                })
                .collect(),
            shorthand: None,
            inputs: vec![port("sample", DECLARATION_KIND, PortDirection::Input)],
            outputs: vec![port("result", PROJECTED_KIND, PortDirection::Output)],
            configuration: PARAMETERS
                .iter()
                .map(|&name| KindConfigurationField {
                    key: name.into(),
                    rule: KindConfigurationRule::Quantity,
                    default_value: ConfigurationValue::Quantity(
                        QuantityConfigurationValue::from_value(Quantity::new(0, Unit::Meter))
                            .unwrap(),
                    ),
                })
                .collect(),
            semantic_laws: vec![KindSemanticLaw::ValueContracts(vec![
                bound(
                    FrontValueLocation::Input(port_id("sample")),
                    DECLARATION_KIND,
                    DECLARATION_MAX,
                ),
                bound(
                    FrontValueLocation::Output(port_id("result")),
                    PROJECTED_KIND,
                    PROJECTED_MAX,
                ),
            ])],
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: PROJECTED_MAX as u32,
            },
        }
    }
    pub fn install(
        startup: &mut conduit_plot::StartupCatalog,
        profile: &mut conduit_plot::ProfileCatalog,
    ) -> Result<(), String> {
        startup.insert_value_kind_alias("DeclaredDistance", kind_id(DECLARATION_KIND))?;
        startup.insert_value_kind_alias("ProjectedDistance", kind_id(PROJECTED_KIND))?;
        startup.insert(conduit_plot::KindSignature {
            kind: KIND.into(),
            startup_parameters: PARAMETERS
                .iter()
                .map(|&name| conduit_plot::StartupParameterSignature {
                    name: name.into(),
                    value_type: "Quantity".into(),
                    default: None,
                })
                .collect(),
        })?;
        let kind = Self::contract();
        startup
            .insert_fore(KIND, kind.checked_front())
            .map_err(|e| format!("{e:?}"))?;
        profile.insert_kind(kind).map_err(|e| e.to_string())
    }
    pub fn offer(&self) -> CapabilityOffer {
        let digest = |domain: &str, bytes: &[u8]| {
            semantic_digest(domain, bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        let admission = digest(DECLARATION_KIND, self.declaration());
        let artifact = digest(
            IMPLEMENTATION,
            concat!(
                include_str!("observation.rs"),
                include_str!("observation/step.rs"),
                include_str!("../../../../semantics/data/src/observation_uncertainty.rs"),
                include_str!("../../../../semantics/data/src/observation_uncertainty/wire.rs"),
                include_str!("../../../../semantics/data/src/scientific_digest.rs"),
                include_str!("../../../../semantics/data/types.conduit"),
                include_str!(
                    "../../../../architecture/core/src/exact_numeric/quantity/binary32.rs"
                ),
                include_str!("../../../../architecture/core/src/exact_numeric/binary32.rs")
            )
            .as_bytes(),
        );
        BackOfferBuilder::new(
            Self::contract(),
            Back {
                capability_id: format!("declared-distance/{admission}").into(),
                execution_profile_id: IMPLEMENTATION.into(),
                implementation_id: self.implementation.clone(),
                artifact_id: format!("sha256:{artifact}").into(),
                host_calls: vec![],
                resource_requirements: vec![],
                authority_requirements: vec![],
            },
        )
        .build()
    }
    fn check(&self, p: &PlannedGear) -> Result<(), String> {
        let offer = self.offer();
        let selected = p.configuration.len() == PARAMETERS.len()
            && PARAMETERS.iter().zip(self.expected).all(|(&name, q)| {
                p.configuration.iter().any(|entry| {
                    entry.key == name
                        && matches!(&entry.value,
                        ConfigurationValue::Quantity(actual) if actual.value() == q)
                })
            });
        if !selected
            || p.kind_id != offer.kind_id
            || p.kind_contract_revision != offer.kind_contract_revision
            || p.implementation_id != self.implementation
            || p.capability_id != offer.capability_id
            || p.execution_profile_id != offer.implementation.execution_profile_id
            || p.artifact_id != offer.implementation.artifact_id
            || p.semantic_contract != offer.semantic_contract
            || p.inputs != offer.inputs
            || p.outputs != offer.outputs
            || p.limits != offer.limits
            || p.realization_properties != offer.realization_properties
            || !p.host_calls.is_empty()
            || !p.resources.is_empty()
            || !p.authority.is_empty()
            || p.base.is_some()
            || !p.realization_characteristics.is_empty()
            || !p.pool_references.is_empty()
            || !p.terminal_transductions.is_empty()
        {
            return Err("data/declared-distance-placement-mismatch@1".into());
        }
        Ok(())
    }
}
impl KernelOperationFactory for DistanceFactory {
    fn implementation_id(&self) -> &ImplementationId {
        &self.implementation
    }
    fn budget(&self, p: &PlannedGear) -> Result<KernelOperationBudget, String> {
        self.check(p)?;
        Ok(KernelOperationBudget {
            value_items: 2,
            value_bytes: (DECLARATION_MAX + PROJECTED_MAX) as u32,
            maximum_value_bytes: PROJECTED_MAX as u32,
            host_requests: 0,
            sign_items: 24,
        })
    }
    fn prepare(
        &self,
        p: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<PORTS> + Send>, String> {
        self.check(p)?;
        Ok(Box::new(step::DistanceBack::new(self.admitted.clone())))
    }
}
