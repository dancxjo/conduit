//! One owner-held selected local Mask route. The carrier tag is private;
//! no caller-provided ID or claimed liveness can select a provider.
use super::OwnerHost;
use conduit_body::BodyLifecycleSession;
#[cfg(unix)]
use conduit_face::LocalOwnerMaskRouteError;
use conduit_face::{Face, LocalOwnerMaskRouteSeal};

#[cfg(unix)]
#[derive(Clone, Copy)]
enum LocalCarrier {
    Terminal,
}

#[cfg(unix)]
pub(super) struct AttachedLocalRoute {
    carrier: LocalCarrier,
    seal: LocalOwnerMaskRouteSeal,
}

#[cfg(unix)]
impl AttachedLocalRoute {
    /// Construct only from the actual attached terminal provider and the
    /// current owner seal. A different valid local Mask is not this carrier.
    pub(super) fn terminal(
        host: &OwnerHost,
        session: &BodyLifecycleSession,
        face: &Face,
        seal: &LocalOwnerMaskRouteSeal,
    ) -> Result<Self, String> {
        if host.is_playing() {
            return Err("attached terminal witness is not current".into());
        }
        let selected = host.prepare_terminal_mask_execution()?;
        if selected.planned_mask() != &seal.planned_mask {
            return Err("attached terminal witness differs from selected provider".into());
        }
        seal.validate_current(session, face, host.advertisement())
            .map_err(|error| format!("attached terminal witness invalid: {error:?}"))?;
        Ok(Self {
            carrier: LocalCarrier::Terminal,
            seal: seal.clone(),
        })
    }

    pub(super) fn matches_terminal(&self, seal: &LocalOwnerMaskRouteSeal) -> bool {
        matches!(self.carrier, LocalCarrier::Terminal) && &self.seal == seal
    }

    pub(super) fn current(
        &self,
        host: &OwnerHost,
        session: &BodyLifecycleSession,
        face: &Face,
    ) -> Result<Option<&LocalOwnerMaskRouteSeal>, String> {
        match self.carrier {
            LocalCarrier::Terminal => {
                if host.is_playing() || !host.current().terminal_attachment_is_live()? {
                    return Ok(None);
                }
                match self
                    .seal
                    .validate_current(session, face, host.advertisement())
                {
                    Ok(()) => Ok(Some(&self.seal)),
                    Err(
                        LocalOwnerMaskRouteError::StaleBody
                        | LocalOwnerMaskRouteError::StaleFace
                        | LocalOwnerMaskRouteError::StaleHost,
                    ) => Ok(None),
                    Err(error) => Err(format!("attached terminal witness invalid: {error:?}")),
                }
            }
        }
    }
}

/// No selected local terminal carrier exists on unsupported targets.
#[cfg(not(unix))]
pub(super) enum AttachedLocalRoute {}

#[cfg(not(unix))]
impl AttachedLocalRoute {
    pub(super) fn current(
        &self,
        _host: &OwnerHost,
        _session: &BodyLifecycleSession,
        _face: &Face,
    ) -> Result<Option<&LocalOwnerMaskRouteSeal>, String> {
        match *self {}
    }
}
