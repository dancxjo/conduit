use super::AlsaMicrophoneAdapter;

impl crate::StdHost {
    pub fn new_with_microphone(
        config: crate::StdHostConfig,
        composition: crate::StdHostComposition,
        adapter: AlsaMicrophoneAdapter,
    ) -> Result<Self, String> {
        let mut host = Self::new_with_composition(config, composition);
        host.attach_microphone(adapter)?;
        Ok(host)
    }

    pub fn attach_microphone(&mut self, adapter: AlsaMicrophoneAdapter) -> Result<(), String> {
        let capability = adapter.offer();
        self.attach_selected_microphone(adapter, capability)
    }

    /// Select the finite PCM Back for a remote member instead of whole-clip capture.
    pub fn attach_remote_finite_microphone(
        &mut self,
        adapter: AlsaMicrophoneAdapter,
    ) -> Result<(), String> {
        let capability = match adapter.capture_format() {
            super::AlsaMicrophoneFormat::ExactHardware => {
                conduit_std_offers::finite_microphone_pcm_offer()
            }
            super::AlsaMicrophoneFormat::AlsaPlug => {
                conduit_std_offers::converted_finite_microphone_pcm_offer()
            }
        };
        self.attach_selected_microphone(adapter, capability)
    }

    fn attach_selected_microphone(
        &mut self,
        adapter: AlsaMicrophoneAdapter,
        capability: conduit_core::CapabilityOffer,
    ) -> Result<(), String> {
        self.kernel_resources.require_reference_reconfiguration()?;
        if !self.kernel_resources.is_idle() {
            return Err("microphone cannot replace active Host reservations".into());
        }
        if self.microphone.is_some() {
            return Err("std Host already has an initialized microphone".into());
        }
        let mut advertisement = self.advertisement.clone();
        let next_generation = advertisement
            .offer_generation
            .0
            .checked_add(1)
            .ok_or("std Host offer generation exhausted")?;
        let resource = conduit_core::resource_offer(
            adapter.resource_pool_id().as_str(),
            conduit_std_offers::MICROPHONE_CAPTURE_RESOURCE_CLASS,
            1,
        );
        let observation = adapter.observation();
        let base_id = conduit_core::HostBaseId::from(observation.base_identity.clone());
        let mut registry = self.base_registry.clone();
        let implementation = capability.implementation.implementation_id.as_str();
        registry
            .register(conduit_core::BaseProviderEntry {
                base_id: base_id.clone(),
                provider_instance_id: conduit_core::BaseInstanceId::from(format!(
                    "std/alsa/{}/card-{}/device-{}/{}/{}",
                    observation.base_identity,
                    observation.card_id,
                    observation.device,
                    adapter.executable_sha256(),
                    implementation
                )),
                provider_generation: next_generation,
                implementation_id: conduit_core::BaseImplementationId::from(implementation),
                mechanism_family: conduit_core::HostBaseKindId::from("std.base/alsa-microphone@1"),
                enforcement_class: conduit_core::BaseEnforcementClass::Cooperative,
                lifecycle: conduit_core::BaseLifecycle::Ready,
                capabilities: vec![capability],
                resources: vec![resource],
            })
            .map_err(|error| format!("std microphone Base registration: {error:?}"))?;
        registry
            .project_base_ready_into(&base_id, &mut advertisement)
            .map_err(|error| format!("std microphone Base advertisement: {error:?}"))?;
        advertisement.offer_generation = conduit_core::OfferGeneration(next_generation);
        advertisement.resources.sort();
        advertisement.capabilities.sort_by(|left, right| {
            left.capability_id
                .as_str()
                .cmp(right.capability_id.as_str())
        });
        let kernel_resources = self.kernel_resources.replacement_for(&advertisement)?;
        self.advance_retained_spoken_offer_generation(advertisement.offer_generation)?;
        self.advertisement = advertisement;
        self.microphone = Some(adapter);
        self.base_registry = registry;
        self.kernel_resources = kernel_resources;
        Ok(())
    }

    pub fn microphone_authority_grant(
        &self,
        grant_id: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        let adapter = self
            .microphone
            .as_ref()
            .ok_or("std Host has no selected microphone")?;
        self.selected_microphone_grant(
            grant_id,
            adapter.implementation_id(),
            conduit_std_offers::MICROPHONE_CLIP_OPERATION,
        )
    }

    pub fn finite_microphone_authority_grant(
        &self,
        grant_id: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        let adapter = self
            .microphone
            .as_ref()
            .ok_or("std Host has no selected microphone")?;
        self.selected_microphone_grant(
            grant_id,
            adapter.finite_pcm_implementation_id(),
            conduit_std_offers::FINITE_MICROPHONE_PCM_OPERATION,
        )
    }

    pub fn standing_microphone_authority_grant(
        &self,
        grant_id: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        self.selected_microphone_grant(
            grant_id,
            conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION,
            conduit_std_offers::START_MICROPHONE_PCM_OPERATION,
        )
    }

    fn selected_microphone_grant(
        &self,
        grant_id: &str,
        implementation: &str,
        operation: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        let capability = self
            .advertisement
            .capabilities
            .iter()
            .find(|offer| offer.implementation.implementation_id.as_str() == implementation)
            .ok_or_else(|| "selected microphone capability is not advertised".to_string())?;
        let requirement = capability
            .authority_requirements
            .iter()
            .find(|requirement| requirement.host_call_contract_id.as_str() == operation)
            .ok_or_else(|| "microphone capability has no authority contract".to_string())?;
        Ok(conduit_core::AuthorityGrant {
            grant_id: conduit_core::AuthorityGrantId::from(grant_id),
            contract_id: requirement.contract_id.clone(),
            host_call_contract_id: requirement.host_call_contract_id.clone(),
            subject_kind: requirement.subject_kind.clone(),
            host_id: self.advertisement.host_id.clone(),
            boot_id: self.advertisement.boot_id.clone(),
            capability_id: capability.capability_id.clone(),
        })
    }
}
