//! Local client entrance for one service-owned Body start request.
#[cfg(any(unix, windows))]
use super::{call, token, Request, Response, PROTOCOL};
use std::path::Path;

#[cfg(any(unix, windows))]
pub(crate) fn start_owned_body(
    state_dir: &Path,
    maximum_millis: u64,
    todo_new_list: Option<String>,
    startup_member: Option<&Path>,
    renewals: u16,
    authorize_startup_chime: bool,
    authorize_microphone_capture: bool,
) -> Result<(), String> {
    if renewals > 0
        && (todo_new_list.is_some() || authorize_startup_chime || authorize_microphone_capture)
    {
        return Err(
            "renewal cannot add a Todo list or carry explicit Wake effect authorization".into(),
        );
    }
    let startup_member = startup_member
        .map(crate::durable_host::owner::StartupSelection::read)
        .transpose()?
        .map(Box::new);
    let token = token(state_dir)?;
    let request = if renewals == 0 {
        Request::BodyStart {
            protocol: PROTOCOL,
            token,
            maximum_millis,
            todo_new_list,
            startup_member,
            authorize_startup_chime: authorize_startup_chime.then_some(true),
            authorize_microphone_capture: authorize_microphone_capture.then_some(true),
        }
    } else {
        Request::BodyStartRenewing {
            protocol: PROTOCOL,
            token,
            maximum_millis,
            renewals,
            startup_member,
        }
    };
    match call(state_dir, request)? {
        Response::BodyRunRequested {
            protocol: PROTOCOL,
            maximum_millis,
            renewals: acknowledged,
        } if acknowledged == renewals => {
            println!(
                "{}",
                serde_json::json!({
                    "schema":"conduit.body/service-run-requested@1",
                    "maximum_millis":maximum_millis,
                    "renewals":acknowledged,
                    "play_state":"preparing",
                })
            );
            Ok(())
        }
        Response::BodyRunRequested { .. } => Err("Body owner did not acknowledge renewal".into()),
        Response::Refused { code, .. } => Err(format!("Body owner refused start: {code}")),
        _ => Err("Body owner returned the wrong start response".into()),
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn start_owned_body(
    _state_dir: &Path,
    _maximum_millis: u64,
    _todo_new_list: Option<String>,
    _startup_member: Option<&Path>,
    _renewals: u16,
    _authorize_startup_chime: bool,
    _authorize_microphone_capture: bool,
) -> Result<(), String> {
    Err("service-owned Body Play requires local Unix control".into())
}
