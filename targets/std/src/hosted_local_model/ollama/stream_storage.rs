//! Prepared wire buffers retained by one incremental Ollama adapter.
use crate::hosted_local_model::ollama_stream::{prepare_reply_line, ReplyLine};
use std::io::Cursor;

#[derive(Default)]
pub(super) struct PreparedStreamStorage {
    bytes: Box<[u8]>,
    len: usize,
    reply_line: ReplyLine,
}

impl PreparedStreamStorage {
    pub(super) fn prepare(maximum_input_bytes: u64, model_name: &str) -> Self {
        // JSON may escape each input byte to six ASCII bytes. Sixteen bytes
        // cover the context separators, and 256 cover fixed fields and numbers.
        let bytes = 6 * (maximum_input_bytes as usize + model_name.len() + 16) + 256;
        Self {
            bytes: vec![0; bytes].into_boxed_slice(),
            len: 0,
            reply_line: prepare_reply_line(),
        }
    }

    pub(super) fn exchange(&mut self) -> (&[u8], &mut ReplyLine) {
        (&self.bytes[..self.len], &mut self.reply_line)
    }

    pub(super) fn encode(
        &mut self,
        request: &impl serde::Serialize,
    ) -> Result<(), serde_json::Error> {
        self.len = 0;
        let mut cursor = Cursor::new(self.bytes.as_mut());
        serde_json::to_writer(&mut cursor, request)?;
        self.len = cursor.position() as usize;
        self.reply_line.clear();
        Ok(())
    }
}
