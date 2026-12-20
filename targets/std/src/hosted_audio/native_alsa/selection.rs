//! Explicit native PCM endpoint selection from current device metadata.

use super::NativeAlsaRefusal;

/// Exact card, endpoint number and equipment identity from Host configuration.
#[derive(Debug, Clone, Copy)]
pub struct NativeAlsaEndpointIdentity<'a> {
    pub card_id: &'a str,
    pub device: u16,
    pub base_identity: &'a str,
}

impl NativeAlsaEndpointIdentity<'_> {
    pub(super) fn select<T>(
        self,
        rows: impl IntoIterator<Item = T>,
        identity: impl Fn(&T) -> (&str, u16, &str),
    ) -> Result<T, NativeAlsaRefusal> {
        // Card IDs go into ALSA's parameter syntax, so only accept literal IDs.
        if self.card_id.is_empty()
            || self.card_id.len() > 64
            || !self
                .card_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || self.base_identity.is_empty()
            || self.base_identity.len() > 256
        {
            return Err(NativeAlsaRefusal::StaleSelection);
        }
        let mut matches = rows
            .into_iter()
            .filter(|row| identity(row) == (self.card_id, self.device, self.base_identity));
        let selected = matches.next().ok_or(NativeAlsaRefusal::StaleSelection)?;
        if matches.next().is_some() {
            return Err(NativeAlsaRefusal::AmbiguousSelection);
        }
        Ok(selected)
    }
}
