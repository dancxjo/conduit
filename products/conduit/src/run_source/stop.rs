//! One-shot CLI listener. An open input pipe (including a partially supplied
//! line) is independent of Play lifetime. The owner can retire without EOF.
use conduit_std_host::{RunControl, RunControlRequestId};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    io::{self, Write},
    thread::JoinHandle,
};

pub(crate) struct Listener {
    #[cfg(unix)]
    wake: Option<UnixStream>,
    input: Option<JoinHandle<io::Result<()>>>,
}

impl Listener {
    pub(crate) fn close(mut self) -> Result<(), String> {
        self.finish()
    }
    fn finish(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        drop(self.wake.take());
        let Some(input) = self.input.take() else {
            return Ok(());
        };
        // A non-Unix one-command process has no pollable stop pipe here.
        // Never join a still-blocked console read after the runner retired.
        #[cfg(not(unix))]
        if !input.is_finished() {
            return Ok(());
        }
        input
            .join()
            .map_err(|_| "interactive input thread failed")?
            .map_err(|e| format!("interactive input failed: {e}"))
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
pub(crate) fn listen_for_stop(
    out: &mut impl Write,
    control: &RunControl,
) -> Result<Listener, String> {
    writeln!(
        out,
        "Press Enter or close standard input to cancel the live Plot"
    )
    .map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let (wake, reader) = UnixStream::pair().map_err(|e| e.to_string())?;
    let control = control.clone();
    let input = std::thread::Builder::new()
        .spawn(move || {
            #[cfg(unix)]
            let signal = wait(&io::stdin(), &reader);
            #[cfg(not(unix))]
            let signal = std::io::BufRead::skip_until(&mut io::stdin().lock(), b'\n').map(|_| true);
            if !matches!(signal, Ok(false)) {
                let _ = control.request_stop(
                    RunControlRequestId::new("conduct-run/operator-interrupt")
                        .expect("static Stop identity"),
                );
            }
            signal.map(drop)
        })
        .map_err(|e| e.to_string())?;
    Ok(Listener {
        #[cfg(unix)]
        wake: Some(wake),
        input: Some(input),
    })
}

#[cfg(unix)]
fn wait(input: &impl std::os::fd::AsRawFd, retired: &UnixStream) -> io::Result<bool> {
    use std::os::fd::AsRawFd;
    let pollfd = |fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let mut watch = [pollfd(retired.as_raw_fd()), pollfd(input.as_raw_fd())];
    let mut buf = [0u8; 1024];
    loop {
        // SAFETY: both descriptors are borrowed for this entire wait and
        // watch owns two initialized pollfd entries.
        if unsafe { libc::poll(watch.as_mut_ptr(), 2, -1) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if watch[0].revents != 0 {
            return Ok(false);
        }
        if watch[1].revents == 0 {
            continue;
        }
        // SAFETY: the CLI is the sole input reader. Read just available
        // bytes into this fixed buffer and repoll both descriptors before
        // reading another chunk. Never wait inside read_line for a newline.
        let n = unsafe { libc::read(input.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if matches!(
                e.kind(),
                io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
            ) {
                continue;
            }
            return Err(e);
        }
        if n == 0 || buf[..n as usize].contains(&b'\n') {
            return Ok(true);
        }
    }
}

#[cfg(all(test, unix))]
#[test]
fn retirement_wakes_listener_with_partial_line_and_open_writer() {
    let (mut writer, input) = UnixStream::pair().unwrap();
    let (wake, reader) = UnixStream::pair().unwrap();
    writer.write_all(b"partial").unwrap();
    let thread = std::thread::spawn(move || wait(&input, &reader));
    drop(wake);
    assert!(!thread.join().unwrap().unwrap());
    drop(writer);
}
