//! Current installed member, pinned contact and finite native owner-return grant.
//! No Source execution or persistent browser-carrier protocol lives here.
use crate::durable_host::{self, membership, routed_join};
use conduit_body::{MembershipCredential, RendezvousCandidate, RendezvousLineFamily};
use conduit_core::HostAdvertisement;
use conduit_face::{
    Face, FaceInteraction, MaskShow, MaskShowId, OwnerFaceSnapshotRequest,
    RemoteOwnerMaskRouteSeal, OWNER_FACE_REQUEST_SCHEMA, OWNER_FACE_RESPONSE_SCHEMA,
};
use conduit_std_host::secure_websocket::SecureWebSocketClientLine;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    path::Path,
    time::{Duration, Instant},
};
#[path = "native_route/wire.rs"]
mod wire;
use wire::{RawDocument, RawSnapshot};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    schema: String,
    token: [u8; 32],
    credential_id: String,
    body_id: String,
    part_id: String,
    host_id: String,
    boot_id: String,
    remaining_millis: u32,
    maximum_actions: u8,
}

/// All owning buffers and route metadata remain inside Root's original-counter
/// funded context. Owning Face/Plan decode has its separate census-based grant.
pub(in crate::durable_host) struct NativeRoute {
    owner: conduit_body::FederationPeer,
    candidate: RendezvousCandidate,
    request: OwnerFaceSnapshotRequest,
    grant: Grant,
    deadline: Instant,
    descriptor_expiry: u64,
    sequence: u8,
    refreshes_left: u8,
    acknowledged: Option<MaskShowId>,
    raw: RawDocument,
}

pub(in crate::durable_host) struct Snapshot {
    pub face: Face,
    pub route: RemoteOwnerMaskRouteSeal,
    pub interactions_admitted: bool,
}

impl NativeRoute {
    /// Caller must already fund the closed contact/transport/raw workspace.
    pub(in crate::durable_host) const fn managed_raw_buffer_bytes() -> usize {
        wire::MESSAGE + wire::DOCUMENT
    }
    pub(in crate::durable_host) fn connect(
        state: &Path,
        actual: &HostAdvertisement,
    ) -> Result<Self, String> {
        Self::connect_with_membership(state, actual, true)
    }

    pub(in crate::durable_host) fn check_connect_offer_extent(
        actual: &HostAdvertisement,
    ) -> Result<(), String> {
        wire::bounded_json(actual).map(|_| ())
    }

    pub(in crate::durable_host) fn connect_current(
        state: &Path,
        actual: &HostAdvertisement,
    ) -> Result<Self, String> {
        Self::connect_with_membership(state, actual, false)
    }

    fn connect_with_membership(
        state: &Path,
        actual: &HostAdvertisement,
        allow_return: bool,
    ) -> Result<Self, String> {
        let contact = membership::selected_member_contact(state)?;
        let installation = durable_host::read_installation(&state.join("installation.json"))?;
        let mut credential = membership::load_joined_credential(state, &installation)?;
        if actual.host_id != credential.host_id {
            return Err("native member Host differs from retained membership".into());
        }
        if !allow_return && credential.boot_id != actual.boot_id {
            return Err("native reconnect requires the current retained membership".into());
        }
        let mut raw = RawDocument::new();
        let (mut line, mut encounter) = resolve(&contact, &credential, &mut raw)?;
        if credential.boot_id != actual.boot_id {
            let returned = return_on_line(state, &credential, actual, &mut line, &mut raw)?;
            membership::retain_returned_membership(state, &credential, &returned, actual)?;
            credential = returned;
            let _ = line.close();
            // PartReturn and current-member authentication are distinct. A new
            // resolution and Resume stay together on their own accepted line.
            (line, encounter) = resolve(&contact, &credential, &mut raw)?;
        }
        routed_join::resume_current_member_with_receiver(
            state,
            &credential,
            actual,
            &encounter,
            &contact.owner,
            &mut line,
            Some(wire::MESSAGE),
            |line| raw.member_control(line, &["CarrierChallenge", "CarrierAuthenticated"]),
        )?;
        let request = OwnerFaceSnapshotRequest {
            schema: OWNER_FACE_REQUEST_SCHEMA.into(),
            credential_id: credential.credential_id.as_str().into(),
            body_id: credential.body_id,
            part_id: credential.part_id,
            host_id: credential.host_id,
            boot_id: credential.boot_id,
            last_seen_revision: None,
            last_seen_identity: None,
        };
        let started = Instant::now();
        wire::send(
            &mut line,
            &Initial {
                schema: "conduit.body/native-owner-face-request@1",
                request: &request,
                mask: "native",
            },
        )?;
        raw.receive(&mut line)?;
        let grant: Grant = raw.control(&mut line)?;
        validate_grant(&grant, &request)?;
        let deadline = started + Duration::from_millis(u64::from(grant.remaining_millis));
        let _ = line.close();
        Ok(Self {
            owner: contact.owner,
            candidate: encounter.candidate.clone(),
            request,
            grant,
            deadline,
            descriptor_expiry: encounter.candidate.expires_at_millis,
            sequence: 1,
            refreshes_left: 4,
            acknowledged: None,
            raw,
        })
    }
    pub(in crate::durable_host) fn check(&self) -> Result<(), String> {
        if Instant::now() >= self.deadline
            || durable_host::current_time_millis()? >= self.descriptor_expiry
        {
            Err("native owner encounter expired".into())
        } else {
            Ok(())
        }
    }
    pub(in crate::durable_host) fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
    pub(in crate::durable_host) fn renewal_due(&self) -> bool {
        self.deadline.saturating_duration_since(Instant::now()) <= Duration::from_secs(3)
            || durable_host::current_time_millis().map_or(true, |now| {
                self.descriptor_expiry.saturating_sub(now) <= 3000
            })
    }
    pub(in crate::durable_host) fn raw_snapshot(
        &self,
    ) -> Result<(&RawValue, &RawValue, bool), String> {
        let snapshot: RawSnapshot<'_> = serde_json::from_slice(self.raw.bytes())
            .map_err(|error| format!("native snapshot envelope:{error}"))?;
        if snapshot.outcome != "snapshot" || snapshot.schema != OWNER_FACE_RESPONSE_SCHEMA {
            return Err("native Face response is not a current snapshot".into());
        }
        Ok((
            snapshot.face,
            snapshot
                .route
                .ok_or("native Face lacks an admitted route")?,
            snapshot.interactions_admitted,
        ))
    }
    /// Call only after census and original-counter owning-model funding.
    pub(in crate::durable_host) fn decode_snapshot(
        &self,
        actual: &HostAdvertisement,
    ) -> Result<Snapshot, String> {
        self.check()?;
        let (face_raw, route_raw, interactions_admitted) = self.raw_snapshot()?;
        let face: Face = serde_json::from_str(face_raw.get())
            .map_err(|error| format!("native Face decode:{error}"))?;
        let route: RemoteOwnerMaskRouteSeal = serde_json::from_str(route_raw.get())
            .map_err(|error| format!("native route decode:{error}"))?;
        route
            .validate_mask_host_offer(actual)
            .map_err(|error| format!("native route offer:{error:?}"))?;
        face.validate()
            .map_err(|error| format!("native Face:{error:?}"))?;
        if route.owner_host.host_id != self.owner.host_id
            || route.owner_host.boot_id != self.owner.boot_id
            || route.owner_host.offer_generation != self.owner.offer_generation
            || route.face_id != face.identity
            || route.face_revision != face.revision
            || route.face_basis != face.basis
            || route.body_id != self.request.body_id
            || route.mask_host.host_id != self.request.host_id
            || route.mask_host.boot_id != self.request.boot_id
        {
            return Err("native route Face/member basis differs".into());
        }
        Ok(Snapshot {
            face,
            route,
            interactions_admitted,
        })
    }

    fn connection(&self) -> Result<SecureWebSocketClientLine, String> {
        self.check()?;
        let left = self.deadline.saturating_duration_since(Instant::now());
        connect(
            &self.candidate,
            left.min(Duration::from_millis(u64::from(
                self.candidate.attempt_timeout_millis,
            ))),
        )
    }
    pub(in crate::durable_host) fn acknowledge(&mut self, show: &MaskShow) -> Result<bool, String> {
        let mut line = self.connection()?;
        wire::send_return(
            &mut line,
            &Ack {
                schema: "conduit.body/native-owner-show-ack@1",
                token: &self.grant.token,
                sequence: self.sequence,
                request: &self.request,
                show,
            },
        )?;
        #[derive(Deserialize)]
        struct Reply {
            schema: String,
            accepted: bool,
            code: String,
        }
        let reply: Reply = self.raw.control(&mut line)?;
        if reply.schema != "conduit.body/native-owner-show-ack-response@1" {
            return Err("native Show response schema".into());
        }
        if reply.accepted && reply.code == "accepted" {
            self.acknowledged = Some(show.show_id.clone());
            Ok(true)
        } else if !reply.accepted && reply.code == "stale-face" {
            self.acknowledged = None;
            Ok(false)
        } else {
            Err(format!("native Show refused:{}", reply.code))
        }
    }
    pub(in crate::durable_host) fn check_show(&self, show: &MaskShow) -> Result<(), String> {
        self.check()?;
        if self.acknowledged.as_ref() != Some(&show.show_id)
            || show.show.lifecycle != conduit_face::ManifestationLifecycle::Available
            || show.show.host_id != self.request.host_id
            || show.show.boot_id != self.request.boot_id
        {
            return Err("native input Show is not the acknowledged current encounter".into());
        }
        Ok(())
    }
    pub(in crate::durable_host) fn refresh(&mut self) -> Result<(), String> {
        if self.refreshes_left == 0 {
            return Err("native refresh budget exhausted".into());
        }
        self.refreshes_left -= 1;
        let mut line = self.connection()?;
        self.acknowledged = None;
        wire::send_return(
            &mut line,
            &Refresh {
                schema: "conduit.body/native-owner-return-refresh@1",
                token: &self.grant.token,
                sequence: 0,
                request: &self.request,
                mask: "native",
            },
        )?;
        self.raw.receive(&mut line)?;
        #[derive(Deserialize)]
        struct Reply<'a> {
            schema: &'a str,
            #[serde(borrow)]
            face: &'a RawValue,
            #[serde(borrow)]
            grant: Option<&'a RawValue>,
        }
        let reply: Reply<'_> = serde_json::from_slice(self.raw.bytes())
            .map_err(|error| format!("native refresh envelope:{error}"))?;
        if reply.schema != "conduit.body/native-owner-return-refresh-response@1" {
            return Err("native refresh schema".into());
        }
        let grant = reply.grant.ok_or_else(|| refresh_refusal(reply.face))?;
        let grant: Grant = serde_json::from_str(grant.get()).map_err(|error| error.to_string())?;
        validate_grant(&grant, &self.request)?;
        let face_offset = reply.face.get().as_ptr() as usize - self.raw.bytes().as_ptr() as usize;
        let face_len = reply.face.get().len();
        self.raw.retain_span(face_offset, face_len)?;
        self.deadline = self
            .deadline
            .min(Instant::now() + Duration::from_millis(u64::from(grant.remaining_millis)));
        self.grant = grant;
        self.sequence = 1;
        Ok(())
    }
    pub(in crate::durable_host) fn action(
        &mut self,
        show: &MaskShow,
        interaction: FaceInteraction,
    ) -> Result<(), String> {
        self.check_show(show)?;
        if self.sequence > self.grant.maximum_actions {
            return Err("native action budget exhausted".into());
        }
        let mut line = self.connection()?;
        let sequence = self.sequence;
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("native action sequence exhausted")?;
        // Consume once before IO. An unknown outcome is never retried.
        self.acknowledged = None;
        wire::send_return(
            &mut line,
            &Action {
                schema: "conduit.body/native-owner-return-action@1",
                token: &self.grant.token,
                sequence,
                request: &self.request,
                show,
                interaction: &interaction,
            },
        )?;
        self.raw.receive(&mut line)?;
        #[derive(Deserialize)]
        struct Reply<'a> {
            schema: &'a str,
            accepted: bool,
            code: &'a str,
        }
        let reply: Reply<'_> = serde_json::from_slice(self.raw.bytes())
            .map_err(|error| format!("native action reply:{error}"))?;
        if reply.schema != "conduit.body/native-owner-return-response@1" {
            return Err("native action response schema".into());
        }
        if !reply.accepted {
            return Err(format!("native owner refused:{}", reply.code));
        }
        Ok(())
    }
}

fn validate_grant(grant: &Grant, request: &OwnerFaceSnapshotRequest) -> Result<(), String> {
    if grant.schema != "conduit.body/native-owner-return-grant@1"
        || !(1..=60_000).contains(&grant.remaining_millis)
        || !(1..=4).contains(&grant.maximum_actions)
        || grant.credential_id != request.credential_id
        || grant.body_id != request.body_id.as_str()
        || grant.part_id != request.part_id.as_str()
        || grant.host_id != request.host_id.as_str()
        || grant.boot_id != request.boot_id.as_str()
    {
        Err("native return grant differs from current member/bounds".into())
    } else {
        Ok(())
    }
}

#[path = "native_route/preparse.rs"]
mod preparse;
pub(in crate::durable_host) use preparse::ModelShapes;

#[path = "native_route/member_codec.rs"]
mod member_codec;

#[derive(Serialize)]
struct Ack<'a> {
    schema: &'static str,
    token: &'a [u8; 32],
    sequence: u8,
    request: &'a OwnerFaceSnapshotRequest,
    show: &'a MaskShow,
}
#[derive(Serialize)]
struct Refresh<'a> {
    schema: &'static str,
    token: &'a [u8; 32],
    sequence: u8,
    request: &'a OwnerFaceSnapshotRequest,
    mask: &'static str,
}
#[derive(Serialize)]
struct Action<'a> {
    schema: &'static str,
    token: &'a [u8; 32],
    sequence: u8,
    request: &'a OwnerFaceSnapshotRequest,
    show: &'a MaskShow,
    interaction: &'a FaceInteraction,
}

#[path = "native_route/entrance.rs"]
mod entrance;
use entrance::{connect, resolve, return_on_line};

#[derive(Serialize)]
struct Initial<'a> {
    schema: &'static str,
    request: &'a OwnerFaceSnapshotRequest,
    mask: &'static str,
}
#[cfg(test)]
#[path = "native_route/tests.rs"]
mod tests;

fn refresh_refusal(face: &RawValue) -> String {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Refusal<'a> {
        schema: &'a str,
        outcome: &'a str,
        code: &'a str,
    }

    match serde_json::from_str::<Refusal<'_>>(face.get()) {
        Ok(refusal)
            if refusal.schema == OWNER_FACE_RESPONSE_SCHEMA
                && refusal.outcome == "refused"
                && !refusal.code.is_empty()
                && refusal.code.len() <= 256
                && !refusal.code.chars().any(char::is_control) =>
        {
            format!("native Face refresh refused: {}", refusal.code)
        }
        _ => "native Face refresh omitted its required grant".into(),
    }
}

#[cfg(test)]
mod refresh_refusal_tests {
    use super::*;

    #[test]
    fn absent_refresh_grant_reports_only_a_typed_refusal() {
        let refusal = serde_json::json!({
            "schema": OWNER_FACE_RESPONSE_SCHEMA, "outcome": "refused", "code": "face-unavailable"
        });
        let raw = serde_json::value::to_raw_value(&refusal).unwrap();
        assert_eq!(
            refresh_refusal(&raw),
            "native Face refresh refused: face-unavailable"
        );
        let malformed =
            serde_json::value::to_raw_value(&serde_json::json!({"outcome":"snapshot"})).unwrap();
        assert_eq!(
            refresh_refusal(&malformed),
            "native Face refresh omitted its required grant"
        );
    }
}
