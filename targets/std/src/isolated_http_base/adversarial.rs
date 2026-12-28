#[cfg(feature = "isolated-base-proof")]
use super::host::capability_for;
use super::host::{capability, read, spawn_provider, write};
#[cfg(feature = "isolated-base-proof")]
use super::ReadOnlyHttpSelection;
use super::{
    HttpBootstrap, IsolatedHttpBaseConfig, ReadOnlyHttpRoute, RequestFrame, ResponseFrame,
    PROTOCOL_VERSION,
};
use conduit_core::{BaseOperationClaim, CapabilityIssueRequest};
use std::net::TcpStream;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdversarialHttpReport {
    pub forged_scope_refused: bool,
    pub wrong_authority_refused_at_provider: bool,
    pub stale_generation_refused_after_restart: bool,
    pub revoked_handle_refused: bool,
    pub raw_socket_errno: i32,
    pub listener_errno: i32,
    pub process_spawn_errno: i32,
}

pub fn run_adversarial_http_proof(
    config: &IsolatedHttpBaseConfig,
    fragment: &conduit_core::PlanFragment,
    play: &crate::IssuedKernelPlay,
    exact_request: &conduit_web::HttpRequest,
    sibling_authority: &str,
) -> Result<AdversarialHttpReport, String> {
    let placement = fragment
        .placements
        .iter()
        .find(|placement| {
            placement.implementation_id.as_str() == super::ISOLATED_HTTP_IMPLEMENTATION
        })
        .ok_or("adversarial Plan has no isolated HTTP placement")?;
    let (issue, claim) = capability(fragment, placement, play.identity(), config)?;

    let (
        forged_scope_refused,
        revoked_handle_refused,
        raw_socket_errno,
        listener_errno,
        process_spawn_errno,
    ) = revoked_and_os_probes(config, issue.clone(), claim.clone())?;

    let mut replacement = config.clone();
    replacement.provider_generation += 1;
    replacement.resource_generation_id = conduit_core::ResourceGenerationId(format!(
        "{}/replacement",
        config.resource_generation_id.0
    ));
    let stale_generation_refused_after_restart =
        capability(fragment, placement, play.identity(), &replacement).is_err();

    let mut wrong_request = exact_request.clone();
    wrong_request.target = conduit_web::HttpTarget::new(
        sibling_authority.into(),
        wrong_request.target.path_and_query().clone(),
        *wrong_request.target.scheme(),
    )
    .map_err(|error| format!("construct adversarial HTTP target: {error:?}"))?;
    let (endpoint_issue, endpoint_claim) =
        capability(fragment, placement, play.identity(), config)?;
    let wrong_authority_refused_at_provider =
        single_refusal(config, endpoint_issue, endpoint_claim, &wrong_request, None)?
            == "endpoint:wrong-authority";

    Ok(AdversarialHttpReport {
        forged_scope_refused,
        wrong_authority_refused_at_provider,
        stale_generation_refused_after_restart,
        revoked_handle_refused,
        raw_socket_errno,
        listener_errno,
        process_spawn_errno,
    })
}

/// Exercise the actual confined worker with requests bypassing the trusted
/// Host's ordinary pre-connect validation. Used only by the loopback proof.
#[cfg(feature = "isolated-base-proof")]
pub fn run_adversarial_read_only_http_proof(
    config: &IsolatedHttpBaseConfig,
    fragment: &conduit_core::PlanFragment,
    play: &crate::IssuedKernelPlay,
    selected: &ReadOnlyHttpSelection,
    exact_request: &conduit_web::HttpRequest,
) -> Result<[bool; 8], String> {
    selected.validate_provider(config)?;
    selected
        .route
        .validate_request(&config.authority, exact_request)?;
    let placement = fragment
        .placements
        .iter()
        .find(|placement| {
            placement.implementation_id.as_str() == super::ISOLATED_HTTP_IMPLEMENTATION
        })
        .ok_or("read-only proof has no isolated placement")?;
    let mut method = exact_request.clone();
    method.method = conduit_web::HttpMethod::Post;
    let mut path = exact_request.clone();
    path.target = conduit_web::HttpTarget::new(
        config.authority.clone(),
        "/not-selected".into(),
        conduit_web::HttpScheme::Http,
    )
    .map_err(|_| "construct read-only path control")?;
    let mut body = exact_request.clone();
    body.body = conduit_web::HttpBody::inline(b"fixture body");
    let mut header = exact_request.clone();
    header.headers = conduit_web::http_headers([conduit_web::HttpHeader::new(
        "x-readonly-proof".into(),
        conduit_plot::rust_binding::BoundedBytes::new(b"fixture-not-secret").unwrap(),
    )
    .unwrap()])
    .map_err(|_| "construct read-only header control")?;
    let mut refused = [false; 8];
    for (result, request) in refused.iter_mut().zip([method, path, body, header]) {
        let (issue, claim) =
            capability_for(fragment, placement, play.identity(), config, Some(selected))?;
        *result = single_refusal(config, issue, claim, &request, Some(&selected.route))?
            == "read-only:wrong-method-path-headers-or-body";
    }
    let (issue, mut claim) =
        capability_for(fragment, placement, play.identity(), config, Some(selected))?;
    let (mut child, mut input, mut output) = start(config, issue.clone(), Some(&selected.route))?;
    let encoded = conduit_web::encode_request(exact_request)
        .map_err(|_| "encode exact read-only claim-length control")?;
    // The exact valid request and all other claim fields are unchanged.
    claim.parameter_bytes = u32::try_from(encoded.len())
        .map_err(|_| "read-only proof parameter extent overflow")?
        .checked_sub(1)
        .ok_or("read-only proof expected a nonempty request")?;
    write(
        &mut input,
        &RequestFrame::Exchange {
            claim: Box::new(claim),
            request: encoded,
        },
    )?;
    refused[4] = matches!(read(&mut output)?, ResponseFrame::Refused { reason }
        if reason == "read-only:parameter-extent-mismatch");
    stop(&mut child, input, output)?;

    // Tamper both descriptive envelope copies consistently. The independently
    // recomputed scope preimage must still refuse, before Ready or HTTP I/O.
    let mut changed_envelope = issue.clone();
    let fake = conduit_core::CapabilityEnvelopeId::from("http/read-only-selected@1/forged");
    changed_envelope.scope.envelope_id = fake.clone();
    changed_envelope.authority.envelope_id = fake;
    refused[5] = refused_bootstrap(config, changed_envelope, Some(&selected.route))?;
    // Keep the original envelope but change only its bound active Play.
    let mut changed_scope = issue.clone();
    changed_scope.scope.active_play_id = "play/foreign-read-only".into();
    refused[6] = refused_bootstrap(config, changed_scope, Some(&selected.route))?;
    // Removing the route must not reinterpret a scoped envelope as legacy.
    refused[7] = refused_bootstrap(config, issue, None)?;
    Ok(refused)
}

/// Actual provider process, same inherited trusted connected descriptor, no
/// Exchange sent. Require the exact bootstrap envelope refusal and no Ready.
#[cfg(feature = "isolated-base-proof")]
fn refused_bootstrap(
    config: &IsolatedHttpBaseConfig,
    issue: CapabilityIssueRequest,
    route: Option<&ReadOnlyHttpRoute>,
) -> Result<bool, String> {
    let stream = TcpStream::connect_timeout(&config.endpoint, Duration::from_secs(2))
        .map_err(|error| format!("connect read-only bootstrap proof: {error}"))?;
    let mut child =
        spawn_provider(&config.executable, &stream).map_err(|error| error.to_string())?;
    drop(stream);
    let mut input = child.stdin.take().ok_or("HTTP proof stdin missing")?;
    let sent = write(
        &mut input,
        &RequestFrame::Bootstrap {
            protocol_version: PROTOCOL_VERSION,
            bootstrap: Box::new(HttpBootstrap {
                issue,
                expected_authority: config.authority.clone(),
                expected_endpoint: config.endpoint,
                read_only: route.cloned(),
            }),
        },
    );
    drop(input);
    if let Err(error) = sent {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let result = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    // Fixed fixture-only diagnostic; never log raw provider output.
    Ok(result.status.code() == Some(1)
        && result.stdout.is_empty()
        && result.stderr.as_slice()
            == b"isolated HTTP Base: HTTP Base bootstrap has a different selected envelope\n")
}

fn revoked_and_os_probes(
    config: &IsolatedHttpBaseConfig,
    issue: CapabilityIssueRequest,
    claim: BaseOperationClaim,
) -> Result<(bool, bool, i32, i32, i32), String> {
    let (mut child, mut input, mut output) = start(config, issue, None)?;
    let mut forged = claim.clone();
    forged.subject_kind = conduit_core::KindId::from("http/forged-sibling");
    write(
        &mut input,
        &RequestFrame::Exchange {
            claim: Box::new(forged),
            request: Vec::new(),
        },
    )?;
    let forged_scope_refused = matches!(
        read(&mut output)?,
        ResponseFrame::Refused { reason } if reason == "capability:WrongScope"
    );
    let raw_socket_errno = probe(
        &mut input,
        &mut output,
        RequestFrame::ProbeRawSocket,
        "raw-socket",
    )?;
    let listener_errno = probe(
        &mut input,
        &mut output,
        RequestFrame::ProbeListener,
        "listener",
    )?;
    let process_spawn_errno = probe(
        &mut input,
        &mut output,
        RequestFrame::ProbeProcessSpawn,
        "process-spawn",
    )?;
    write(&mut input, &RequestFrame::Revoke)?;
    if read(&mut output)? != ResponseFrame::Revoked {
        return Err("HTTP proof provider did not revoke".into());
    }
    write(
        &mut input,
        &RequestFrame::Exchange {
            claim: Box::new(claim),
            request: Vec::new(),
        },
    )?;
    let revoked_handle_refused = matches!(
        read(&mut output)?,
        ResponseFrame::Refused { reason } if reason == "capability:Revoked"
    );
    stop(&mut child, input, output)?;
    Ok((
        forged_scope_refused,
        revoked_handle_refused,
        raw_socket_errno,
        listener_errno,
        process_spawn_errno,
    ))
}

fn single_refusal(
    config: &IsolatedHttpBaseConfig,
    issue: CapabilityIssueRequest,
    mut claim: BaseOperationClaim,
    request: &conduit_web::HttpRequest,
    route: Option<&ReadOnlyHttpRoute>,
) -> Result<String, String> {
    // The ordinary codec must be able to carry this adversarial shape;
    // a stronger child policy refusal is what this process proof exercises.
    let encoded =
        conduit_web::encode_request(request).map_err(|_| "encode adversarial HTTP request")?;
    let (mut child, mut input, mut output) = start(config, issue, route)?;
    if route.is_some() {
        claim.parameter_bytes = encoded.len() as u32;
    }
    write(
        &mut input,
        &RequestFrame::Exchange {
            claim: Box::new(claim),
            request: encoded,
        },
    )?;
    let reason = match read(&mut output)? {
        ResponseFrame::Refused { reason } => reason,
        other => return Err(format!("HTTP proof expected refusal, received {other:?}")),
    };
    stop(&mut child, input, output)?;
    Ok(reason)
}

type ProviderIo = (
    std::process::Child,
    std::process::ChildStdin,
    std::process::ChildStdout,
);

fn start(
    config: &IsolatedHttpBaseConfig,
    issue: CapabilityIssueRequest,
    route: Option<&ReadOnlyHttpRoute>,
) -> Result<ProviderIo, String> {
    let stream = TcpStream::connect_timeout(&config.endpoint, Duration::from_secs(2))
        .map_err(|error| format!("connect exact HTTP proof endpoint: {error}"))?;
    let mut child =
        spawn_provider(&config.executable, &stream).map_err(|error| error.to_string())?;
    drop(stream);
    let mut input = child.stdin.take().ok_or("HTTP proof stdin missing")?;
    let mut output = child.stdout.take().ok_or("HTTP proof stdout missing")?;
    write(
        &mut input,
        &RequestFrame::Bootstrap {
            protocol_version: PROTOCOL_VERSION,
            bootstrap: Box::new(HttpBootstrap {
                issue,
                expected_authority: config.authority.clone(),
                expected_endpoint: config.endpoint,
                read_only: route.cloned(),
            }),
        },
    )?;
    match read(&mut output)? {
        ResponseFrame::Ready {
            enforcement,
            environment_entries: 0,
            descriptor_ceiling: 8,
            peer,
            ..
        } if enforcement == "os-capability/connected-fd+landlock+seccomp"
            && peer == config.endpoint => {}
        other => return Err(format!("HTTP proof provider not confined: {other:?}")),
    }
    Ok((child, input, output))
}

fn probe(
    input: &mut impl std::io::Write,
    output: &mut impl std::io::Read,
    request: RequestFrame,
    expected: &str,
) -> Result<i32, String> {
    write(input, &request)?;
    match read(output)? {
        ResponseFrame::ProbeDenied { probe, os_error } if probe == expected => Ok(os_error),
        other => Err(format!("HTTP proof {expected} was not denied: {other:?}")),
    }
}

fn stop(
    child: &mut std::process::Child,
    mut input: std::process::ChildStdin,
    mut output: std::process::ChildStdout,
) -> Result<(), String> {
    write(&mut input, &RequestFrame::Shutdown)?;
    if read(&mut output)? != ResponseFrame::Stopped {
        return Err("HTTP proof provider did not stop".into());
    }
    drop(input);
    if !child.wait().map_err(|error| error.to_string())?.success() {
        return Err("HTTP proof provider failed".into());
    }
    Ok(())
}
