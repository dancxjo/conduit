use conduit_core::ConnectionTrack;
use conduit_std_host::{ExternalForeDelivery, ExternalForeOutputAdapter};
pub struct Sink {
    pub bytes: Box<[u8]>,
    pub length: usize,
    pub calls: usize,
}
impl Sink {
    pub fn new() -> Self {
        Self {
            bytes: vec![0; 262144].into_boxed_slice(),
            length: 0,
            calls: 0,
        }
    }
}
impl ExternalForeOutputAdapter for Sink {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        if value.track == ConnectionTrack::Payload {
            if value.bytes.len() > self.bytes.len() {
                return Err("admitted output exhausted".into());
            }
            self.bytes[..value.bytes.len()].copy_from_slice(&value.bytes);
            self.length = value.bytes.len();
            self.calls += 1;
        }
        Ok(())
    }
}
