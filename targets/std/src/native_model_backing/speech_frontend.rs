//! Pronunciation for the pinned Ryan worker. This front end returns tokens only.

use super::{speech_tokens::RyanSpeechTokens, NativeBackingRefusal as Refusal};
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    io::Read,
    os::fd::AsRawFd,
    path::Path,
    sync::Mutex,
};

const LIBRARY_SHA256: [u8; 32] = [
    108, 116, 178, 254, 213, 82, 68, 34, 137, 111, 163, 230, 1, 14, 205, 200, 191, 73, 155, 241,
    109, 33, 228, 105, 10, 175, 93, 136, 15, 93, 197, 115,
];
const MAX_TEXT_BYTES: usize = 1024;
const MAX_IPA_BYTES: usize = 512;
const MAX_CLAUSES: usize = 16;
type Translate =
    unsafe extern "C" fn(*mut *const c_void, c_int, c_int, *mut c_int) -> *const c_char;

static TRANSLATOR: Mutex<Option<Translate>> = Mutex::new(None);

#[derive(Clone)]
pub struct RyanSpeechFrontend {
    tokens: RyanSpeechTokens,
}

impl RyanSpeechFrontend {
    pub fn prepare(library: &Path, config: &[u8]) -> Result<Self, Refusal> {
        let tokens = RyanSpeechTokens::prepare(config)?;
        let mut file = std::fs::File::open(library).map_err(|_| Refusal::Io)?;
        let mut digest = Sha256::new();
        let mut block = [0; 8192];
        loop {
            let count = file.read(&mut block).map_err(|_| Refusal::Io)?;
            if count == 0 {
                break;
            }
            digest.update(&block[..count]);
        }
        if digest.finalize().as_slice() != LIBRARY_SHA256 {
            return Err(Refusal::IdentityMismatch);
        }
        let mut translator = TRANSLATOR.lock().map_err(|_| Refusal::ProviderLost)?;
        if translator.is_none() {
            *translator = Some(load(file.as_raw_fd())?);
        }
        Ok(Self { tokens })
    }

    pub fn encode(&self, text: &str, output: &mut [i64]) -> Result<usize, Refusal> {
        let text = text.trim();
        if text.is_empty() || text.as_bytes().contains(&0) {
            return Err(Refusal::InvalidInput);
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err(Refusal::Capacity);
        }
        let mut input = [0u8; MAX_TEXT_BYTES + 1];
        input[..text.len()].copy_from_slice(text.as_bytes());
        let mut cursor = input.as_ptr().cast::<c_void>();
        let mut ipa = [0u8; MAX_IPA_BYTES];
        let mut length = 0;
        // The library owns one mutable translation buffer. Keep the lock until
        // each result has been copied into caller-owned storage.
        let translator = TRANSLATOR.lock().map_err(|_| Refusal::ProviderLost)?;
        let translate = translator.ok_or(Refusal::ProviderLost)?;
        for _ in 0..MAX_CLAUSES {
            let previous = cursor;
            let mut terminator = 0;
            // UTF-8 text, IPA output.
            let result = unsafe { translate(&mut cursor, 1, 2, &mut terminator) };
            if result.is_null()
                || (!cursor.is_null()
                    && (cursor <= previous || cursor.addr() > input.as_ptr().addr() + text.len()))
            {
                return Err(Refusal::InvalidOutput);
            }
            let phones = unsafe { CStr::from_ptr(result) }
                .to_str()
                .map_err(|_| Refusal::InvalidOutput)?;
            append(&mut ipa, &mut length, phones.trim().as_bytes())?;
            append(&mut ipa, &mut length, punctuation(terminator))?;
            if cursor.is_null() {
                let phones =
                    std::str::from_utf8(&ipa[..length]).map_err(|_| Refusal::InvalidOutput)?;
                return self.tokens.encode(phones, output);
            }
        }
        Err(Refusal::Capacity)
    }
}

fn append(output: &mut [u8], length: &mut usize, bytes: &[u8]) -> Result<(), Refusal> {
    let end = *length + bytes.len();
    output
        .get_mut(*length..end)
        .ok_or(Refusal::Capacity)?
        .copy_from_slice(bytes);
    *length = end;
    Ok(())
}

fn punctuation(terminator: c_int) -> &'static [u8] {
    match terminator & 0x000f_7fff {
        0x0008_0028 => b".",
        0x0008_2028 => b"?",
        0x0008_302d => b"!",
        0x0004_1014 => b", ",
        0x0004_001e => b": ",
        0x0004_101e => b"; ",
        _ => b"",
    }
}

fn load(fd: i32) -> Result<Translate, Refusal> {
    let path = CString::new(format!("/proc/self/fd/{fd}")).map_err(|_| Refusal::Io)?;
    // Load from the same open file that passed the digest check.
    unsafe {
        let library = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if library.is_null() {
            return Err(Refusal::UnsupportedProfile);
        }
        let initialize = libc::dlsym(library, c"espeak_Initialize".as_ptr());
        let set_voice = libc::dlsym(library, c"espeak_SetVoiceByName".as_ptr());
        let translate = libc::dlsym(library, c"espeak_TextToPhonemesWithTerminator".as_ptr());
        if initialize.is_null() || set_voice.is_null() || translate.is_null() {
            libc::dlclose(library);
            return Err(Refusal::UnsupportedProfile);
        }
        let initialize: unsafe extern "C" fn(c_int, c_int, *const c_char, c_int) -> c_int =
            std::mem::transmute(initialize);
        let set_voice: unsafe extern "C" fn(*const c_char) -> c_int =
            std::mem::transmute(set_voice);
        // Synchronous mode and DONT_EXIT. No synthesis API is called.
        if initialize(2, 0, std::ptr::null(), 0x8000) <= 0 || set_voice(c"en-us".as_ptr()) != 0 {
            return Err(Refusal::BackingPreparation);
        }
        Ok(std::mem::transmute::<*mut c_void, Translate>(translate))
    }
}
