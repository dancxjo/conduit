//! Fixed-width exchanges with the dedicated Ryan pronunciation worker.
use super::{
    speech_frontend::RyanSpeechFrontend, speech_tokens::TOKEN_LIMIT,
    NativeBackingRefusal as Refusal,
};
#[cfg(feature = "native-model-backing")]
use std::io::Read;
use std::io::Write;
#[cfg(feature = "native-model-backing")]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

pub(super) const ADDRESS_SPACE_BYTES: usize = 64 * 1024 * 1024;
pub(super) const LIBRARY_PATH_BYTES: usize = 4096;
pub(super) const CONFIG_BYTES: usize = 16 * 1024;
pub(super) const TEXT_BYTES: usize = 1024;

pub(super) fn write_bytes(output: &mut impl Write, bytes: &[u8]) -> Result<(), Refusal> {
    let length = u16::try_from(bytes.len()).map_err(|_| Refusal::Capacity)?;
    output
        .write_all(&length.to_le_bytes())
        .map_err(|_| Refusal::Io)?;
    output.write_all(bytes).map_err(|_| Refusal::Io)?;
    output.flush().map_err(|_| Refusal::Io)
}

#[cfg(feature = "native-model-backing")]
fn read_bytes<'a>(input: &mut impl Read, buffer: &'a mut [u8]) -> Result<&'a [u8], Refusal> {
    let mut length = [0; 2];
    input.read_exact(&mut length).map_err(|_| Refusal::Io)?;
    let length = usize::from(u16::from_le_bytes(length));
    let value = buffer.get_mut(..length).ok_or(Refusal::Capacity)?;
    input.read_exact(value).map_err(|_| Refusal::Io)?;
    Ok(value)
}

#[cfg(feature = "native-model-backing")]
pub(super) fn run() -> Result<(), Refusal> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut path = [0; LIBRARY_PATH_BYTES];
    let mut config = [0; CONFIG_BYTES];
    let library = Path::new(OsStr::from_bytes(read_bytes(&mut input, &mut path)?));
    if !library.is_absolute() {
        return Err(Refusal::UnsupportedProfile);
    }
    let frontend = RyanSpeechFrontend::prepare(library, read_bytes(&mut input, &mut config)?)?;
    output
        .write_all(b"R")
        .and_then(|_| output.flush())
        .map_err(|_| Refusal::Io)?;

    let mut text = [0; TEXT_BYTES];
    let mut tokens = [0; TOKEN_LIMIT];
    let mut wire_tokens = [0; TOKEN_LIMIT];
    loop {
        let bytes = read_bytes(&mut input, &mut text)?;
        if bytes.is_empty() {
            return Ok(());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| Refusal::InvalidInput)?;
        let (status, length) = match frontend.encode(text, &mut tokens) {
            Ok(length) => {
                for (wire, &value) in wire_tokens.iter_mut().zip(&tokens[..length]) {
                    *wire = u8::try_from(value).map_err(|_| Refusal::InvalidOutput)?;
                }
                (b'Y', length)
            }
            Err(Refusal::Capacity) => (b'C', 0),
            Err(Refusal::InvalidInput) => (b'I', 0),
            Err(Refusal::InvalidOutput) => (b'O', 0),
            Err(error) => return Err(error),
        };
        output.write_all(&[status]).map_err(|_| Refusal::Io)?;
        write_bytes(&mut output, &wire_tokens[..length])?;
    }
}
