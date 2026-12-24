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
    McpResource,
    McpAction,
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

    /// Selected owner-local MCP route, never inferred from a terminal Show.
    pub(super) fn mcp_resource(
        host: &OwnerHost,
        session: &BodyLifecycleSession,
        face: &Face,
        seal: &LocalOwnerMaskRouteSeal,
    ) -> Result<Self, String> {
        if host.is_playing() {
            return Err("attached MCP witness is not current".into());
        }
        if host.prepare_mcp_resource_mask_plan()? != seal.planned_mask {
            return Err("attached MCP witness differs from selected provider".into());
        }
        seal.validate_current(session, face, host.advertisement())
            .map_err(|error| format!("attached MCP witness invalid: {error:?}"))?;
        Ok(Self {
            carrier: LocalCarrier::McpResource,
            seal: seal.clone(),
        })
    }

    pub(super) fn mcp_action(
        host: &OwnerHost,
        session: &BodyLifecycleSession,
        face: &Face,
        seal: &LocalOwnerMaskRouteSeal,
    ) -> Result<Self, String> {
        if host.is_playing() || host.prepare_mcp_action_mask_plan()? != seal.planned_mask {
            return Err("attached MCP action witness differs from current provider".into());
        }
        seal.validate_current(session, face, host.advertisement())
            .map_err(|error| format!("attached MCP action witness invalid: {error:?}"))?;
        Ok(Self {
            carrier: LocalCarrier::McpAction,
            seal: seal.clone(),
        })
    }
    pub(super) fn matches_mcp_action(&self, seal: &LocalOwnerMaskRouteSeal) -> bool {
        matches!(self.carrier, LocalCarrier::McpAction) && &self.seal == seal
    }

    pub(super) fn matches_mcp_resource(&self, seal: &LocalOwnerMaskRouteSeal) -> bool {
        matches!(self.carrier, LocalCarrier::McpResource) && &self.seal == seal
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
        if host.is_playing() {
            return Ok(None);
        }
        let (live, carrier) = match self.carrier {
            LocalCarrier::Terminal => (host.current().terminal_attachment_is_live()?, "terminal"),
            LocalCarrier::McpResource => (host.current().mcp_resource_attachment_is_live()?, "MCP"),
            LocalCarrier::McpAction => (
                host.current().mcp_action_attachment_is_live()?,
                "MCP action",
            ),
        };
        if !live {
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
            Err(error) => Err(format!("attached {carrier} witness invalid: {error:?}")),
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
