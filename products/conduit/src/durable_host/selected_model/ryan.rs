//! Retained local custody for the reviewed Ryan voice.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAXIMUM_CONFIG_BYTES: u64 = 65_536;

const fn legacy_ryan_maximum_calls() -> u16 {
    8
}

fn is_legacy_ryan_maximum_calls(value: &u16) -> bool {
    *value == legacy_ryan_maximum_calls()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    worker: PathBuf,
    pronunciation_library: PathBuf,
    config: PathBuf,
    checkpoint: PathBuf,
    runtime_library: String,
    content_sha256: String,
    #[serde(
        default = "legacy_ryan_maximum_calls",
        skip_serializing_if = "is_legacy_ryan_maximum_calls"
    )]
    maximum_calls: u16,
}

#[cfg(all(
    test,
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[test]
fn ryan_retained_selection_requires_absolute_assets_and_exact_digest() {
    let mut selected = Selection {
        worker: "/reviewed/worker".into(),
        pronunciation_library: "/reviewed/pronunciation".into(),
        config: "/reviewed/config".into(),
        checkpoint: "/reviewed/checkpoint".into(),
        runtime_library: "/reviewed/runtime".into(),
        content_sha256: "ab".repeat(32),
        maximum_calls: legacy_ryan_maximum_calls(),
    };
    assert_eq!(selected.identity().unwrap(), [0xab; 32]);
    assert!(selected.validate().is_ok());
    let legacy = serde_json::to_value(&selected).unwrap();
    assert!(legacy.get("maximum_calls").is_none());
    assert_eq!(
        serde_json::from_value::<Selection>(legacy).unwrap(),
        selected
    );
    selected.maximum_calls = 16;
    let reviewed = serde_json::to_value(&selected).unwrap();
    assert_eq!(reviewed["maximum_calls"], 16);
    assert_eq!(
        serde_json::from_value::<Selection>(reviewed).unwrap(),
        selected
    );
    selected.maximum_calls = 0;
    assert!(selected.validate().is_err());
    selected.maximum_calls = conduit_std_offers::RYAN_MAXIMUM_SEGMENTS as u16 + 1;
    assert!(selected.validate().is_err());
    selected.maximum_calls = legacy_ryan_maximum_calls();
    selected.worker = "worker".into();
    assert!(selected.validate().is_err());
    selected.worker = "/reviewed/worker".into();
    selected.content_sha256.pop();
    assert!(selected.validate().is_err());
}

impl Selection {
    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let bytes = super::super::bounded_read(path, MAXIMUM_CONFIG_BYTES)?;
        let reviewed: Self = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid reviewed Ryan selection: {error}"))?;
        reviewed.validate()?;
        Ok(reviewed)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if !cfg!(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )) {
            return Err(
                "installed Ryan voice requires native model backing on x86_64 GNU/Linux".into(),
            );
        }
        if [
            self.worker.as_path(),
            self.pronunciation_library.as_path(),
            self.config.as_path(),
            self.checkpoint.as_path(),
            Path::new(&self.runtime_library),
        ]
        .iter()
        .any(|path| !path.is_absolute() || path.as_os_str().len() > 4096)
        {
            return Err("reviewed Ryan assets require bounded absolute paths".into());
        }
        if self.maximum_calls == 0
            || u32::from(self.maximum_calls) > conduit_std_offers::RYAN_MAXIMUM_SEGMENTS
        {
            return Err("reviewed Ryan call budget is outside the qualified range".into());
        }
        self.identity().map(|_| ())
    }

    fn identity(&self) -> Result<[u8; 32], String> {
        let text = self.content_sha256.as_bytes();
        if text.len() != 64 || !text.iter().all(|c| c.is_ascii_hexdigit()) {
            return Err("reviewed Ryan selection requires a 64-digit content digest".into());
        }
        let mut digest = [0; 32];
        for (slot, digits) in digest
            .iter_mut()
            .zip(self.content_sha256.as_bytes().chunks_exact(2))
        {
            let digits = std::str::from_utf8(digits).expect("validated ASCII digest");
            *slot = u8::from_str_radix(digits, 16).expect("validated hexadecimal digest");
        }
        Ok(digest)
    }

    pub(super) fn attach(&self, host: &mut conduit_std_host::StdHost) -> Result<(), String> {
        self.validate()?;
        self.attach_supported(host)
    }

    #[cfg(all(
        feature = "native-model-backing",
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    fn attach_supported(&self, host: &mut conduit_std_host::StdHost) -> Result<(), String> {
        use conduit_std_host::native_model_backing::ryan_provider::RyanBodyProvider;

        let config = super::super::bounded_read(&self.config, MAXIMUM_CONFIG_BYTES)?;
        let provider = RyanBodyProvider::prepare_local(
            host.advertisement(),
            self.worker.clone(),
            self.pronunciation_library.clone(),
            config,
            &self.checkpoint,
            self.runtime_library.clone(),
            "grant/installed-ryan",
            Some(self.identity()?),
            self.maximum_calls,
        )?;
        host.attach_ryan_body_voice(provider)
    }

    #[cfg(not(all(
        feature = "native-model-backing",
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )))]
    fn attach_supported(&self, _: &mut conduit_std_host::StdHost) -> Result<(), String> {
        Err("installed Ryan voice requires native model backing on x86_64 GNU/Linux".into())
    }
}
