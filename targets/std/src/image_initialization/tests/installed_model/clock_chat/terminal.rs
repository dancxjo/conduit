use crate::StdHost;

// The observer owns a local terminal provider. Only the attached Mask's
// acknowledged Show can be used to read this revision of the Body Face.
pub(super) struct AttachedReader {
    host: StdHost,
    foreground: std::os::unix::net::UnixStream,
    execution: crate::terminal_mask_execution::HostedTerminalMaskExecution,
}

impl AttachedReader {
    pub(super) fn prepare() -> Self {
        let mut host = StdHost::new();
        let (provider, foreground) = std::os::unix::net::UnixStream::pair().unwrap();
        host.attach_terminal_mask(provider).unwrap();
        let execution = host.prepare_terminal_mask_execution().unwrap();
        Self {
            host,
            foreground,
            execution,
        }
    }

    pub(super) fn retire(&mut self) {
        use crate::terminal_face_mask::TerminalMaskExecution;
        assert!(self.execution.has_pending_play());
        self.execution.close_without_input().unwrap();
        assert!(!self.execution.has_pending_play());
    }

    pub(super) fn present(&mut self, face: &conduit_face::Face) -> conduit_face::MaskShow {
        use crate::hosted_terminal_mask_host::receive_terminal_frame_and_ack;
        use sha2::{Digest, Sha256};
        if self.execution.has_pending_play() {
            self.retire();
        }
        std::thread::scope(|scope| {
            let foreground = &mut self.foreground;
            let client = scope.spawn(move || {
                let mut output = Vec::new();
                let receipt = receive_terminal_frame_and_ack(foreground, &mut output).unwrap();
                assert_eq!(receipt.bytes_written as usize, output.len());
                let frame = std::str::from_utf8(&output).unwrap();
                let clock = face
                    .properties
                    .iter()
                    .find(|p| p.name == "local-time")
                    .unwrap();
                let conduit_face::FacePropertyValue::Text(time) = &clock.value else {
                    panic!("expected the current civil clock");
                };
                assert!(frame.contains("Body Chat"));
                assert!(frame.contains(time.as_str()));
                receipt
            });
            let show = self
                .host
                .represent_attached_terminal_face_with_execution(face, &mut self.execution)
                .unwrap();
            let receipt = client.join().unwrap();
            assert_eq!(
                receipt.show_sha256,
                <[u8; 32]>::from(Sha256::digest(show.show_id.as_str().as_bytes()))
            );
            show.validate(face).unwrap();
            show
        })
    }
}
