//! Projection-only companion for the installed checkpoint proof.
//! Build against tongues-tts b03702798db5 with default features disabled.
//! Receives a verified voice configuration and committed UTF-8 segments.
//! Does not load a graph, run inference, open a speaker or store audio.
use std::{
    error::Error,
    io::{self, Read, Write},
};
use tongues_tts::{
    phoneme_sequence_from_plan, phonemicize_speech_text, utterance_plan_from_phonemicized,
    SpeechRequest, VoiceConfig,
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut config = [0u8; 4883];
    input.read_exact(&mut config)?;
    let voice = VoiceConfig::from_json_str(std::str::from_utf8(&config)?)?;
    if voice.sample_rate_hz != 22_050 || voice.speaker_count() != 1 {
        return Err("wrong voice metadata".into());
    }
    let scales = [voice.noise_scale, voice.length_scale, voice.noise_w];
    for sequence in 1u32..=4 {
        let mut header = [0; 6];
        input.read_exact(&mut header)?;
        let size = u16::from_le_bytes(header[4..].try_into()?) as usize;
        if header[..4] != sequence.to_le_bytes() || !(1..=1024).contains(&size) {
            return Err("invalid segment".into());
        }
        let mut bytes = [0; 1024];
        input.read_exact(&mut bytes[..size])?;
        let speech = phonemicize_speech_text(SpeechRequest {
            text: std::str::from_utf8(&bytes[..size])?.into(),
            variety: "en-US".into(),
        })?;
        if speech.warnings.iter().any(|warning| {
            matches!(
                warning.kind,
                speaking::PronunciationWarningKind::UnknownPronunciation
                    | speaking::PronunciationWarningKind::GuessedWord
            )
        }) {
            return Err("unresolved or guessed pronunciation".into());
        }
        let plan = utterance_plan_from_phonemicized(&speech);
        let phones = phoneme_sequence_from_plan(&plan)?;
        let compatible = phones.to_symbols_compatible(&voice)?;
        let changed = phones.symbols != compatible.symbols;
        let ids = phones.to_text_ids_compatible(&voice)?.ids;
        if !(1..=1024).contains(&ids.len()) || ids.iter().any(|id| !(0..256).contains(id)) {
            return Err("unsupported checkpoint projection".into());
        }
        output.write_all(&sequence.to_le_bytes())?;
        output.write_all(&[u8::from(changed)])?;
        output.write_all(&(ids.len() as u16).to_le_bytes())?;
        for scale in scales {
            output.write_all(&scale.ok_or("missing scale")?.to_le_bytes())?;
        }
        for id in ids {
            output.write_all(&id.to_le_bytes())?;
        }
        output.flush()?;
    }
    Ok(())
}
