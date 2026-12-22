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
        let mut capabilities = vec![adapter.offer()];
        if adapter.implementation_id()
            == conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION
        {
            capabilities.push(conduit_std_offers::converted_microphone_clip_sequence_offer());
            capabilities.push(conduit_std_offers::converted_microphone_pcm_offer());
            capabilities.push(conduit_std_offers::standing_microphone_pcm_offer());
        }
        let observation = adapter.observation();
        let base_id = conduit_core::HostBaseId::from(observation.base_identity.clone());
        let mut registry = self.base_registry.clone();
        registry
            .register(conduit_core::BaseProviderEntry {
                base_id: base_id.clone(),
                provider_instance_id: conduit_core::BaseInstanceId::from(format!(
                    "std/alsa/{}/card-{}/device-{}/{}/{}",
                    observation.base_identity,
                    observation.card_id,
                    observation.device,
                    adapter.executable_sha256(),
                    adapter.implementation_id()
                )),
                provider_generation: next_generation,
                implementation_id: conduit_core::BaseImplementationId::from(
                    adapter.implementation_id(),
                ),
                mechanism_family: conduit_core::HostBaseKindId::from("std.base/alsa-microphone@1"),
                enforcement_class: conduit_core::BaseEnforcementClass::Cooperative,
                lifecycle: conduit_core::BaseLifecycle::Ready,
                capabilities,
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
            .ok_or("std Host has no selected microphone resource")?;
        self.microphone_grant_for(grant_id, adapter.implementation_id())
    }

    pub fn microphone_clip_sequence_authority_grant(
        &self,
        grant_id: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        self.microphone_grant_for(
            grant_id,
            conduit_std_offers::MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION,
        )
    }

    pub fn microphone_pcm_authority_grant(
        &self,
        grant_id: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        self.microphone_grant_for_kind(
            grant_id,
            conduit_semantic_catalog::MICROPHONE_PCM_SOURCE_KIND,
        )
    }

    pub fn standing_microphone_pcm_authority_grant(
        &self,
        grant_id: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        self.microphone_grant_for_kind(
            grant_id,
            conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND,
        )
    }

    fn microphone_grant_for_kind(
        &self,
        grant_id: &str,
        kind: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        self.microphone_grant_matching(grant_id, |offer| offer.kind_id.as_str() == kind)
    }

    fn microphone_grant_for(
        &self,
        grant_id: &str,
        implementation: &str,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        self.microphone_grant_matching(grant_id, |offer| {
            offer.implementation.implementation_id.as_str() == implementation
        })
    }

    fn microphone_grant_matching(
        &self,
        grant_id: &str,
        matches: impl Fn(&conduit_core::CapabilityOffer) -> bool,
    ) -> Result<conduit_core::AuthorityGrant, String> {
        let capability = self
            .advertisement
            .capabilities
            .iter()
            .find(|offer| matches(offer))
            .ok_or_else(|| "selected microphone capability is not advertised".to_string())?;
        let requirement = capability
            .authority_requirements
            .first()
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
