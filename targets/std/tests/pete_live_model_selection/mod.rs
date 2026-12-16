//! Shared selection for the opt-in Pete qualification tests.

pub struct Selection {
    pub name: String,
    pub memory_mib: u32,
    pub digest: Option<String>,
}

impl Selection {
    pub fn from_environment(default_name: &str, default_memory_mib: u32) -> Self {
        let setting = |name| match std::env::var(name) {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(error) => panic!("{name}: {error}"),
        };
        let name = setting("CONDUIT_PETE_LIVE_MODEL").unwrap_or_else(|| default_name.into());
        let memory_mib = setting("CONDUIT_PETE_LIVE_MEMORY_MIB")
            .map(|value| {
                value
                    .parse()
                    .expect("expected a positive memory size in MiB")
            })
            .unwrap_or(default_memory_mib);
        assert!(memory_mib > 0, "expected a positive memory size in MiB");
        let digest = setting("CONDUIT_PETE_LIVE_MODEL_DIGEST");
        if let Some(digest) = &digest {
            assert!(
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                "expected a 64-character lowercase model digest"
            );
        }
        Self {
            name,
            memory_mib,
            digest,
        }
    }
}
