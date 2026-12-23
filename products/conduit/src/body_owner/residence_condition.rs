//! Only omission is unconditional. Null and unknown conditions must fail closed.
#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ExpectedCurrent {
    #[default]
    #[serde(skip)]
    Unconditional,
    Absent,
    Exact(Vec<u8>),
}

#[cfg(target_os = "linux")]
impl ExpectedCurrent {
    pub(super) fn checked(
        &self,
        writing: bool,
    ) -> Result<Option<conduit_std_host::body_execution::StatePrecondition<'_>>, String> {
        use conduit_std_host::body_execution::StatePrecondition;
        match self {
            Self::Unconditional => Ok(None),
            _ if !writing => Err("expected_current requires a publication".into()),
            Self::Absent => Ok(Some(StatePrecondition::Absent)),
            Self::Exact(bytes) if (1..=1024).contains(&bytes.len()) => {
                Ok(Some(StatePrecondition::Exact(bytes)))
            }
            Self::Exact(_) => Err("expected_current must contain 1..=1024 Current bytes".into()),
        }
    }
}
