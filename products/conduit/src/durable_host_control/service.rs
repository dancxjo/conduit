//! Existing local control loop with explicit main-thread physical lifetime polling.
use super::*;
pub(crate) type ForegroundPoll<'a> = dyn FnMut(&mut DurableHostRuntime) -> Result<(), String> + 'a;
pub(crate) fn serve(state_dir: &Path, runtime: DurableHostRuntime) -> Result<(), String> {
    serve_inner(state_dir, runtime, None)
}
#[cfg(all(unix, feature = "native-display"))]
pub(crate) fn serve_with_foreground(
    state_dir: &Path,
    runtime: DurableHostRuntime,
    foreground: &mut ForegroundPoll<'_>,
) -> Result<(), String> {
    serve_inner(state_dir, runtime, Some(foreground))
}
/// Test-only bounded foreground custody; uses the exact production dispatch loop.
#[cfg(test)]
pub(crate) fn serve_with_test_foreground(
    state_dir: &Path,
    runtime: DurableHostRuntime,
    foreground: &mut ForegroundPoll<'_>,
) -> Result<(), String> {
    serve_inner(state_dir, runtime, Some(foreground))
}
fn serve_inner(
    state_dir: &Path,
    mut runtime: DurableHostRuntime,
    mut foreground: Option<&mut ForegroundPoll<'_>>,
) -> Result<(), String> {
    runtime.install_cancellation_signal(state_dir);
    runtime.birth_root = Some(state_dir.to_path_buf());
    #[cfg(unix)]
    let listener = bind_unix(state_dir)?;
    #[cfg(windows)]
    let listener = windows_listener::Listener::bind(state_dir)
        .map_err(|error| format!("bind durable host control endpoint: {error}"))?;
    let token = read_secret(&state_dir.join("control.token"))?;
    let mut polling_play = false;
    loop {
        if let Some(poll) = foreground.as_deref_mut() {
            let started = std::time::Instant::now();
            poll(&mut runtime)?;
            let elapsed = started.elapsed();
            if elapsed.as_millis() >= 150 {
                eprintln!(
                    "rehearsal slow member foreground elapsed_ms={}",
                    elapsed.as_millis()
                );
            }
        }
        #[cfg(unix)]
        terminal_attach::retire_closed_attachment(state_dir, &mut runtime)?;
        let running = foreground.is_some()
            || runtime.host.body_is_running()
            || runtime.speech_worker.is_some()
            || runtime.owner_spoken_worker.is_some();
        #[cfg(unix)]
        let running = running || terminal_attach::is_attached(&mut runtime);
        if running != polling_play {
            listener
                .set_nonblocking(running)
                .map_err(|error| format!("set Body owner control responsiveness: {error}"))?;
            polling_play = running;
        }
        runtime.progress_owned_body()?;
        runtime.progress_browser_speech()?;
        runtime.progress_owner_spoken()?;
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                let pause = if foreground.is_some()
                    || runtime.host.body_is_running()
                    || runtime.speech_worker.is_some()
                    || runtime.owner_spoken_worker.is_some()
                {
                    10
                } else {
                    100
                };
                std::thread::sleep(std::time::Duration::from_millis(pause));
                continue;
            }
            Err(error) => return Err(format!("accept local host control: {error}")),
        };
        #[cfg(unix)]
        {
            let started = std::time::Instant::now();
            client_frame::serve_client(state_dir, &mut stream, &mut runtime, &token)?;
            let elapsed = started.elapsed();
            if elapsed.as_millis() >= 150 {
                eprintln!(
                    "rehearsal slow member control elapsed_ms={}",
                    elapsed.as_millis()
                );
            }
        }
        #[cfg(windows)]
        client_frame::serve_windows_client(&mut stream, &mut runtime, &token);
    }
}

#[cfg(unix)]
fn bind_unix(state_dir: &Path) -> Result<std::os::unix::net::UnixListener, String> {
    use std::os::unix::{fs::PermissionsExt, net::UnixListener};
    let socket = state_dir.join("control.sock");
    if socket.exists() {
        fs::remove_file(&socket)
            .map_err(|error| format!("remove stale control endpoint: {error}"))?;
    }
    let listener = UnixListener::bind(&socket)
        .map_err(|error| format!("bind durable host control endpoint: {error}"))?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("restrict durable host control endpoint: {error}"))?;
    Ok(listener)
}
