//! Transfer successive Face and Show occurrences through one selected Mask Play.
use super::*;
use conduit_core::ActivePlayIdentity;
use conduit_face::ManifestationLifecycle;
use conduit_std_host::InstalledRemoteFragment;
use std::io::Cursor;

#[derive(Default)]
pub(super) struct StandingShow {
    pending: Option<PendingFace>,
    pub(super) bound: bool,
    pub(super) available: bool,
    latest: Option<MaskShow>,
    sequence: u64,
    extent: usize,
}

impl StandingShow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn advance(
        &mut self,
        runtime: &mut InstalledRemoteFragment,
        play: &ActivePlayIdentity,
        planned: &PlannedMaskPlot,
        input: &PortId,
        output: &PortId,
        buffer: &mut [u8],
        face: Option<Face>,
    ) -> Result<bool, String> {
        if self.pending.is_none() {
            let Some(face) = face else {
                return Ok(false);
            };
            if let Some(previous) = &self.latest {
                if previous.face_revision == face.revision && previous.face_id == face.identity {
                    return Ok(false);
                }
                if previous.face_revision >= face.revision {
                    return Err("standing Mask Face occurrence regressed".into());
                }
            }
            let mut writer = Cursor::new(&mut *buffer);
            serde_json::to_writer(&mut writer, &face)
                .map_err(|error| format!("encode standing Mask Face within its Fore: {error}"))?;
            self.extent = writer.position() as usize;
            self.pending = Some(PendingFace {
                face,
                submitted: false,
            });
        }
        let pending = self.pending.as_mut().expect("pending standing Mask Face");
        let expected = self.sequence;
        let next = expected
            .checked_add(1)
            .ok_or("standing Mask occurrence exhausted")?;
        if !pending.submitted {
            return match runtime.admit_local_fore_input(input, expected, &buffer[..self.extent])? {
                RemoteIngressOutcome::Accepted { sequence } if sequence == expected => {
                    pending.submitted = true;
                    buffer[..self.extent].fill(0);
                    Ok(true)
                }
                RemoteIngressOutcome::Full { sequence } if sequence == expected => Ok(false),
                _ => Err("standing Mask Face admission disagrees with its occurrence".into()),
            };
        }
        let mut observed: Option<Result<MaskShow, String>> = None;
        let delivered = runtime.deliver_local_fore(
            output,
            ConnectionTrack::Payload,
            |_, sequence, bytes| {
                observed = Some((|| {
                    let show: MaskShow = serde_json::from_slice(bytes)
                        .map_err(|error| format!("decode standing Mask Show: {error}"))?;
                    show.validate(&pending.face)
                        .map_err(|error| format!("validate standing Mask Show: {error:?}"))?;
                    if sequence != expected
                        || &show.planned_mask != planned
                        || show.show.active_play_id != play.active_play_id
                        || show.show.plan_id != play.plan_id
                        || show.show.host_id != play.host_id
                        || show.show.boot_id != play.boot_id
                        || show.show.lifecycle != ManifestationLifecycle::Available
                    {
                        return Err("standing Mask Show differs from its exact Face or Play".into());
                    }
                    Ok(show)
                })());
                observed.as_ref().is_some_and(Result::is_ok)
            },
        )?;
        if let Some(observed) = observed {
            self.latest = Some(observed?);
            self.sequence = next;
            self.pending = None;
        } else if runtime
            .local_fore_terminal(output, ConnectionTrack::Payload)?
            .is_some()
        {
            return Err("standing Mask ended without a Show for the admitted Face".into());
        }
        Ok(delivered)
    }

    pub(super) fn current_show(&self, face: &Face) -> Option<&MaskShow> {
        self.latest
            .as_ref()
            .filter(|_| self.available)
            .filter(|show| show.face_id == face.identity && show.face_revision == face.revision)
    }

    pub(super) fn needs_face(&self, revision: u64) -> bool {
        self.pending.is_none()
            && self
                .latest
                .as_ref()
                .is_none_or(|show| show.face_revision != revision)
    }

    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn receipt(&self) -> Option<serde_json::Value> {
        self.latest.as_ref().map(|show| {
            serde_json::json!({
                "face": show.face_id,
                "face_revision": show.face_revision,
                "show": show.show_id,
            })
        })
    }
}
