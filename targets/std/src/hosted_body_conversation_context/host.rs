//! Admission and publication of a Host-owned Body context source.
use super::BodyConversationContextSource;

impl crate::StdHost {
    /// Reserve the owned context buffers before planning. The source remains
    /// pending until this exact Body publishes a committed context.
    pub fn reserve_body_conversation_context(
        &mut self,
        body: &conduit_body::BodyId,
    ) -> Result<(), String> {
        if let Some(source) = &self.body_conversation_context {
            return if source.retains_body(body) {
                Ok(())
            } else {
                Err("cannot reserve conversation context for a different or lost Body".into())
            };
        }
        self.attach_body_conversation_context(BodyConversationContextSource::pending(body))
    }

    pub fn install_body_conversation_context(
        &mut self,
        context: &conduit_body::BodyConversationContext,
    ) -> Result<(), String> {
        if let Some(source) = &self.body_conversation_context {
            source
                .replace(context)
                .map_err(|error| format!("replace Body conversation context: {error:?}"))?;
            Ok(())
        } else {
            self.attach_body_conversation_context(BodyConversationContextSource::new(context)?)
        }
    }

    fn attach_body_conversation_context(
        &mut self,
        source: BodyConversationContextSource,
    ) -> Result<(), String> {
        let missing: Vec<_> = [
            conduit_std_offers::body_conversation_context_std_offer(),
            conduit_std_offers::body_conversation_context_snapshot_offer(),
        ]
        .into_iter()
        .filter(|offer| {
            !self
                .advertisement
                .capabilities
                .iter()
                .any(|installed| installed.capability_id == offer.capability_id)
        })
        .collect();
        let refresh = if missing.is_empty() {
            None
        } else {
            let mut next = self.advertisement.clone();
            next.capabilities.extend(missing);
            next.capabilities
                .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
            next.offer_generation = conduit_core::OfferGeneration(
                next.offer_generation
                    .0
                    .checked_add(1)
                    .ok_or_else(|| "Body context offer generation exhausted".to_string())?,
            );
            let backing = self
                .native_source
                .as_ref()
                .and_then(|source| source.backing.as_ref());
            let ledger = self.kernel_resources.prepare_capability_refresh(
                &self.advertisement,
                &next,
                backing,
            )?;
            Some((next, ledger))
        };
        if let Some((advertisement, ledger)) = refresh {
            self.advance_retained_spoken_offer_generation(advertisement.offer_generation)?;
            #[cfg(all(
                feature = "native-model-backing",
                target_os = "linux",
                target_arch = "x86_64",
                target_env = "gnu"
            ))]
            if let Some(provider) = &mut self.ryan_body_voice {
                provider.retain_for_offer_generation(advertisement.offer_generation);
            }
            if let Some(backing) = self
                .native_source
                .as_mut()
                .and_then(|source| source.backing.as_mut())
            {
                backing.adopt_refreshed_ledger(&ledger);
            }
            self.kernel_resources = ledger;
            self.advertisement = advertisement;
        }
        self.body_conversation_context = Some(source);
        Ok(())
    }

    pub fn body_conversation_context_source(&self) -> Option<BodyConversationContextSource> {
        self.body_conversation_context.clone()
    }
}
