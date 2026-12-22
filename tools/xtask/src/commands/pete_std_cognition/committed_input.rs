//! Admit captured Tongues messages before opening a model or Create device.
use std::{fs::File, io::Read, path::PathBuf};

pub(super) fn read(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    if !(1..=16).contains(&paths.len()) {
        return Err("supply 1 to 16 --committed-message files".into());
    }
    paths
        .iter()
        .map(|path| {
            let maximum = conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES;
            let metadata = path.metadata().map_err(|error| {
                format!("inspect committed message {}: {error}", path.display())
            })?;
            if !metadata.is_file() || metadata.len() > maximum as u64 {
                return Err(format!(
                    "committed message {} requires a bounded regular file",
                    path.display()
                ));
            }
            let file = File::open(path)
                .map_err(|error| format!("open committed message {}: {error}", path.display()))?;
            let mut encoded = Vec::new();
            file.take(maximum as u64 + 1)
                .read_to_end(&mut encoded)
                .map_err(|error| format!("read committed message {}: {error}", path.display()))?;
            let mut text = [0; conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES];
            let size = conduit_tongues::project_committed_turn_into(&encoded, &mut text).map_err(
                |error| format!("invalid committed message {}: {error:?}", path.display()),
            )?;
            String::from_utf8(text[..size].to_vec())
                .map_err(|error| format!("invalid committed message text: {error}"))
        })
        .collect()
}
