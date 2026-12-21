//! Finite framed PCM probe for the native Tongues ONNX voice.
//! Build against the selected Tongues revision. The owner selects its model
//! and retains the PCM playback route.

use std::{
    error::Error,
    io::{self, Read, Write},
    path::PathBuf,
};
use tongues_tts::{
    utterance_plan_from_text, AudioChunk, OnnxSpeechBackend, SpeechRequest, SpeechSynthesisEngine,
    SpeechSynthesisRequest, SynthesisOptions, VoiceConfig,
};

const SAMPLE_RATE: u32 = 22_050;
const MAXIMUM_TEXT_BYTES: usize = 1_024;
const MAXIMUM_FRAMES: usize = 30 * SAMPLE_RATE as usize;
const PACKET_FRAMES: usize = 4_096;
const MAXIMUM_REQUESTS: usize = 32;

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let voice = PathBuf::from(arguments.next().ok_or("select the Ryan model")?);
    let config = PathBuf::from(arguments.next().ok_or("select the Ryan configuration")?);
    if arguments.next().is_some() {
        return Err("expected the selected Ryan model and configuration".into());
    }
    let config = VoiceConfig::from_json_file(config)?;
    if config.sample_rate_hz != SAMPLE_RATE {
        return Err("Ryan configuration is not 22050 Hz".into());
    }
    let mut engine = OnnxSpeechBackend::load(voice, config)?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    write_packet(&mut output, &[])?;

    let mut request = [0; MAXIMUM_TEXT_BYTES];
    for _ in 0..MAXIMUM_REQUESTS {
        let Some(text) = read_request(&mut input, &mut request)? else {
            return Ok(());
        };
        let plan = utterance_plan_from_text(SpeechRequest {
            text: text.into(),
            variety: "en-US".into(),
        })?;
        let mut frames = 0usize;
        let mut pcm = [0_u8; 2 * PACKET_FRAMES];
        SpeechSynthesisEngine::synthesize_plan_streaming(
            &mut engine,
            &SpeechSynthesisRequest {
                plan,
                options: SynthesisOptions::default(),
            },
            &mut |chunk: AudioChunk| {
                if chunk.sample_rate_hz != SAMPLE_RATE {
                    return Err(io::Error::other("Tongues changed the PCM sample rate").into());
                }
                frames = frames
                    .checked_add(chunk.pcm_mono_f32.len())
                    .filter(|frames| *frames <= MAXIMUM_FRAMES)
                    .ok_or_else(|| {
                        io::Error::other("Tongues exceeded the utterance frame limit")
                    })?;
                for samples in chunk.pcm_mono_f32.chunks(PACKET_FRAMES) {
                    for (sample, bytes) in samples.iter().zip(pcm.chunks_exact_mut(2)) {
                        if !sample.is_finite() {
                            return Err(
                                io::Error::other("Tongues returned a nonfinite sample").into()
                            );
                        }
                        let sample = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
                        bytes.copy_from_slice(&sample.to_le_bytes());
                    }
                    write_packet(&mut output, &pcm[..2 * samples.len()])?;
                }
                Ok(())
            },
        )?;
        if frames == 0 {
            return Err("Tongues returned no speech frames".into());
        }
        write_packet(&mut output, &[])?;
    }
    if read_request(&mut input, &mut request)?.is_some() {
        return Err("Tongues request limit exhausted".into());
    }
    Ok(())
}

fn read_request<'a>(
    input: &mut impl Read,
    buffer: &'a mut [u8; MAXIMUM_TEXT_BYTES],
) -> io::Result<Option<&'a str>> {
    let mut header = [0_u8; 4];
    if input.read(&mut header[..1])? == 0 {
        return Ok(None);
    }
    input.read_exact(&mut header[1..])?;
    let length = u32::from_le_bytes(header) as usize;
    if length == 0 || length > buffer.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Tongues request extent",
        ));
    }
    input.read_exact(&mut buffer[..length])?;
    let text = std::str::from_utf8(&buffer[..length])
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if text.trim().is_empty() || text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Tongues request text",
        ));
    }
    Ok(Some(text))
}

fn write_packet(output: &mut impl Write, pcm: &[u8]) -> io::Result<()> {
    output.write_all(&(pcm.len() as u32).to_le_bytes())?;
    output.write_all(pcm)?;
    output.flush()
}
