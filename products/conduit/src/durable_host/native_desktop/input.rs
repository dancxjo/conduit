//! Every genuine normalized occurrence retains its original ordering and edge.
use super::*;
use conduit_semantic_catalog::NormalizedPointerSample;
use conduitos::native_compositor::CompositionReceipt;
use std::io::Write;

pub(super) struct InputFeedback {
    sequence: u64,
    observed_at: NativeInputTime,
    superseded: u8,
}
impl InputFeedback {
    pub(super) fn report(self, receipt: Option<&CompositionReceipt>) {
        let Some(receipt) = receipt else { return };
        let Some(elapsed) = self.observed_at.elapsed_millis() else {
            return;
        };
        let _ = writeln!(
            std::io::stderr(),
            "native input {} presented face={} mask-play={} play-sequence={} sdl_age_ms={elapsed} superseded={}",
            self.sequence,
            receipt.face_id.as_str(),
            receipt.active_play_id.as_str(),
            receipt.play_sequence,
            self.superseded,
        );
    }
}

#[derive(Default)]
pub(super) struct PointerHistory {
    pub(super) pressed: bool,
    sequence: Option<u64>,
}
impl PointerHistory {
    pub(super) fn observe(&mut self, sample: &NormalizedPointerSample) -> Result<bool, String> {
        if !(0..=1_000_000).contains(&sample.position_x)
            || !(0..=1_000_000).contains(&sample.position_y)
            || sample.dropped != 0
            || sample.coalesced != 0
            || sample.queue_capacity != 1
            || self
                .sequence
                .is_some_and(|previous| sample.sequence <= previous)
        {
            return Err("native pointer bounds or ordered transition custody lost".into());
        }
        let press = sample.primary_pressed && !self.pressed;
        self.pressed = sample.primary_pressed;
        self.sequence = Some(sample.sequence);
        Ok(press)
    }
}
impl NativeDesktop {
    pub(super) fn input(
        &mut self,
        runtime: &mut DurableHostRuntime,
        output: &mut Scanout<'_>,
        event: NativeInput,
        observed_at: Option<NativeInputTime>,
    ) -> Result<(), String> {
        let press = if let NativeInput::Pointer(sample) | NativeInput::Touch(sample) = &event {
            self.history.observe(sample)?
        } else {
            false
        };
        if self.input_fence || !self.available {
            if !self.fence_reported && (press || matches!(event, NativeInput::Key(_))) {
                eprintln!("native input refused: queued without its acknowledged current Show");
                self.fence_reported = true;
            }
            return Ok(());
        }
        let touch = matches!(&event, NativeInput::Touch(_));
        let held = defer_held_feedback(&event, press);
        if !held {
            self.flush(runtime, output)?;
        }
        let sequence = self
            .input_sequence
            .checked_add(1)
            .ok_or("native input sequence exhausted")?;
        self.input_sequence = sequence;
        let feedback = || {
            observed_at.map(|observed_at| InputFeedback {
                sequence,
                observed_at,
                superseded: 0,
            })
        };
        let model = self.model.as_ref().ok_or("native model absent")?;
        let shown = model.get().shown.as_ref().ok_or("native Show absent")?;
        let current = self
            .carrier
            .as_ref()
            .ok_or("native carrier absent")?
            .get()
            .check_show(shown);
        if let Err(error) = current {
            self.release_expired_show(runtime, output)?;
            return if self.carrier.is_none() {
                Ok(())
            } else {
                Err(error)
            };
        }
        let submitted =
            runtime
                .presentation_host_mut()?
                .with_selected_native_mask(output, |session| {
                    if session.show() != Some(shown) {
                        return Err("native input Show differs from owner acknowledgement".into());
                    }
                    let result = match event {
                        NativeInput::Pointer(sample) | NativeInput::Touch(sample) => {
                            let scene = session.scene().ok_or("native Scene absent")?;
                            let bounds = scene.bounds();
                            let x = (sample.position_x as u64
                                * u64::from(bounds.width.saturating_sub(1))
                                / 1_000_000) as u32;
                            let y = (sample.position_y as u64
                                * u64::from(bounds.height.saturating_sub(1))
                                / 1_000_000) as u32;
                            let result = session.pointer_sample(
                                x,
                                y,
                                sample.primary_pressed,
                                press,
                                sequence,
                            );
                            if touch {
                                session
                                    .hide_pointer()
                                    .map_err(|error| error.as_str().to_string())?;
                            }
                            result
                        }
                        NativeInput::Key(key) => session.key(key, sequence),
                        _ => return Ok(None),
                    };
                    let result = match result {
                        Ok(result) => result,
                        Err(
                            error @ conduitos::native_face_mask::NativeFaceMaskError::Scene(
                                conduitos::native_face_scene::FaceSceneError::IncompleteInput
                                | conduitos::native_face_scene::FaceSceneError::InputBound
                                | conduitos::native_face_scene::FaceSceneError::UnavailableAction
                                | conduitos::native_face_scene::FaceSceneError::UnsupportedInput,
                            ),
                        ) => {
                            let conduitos::native_face_mask::NativeFaceMaskError::Scene(reason) =
                                error
                            else {
                                unreachable!()
                            };
                            if !session
                                .present_local_refusal(reason)
                                .map_err(|error| error.as_str().to_string())?
                            {
                                return Err(error.as_str().to_string());
                            }
                            let presented = session
                                .flush()
                                .map_err(|error| error.as_str().to_string())?;
                            if let Some(feedback) = feedback() {
                                feedback.report(presented.as_ref());
                            }
                            return Ok(None);
                        }
                        Err(error) => return Err(error.as_str().to_string()),
                    };
                    match result {
                        FaceSceneInput::Submitted { interaction, .. } => {
                            let presented = session
                                .flush()
                                .map_err(|error| error.as_str().to_string())?;
                            if let Some(feedback) = feedback() {
                                feedback.report(presented.as_ref());
                            }
                            session
                                .submit(*interaction)
                                .map(Some)
                                .map_err(|error| error.as_str().to_string())
                        }
                        FaceSceneInput::Changed if held => {
                            self.pending_input_feedback = feedback().map(|mut current| {
                                if let Some(previous) = self.pending_input_feedback.take() {
                                    current.superseded = previous.superseded.saturating_add(1);
                                }
                                current
                            });
                            Ok(None)
                        }
                        FaceSceneInput::Changed => {
                            let presented = session
                                .flush()
                                .map_err(|error| error.as_str().to_string())?;
                            if let Some(feedback) = feedback() {
                                feedback.report(presented.as_ref());
                            }
                            Ok(None)
                        }
                        FaceSceneInput::Unchanged => {
                            if !held {
                                session
                                    .flush()
                                    .map_err(|error| error.as_str().to_string())?;
                            }
                            Ok(None)
                        }
                    }
                })?;
        if let Some(correlation) = submitted {
            self.available = false;
            let result = self
                .carrier
                .as_mut()
                .ok_or("native carrier absent")?
                .with_mut(|carrier| carrier.action(shown, correlation.interaction));
            // The completed occurrence is consumed even when outcome is unknown.
            if let Err(error) = result {
                eprintln!("native action refused or uncertain; no replay:{error:.160}");
            }
            self.next_refresh = Instant::now();
            if let Err(error) = self.refresh(runtime, output) {
                self.retire_for_reconnect(runtime, output)?;
                eprintln!("native desktop action refresh refused:{error:.160}");
            }
        }
        Ok(())
    }
}

fn defer_held_feedback(event: &NativeInput, press: bool) -> bool {
    matches!(event,NativeInput::Pointer(sample) | NativeInput::Touch(sample) if sample.primary_pressed && !press)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample(sequence: u64, pressed: bool) -> NormalizedPointerSample {
        NormalizedPointerSample {
            position_x: 500_000,
            position_y: 500_000,
            delta_x: 0,
            delta_y: 0,
            primary_pressed: pressed,
            coalesced: 0,
            dropped: 0,
            queue_capacity: 1,
            sequence,
        }
    }
    #[test]
    fn every_sample_checks_custody_and_only_held_feedback_defers() {
        let mut history = PointerHistory::default();
        let mut trace = Vec::new();
        for (sequence, pressed) in [(1, true), (2, true), (3, true), (4, false)] {
            let sample = sample(sequence, pressed);
            let press = history.observe(&sample).unwrap();
            trace.push((
                press,
                defer_held_feedback(&NativeInput::Pointer(sample), press),
            ));
        }
        assert_eq!(
            trace,
            [(true, false), (false, true), (false, true), (false, false)]
        );
        assert!(!history.pressed);
        assert!(history.observe(&sample(4, true)).is_err());
        for (dropped, coalesced, capacity) in [(1, 0, 1), (0, 1, 1), (0, 0, 2)] {
            let mut sample = sample(5, true);
            sample.dropped = dropped;
            sample.coalesced = coalesced;
            sample.queue_capacity = capacity;
            assert!(history.observe(&sample).is_err());
            assert!(!history.pressed);
        }
    }
}
