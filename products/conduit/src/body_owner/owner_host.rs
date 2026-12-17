//! Affine custody of the one installed Host while an Owner Play executes.
use conduit_core::HostAdvertisement;
use conduit_std_host::StdHost;
use std::{
    ops::{Deref, DerefMut},
    path::Path,
};

/// The owner keeps its Boot advertisement while its one Host executes the
/// admitted Body Play on a worker. No second Host is constructed.
pub(crate) struct OwnerHost {
    current: Option<StdHost>,
    advertised: HostAdvertisement,
}

impl OwnerHost {
    pub(super) fn new(host: StdHost) -> Self {
        Self {
            advertised: host.advertisement().clone(),
            current: Some(host),
        }
    }

    pub(crate) fn advertisement(&self) -> &HostAdvertisement {
        self.current
            .as_ref()
            .map(StdHost::advertisement)
            .unwrap_or(&self.advertised)
    }

    pub(super) fn native_source_planning_grants(
        &self,
    ) -> impl Iterator<Item = &conduit_core::AuthorityGrant> {
        self.current
            .iter()
            .flat_map(StdHost::native_source_planning_grants)
    }

    pub(super) fn selected_mask_planning_grants(
        &self,
    ) -> Result<Vec<conduit_core::AuthorityGrant>, String> {
        let Some(host) = &self.current else {
            return Ok(Vec::new());
        };
        if !host.spoken_mask_artifact_route_is_current() {
            return Ok(Vec::new());
        }
        let mut grants = vec![
            host.spoken_mask_artifact_authority_grant("grant/owner-cohort-mask/artifact")?,
        ];
        for offer in &host.advertisement().capabilities {
            match offer.implementation.implementation_id.as_str() {
                conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
                | conduit_std_offers::ESPEAK_STREAM_IMPLEMENTATION => {
                    grants.push(host.streaming_speech_authority_grant()?);
                }
                conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION => {
                    grants.push(host.reply_streaming_speech_authority_grant()?);
                }
                _ => {}
            }
        }
        Ok(grants)
    }

    pub(crate) fn take_for_play(&mut self) -> Result<StdHost, String> {
        let host = self
            .current
            .take()
            .ok_or("Body Play already owns the Host")?;
        self.advertised = host.advertisement().clone();
        Ok(host)
    }

    pub(crate) fn restore_after_play(&mut self, host: StdHost) -> Result<(), String> {
        if self.current.is_some() || host.advertisement() != &self.advertised {
            return Err(
                "Body Play returned a different Host advertisement or duplicate Host".into(),
            );
        }
        self.advertised = host.advertisement().clone();
        self.current = Some(host);
        Ok(())
    }

    pub(crate) fn transition_todo_checkpoint_offer(
        &mut self,
        root: &Path,
        content: conduit_core::ResourceContentRequirement,
    ) -> Result<(), String> {
        let host = self
            .current
            .as_mut()
            .ok_or("Todo checkpoint transition requires an idle Host")?;
        host.transition_todo_checkpoint_offer(root, content)?;
        self.advertised = host.advertisement().clone();
        Ok(())
    }

    pub(crate) fn current(&self) -> &StdHost {
        self.current
            .as_ref()
            .expect("Host effects require an idle owner")
    }

    pub(crate) fn current_mut(&mut self) -> &mut StdHost {
        self.current
            .as_mut()
            .expect("Host effects require an idle owner")
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.current.is_none()
    }
}

impl Deref for OwnerHost {
    type Target = StdHost;

    fn deref(&self) -> &Self::Target {
        self.current()
    }
}

impl DerefMut for OwnerHost {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.current_mut()
    }
}
