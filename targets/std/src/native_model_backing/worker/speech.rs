//! Bounded execution loop for the pinned Ryan speech worker.

use super::{
    ort_api::{ryan, NativeOrt},
    prepare_execution, BackingSpan, NativeBackingRefusal as Refusal, WorkerContext,
};
use crate::native_model_backing::{
    profile::RYAN_PROFILE,
    tensor_wire::{read_tensor_payload, write_tensor_payload},
};
use std::io::{Read, Write};

const REQUEST_BYTES: usize = 2 + ryan::MAX_TOKENS * 8 + 12;
const REPLY_BYTES: usize = 4 + ryan::MAX_FRAMES * 4;
const SCALES: [f32; 3] = [0.0, 1.0, 0.0];
const HEAP_SEED_BYTES: usize = 112 * 1024 * 1024;
const MAX_CALLS: u16 = conduit_std_offers::RYAN_MAXIMUM_SEGMENTS as u16;

// Qualification inputs cover short and longer dynamic tensor shapes.
const WARMUP: [&[i64]; 2] = [
    &[
        1, 0, 28, 0, 120, 0, 21, 0, 122, 0, 32, 0, 3, 0, 74, 0, 38, 0, 3, 0, 88, 0, 120, 0, 61, 0,
        17, 0, 21, 0, 3, 0, 32, 0, 59, 0, 3, 0, 24, 0, 120, 0, 74, 0, 31, 0, 59, 0, 26, 0, 10, 0,
        2,
    ],
    &[
        1, 0, 14, 0, 74, 0, 3, 0, 23, 0, 39, 0, 26, 0, 3, 0, 32, 0, 120, 0, 61, 0, 24, 0, 3, 0, 22,
        0, 33, 0, 122, 0, 3, 0, 35, 0, 61, 0, 26, 0, 3, 0, 14, 0, 74, 0, 3, 0, 17, 0, 33, 0, 122,
        0, 26, 0, 121, 0, 51, 0, 122, 0, 32, 0, 3, 0, 26, 0, 120, 0, 27, 0, 100, 0, 10, 0, 2,
    ],
];

pub(super) fn execute(context: &WorkerContext, io_span: BackingSpan) -> Result<(), Refusal> {
    let calls = context.bootstrap.profile.maximum_calls;
    if calls > MAX_CALLS {
        return Err(Refusal::UnsupportedProfile);
    }
    let ort = std::mem::ManuallyDrop::new(unsafe {
        NativeOrt::prepare(&context.bootstrap.profile, &context.bootstrap.graph)
    }?);
    let mut reply = vec![0; REPLY_BYTES].into_boxed_slice();
    let mut request = [0; REQUEST_BYTES];
    let mut tokens = [0; ryan::MAX_TOKENS];
    for ids in WARMUP {
        tokens[..ids.len()].copy_from_slice(ids);
        let mut scales = SCALES;
        ryan::run(&ort, &mut tokens[..ids.len()], &mut scales, &mut reply)?;
    }
    // Prepare a representative longer waveform before execution.
    let mut representative = [
        1, 0, 14, 0, 74, 0, 3, 0, 23, 0, 39, 0, 26, 0, 3, 0, 61, 0, 23, 0, 31, 0, 28, 0, 24, 0,
        120, 0, 18, 0, 74, 0, 26, 0, 3, 0, 41, 0, 59, 0, 3, 0, 19, 0, 120, 0, 39, 0, 23, 0, 32, 0,
        31, 0, 8, 0, 3, 0, 120, 0, 39, 0, 26, 0, 31, 0, 60, 0, 3, 0, 22, 0, 100, 0, 88, 0, 3, 0,
        23, 0, 35, 0, 120, 0, 61, 0, 31, 0, 32, 0, 96, 0, 59, 0, 26, 0, 8, 0, 3, 0, 39, 0, 26, 0,
        17, 0, 3, 0, 31, 0, 120, 0, 18, 0, 74, 0, 3, 0, 35, 0, 121, 0, 74, 0, 32, 0, 96, 0, 3, 0,
        17, 0, 21, 0, 122, 0, 32, 0, 120, 0, 18, 0, 74, 0, 24, 0, 38, 0, 3, 0, 51, 0, 122, 0, 88,
        0, 3, 0, 25, 0, 120, 0, 74, 0, 31, 0, 74, 0, 44, 0, 10, 0, 2,
    ];
    let mut scales = SCALES;
    ryan::run(&ort, &mut representative, &mut scales, &mut reply)?;
    let mut seed = Vec::new();
    seed.try_reserve_exact(HEAP_SEED_BYTES)
        .map_err(|_| Refusal::BackingPreparation)?;
    seed.resize(HEAP_SEED_BYTES, 0u8);
    for byte in seed.iter_mut().step_by(4096) {
        unsafe { std::ptr::write_volatile(byte, 1) };
    }
    drop(seed);
    let _snapshot = prepare_execution(context, io_span, RYAN_PROFILE)?;
    let mut input = std::io::stdin();
    let mut output = std::io::stdout();
    let mut command = [0; 1];
    for sequence in 1..=u32::from(calls) {
        let payload = read_tensor_payload(&mut input, sequence, &mut request)?;
        let count = decode(payload, &mut tokens)?;
        let mut scales = SCALES;
        let size = ryan::run(&ort, &mut tokens[..count], &mut scales, &mut reply)?;
        write_tensor_payload(&mut output, sequence, &reply[..size], REPLY_BYTES)?;
        output.flush().map_err(|_| Refusal::Io)?;
        input.read_exact(&mut command).map_err(|_| Refusal::Io)?;
        if command != *b"C" {
            return Err(Refusal::Protocol);
        }
    }
    unsafe { libc::_exit(0) }
}

fn decode(payload: &[u8], tokens: &mut [i64; ryan::MAX_TOKENS]) -> Result<usize, Refusal> {
    let (count, data) = payload
        .split_first_chunk::<2>()
        .ok_or(Refusal::InvalidInput)?;
    let count = usize::from(u16::from_le_bytes(*count));
    if !(1..=tokens.len()).contains(&count) || data.len() != count * 8 + 12 {
        return Err(Refusal::InvalidInput);
    }
    let (encoded_tokens, scales) = data.split_at(count * 8);
    if !scales
        .chunks_exact(4)
        .zip(SCALES)
        .all(|(bytes, scale)| bytes == scale.to_le_bytes())
    {
        return Err(Refusal::InvalidInput);
    }
    for (token, bytes) in tokens.iter_mut().zip(encoded_tokens.chunks_exact(8)) {
        *token = i64::from_le_bytes(bytes.try_into().expect("token width"));
        if !(0..256).contains(token) {
            return Err(Refusal::InvalidInput);
        }
    }
    Ok(count)
}
