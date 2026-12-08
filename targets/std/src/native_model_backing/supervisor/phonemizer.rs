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
    io::Read,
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
        })
    }

    pub(crate) fn encode(
        &mut self,
        text: &str,
        tokens: &mut [i64],
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<usize, Refusal> {
        if text.is_empty() || text.len() > TEXT_BYTES {
            return Err(Refusal::InvalidInput);
        }
        let result = self.exchange(text, tokens, deadline, cancelled);
        if matches!(
            result,
            Err(Refusal::Io
                | Refusal::Protocol
                | Refusal::PreparationTimedOut
                | Refusal::Cancelled)
        ) {
            let _ = self.retire();
        }
        result
    }

    fn exchange(
        &mut self,
        text: &str,
        tokens: &mut [i64],
        expires: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<usize, Refusal> {
        let deadline = Deadline::new(expires).with_cancellation(cancelled);
        let input = self.input.as_mut().ok_or(Refusal::ProviderLost)?;
        let output = self.output.as_mut().ok_or(Refusal::ProviderLost)?;
        write_bytes(&mut deadline.io(input), text.as_bytes())
            .map_err(|error| deadline.classify(error))?;
        let mut reader = deadline.io(output);
        let mut header = [0; 3];
        reader
            .read_exact(&mut header)
            .map_err(|_| deadline.classify(Refusal::Io))?;
        let length = usize::from(u16::from_le_bytes([header[1], header[2]]));
        if header[0] != b'Y' {
            if length != 0 {
                return Err(Refusal::Protocol);
            }
            return Err(match header[0] {
                b'C' => Refusal::Capacity,
                b'I' => Refusal::InvalidInput,
                b'O' => Refusal::InvalidOutput,
                _ => Refusal::Protocol,
            });
        }
        let mut bytes = [0; TOKEN_LIMIT];
        if !(3..=bytes.len()).contains(&length) {
            return Err(Refusal::Protocol);
        }
        reader
            .read_exact(&mut bytes[..length])
            .map_err(|_| deadline.classify(Refusal::Io))?;
        let tokens = tokens.get_mut(..length).ok_or(Refusal::Capacity)?;
        for (token, &byte) in tokens.iter_mut().zip(&bytes[..length]) {
            *token = i64::from(byte);
        }
        Ok(length)
    }

    pub(crate) fn retire(&mut self) -> Result<(), Refusal> {
        if self.termination_unknown {
            return Err(Refusal::Io);
        }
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
