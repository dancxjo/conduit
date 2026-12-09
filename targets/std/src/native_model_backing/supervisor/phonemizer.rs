//! Host owner of one address-space-limited pronunciation process.
use super::{
    nonblocking, preparation_io::Deadline, terminate_worker, AdmissionChild, ImageMemoryLease,
};
use crate::kernel_preparation::KernelResourceLedger;
use crate::native_model_backing::{
    phonemizer::{write_bytes, ADDRESS_SPACE_BYTES, CONFIG_BYTES, LIBRARY_PATH_BYTES, TEXT_BYTES},
    speech_tokens::TOKEN_LIMIT,
    NativeBackingRefusal as Refusal,
};
use std::{
    io::{self, Read, Write},
    os::unix::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::{ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

pub(crate) struct PreparedPhonemizer {
    process: Option<AdmissionChild>,
    input: Option<ChildStdin>,
    output: Option<ChildStdout>,
    termination_unknown: bool,
    exchange: Option<PronunciationExchange>,
}

const REPLY_HEADER_BYTES: usize = 3;

struct PronunciationExchange {
    request: [u8; TEXT_BYTES + 2],
    request_len: usize,
    sent: usize,
    response: [u8; TOKEN_LIMIT + REPLY_HEADER_BYTES],
    received: usize,
}

impl PronunciationExchange {
    fn new(text: &[u8]) -> Result<Self, Refusal> {
        if !(1..=TEXT_BYTES).contains(&text.len()) {
            return Err(Refusal::InvalidInput);
        }
        let mut request = [0; TEXT_BYTES + 2];
        request[..2].copy_from_slice(&(text.len() as u16).to_le_bytes());
        request[2..text.len() + 2].copy_from_slice(text);
        Ok(Self {
            request,
            request_len: text.len() + 2,
            sent: 0,
            response: [0; TOKEN_LIMIT + REPLY_HEADER_BYTES],
            received: 0,
        })
    }

    fn poll(
        &mut self,
        input: &mut impl Write,
        output: &mut impl Read,
        tokens: &mut [i64],
    ) -> Result<Option<usize>, Refusal> {
        if self.sent < self.request_len {
            self.sent += advance_io(input.write(&self.request[self.sent..self.request_len]))?;
            return Ok(None);
        }
        if self.received < REPLY_HEADER_BYTES {
            self.received +=
                advance_io(output.read(&mut self.response[self.received..REPLY_HEADER_BYTES]))?;
            return Ok(None);
        }
        let length = usize::from(u16::from_le_bytes([self.response[1], self.response[2]]));
        if self.response[0] != b'Y' {
            return Err(if length != 0 {
                Refusal::Protocol
            } else {
                match self.response[0] {
                    b'C' => Refusal::Capacity,
                    b'I' => Refusal::InvalidInput,
                    b'O' => Refusal::InvalidOutput,
                    _ => Refusal::Protocol,
                }
            });
        }
        if !(3..=TOKEN_LIMIT).contains(&length) {
            return Err(Refusal::Protocol);
        }
        let end = REPLY_HEADER_BYTES + length;
        if self.received < end {
            self.received += advance_io(output.read(&mut self.response[self.received..end]))?;
            if self.received < end {
                return Ok(None);
            }
        }
        let tokens = tokens.get_mut(..length).ok_or(Refusal::Capacity)?;
        for (token, &byte) in tokens
            .iter_mut()
            .zip(&self.response[REPLY_HEADER_BYTES..end])
        {
            *token = i64::from(byte);
        }
        Ok(Some(length))
    }
}

fn advance_io(result: io::Result<usize>) -> Result<usize, Refusal> {
    match result {
        Ok(0) => Err(Refusal::Io),
        Ok(bytes) => Ok(bytes),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(0)
        }
        Err(_) => Err(Refusal::Io),
    }
}

impl PreparedPhonemizer {
    pub(crate) fn prepare(
        executable: &Path,
        pronunciation_library: &Path,
        config: &[u8],
        ledger: &KernelResourceLedger,
    ) -> Result<Self, String> {
        Self::prepare_with_limit(
            executable,
            pronunciation_library,
            config,
            ledger,
            ADDRESS_SPACE_BYTES,
        )
    }

    fn prepare_with_limit(
        executable: &Path,
        pronunciation_library: &Path,
        config: &[u8],
        ledger: &KernelResourceLedger,
        address_space: usize,
    ) -> Result<Self, String> {
        let path = pronunciation_library.as_os_str().as_bytes();
        if !executable.is_absolute()
            || !pronunciation_library.is_absolute()
            || path.len() > LIBRARY_PATH_BYTES
            || config.is_empty()
            || config.len() > CONFIG_BYTES
        {
            return Err(
                "phonemizer requires selected absolute artifacts and finite configuration".into(),
            );
        }
        let charge = address_space
            .checked_add(ImageMemoryLease::owned_backing_bytes())
            .ok_or("phonemizer backing overflow")?;
        let backing = ledger.fund_tick_preparation(charge)?;
        let mut command = Command::new(executable);
        command
            .arg("--ryan-phonemizer")
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Apply a hard inherited limit before the native library can load.
        unsafe {
            command.pre_exec(move || {
                let bytes = address_space as libc::rlim_t;
                let limit = libc::rlimit {
                    rlim_cur: bytes,
                    rlim_max: bytes,
                };
                let core = libc::rlimit {
                    rlim_cur: 0,
                    rlim_max: 0,
                };
                if libc::setrlimit(libc::RLIMIT_AS, &limit) != 0
                    || libc::setrlimit(libc::RLIMIT_CORE, &core) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command
            .spawn()
            .map_err(|error| format!("start Ryan phonemizer: {error}"))?;
        let mut process = AdmissionChild {
            child,
            backing: Some(backing),
        };
        let mut input = process
            .child
            .stdin
            .take()
            .ok_or("phonemizer input is unavailable")?;
        let mut output = process
            .child
            .stdout
            .take()
            .ok_or("phonemizer output is unavailable")?;
        nonblocking(&input)
            .and_then(|_| nonblocking(&output))
            .map_err(|error| format!("prepare phonemizer pipes: {error:?}"))?;
        let deadline = Deadline::new(Instant::now() + Duration::from_secs(15));
        let mut writer = deadline.io(&mut input);
        write_bytes(&mut writer, path)
            .and_then(|_| write_bytes(&mut writer, config))
            .map_err(|error| {
                format!("prepare phonemizer assets: {:?}", deadline.classify(error))
            })?;
        let mut ready = [0];
        deadline
            .io(&mut output)
            .read_exact(&mut ready)
            .map_err(|_| {
                format!(
                    "prepare phonemizer readiness: {:?}",
                    deadline.classify(Refusal::Io)
                )
            })?;
        if ready != *b"R" {
            return Err("unexpected phonemizer readiness".into());
        }
        Ok(Self {
            process: Some(process),
            input: Some(input),
            output: Some(output),
            termination_unknown: false,
            exchange: None,
        })
    }

    pub(crate) fn begin_encode(&mut self, text: &str) -> Result<(), Refusal> {
        if self.exchange.is_some() {
            return Err(Refusal::Protocol);
        }
        if self.input.is_none() || self.output.is_none() {
            return Err(Refusal::ProviderLost);
        }
        self.exchange = Some(PronunciationExchange::new(text.as_bytes())?);
        Ok(())
    }

    pub(crate) fn poll_encode(&mut self, tokens: &mut [i64]) -> Result<Option<usize>, Refusal> {
        let exchange = self.exchange.as_mut().ok_or(Refusal::Protocol)?;
        let input = self.input.as_mut().ok_or(Refusal::ProviderLost)?;
        let output = self.output.as_mut().ok_or(Refusal::ProviderLost)?;
        match exchange.poll(input, output, tokens) {
            Ok(None) => Ok(None),
            done => {
                self.exchange = None;
                done
            }
        }
    }

    #[cfg(test)]
    fn encode(
        &mut self,
        text: &str,
        tokens: &mut [i64],
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<usize, Refusal> {
        self.begin_encode(text)?;
        loop {
            if cancelled() || Instant::now() >= deadline {
                let _ = self.retire();
                return Err(if cancelled() {
                    Refusal::Cancelled
                } else {
                    Refusal::PreparationTimedOut
                });
            }
            if let Some(length) = self.poll_encode(tokens)? {
                return Ok(length);
            }
            std::thread::sleep(Duration::from_micros(100));
        }
    }

    pub(crate) fn retire(&mut self) -> Result<(), Refusal> {
        if self.termination_unknown {
            return Err(Refusal::Io);
        }
        self.exchange.take();
        drop(self.input.take());
        drop(self.output.take());
        if let Some(process) = self.process.take() {
            let (mut child, backing) = process.into_running();
            if let Err(error) = terminate_worker(&mut child, backing) {
                self.termination_unknown = true;
                return Err(error);
            }
        }
        Ok(())
    }
}

impl Drop for PreparedPhonemizer {
    fn drop(&mut self) {
        let _ = self.retire();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_model_backing::speech_frontend::RyanSpeechFrontend;
    use serde::Deserialize;
    use std::{path::PathBuf, sync::atomic::Ordering};

    #[derive(Deserialize)]
    struct Assets {
        config: PathBuf,
        pronunciation_library: PathBuf,
    }

    #[test]
    #[ignore = "requires the reviewed Ryan phonemizer and the rebuilt native worker"]
    fn selected_phonemizer_enforces_address_space_and_releases_its_charge() {
        let assets: Assets = serde_json::from_slice(
            &std::fs::read(std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap()).unwrap(),
        )
        .unwrap();
        let worker = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
        let config = std::fs::read(assets.config).unwrap();
        let reference =
            RyanSpeechFrontend::prepare(&assets.pronunciation_library, &config).unwrap();

        let mut host = crate::StdHost::new();
        let mut bounds = crate::kernel_preparation::image_test_fixture::bounds();
        bounds.heap_arena_bytes = 128 * 1024 * 1024;
        host.kernel_resources.bind_image_bounds(&bounds).unwrap();
        let ledger = &host.kernel_resources;
        let memory = ledger.image_memory_observer();
        let baseline = memory.load(Ordering::Acquire);
        assert!(PreparedPhonemizer::prepare_with_limit(
            &worker,
            &assets.pronunciation_library,
            &config,
            ledger,
            1024 * 1024,
        )
        .is_err());
        assert_eq!(memory.load(Ordering::Acquire), baseline);

        let mut prepared =
            PreparedPhonemizer::prepare(&worker, &assets.pronunciation_library, &config, ledger)
                .unwrap();
        let charge = ADDRESS_SPACE_BYTES + ImageMemoryLease::owned_backing_bytes();
        assert_eq!(memory.load(Ordering::Acquire), baseline + charge);
        let pid = prepared.process.as_ref().unwrap().child.id();
        let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
        let address_space = limits
            .lines()
            .find_map(|line| line.strip_prefix("Max address space"))
            .unwrap();
        let mut limits = address_space.split_whitespace();
        for _ in 0..2 {
            assert_eq!(
                limits.next().unwrap().parse::<usize>().unwrap(),
                ADDRESS_SPACE_BYTES
            );
        }

        for utterance in ["Pete is speaking.", "Québec? Café!"] {
            let mut actual = [0; TOKEN_LIMIT];
            let mut expected = [0; TOKEN_LIMIT];
            let expected_length = reference.encode(utterance, &mut expected).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            let probe = crate::allocation_probe::begin();
            let length = prepared
                .encode(utterance, &mut actual, deadline, &|| false)
                .unwrap();
            assert_eq!(probe.finish_bytes(), 0);
            assert_eq!(length, expected_length);
            assert_eq!(actual, expected);
        }
        let mut untouched = [-1; TOKEN_LIMIT];
        assert_eq!(
            prepared.encode(
                "in\0valid",
                &mut untouched,
                Instant::now() + Duration::from_secs(2),
                &|| false,
            ),
            Err(Refusal::InvalidInput),
        );
        assert_eq!(untouched, [-1; TOKEN_LIMIT]);
        assert_eq!(
            prepared.encode(
                "Cancelled phrase.",
                &mut untouched,
                Instant::now() + Duration::from_secs(2),
                &|| true,
            ),
            Err(Refusal::Cancelled),
        );
        assert_eq!(untouched, [-1; TOKEN_LIMIT]);
        assert_eq!(memory.load(Ordering::Acquire), baseline);
        prepared.retire().unwrap();
        println!("Ryan phonemizer hard address-space limit={ADDRESS_SPACE_BYTES} reservation={charge} returned to baseline");
    }
}

#[cfg(test)]
mod exchange_tests {
    use super::*;

    struct PartialReply {
        bytes: std::io::Cursor<[u8; 6]>,
        wait: bool,
    }

    impl Read for PartialReply {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            self.wait = !self.wait;
            if self.wait {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            self.bytes.read(&mut output[..1])
        }
    }

    #[test]
    fn retains_partial_phonemizer_reply_across_bounded_turns() {
        let mut exchange = PronunciationExchange::new(b"Pete").unwrap();
        let mut request = Vec::new();
        let mut reply = PartialReply {
            bytes: std::io::Cursor::new([b'Y', 3, 0, 1, 42, 255]),
            wait: false,
        };
        let mut tokens = [0i64; 3];
        assert_eq!(
            exchange
                .poll(&mut request, &mut reply, &mut tokens)
                .unwrap(),
            None
        );
        assert_eq!(request, b"\x04\x00Pete");
        for _ in 0..11 {
            assert_eq!(
                exchange
                    .poll(&mut request, &mut reply, &mut tokens)
                    .unwrap(),
                None
            );
            assert_eq!(tokens, [0, 0, 0]);
        }
        assert_eq!(
            exchange
                .poll(&mut request, &mut reply, &mut tokens)
                .unwrap(),
            Some(3)
        );
        assert_eq!(tokens, [1, 42, 255]);
    }
}
