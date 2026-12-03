//! Construction of an exact offer from an owned semantic contract and Back.
use super::*;

impl BackOfferBuilder {
    pub fn new(contract: Kind, realization: Back) -> Self {
        if let Err(error) = contract.validate() {
            panic!(
                "Back offers require a valid canonical Kind '{}': {error:?}",
                contract.kind_id.as_str()
            );
        }
        let realization_limits = contract.limits.clone();
        Self {
            contract,
            realization,
            realization_limits,
            state_retention: None,
        }
    }

    pub fn try_new(contract: Kind, realization: Back) -> Result<Self, KindValidationError> {
        contract.validate()?;
        let realization_limits = contract.limits.clone();
        Ok(Self {
            contract,
            realization,
            realization_limits,
            state_retention: None,
        })
    }

    /// Advertise the longest keep duration this exact Back can truthfully
    /// satisfy. Only the canonical retained-State Kind may carry this fact.
    pub fn with_state_retention(
        mut self,
        support: crate::StateRetentionSupport,
    ) -> Result<Self, StateRetentionSupportError> {
        if self.contract.kind_id.as_str() != crate::STATE_VALUE_KIND {
            return Err(StateRetentionSupportError::WrongSemanticKind);
        }
        self.state_retention = Some(support);
        Ok(self)
    }

    pub fn narrow_capacity(
        mut self,
        limits: CapabilityLimits,
    ) -> Result<Self, CapabilityCapacityError> {
        if limits.max_active_instances > self.contract.limits.max_active_instances {
            return Err(CapabilityCapacityError::ActiveInstances);
        }
        if limits.max_queue_items > self.contract.limits.max_queue_items {
            return Err(CapabilityCapacityError::QueueItems);
        }
        if limits.max_queue_bytes > self.contract.limits.max_queue_bytes {
            return Err(CapabilityCapacityError::QueueBytes);
        }
        self.realization_limits = limits;
        Ok(self)
    }

    pub fn build(self) -> CapabilityOffer {
        let semantic_contract = crate::KindSemanticContract {
            configuration: self.contract.configuration,
            laws: self.contract.semantic_laws,
        };
        CapabilityOffer {
            startup_parameters: self.contract.startup_parameters,
            shorthand: self.contract.shorthand,
            capability_id: self.realization.capability_id,
            kind_id: self.contract.kind_id,
            kind_contract_revision: self.contract.kind_contract_revision,
            inputs: self.contract.inputs,
            outputs: self.contract.outputs,
            semantic_contract,
            implementation: ImplementationOffer {
                execution_profile_id: self.realization.execution_profile_id,
                implementation_id: self.realization.implementation_id,
                artifact_id: self.realization.artifact_id,
            },
            state_retention: self.state_retention,
            realization_properties: Vec::new(),
            host_calls: self.realization.host_calls,
            resource_requirements: self.realization.resource_requirements,
            authority_requirements: self.realization.authority_requirements,
            limits: self.realization_limits,
        }
    }
}
