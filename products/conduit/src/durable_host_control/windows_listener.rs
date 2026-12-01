//! Windows pathname socket for the installed, owner-private control root.
use std::{io, path::Path};

use socket2::{Domain, SockAddr, Socket, Type};

pub(super) struct Listener(Socket);

impl Listener {
    // The caller holds the verified root and exclusive owner lock. Removal is
    // limited to the fixed control endpoint in that root.
    pub(super) fn bind(root: &Path) -> io::Result<Self> {
        let path = root.join("control.sock");
        let address = SockAddr::unix(&path)?;
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        socket.bind(&address)?;
        socket.listen(1)?;
        Ok(Self(socket))
    }

    pub(super) fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.set_nonblocking(nonblocking)
    }

    pub(super) fn accept(&self) -> io::Result<Socket> {
        self.0.accept().map(|(socket, _)| socket)
    }
}
