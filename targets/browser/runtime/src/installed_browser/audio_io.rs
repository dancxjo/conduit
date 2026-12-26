//! Browser-owned bounded PCM capture and safe playback installations.

mod playback_budget;
use playback_budget::PlaybackBudget;

use super::factory::{validate_placement, BrowserInstallation};
use super::BrowserBack;
use conduit_core::{
    kind_id, resource_requirement, AuthorityContractId, AuthorityRequirement, CapabilityOffer,
    HostCallContractId, HostCallRequirement, PlannedGear,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, PortId, RequestId,
    ValueRef, ValueStorage,
};

pub(crate) const CAPTURE_IMPLEMENTATION: &str = "browser/pcm-push-to-talk@1";
pub(crate) const BUFFERED_PLAY_IMPLEMENTATION: &str = "browser/webaudio-buffered-continuous-pcm@1";
pub(crate) const BUFFERED_PLAY_PROFILE: &str = "browser/pcm-render-buffer-six@1";
pub(crate) const BUFFERED_PLAY_RESOURCE: &str = "conduit.resource/browser-audio-render-buffer@1";
pub(crate) const BUFFERED_PLAY_POOL: &str = "browser/audio-render-buffer";
/// Six maximum decoded stereo Float32 PCM blocks, independently of the WASM value queue.
pub(crate) const BUFFERED_PLAY_BYTES: u32 = 6 * 2048 * 2 * 4;
pub(crate) const CONTINUOUS_PLAY_IMPLEMENTATION: &str = "browser/webaudio-continuous-pcm@1";
pub(crate) const PLAY_IMPLEMENTATION: &str = "browser/webaudio-safe-pcm@2";
const PROFILE: &str = "browser/pcm-human-audio@1";
// Playback preserves mixed integer PCM rates, with exact reduced-rational
// duration accounting whose numerator, denominator and intermediates fit u128.
// Numeric capacity exhaustion is an explicit failure, never rounded duration.
const PLAY_PROFILE: &str = "browser/pcm-playback-rational128@2";
const PLAY_ARTIFACT: &str = "conduit-browser-runtime/pcm-playback-rational128@2";
const ARTIFACT: &str = "conduit-browser-runtime/pcm-human-audio@1";
pub(crate) const CAPTURE_OPERATION: &str = "conduit.host/browser-pcm-push-to-talk@1";
pub(crate) const DRAIN_OPERATION: &str = "conduit.host/browser-pcm-playback-drain@1";
pub(crate) const PLAY_OPERATION: &str = "conduit.host/browser-safe-pcm-playback@1";
pub(crate) const CAPTURE_RESOURCE: &str = "conduit.resource/browser-microphone-turn@1";
pub(crate) const PLAY_RESOURCE: &str = "conduit.resource/browser-audio-output@1";
pub(crate) const CAPTURE_POOL: &str = "browser/microphone-turn";
pub(crate) const PLAY_POOL: &str = "browser/audio-output";
pub(crate) const CAPTURE_AUTHORITY: &str = "conduit.authority/request-browser-microphone@1";
pub(crate) const PLAY_AUTHORITY: &str = "conduit.authority/use-browser-audio-output@1";
pub(crate) const MAXIMUM_SAFE_GAIN_MILLIONTHS: u32 = 50_000;
pub(crate) const MAXIMUM_CAPTURE_REQUESTS: u32 = 8_192;
const _: () = assert!(MAXIMUM_SAFE_GAIN_MILLIONTHS <= 50_000);
const _: () = assert!(MAXIMUM_CAPTURE_REQUESTS > 0);

pub(crate) static CAPTURE: BrowserInstallation = BrowserInstallation {
    implementation_id: CAPTURE_IMPLEMENTATION,
    offer: capture_offer,
    prepare: prepare_capture,
    perform: None,
};

pub(crate) static PLAYBACK: BrowserInstallation = BrowserInstallation {
    implementation_id: PLAY_IMPLEMENTATION,
    offer: playback_offer,
    prepare: prepare_playback,
    perform: None,
};

pub(crate) static CONTINUOUS_PLAYBACK: BrowserInstallation = BrowserInstallation {
    implementation_id: CONTINUOUS_PLAY_IMPLEMENTATION,
    offer: continuous_playback_offer,
    prepare: prepare_playback,
    perform: None,
};

pub(crate) static BUFFERED_PLAYBACK: BrowserInstallation = BrowserInstallation {
    implementation_id: BUFFERED_PLAY_IMPLEMENTATION,
    offer: buffered_playback_offer,
    prepare: prepare_playback,
    perform: None,
};

pub(crate) fn capture_offer() -> CapabilityOffer {
    let contract = conduit_semantic_catalog::audio_capture_push_to_talk_contract();
    conduit_semantic_catalog::realization_offer(
        contract,
        conduit_semantic_catalog::AUDIO_CAPTURE_PUSH_TO_TALK_REVISION,
        conduit_semantic_catalog::RealizationOfferIdentity {
            capability: CAPTURE_IMPLEMENTATION,
            execution_profile: PROFILE,
            implementation: CAPTURE_IMPLEMENTATION,
            artifact: ARTIFACT,
        },
        vec![HostCallRequirement {
            contract_id: HostCallContractId::from(CAPTURE_OPERATION),
            target_kind: Some(kind_id(
                conduit_semantic_catalog::AUDIO_CAPTURE_PUSH_TO_TALK_KIND,
            )),
            maximum_in_flight: 1,
            maximum_input_bytes: 1,
            maximum_output_bytes: conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
        }],
        vec![resource_requirement(CAPTURE_RESOURCE, 1)],
        vec![AuthorityRequirement {
            contract_id: AuthorityContractId::from(CAPTURE_AUTHORITY),
            host_call_contract_id: HostCallContractId::from(CAPTURE_OPERATION),
            subject_kind: kind_id(conduit_semantic_catalog::AUDIO_CAPTURE_PUSH_TO_TALK_KIND),
        }],
    )
}

pub(crate) fn playback_offer() -> CapabilityOffer {
    playback_offer_for(false, false)
}

pub(crate) fn continuous_playback_offer() -> CapabilityOffer {
    playback_offer_for(true, false)
}

pub(crate) fn buffered_playback_offer() -> CapabilityOffer {
    playback_offer_for(true, true)
}

/// Local planning may derive this fixed installed realization only from a
/// checked expanded source that actually uses it and a current audio Host.
/// Discovery and remote membership continue to advertise only the legacy
/// capability; the selected Plan still requires a fresh acquired resource.
pub(crate) fn admit_buffered_render_for_expanded(
    host: &mut conduit_core::HostAdvertisement,
    plot: &conduit_plot::ExpandedCanonicalPlot,
) -> Result<(), String> {
    if !plot.gears.iter().any(|gear| {
        gear.kind_id.as_str() == conduit_semantic_catalog::AUDIO_BUFFERED_CONTINUOUS_PLAY_KIND
    }) {
        return Ok(());
    }
    let ordinary = continuous_playback_offer();
    if !host.capabilities.contains(&ordinary)
        || host
            .resources
            .iter()
            .filter(|r| {
                r.class_id.as_str() == PLAY_RESOURCE
                    && r.pool_id.as_str() == PLAY_POOL
                    && r.capacity_units == 1
                    && r.compute.is_none()
                    && r.content.is_none()
            })
            .count()
            != 1
    {
        return Err("buffered render requires the current local installed audio output".into());
    }
    let offer = buffered_playback_offer();
    let resource = conduit_core::resource_offer(
        BUFFERED_PLAY_POOL,
        BUFFERED_PLAY_RESOURCE,
        BUFFERED_PLAY_BYTES,
    );
    let offers: Vec<_> = host
        .capabilities
        .iter()
        .filter(|c| c.capability_id == offer.capability_id)
        .collect();
    let resources: Vec<_> = host
        .resources
        .iter()
        .filter(|r| r.pool_id == resource.pool_id || r.class_id == resource.class_id)
        .collect();
    match (offers.as_slice(), resources.as_slice()) {
        ([], []) => {
            host.capabilities.push(offer);
            host.resources.push(resource);
        }
        ([existing], [reserved]) if **existing == offer && **reserved == resource => {}
        _ => return Err("inconsistent local buffered render offer".into()),
    }
    host.capabilities
        .sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
    host.resources.sort_by(|a, b| a.pool_id.cmp(&b.pool_id));
    Ok(())
}

pub(crate) fn is_buffered_placement(gear: &PlannedGear) -> bool {
    gear.kind_id.as_str() == conduit_semantic_catalog::AUDIO_BUFFERED_CONTINUOUS_PLAY_KIND
        || gear.capability_id.as_str() == BUFFERED_PLAY_IMPLEMENTATION
        || gear.implementation_id.as_str() == BUFFERED_PLAY_IMPLEMENTATION
        || gear.execution_profile_id.as_str() == BUFFERED_PLAY_PROFILE
        || gear.resources.iter().any(|r| {
            r.class_id.as_str() == BUFFERED_PLAY_RESOURCE
                || r.pool_id.as_str() == BUFFERED_PLAY_POOL
        })
}

pub(crate) fn validate_buffered_placement(gear: &PlannedGear) -> Result<(), String> {
    let offer = buffered_playback_offer();
    if gear.capability_id != offer.capability_id
        || gear.implementation_id.as_str() != BUFFERED_PLAY_IMPLEMENTATION
    {
        return Err("buffered playback differs from its exact installed realization".into());
    }
    validate_placement(gear, &offer)?;
    PlaybackBudget::from_placement(gear)?;
    Ok(())
}

fn playback_offer_for(continuous: bool, buffered: bool) -> CapabilityOffer {
    let (contract, revision, implementation, profile, artifact) = if buffered {
        (
            conduit_semantic_catalog::audio_buffered_continuous_play_contract(),
            conduit_semantic_catalog::AUDIO_BUFFERED_CONTINUOUS_PLAY_REVISION,
            BUFFERED_PLAY_IMPLEMENTATION,
            BUFFERED_PLAY_PROFILE,
            "conduit-browser-runtime/pcm-render-buffer-six@1",
        )
    } else if continuous {
        (
            conduit_semantic_catalog::audio_continuous_play_contract(),
            conduit_semantic_catalog::AUDIO_CONTINUOUS_PLAY_REVISION,
            CONTINUOUS_PLAY_IMPLEMENTATION,
            "browser/pcm-continuous-bounded-queue@1",
            "conduit-browser-runtime/pcm-continuous-bounded-queue@1",
        )
    } else {
        (
            conduit_semantic_catalog::audio_play_contract(),
            conduit_semantic_catalog::AUDIO_PLAY_REVISION,
            PLAY_IMPLEMENTATION,
            PLAY_PROFILE,
            PLAY_ARTIFACT,
        )
    };
    let mut offer = conduit_semantic_catalog::realization_offer(
        contract,
        revision,
        conduit_semantic_catalog::RealizationOfferIdentity {
            capability: implementation,
            execution_profile: profile,
            implementation,
            artifact,
        },
        vec![
            HostCallRequirement {
                contract_id: HostCallContractId::from(DRAIN_OPERATION),
                // Drain targets the same selected audio output authority; its
                // request body is empty because it carries no additional PCM.
                target_kind: Some(kind_id(conduit_audio::AUDIO_PCM_INFO_ID)),
                maximum_in_flight: 1,
                maximum_input_bytes: 0,
                maximum_output_bytes: 0,
            },
            HostCallRequirement {
                contract_id: HostCallContractId::from(PLAY_OPERATION),
                target_kind: Some(kind_id(conduit_audio::AUDIO_PCM_INFO_ID)),
                maximum_in_flight: 1,
                maximum_input_bytes: conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                    + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
                maximum_output_bytes: 0,
            },
        ],
        if buffered {
            vec![
                resource_requirement(PLAY_RESOURCE, 1),
                resource_requirement(BUFFERED_PLAY_RESOURCE, BUFFERED_PLAY_BYTES),
            ]
        } else {
            vec![resource_requirement(PLAY_RESOURCE, 1)]
        },
        vec![
            AuthorityRequirement {
                contract_id: AuthorityContractId::from(PLAY_AUTHORITY),
                host_call_contract_id: HostCallContractId::from(DRAIN_OPERATION),
                subject_kind: kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
            },
            AuthorityRequirement {
                contract_id: AuthorityContractId::from(PLAY_AUTHORITY),
                host_call_contract_id: HostCallContractId::from(PLAY_OPERATION),
                subject_kind: kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
            },
        ],
    );
    // The advertised browser profile admits this exact value-store queue bound.
    // Keep installation validation aligned with the offer selected by planning.
    offer.limits.max_queue_bytes = super::MAXIMUM_BROWSER_VALUE_BYTES as u32;
    offer
}

fn prepare_capture(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<BrowserBack, String> {
    validate_placement(placement, &capture_offer())?;
    let request = values
        .store(&[0])
        .map_err(|error| format!("store browser microphone request: {error:?}"))?;
    Ok(BrowserBack::installed_step(CaptureBack {
        request,
        next: 0,
        pending: false,
        completed: false,
    }))
}

fn prepare_playback(
    placement: &PlannedGear,
    values: &mut conduit_kernel::HostedValueStore,
) -> Result<BrowserBack, String> {
    let offer = if placement.implementation_id.as_str() == BUFFERED_PLAY_IMPLEMENTATION {
        buffered_playback_offer()
    } else if placement.implementation_id.as_str() == CONTINUOUS_PLAY_IMPLEMENTATION {
        continuous_playback_offer()
    } else {
        playback_offer()
    };
    validate_placement(placement, &offer)?;
    let budget = PlaybackBudget::from_placement(placement)?;
    Ok(BrowserBack::installed_step(PlaybackBack {
        budget,
        drain: values
            .store(&[])
            .map_err(|error| format!("store PCM drain request: {error:?}"))?,
        draining: false,
        next: 0,
        pending: None,
    }))
}

struct CaptureBack {
    request: ValueRef,
    next: u32,
    pending: bool,
    completed: bool,
}

impl CaptureBack {
    fn request<const PORTS: usize>(&mut self, io: &mut StepIo<PORTS>) {
        io.request_host_call(
            RequestId(self.next),
            HostCallId(0),
            BoundedValueRef::new(self.request, 1).expect("capture request is one byte"),
        )
        .expect("browser capture Host Call");
        self.pending = true;
    }
}

impl<const PORTS: usize> StepBack<PORTS> for CaptureBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            if !self.pending || request != RequestId(self.next) {
                return invalid(1);
            }
            if outcome.disposition != HostCallDisposition::Completed || outcome.failure.is_some() {
                return host_failure(outcome.disposition);
            }
            let Some(output) = outcome.output else {
                io.consume_host_completion()
                    .expect("observed completed browser capture");
                self.pending = false;
                self.completed = true;
                return StepOutcome::Complete;
            };
            if !io.output_ready(PortId(0)) {
                return StepOutcome::Await;
            }
            let Some(next) = self.next.checked_add(1) else {
                return identity_exhausted();
            };
            io.consume_host_completion()
                .expect("observed browser capture frame");
            io.send(PortId(0), output.value)
                .expect("ready browser capture output");
            self.pending = false;
            if next >= MAXIMUM_CAPTURE_REQUESTS {
                self.completed = true;
                return StepOutcome::Complete;
            }
            self.next = next;
            self.request(io);
            return StepOutcome::Progress;
        }
        if !self.pending && !self.completed {
            self.request(io);
            return StepOutcome::Progress;
        }
        StepOutcome::Await
    }

    fn cancel(&mut self) {
        self.pending = false;
        self.completed = true;
    }
}

struct PlaybackBack {
    budget: PlaybackBudget,
    drain: ValueRef,
    draining: bool,
    next: u32,
    pending: Option<RequestId>,
}

impl<const PORTS: usize> StepBack<PORTS> for PlaybackBack {
    fn step(
        &mut self,
        io: &mut StepIo<PORTS>,
        input_bytes: &StepInputBytes<'_, PORTS>,
    ) -> StepOutcome {
        if let Some((request, outcome)) = io.host_completion() {
            if self.pending != Some(request) {
                return invalid(3);
            }
            if outcome.disposition != HostCallDisposition::Completed
                || outcome.failure.is_some()
                || outcome.output.is_some()
            {
                return host_failure(outcome.disposition);
            }
            let Some(next) = self.next.checked_add(1) else {
                return identity_exhausted();
            };
            io.consume_host_completion()
                .expect("observed browser playback completion");
            self.pending = None;
            self.next = next;
            return if self.draining {
                StepOutcome::Complete
            } else {
                StepOutcome::Progress
            };
        }
        if let Some(value) = io.input(PortId(0)) {
            if self.pending.is_some() {
                return invalid(4);
            }
            let Some(canonical) = input_bytes.input(PortId(0)) else {
                return invalid(5);
            };
            if canonical.len() != value.byte_len as usize {
                return invalid(5);
            }
            let Ok((header, payload)) = conduit_audio::PcmFrameHeader::decode_frame(canonical)
            else {
                return invalid(5);
            };
            if header.validate_payload(payload).is_err() {
                return invalid(6);
            }
            if let Err(failure) = self.budget.charge(&header) {
                return StepOutcome::Fail(failure);
            }
            let request = RequestId(self.next);
            let input = BoundedValueRef::new(
                value,
                conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                    + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
            )
            .expect("validated PCM fits the playback operation");
            io.consume(PortId(0)).expect("present PCM frame");
            io.request_host_call(request, HostCallId(1), input)
                .expect("browser playback Host Call");
            self.pending = Some(request);
            return StepOutcome::Progress;
        }
        if io.input_closed(PortId(0)) && self.pending.is_none() {
            io.consume_closed(PortId(0))
                .expect("observed PCM input closure");
            let request = RequestId(self.next);
            io.request_host_call(
                request,
                HostCallId(0),
                BoundedValueRef::new(self.drain, 0).expect("empty PCM drain request"),
            )
            .expect("PCM drain Host Call");
            self.pending = Some(request);
            self.draining = true;
            return StepOutcome::Progress;
        }
        StepOutcome::Await
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

fn invalid(detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::InvalidInput,
        detail,
    })
}

fn host_failure(disposition: HostCallDisposition) -> StepOutcome {
    let code = match disposition {
        HostCallDisposition::Denied => FailureCode::HostCallDenied,
        HostCallDisposition::Cancelled => FailureCode::Cancelled,
        _ => FailureCode::HostCallFailed,
    };
    StepOutcome::Fail(Failure { code, detail: 7 })
}

fn identity_exhausted() -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::IdentityCapacityExhausted,
        detail: 8,
    })
}

#[cfg(test)]
mod tests;
