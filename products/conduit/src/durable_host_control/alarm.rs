//! Exact alarm claims on the authenticated local owner control carrier.
use super::{body::HostSource, body_run::OwnedRunWorker, DurableHostRuntime};
use crate::durable_host::owner::{AlarmClaim, AlarmOutcome};
use conduit_body::BodyId;
use conduit_core::{ActivePlayId, BootId};

impl DurableHostRuntime {
    pub(super) fn settle_owned_alarm(
        &mut self,
        body: &BodyId,
        boot: &BootId,
        play: &ActivePlayId,
        outcome: AlarmOutcome,
    ) -> Result<(), &'static str> {
        let HostSource::Body { owner, running, .. } = &mut self.host else {
            return Err("alarm-unavailable");
        };
        if owner.alarm_body_id() != body
            || &owner.host.advertisement().boot_id != boot
            || owner.current_play_id() != Some(play)
        {
            return Err("alarm-stale");
        }
        match running {
            Some(OwnedRunWorker::General(worker)) => worker.settle_alarm(play, outcome),
            _ => Err("alarm-unavailable"),
        }
    }

    pub(super) fn claim_owned_alarm(&mut self, body: &BodyId, boot: &BootId) -> AlarmClaim {
        let HostSource::Body { owner, running, .. } = &mut self.host else {
            return AlarmClaim::Unavailable;
        };
        if owner.alarm_body_id() != body || &owner.host.advertisement().boot_id != boot {
            return AlarmClaim::Stale;
        }
        let Some(play) = owner.current_play_id() else {
            return AlarmClaim::Unavailable;
        };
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

#[cfg(any(unix, windows))]
pub(crate) fn settle(
    state: &std::path::Path,
    play: &conduit_body::BodyPlayIdentity,
    boot: &BootId,
    outcome: AlarmOutcome,
) -> Result<(), String> {
    use super::{
        body::{call, token},
        Request, Response, PROTOCOL,
    };
    match call(
        state,
        Request::BodySettleAlarm {
            protocol: PROTOCOL,
            token: token(state)?,
            body: play.body_id.clone(),
            boot: boot.clone(),
            play: play.active_play_id.clone(),
            outcome,
        },
    )? {
        Response::BodyAlarmSettled { protocol: PROTOCOL } => Ok(()),
        Response::Refused { code, .. } => Err(format!("Body owner refused alarm outcome: {code}")),
        _ => Err("Body owner returned the wrong alarm outcome response".into()),
    }
}
