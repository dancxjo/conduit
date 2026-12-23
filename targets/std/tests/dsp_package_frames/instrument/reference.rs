//! Wide independent arithmetic for prepared and installed instrument proofs.

pub(crate) fn reference_window(
    period: i64,
    samples: &mut [(i16, i32)],
    total: i64,
    attack: i64,
    release: i64,
) {
    let open = (period * 3 / 4 / 256) * 256;
    let cubic = |x: i64| {
        if x > 0 && x < 256 {
            x * x * (256 - x) / 256
        } else {
            0
        }
    };
    let mut history = [0, 0];
    for (frame, (sample, filtered_output)) in samples.iter_mut().take(total as usize).enumerate() {
        let frame = frame as i64;
        let phase = frame * 256 % period;
        let excitation = cubic(phase * 256 / open)
            - cubic(if phase < 256 {
                0
            } else {
                (phase - 256) * 256 / open
            });
        let filtered = ((excitation * 16384 + history[0] * 4096 - history[1] * 2048) / 16384)
            .clamp(-32767, 32767);
        let level = match frame {
            _ if frame < attack => frame * 256 / attack,
            _ if frame > total - release => (total - frame) * 256 / release,
            _ => 256,
        };
        *sample = (filtered * level / 256) as i16;
        *filtered_output = filtered as i32;
        history = [filtered, history[0]];
    }
}
