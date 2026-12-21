//! Stream bounded A/B capture blocks while the native devices are running.

use super::{
    acoustic_fit, ObservedPlaybackWindow, PlaybackProjectionOutcome, PlaybackRenderReference,
    PositionPair, PreparedPlaybackProjection, RecognitionProjectionOutcome, BLOCK, INPUT_STREAM,
    OUTPUT_STREAM,
};
use conduit_audio::{align_pcm_render_frame, PcmRenderAlignmentBounds};
use conduit_std_host::hosted_microphone::{PlaybackEchoEvidence, PlaybackEchoSummary};
use std::io::{self, Write};
use std::time::{Duration, Instant};

const FIRST_HOLDOUT_BLOCK: u64 = 25;
const MAXIMUM_REFERENCE_WAIT: Duration = Duration::from_millis(80);

pub(super) struct LiveOverlap {
    playback: PositionPair,
    capture: PositionPair,
    projection: PreparedPlaybackProjection,
    echo: PlaybackEchoEvidence,
    recognition_pcm: Option<Vec<u8>>,
    next_capture: usize,
    next_render: u64,
    reference_end: u64,
    ready_since: Option<Instant>,
    frames_sent: usize,
    projected: usize,
    passthrough: usize,
    timed_out: usize,
    raw_energy: u64,
    derived_energy: u64,
    maximum_wait: Duration,
}

impl LiveOverlap {
    pub fn try_prepare(
        raw: &[i16],
        playback: &PositionPair,
        capture: &PositionPair,
        reference_end: u64,
    ) -> io::Result<Option<Self>> {
        let (Some(render_anchor), Some(capture_anchor)) =
            (playback.try_qualified(), capture.try_qualified())
        else {
            return Ok(None);
        };
        let mut bounds = PcmRenderAlignmentBounds {
            acoustic_delay_ns: 0,
            acoustic_uncertainty_ns: 0,
            maximum_anchor_distance_frames: reference_end.max(50_000),
            maximum_uncertainty_frames: 2,
        };
        let Ok(aligned) = align_pcm_render_frame(
            render_anchor,
            capture_anchor,
            (OUTPUT_STREAM, INPUT_STREAM),
            0,
            bounds,
        ) else {
            return Ok(None);
        };
        let base = aligned.capture_frame as usize;
        if raw.len() < base + acoustic_fit::MINIMUM_CAPTURE_FRAMES {
            return Ok(None);
        }
        let fit = acoustic_fit::calibrate(raw, base);
        if !fit.usable() {
            return Err(io::Error::other(format!(
                "live calibration refused: training correlation {:.3}, validation attenuation {:.2} dB",
                fit.training_correlation, fit.validation_attenuation_db,
            )));
        }
        let mut chronological = fit.coefficients;
        chronological.reverse();
        bounds.acoustic_delay_ns = fit.delay as u64 * 62_500;
        bounds.acoustic_uncertainty_ns = 62_500;
        let next_render = FIRST_HOLDOUT_BLOCK * BLOCK as u64 * 3;
        let next_capture = align_pcm_render_frame(
            render_anchor,
            capture_anchor,
            (OUTPUT_STREAM, INPUT_STREAM),
            next_render,
            bounds,
        )
        .unwrap()
        .capture_frame as usize;
        Ok(Some(Self {
            playback: playback.clone(),
            capture: capture.clone(),
            projection: PreparedPlaybackProjection::new(
                OUTPUT_STREAM,
                INPUT_STREAM,
                bounds,
                chronological,
            )
            .unwrap(),
            echo: PlaybackEchoEvidence::new(OUTPUT_STREAM, INPUT_STREAM, next_capture as u64)
                .unwrap(),
            recognition_pcm: None,
            next_capture,
            next_render,
            reference_end,
            ready_since: None,
            frames_sent: 0,
            projected: 0,
            passthrough: 0,
            timed_out: 0,
            raw_energy: 0,
            derived_energy: 0,
            maximum_wait: Duration::ZERO,
        }))
    }

    pub fn set_recognition_pcm(&mut self, pcm: Option<Vec<u8>>) {
        self.recognition_pcm = pcm;
    }

    pub fn pump(
        &mut self,
        raw: &[i16],
        rendering: &mut PlaybackRenderReference<'_>,
        observed_render_end: u64,
        final_capture: bool,
        output: &mut impl Write,
    ) -> io::Result<()> {
        while raw.len() >= self.next_capture + BLOCK
            || (final_capture && raw.len() > self.next_capture)
        {
            let count = (raw.len() - self.next_capture).min(BLOCK);
            let observed = &raw[self.next_capture..self.next_capture + count];
            let ready_since = *self.ready_since.get_or_insert_with(Instant::now);
            let next_render = self.next_render + count as u64 * 3;
            let in_playback = self.next_render < self.reference_end;
            let complete = next_render <= observed_render_end;
            let waiting = ready_since.elapsed();
            if in_playback && !complete && !final_capture && waiting < MAXIMUM_REFERENCE_WAIT {
                break;
            }
            let window = (in_playback && complete).then(|| ObservedPlaybackWindow {
                retained: rendering,
                first_frame: self.next_render,
                playback: self.playback.qualified(),
                capture: self.capture.qualified(),
            });
            let mut derived = [0; BLOCK];
            let outcome = self
                .projection
                .project_with_echo_evidence(
                    self.next_capture as u64,
                    observed,
                    window,
                    &mut derived[..count],
                    &mut self.echo,
                )
                .unwrap();
            if in_playback {
                self.maximum_wait = self.maximum_wait.max(waiting);
                if !complete {
                    self.timed_out += 1;
                }
                match outcome {
                    PlaybackProjectionOutcome::Recognition(
                        RecognitionProjectionOutcome::Projected
                        | RecognitionProjectionOutcome::PhaseCorrected { .. },
                    ) => self.projected += 1,
                    _ => self.passthrough += 1,
                }
                self.raw_energy += observed
                    .iter()
                    .map(|&x| i64::from(x).pow(2) as u64)
                    .sum::<u64>();
                self.derived_energy += derived[..count]
                    .iter()
                    .map(|&x| i64::from(x).pow(2) as u64)
                    .sum::<u64>();
                rendering
                    .retire_before(next_render.min(observed_render_end))
                    .unwrap();
            }
            // Packed pairs keep raw and derived bytes synchronized as they
            // leave the fixture. The harness never writes these to disk.
            if let Some(pcm) = &mut self.recognition_pcm {
                assert!(count * 2 <= pcm.capacity() - pcm.len());
                for sample in &derived[..count] {
                    pcm.extend_from_slice(&sample.to_le_bytes());
                }
            } else {
                let mut pair_bytes = [0; BLOCK * 4];
                for ((&raw_sample, &projected_sample), slot) in observed
                    .iter()
                    .zip(&derived)
                    .zip(pair_bytes.chunks_exact_mut(4))
                {
                    slot[..2].copy_from_slice(&raw_sample.to_le_bytes());
                    slot[2..].copy_from_slice(&projected_sample.to_le_bytes());
                }
                output.write_all(&pair_bytes[..count * 4])?;
            }
            self.frames_sent += count;
            self.next_capture += count;
            self.next_render = next_render;
            self.ready_since = None;
        }
        Ok(())
    }

    pub fn finish(
        &self,
        reply: Option<&mut super::live_output::FixtureSpeechOutput>,
        microphone: &super::FixturePcm,
        follow_up: bool,
    ) -> io::Result<()> {
        assert!(self.projected > 0);
        let echo: PlaybackEchoSummary = self.echo.summary();
        assert_eq!(echo.capture_frames, self.frames_sent as u64);
        eprintln!(
            "OVERLAP_ECHO_ENERGY {} {} {} {} {}",
            echo.capture_frames,
            echo.projected_frames,
            echo.raw_energy,
            echo.projected_raw_energy,
            echo.residual_energy
        );
        let attenuation_db =
            10.0 * (self.raw_energy as f64 / self.derived_energy.max(1) as f64).log10();
        eprintln!(
            "OVERLAP_PCM {} {} {} {:.2} {} {}",
            self.frames_sent,
            self.projected,
            self.passthrough,
            attenuation_db,
            self.timed_out,
            self.maximum_wait.as_micros(),
        );
        if let Some(pcm) = &self.recognition_pcm {
            super::live_turn::exchange(pcm, &self.echo, reply, microphone, follow_up)?;
        }
        Ok(())
    }
}
