//! Retain actual KMSDRM/Mask ownership with optional IMAGE-selected playback.
//! Initialization does not bind a Show or admit per-Plan native rendering.
use super::*;
use startup_trace::{Phase, Trace};
#[path = "native_desktop.rs"]
mod native_desktop;
pub(super) fn run_if_selected(
    state_dir: &Path,
    trace: &Trace,
    owns_body: bool,
) -> Result<Option<()>, String> {
    let installation = read_installation(&state_dir.join("installation.json"))?;
    let Some(selection) = installation.selected_host_configuration.as_ref() else {
        return Ok(None);
    };
    let Some(parameters) = selection.scanout_parameters()? else {
        return Ok(None);
    };
    let input_selected = selection.requires_native_input()?;
    if input_selected && owns_body {
        return Err("native desktop cannot borrow a Host owned by its active local Body; select an admitted joined-member viewer".into());
    }
    conduit_linux_display::with_kmsdrm(
        parameters.width(),
        parameters.height(),
        |scanout, events| {
            let result = (|| {
                if input_selected
                    && scanout
                        .prepare_input(events, 256)
                        .map_err(|error| format!("native input preparation:{error:?}"))?
                        != conduit_linux_display::NativeInput::Idle
                {
                    return Err(
                        "native input queue did not settle within its finite preparation allowance"
                            .into(),
                    );
                }
                let (status, mut runtime) =
                    runtime_preparation::prepare_traced_runtime_with_scanout(
                        state_dir, trace, scanout,
                    )?;
                if owns_body {
                    trace.run(Phase::OwnedBody, || runtime.attach_owned_body(state_dir))?;
                }
                let mut desktop = if input_selected {
                    Some(native_desktop::NativeDesktop::new(state_dir, &mut runtime)?)
                } else {
                    None
                };
                trace.prepared();
                println!(
                    "durable host {} boot {} is running",
                    status.host_id, status.boot_id
                );
                let mut progress =
                    |runtime: &mut crate::durable_host_control::DurableHostRuntime| {
                        if let Some(desktop) = desktop.as_mut() {
                            desktop.progress(runtime, scanout, |output, fenced| {
                                output.poll_input_entry(events, fenced)
                            })
                        } else {
                            match scanout
                                .poll_output_lifecycle(events, 16)
                                .map_err(|_| "native output lifetime lost")?
                            {
                                conduit_linux_display::NativeInput::Quit => {
                                    Err("native output lifetime ended".into())
                                }
                                _ => Ok(()),
                            }
                        }
                    };
                crate::durable_host_control::serve_with_foreground(
                    state_dir,
                    runtime,
                    &mut progress,
                )
            })();
            match fs::remove_file(state_dir.join("runtime.json")) {
                Ok(()) => result,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => result,
                Err(_) => Err("native service runtime marker could not be retired".into()),
            }
        },
    )?;
    Ok(Some(()))
}
