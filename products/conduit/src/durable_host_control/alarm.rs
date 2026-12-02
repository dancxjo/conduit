//! Exact alarm claims on the authenticated local owner control carrier.
use super::{body::HostSource, body_run::OwnedRunWorker, DurableHostRuntime};
use crate::durable_host::owner::AlarmClaim;
use conduit_body::BodyId;
use conduit_core::{ActivePlayId, BootId};

impl DurableHostRuntime {
    pub(super) fn claim_owned_alarm(
        &mut self,
        body: &BodyId,
        boot: &BootId,
        play: &ActivePlayId,
    ) -> AlarmClaim {
        let HostSource::Body { owner, running, .. } = &mut self.host else {
            return AlarmClaim::Unavailable;
        };
        if owner.body_id() != body
            || &owner.host.advertisement().boot_id != boot
            || owner.current_play_id() != Some(play)
        {
            return AlarmClaim::Stale;
        }
        match running {
            Some(OwnedRunWorker::General(worker)) => worker.claim_alarm(play),
            _ => AlarmClaim::Unavailable,
        }
    }
}

#[cfg(any(unix, windows))]
pub(crate) fn claim(
    state: &std::path::Path,
    body: &BodyId,
    boot: &BootId,
    play: &ActivePlayId,
) -> Result<AlarmClaim, String> {
    use super::{
        body::{call, token},
        Request, Response, PROTOCOL,
    };
    match call(
        state,
        Request::BodyClaimAlarm {
            protocol: PROTOCOL,
            token: token(state)?,
            body: body.clone(),
            boot: boot.clone(),
            play: play.clone(),
        },
    )? {
        Response::BodyClaimAlarm {
            protocol: PROTOCOL,
            claim,
        } => Ok(claim),
        Response::Refused { code, .. } => Err(format!("Body owner refused alarm claim: {code}")),
        _ => Err("Body owner returned the wrong alarm response".into()),
    }
}
