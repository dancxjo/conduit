#![cfg(all(target_os = "linux", feature = "isolated-http-base"))]

use conduit_core::{
    AuthorityGrant, AuthorityGrantId, BaseImplementationId, BaseInstanceId, BootId, HostId,
    OfferGeneration, ResourceGenerationId,
};
#[cfg(feature = "isolated-base-proof")]
use conduit_std_host::isolated_http_base::run_adversarial_read_only_http_proof;
use conduit_std_host::isolated_http_base::{
    isolated_http_client_offer, run_adversarial_http_proof, IsolatedHttpBaseConfig,
    IsolatedHttpHost, ReadOnlyHttpSelection, ISOLATED_HTTP_IMPLEMENTATION,
};
use conduit_std_host::{StdHostComposition, StdHostConfig};
use conduit_web::{HttpBody, HttpMethod, HttpRequest, HttpTarget, HttpTransactionId};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

#[test]
fn exact_endpoint_plan_executes_without_redirect_or_sibling_authority() {
    let exact = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let exact_address = exact.local_addr().unwrap();
    let sibling = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    sibling.set_nonblocking(true).unwrap();
    let sibling_address = sibling.local_addr().unwrap();
    let alternate_ip = TcpListener::bind((Ipv4Addr::new(127, 0, 0, 2), 0)).unwrap();
    alternate_ip.set_nonblocking(true).unwrap();
    let alternate_ip_address = alternate_ip.local_addr().unwrap();
    let authority = format!("fixture.invalid:{}", exact_address.port());
    let provider = config(exact_address, authority.clone(), 1, "endpoint/generation/1");
    let mut host = IsolatedHttpHost::new(
        StdHostConfig {
            host_id: HostId::from("host/isolated-http"),
            boot_id: BootId::from("boot/isolated-http/current"),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        provider.clone(),
    )
    .unwrap();
    let (plot, plan) = plan(&host, &authority);
    assert!(plot
        .gears
        .iter()
        .any(|gear| gear.kind_id.as_str() == conduit_web::HTTP_CLIENT_KIND));
    let fragment = &plan.fragments[0];
    let planned_http = fragment
        .placements
        .iter()
        .find(|placement| placement.implementation_id.as_str() == ISOLATED_HTTP_IMPLEMENTATION)
        .expect("isolated HTTP placement");
    let advertised_base = &host.host().advertisement().bases[0];
    assert_eq!(host.registry().entries().len(), 1);
    assert_eq!(
        advertised_base.provider_instance_id,
        provider.base_instance_id
    );
    assert_eq!(
        advertised_base.provider_generation,
        provider.provider_generation
    );
    assert_eq!(
        planned_http
            .base
            .as_ref()
            .expect("Base-backed placement retains provenance")
            .provider_instance_id,
        provider.base_instance_id
    );
    assert!(fragment
        .placements
        .iter()
        .filter(|placement| placement.implementation_id.as_str() != ISOLATED_HTTP_IMPLEMENTATION)
        .all(|placement| placement.base.is_none()));
    let mut forged_plan = plan.clone();
    forged_plan.fragments[0]
        .placements
        .iter_mut()
        .find(|placement| placement.implementation_id.as_str() == ISOLATED_HTTP_IMPLEMENTATION)
        .unwrap()
        .base
        .as_mut()
        .unwrap()
        .provider_generation += 1;
    assert!(!conduit_core::verify_plan(&forged_plan));

    let server = thread::spawn(move || {
        let mut observed_requests = 0_u8;
        for sequence in 0..3 {
            let (mut stream, _) = exact.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            if sequence == 0 {
                let request = read_http_message(&mut stream).unwrap();
                assert!(request.starts_with(b"GET /selected HTTP/1.1\r\n"));
                assert!(request
                    .windows(b"Content-Length: 0\r\n".len())
                    .any(|window| window == b"Content-Length: 0\r\n"));
                assert!(request
                    .windows(authority.len() + 6)
                    .any(|window| window == format!("Host: {authority}").as_bytes()));
                observed_requests += 1;
                write!(
                    stream,
                    "HTTP/1.1 302 Found\r\nLocation: http://{sibling_address}/escape\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            } else {
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).unwrap();
                assert!(bytes.is_empty(), "negative provider emitted HTTP bytes");
            }
        }
        observed_requests
    });

    let exact_request = request(&provider.authority, "/selected");
    let play = host.host_mut().issue_kernel_play(fragment).unwrap();
    let receipt = host.exchange(play, fragment, &exact_request).unwrap();
    assert_eq!(receipt.status, 302);
    assert!(receipt.response_bytes <= conduit_web::HTTP_MAXIMUM_ENCODED_RESPONSE_BYTES);

    let inspection = host.inspection();
    assert_eq!(inspection.endpoint, exact_address);
    assert_eq!(inspection.authority, provider.authority);
    assert_eq!(
        inspection.enforcement_class,
        conduit_core::BaseEnforcementClass::OsCapabilityMediated
    );

    let negative_play = host.host_mut().issue_kernel_play(fragment).unwrap();
    let report = run_adversarial_http_proof(
        &provider,
        fragment,
        &negative_play,
        &exact_request,
        &sibling_address.to_string(),
    )
    .unwrap();
    assert!(report.forged_scope_refused);
    assert!(report.wrong_authority_refused_at_provider);
    assert!(report.stale_generation_refused_after_restart);
    assert!(report.revoked_handle_refused);
    assert_eq!(report.raw_socket_errno, libc::EPERM);
    assert_eq!(report.listener_errno, libc::EPERM);
    assert_eq!(report.process_spawn_errno, libc::EPERM);
    assert_eq!(server.join().unwrap(), 1);

    let outside = request(&sibling_address.to_string(), "/escape");
    let rejected_play = host.host_mut().issue_kernel_play(fragment).unwrap();
    assert!(host.exchange(rejected_play, fragment, &outside).is_err());
    assert!(matches!(
        sibling.accept(),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
    ));
    let alternate = request(&alternate_ip_address.to_string(), "/alternate-ip");
    let alternate_play = host.host_mut().issue_kernel_play(fragment).unwrap();
    assert!(host.exchange(alternate_play, fragment, &alternate).is_err());
    assert!(matches!(
        alternate_ip.accept(),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
    ));
}

#[test]
fn independently_selected_read_only_route_refuses_before_socket_and_consumes_only_one_attempt() {
    let exact = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    exact.set_nonblocking(true).unwrap();
    let addr = exact.local_addr().unwrap();
    let sibling = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    sibling.set_nonblocking(true).unwrap();
    let sibling_addr = sibling.local_addr().unwrap();
    let provider = config(addr, addr.to_string(), 1, "endpoint/read-only/1");
    let identity = StdHostConfig {
        host_id: HostId::from("host/read-only-http"),
        boot_id: BootId::from("boot/read-only-http/current"),
        offer_generation: OfferGeneration(1),
    };
    // Trusted fixture owner supplies this grant independently, before any
    // Source is checked or Plan selected. No production owner issuance claim.
    let offer = isolated_http_client_offer();
    let requirement = &offer.authority_requirements[0];
    let grant = AuthorityGrant {
        grant_id: AuthorityGrantId::from("owner/read-only-http"),
        contract_id: requirement.contract_id.clone(),
        host_call_contract_id: requirement.host_call_contract_id.clone(),
        subject_kind: requirement.subject_kind.clone(),
        host_id: identity.host_id.clone(),
        boot_id: identity.boot_id.clone(),
        capability_id: offer.capability_id.clone(),
    };
    for path in ["/", "/api/value", "/api/a-b_2.json"] {
        assert!(ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            path
        )
        .is_ok());
    }
    for path in [
        "",
        "relative",
        "/../other",
        "/./value",
        "//elsewhere",
        "/query?key=1",
        "/escape%2fpath",
        "/bad#x",
        "/x\r\ny",
        "/space x",
    ] {
        assert!(ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            path
        )
        .is_err());
    }
    let mut stale = grant.clone();
    stale.boot_id = BootId::from("boot/foreign");
    assert!(IsolatedHttpHost::new_read_only(
        identity.clone(),
        StdHostComposition::minimal(),
        provider.clone(),
        ReadOnlyHttpSelection::new(stale, identity.offer_generation, &provider, "/environment")
            .unwrap(),
    )
    .is_err());
    assert!(IsolatedHttpHost::new_read_only(
        identity.clone(),
        StdHostComposition::minimal(),
        provider.clone(),
        ReadOnlyHttpSelection::new(grant.clone(), OfferGeneration(2), &provider, "/environment")
            .unwrap(),
    )
    .is_err());
    let mut changed_provider = provider.clone();
    changed_provider.endpoint = sibling_addr;
    changed_provider.authority = sibling_addr.to_string();
    assert!(IsolatedHttpHost::new_read_only(
        identity.clone(),
        StdHostComposition::minimal(),
        changed_provider,
        ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            "/environment"
        )
        .unwrap(),
    )
    .is_err());
    let mut changed_provider = provider.clone();
    changed_provider.provider_generation += 1;
    assert!(IsolatedHttpHost::new_read_only(
        identity.clone(),
        StdHostComposition::minimal(),
        changed_provider,
        ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            "/environment"
        )
        .unwrap(),
    )
    .is_err());
    let mut withdrawn = IsolatedHttpHost::new_read_only(
        identity.clone(),
        StdHostComposition::minimal(),
        provider.clone(),
        ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            "/environment",
        )
        .unwrap(),
    )
    .unwrap();
    let (_, withdrawn_plan) = plan_with_selection(&withdrawn, Some(&grant));
    withdrawn.revoke_read_only().unwrap();
    let play = withdrawn
        .host_mut()
        .issue_kernel_play(&withdrawn_plan.fragments[0])
        .unwrap();
    assert!(withdrawn
        .exchange_read_only(
            play,
            &withdrawn_plan.fragments[0],
            &request(&provider.authority, "/environment")
        )
        .is_err());
    let mut host = IsolatedHttpHost::new_read_only(
        identity.clone(),
        StdHostComposition::minimal(),
        provider.clone(),
        ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            "/environment",
        )
        .unwrap(),
    )
    .unwrap();
    let (_, plan) = plan_with_selection(&host, Some(&grant));
    let (_, foreign) = plan_with_selection(&host, None);
    assert!(conduit_core::verify_plan(&foreign));
    let fragment = &plan.fragments[0];
    let good = request(&provider.authority, "/environment");
    let mut post = good.clone();
    post.method = HttpMethod::Post;
    let mut body = good.clone();
    body.body = HttpBody::inline(b"not empty");
    let mut header = good.clone();
    header.headers = conduit_web::http_headers([conduit_web::HttpHeader::new(
        "authorization".into(),
        conduit_plot::rust_binding::BoundedBytes::new(b"not-secret-fixture").unwrap(),
    )
    .unwrap()])
    .unwrap();
    // The existing semantic codec already rejects sensitive ambient headers.
    // Independently test the narrower selected profile with a header the
    // ordinary HTTP contract permits, rather than lowering that contract.
    assert!(matches!(
        conduit_web::encode_request(&header),
        Err(conduit_web::HttpContractError::SensitiveHeaderRequiresProtectedPath)
    ));
    let mut ordinary_header = good.clone();
    ordinary_header.headers = conduit_web::http_headers([conduit_web::HttpHeader::new(
        "x-readonly-proof".into(),
        conduit_plot::rust_binding::BoundedBytes::new(b"fixture-not-secret").unwrap(),
    )
    .unwrap()])
    .unwrap();
    assert!(conduit_web::encode_request(&ordinary_header).is_ok());
    for bad in [
        request(&provider.authority, "/elsewhere"),
        request(&provider.authority, "/environment?query=1"),
        request(&sibling_addr.to_string(), "/environment"),
        post,
        body,
        header,
        ordinary_header,
    ] {
        let play = host.host_mut().issue_kernel_play(fragment).unwrap();
        assert!(host.exchange_read_only(play, fragment, &bad).is_err());
    }
    let foreign_fragment = &foreign.fragments[0];
    let play = host.host_mut().issue_kernel_play(foreign_fragment).unwrap();
    assert!(host
        .exchange_read_only(play, foreign_fragment, &good)
        .is_err());
    let mut stale_fragment = fragment.clone();
    stale_fragment.offer_generation = OfferGeneration(2);
    let play = host.host_mut().issue_kernel_play(&stale_fragment).unwrap();
    assert!(host
        .exchange_read_only(play, &stale_fragment, &good)
        .is_err());
    assert!(matches!(exact.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    assert!(matches!(sibling.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    // The actual confined worker independently refuses adverse request
    // shapes, claim byte extent, and tampered/downgraded bootstrap scope
    // even when the trusted Host pre-check is bypassed.
    exact.set_nonblocking(false).unwrap();
    #[cfg(feature = "isolated-base-proof")]
    let exact = {
        let child_selection = ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            "/environment",
        )
        .unwrap();
        let negative_server = thread::spawn(move || {
            for _ in 0..8 {
                let (mut stream, _) = exact.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).unwrap();
                assert!(
                    bytes.is_empty(),
                    "confined child sent forbidden request bytes"
                );
            }
            exact
        });
        let play = host.host_mut().issue_kernel_play(fragment).unwrap();
        let child_refusals = run_adversarial_read_only_http_proof(
            &provider,
            fragment,
            &play,
            &child_selection,
            &good,
        )
        .unwrap();
        assert_eq!(child_refusals, [true; 8]);
        negative_server.join().unwrap()
    };
    let server = thread::spawn(move || {
        let (mut stream, _) = exact.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let bytes = read_http_message(&mut stream).unwrap();
        assert!(bytes.starts_with(b"GET /environment HTTP/1.1\r\n"));
        assert!(!String::from_utf8(bytes)
            .unwrap()
            .to_lowercase()
            .contains("authorization:"));
        write!(
            stream,
            "HTTP/1.1 302 Found\r\nLocation: http://{sibling_addr}/escape\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        )
        .unwrap();
        exact.set_nonblocking(true).unwrap();
        exact
    });
    let play = host.host_mut().issue_kernel_play(fragment).unwrap();
    let id = play.identity().active_play_id.clone();
    let (receipt, response) = host.exchange_read_only(play, fragment, &good).unwrap();
    assert_eq!(receipt.active_play_id, id);
    assert_eq!(receipt.status, 302);
    assert_eq!(response.transaction_id, good.transaction_id);
    assert_eq!(response.body.as_inline(), Some(b"{}".as_slice()));
    let exact = server.join().unwrap();
    // Both the typed response and legacy receipt API must respect spent
    // custody, even with a newly-issued Play from the same Plan.
    let play = host.host_mut().issue_kernel_play(fragment).unwrap();
    assert!(host.exchange_read_only(play, fragment, &good).is_err());
    let play = host.host_mut().issue_kernel_play(fragment).unwrap();
    assert!(host.exchange(play, fragment, &good).is_err());
    assert!(matches!(exact.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    assert!(matches!(sibling.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));

    // A distinct independently selected fixture Boot observes one admitted
    // GET and then drops the response. Outcome is not retry eligibility.
    let lost_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let lost_address = lost_listener.local_addr().unwrap();
    let lost_provider = config(
        lost_address,
        lost_address.to_string(),
        2,
        "endpoint/read-only/2",
    );
    let mut lost_identity = identity;
    lost_identity.boot_id = BootId::from("boot/read-only-http/replacement");
    let mut lost_grant = grant;
    lost_grant.boot_id = lost_identity.boot_id.clone();
    lost_grant.grant_id = AuthorityGrantId::from("owner/read-only-http/replacement");
    let mut lost_host = IsolatedHttpHost::new_read_only(
        lost_identity.clone(),
        StdHostComposition::minimal(),
        lost_provider.clone(),
        ReadOnlyHttpSelection::new(
            lost_grant.clone(),
            lost_identity.offer_generation,
            &lost_provider,
            "/environment",
        )
        .unwrap(),
    )
    .unwrap();
    let (_, lost_plan) = plan_with_selection(&lost_host, Some(&lost_grant));
    let lost_fragment = &lost_plan.fragments[0];
    let lost_request = request(&lost_provider.authority, "/environment");
    let lost_server = thread::spawn(move || {
        let mut stream = accept_before(&lost_listener, Duration::from_secs(10));
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        assert!(read_http_message(&mut stream)
            .unwrap()
            .starts_with(b"GET /environment HTTP/1.1\r\n"));
        drop(stream); // Deliberate physical lost response after valid request.
        lost_listener.set_nonblocking(true).unwrap();
        lost_listener
    });
    let play = lost_host
        .host_mut()
        .issue_kernel_play(lost_fragment)
        .unwrap();
    assert!(lost_host
        .exchange_read_only(play, lost_fragment, &lost_request)
        .is_err());
    let lost_listener = lost_server.join().unwrap();
    let play = lost_host
        .host_mut()
        .issue_kernel_play(lost_fragment)
        .unwrap();
    assert!(lost_host
        .exchange_read_only(play, lost_fragment, &lost_request)
        .is_err());
    assert!(matches!(lost_listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));

    // Distinct selected fixture Boot, silent but connected endpoint. A
    // server-side watchdog keeps the control finite if timeout regresses.
    // A host return before the watchdog, while the peer remains open, proves
    // the existing per-read timeout; not a total wall-clock protocol bound.
    let quiet_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let quiet_address = quiet_listener.local_addr().unwrap();
    let quiet_provider = config(
        quiet_address,
        quiet_address.to_string(),
        3,
        "endpoint/read-only/3",
    );
    let mut quiet_identity = lost_identity;
    quiet_identity.boot_id = BootId::from("boot/read-only-http/quiet");
    let mut quiet_grant = lost_grant;
    quiet_grant.boot_id = quiet_identity.boot_id.clone();
    quiet_grant.grant_id = AuthorityGrantId::from("owner/read-only-http/quiet");
    let mut quiet_host = IsolatedHttpHost::new_read_only(
        quiet_identity.clone(),
        StdHostComposition::minimal(),
        quiet_provider.clone(),
        ReadOnlyHttpSelection::new(
            quiet_grant.clone(),
            quiet_identity.offer_generation,
            &quiet_provider,
            "/environment",
        )
        .unwrap(),
    )
    .unwrap();
    let (_, quiet_plan) = plan_with_selection(&quiet_host, Some(&quiet_grant));
    let quiet_fragment = &quiet_plan.fragments[0];
    let quiet_request = request(&quiet_provider.authority, "/environment");
    let (returned, wait_for_return) = std::sync::mpsc::channel();
    let quiet_server = thread::spawn(move || {
        let mut stream = accept_before(&quiet_listener, Duration::from_secs(10));
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        assert!(read_http_message(&mut stream)
            .unwrap()
            .starts_with(b"GET /environment HTTP/1.1\r\n"));
        let returned_while_open = wait_for_return
            .recv_timeout(Duration::from_secs(10))
            .is_ok();
        drop(stream);
        quiet_listener.set_nonblocking(true).unwrap();
        (quiet_listener, returned_while_open)
    });
    let play = quiet_host
        .host_mut()
        .issue_kernel_play(quiet_fragment)
        .unwrap();
    let started = std::time::Instant::now();
    let result = quiet_host.exchange_read_only(play, quiet_fragment, &quiet_request);
    let elapsed = started.elapsed();
    // Send even if the host returned the wrong outcome, so the fixture
    // doesn't depend on a panic to close its held-open socket.
    let _ = returned.send(());
    let (quiet_listener, returned_while_open) = quiet_server.join().unwrap();
    assert!(
        result.is_err(),
        "silent endpoint cannot complete a response"
    );
    assert!(
        returned_while_open,
        "host did not return until watchdog closed peer"
    );
    eprintln!("actual silent-peer refusal elapsed={elapsed:?} (per-read timeout control)");
    let play = quiet_host
        .host_mut()
        .issue_kernel_play(quiet_fragment)
        .unwrap();
    assert!(quiet_host
        .exchange_read_only(play, quiet_fragment, &quiet_request)
        .is_err());
    assert!(
        matches!(quiet_listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
    );
}

fn config(
    endpoint: std::net::SocketAddr,
    authority: String,
    generation: u64,
    resource_generation: &str,
) -> IsolatedHttpBaseConfig {
    IsolatedHttpBaseConfig {
        executable: PathBuf::from(env!("CARGO_BIN_EXE_conduit-isolated-http-base")),
        base_instance_id: BaseInstanceId::from("base/http/exact-endpoint"),
        provider_generation: generation,
        authority,
        endpoint,
        resource_generation_id: ResourceGenerationId(resource_generation.into()),
    }
}

fn plan(
    host: &IsolatedHttpHost,
    _authority: &str,
) -> (conduit_plot::CheckedPlot, conduit_core::Plan) {
    plan_with_selection(host, None)
}

fn plan_with_selection(
    host: &IsolatedHttpHost,
    selected: Option<&AuthorityGrant>,
) -> (conduit_plot::CheckedPlot, conduit_core::Plan) {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut catalog = conduit_plot::ProfileCatalog::new();
    conduit_web::install_http_catalogs(&mut startup, &mut catalog).unwrap();
    let plot = conduit_plot::parse(
        "plot proxy {\n server: http/server\n client: http/client\n server.request >> client.request\n client.response >> server.response\n}\n",
        &catalog,
    )
    .unwrap();
    let mut grants = host
        .host()
        .advertisement()
        .capabilities
        .iter()
        .flat_map(|capability| {
            capability
                .authority_requirements
                .iter()
                .enumerate()
                .map(|(index, requirement)| AuthorityGrant {
                    grant_id: AuthorityGrantId::from(format!(
                        "grant/{}/{index}",
                        capability.capability_id.as_str()
                    )),
                    contract_id: requirement.contract_id.clone(),
                    host_call_contract_id: requirement.host_call_contract_id.clone(),
                    subject_kind: requirement.subject_kind.clone(),
                    host_id: host.host().advertisement().host_id.clone(),
                    boot_id: host.host().advertisement().boot_id.clone(),
                    capability_id: capability.capability_id.clone(),
                })
        })
        .collect::<Vec<_>>();
    if let Some(selected) = selected {
        grants.retain(|grant| grant.capability_id != selected.capability_id);
        grants.push(selected.clone());
    }
    let hosts = [host.host().advertisement().clone()];
    let placements = conduit_planner::default_placements(&plot, &hosts).unwrap();
    let plan = conduit_planner::plan_with_options(
        &plot,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: conduit_web::HTTP_MAXIMUM_ENCODED_REQUEST_BYTES
                .max(conduit_web::HTTP_MAXIMUM_ENCODED_RESPONSE_BYTES),
            authority_grants: &grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
    )
    .unwrap();
    (plot, plan)
}

fn request(authority: &str, path: &str) -> HttpRequest {
    HttpRequest {
        transaction_id: HttpTransactionId::new(7).unwrap(),
        method: HttpMethod::Get,
        target: HttpTarget::new(authority.into(), path.into(), conduit_web::HttpScheme::Http)
            .unwrap(),
        headers: Default::default(),
        body: HttpBody::inline(Vec::new()),
    }
}

// Finite fixture watchdog, independent of the provider's I/O timeout.
// A local pre-connect refusal must fail the positive-contact control, not
// leave the server fixture waiting forever.
fn accept_before(listener: &TcpListener, maximum: Duration) -> std::net::TcpStream {
    listener.set_nonblocking(true).unwrap();
    let start = std::time::Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < maximum =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("expected actual connection before fixture watchdog: {error}"),
        }
    }
}

fn read_http_message(stream: &mut impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    loop {
        let mut byte = [0_u8; 1];
        stream
            .read_exact(&mut byte)
            .map_err(|error| error.to_string())?;
        bytes.push(byte[0]);
        if bytes.ends_with(b"\r\n\r\n") {
            return Ok(bytes);
        }
        if bytes.len() > conduit_web::HTTP_MAXIMUM_ENCODED_REQUEST_BYTES as usize {
            return Err("request exceeded bound".into());
        }
    }
}

// Identical historical firmware parser, b47cdd80f9, retained for wire compatibility proof only.
#[cfg(feature = "isolated-base-proof")]
#[path = "support/historical_environment_http_request.rs"]
mod historical_environment_http_request;

#[cfg(feature = "isolated-base-proof")]
mod selected_environment_proof {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::net::SocketAddr;
    use std::time::{SystemTime, UNIX_EPOCH};

    // Only these fields survive deserialization. Unknown diagnostic fields
    // are ignored, never printed, returned or retained in a proof record.
    #[derive(Deserialize, Serialize)]
    struct Sample {
        role: String,
        build: String,
        configuration: String,
        samples: u64,
        sampled_at_boot_ms: u64,
        temperature_centi_celsius: i32,
        humidity_percent_q10: u32,
        pressure_centi_pascal: u32,
        sensor_error: bool,
        body_member: bool,
    }

    struct Expected {
        role: &'static str,
        build: &'static str,
        configuration: &'static str,
        prior_samples: u64,
        prior_boot_ms: u64,
    }

    // Synthetic fixture identities; no physical endpoint or live inventory.
    const FIXTURE: Expected = Expected {
        role: "fixture.environment@1",
        build: "fixture-build-a",
        configuration: "fixture-config-a",
        prior_samples: 7,
        prior_boot_ms: 100,
    };
    const FOREIGN: Expected = Expected {
        role: "fixture.environment@1",
        build: "fixture-build-b",
        configuration: "fixture-config-b",
        prior_samples: 7,
        prior_boot_ms: 100,
    };

    fn parse(body: &[u8], status: u16, expected: &Expected) -> Result<Sample, &'static str> {
        if status != 200 || body.len() > 4096 {
            return Err("status or extent");
        }
        let value: Sample = serde_json::from_slice(body).map_err(|_| "invalid typed sample")?;
        if value.role != expected.role
            || value.build != expected.build
            || value.configuration != expected.configuration
        {
            return Err("identity drift");
        }
        if value.samples <= expected.prior_samples
            || value.sampled_at_boot_ms <= expected.prior_boot_ms
        {
            return Err("nonadvancing observation or device restart");
        }
        if value.sensor_error
            || !(-10000..=15000).contains(&value.temperature_centi_celsius)
            || value.humidity_percent_q10 > 102400
            || !(1_000_000..=15_000_000).contains(&value.pressure_centi_pascal)
        {
            return Err("invalid measurement");
        }
        Ok(value)
    }

    fn utc_ms() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    }

    fn acquire(
        endpoint: SocketAddr,
        expected: &Expected,
        attempt: &str,
    ) -> Result<serde_json::Value, &'static str> {
        // This proof helper may only contact a nonzero loopback socket supplied
        // by its local listener; there is no physical test or ignored route.
        assert!(endpoint.ip().is_loopback() && endpoint.port() != 0);
        let nonce = utc_ms();
        let provider = config(
            endpoint,
            endpoint.to_string(),
            1,
            &format!("endpoint/environment/{attempt}/{nonce}"),
        );
        let identity = StdHostConfig {
            host_id: HostId::from(format!("host/disposable-environment/{attempt}")),
            boot_id: BootId::from(format!("boot/disposable-environment/{nonce}")),
            offer_generation: OfferGeneration(1),
        };
        let offer = isolated_http_client_offer();
        let requirement = &offer.authority_requirements[0];
        let grant = AuthorityGrant {
            grant_id: AuthorityGrantId::from(format!(
                "owner/authorized-environment/{attempt}/{nonce}"
            )),
            contract_id: requirement.contract_id.clone(),
            host_call_contract_id: requirement.host_call_contract_id.clone(),
            subject_kind: requirement.subject_kind.clone(),
            host_id: identity.host_id.clone(),
            boot_id: identity.boot_id.clone(),
            capability_id: offer.capability_id.clone(),
        };
        let selected = ReadOnlyHttpSelection::new(
            grant.clone(),
            identity.offer_generation,
            &provider,
            "/environment",
        )
        .map_err(|_| "selection refused")?;
        let mut host = IsolatedHttpHost::new_read_only(
            identity.clone(),
            StdHostComposition::minimal(),
            provider.clone(),
            selected,
        )
        .map_err(|_| "host refused")?;
        let (_, plan) = plan_with_selection(&host, Some(&grant));
        assert!(conduit_core::verify_plan(&plan));
        let fragment = &plan.fragments[0];
        let play = host
            .host_mut()
            .issue_kernel_play(fragment)
            .map_err(|_| "Play refused")?;
        let request = request(&provider.authority, "/environment");
        let started = utc_ms();
        let (receipt, response) = host
            .exchange_read_only(play, fragment, &request)
            .map_err(|_| "selected exchange refused")?;
        let received = utc_ms();
        if response.transaction_id != request.transaction_id {
            return Err("transaction mismatch");
        }
        let body = response.body.as_inline().ok_or("non-inline response")?;
        // Independently retain only safe typed transport metadata even if the
        // sensor parser refuses. Never print the raw response or its headers.
        println!(
            "{}",
            serde_json::json!({"transport_status":receipt.status,"inline_body_bytes":body.len(),"encoded_response_bytes":receipt.response_bytes,"plan_id":plan.plan_id,"play_id":receipt.active_play_id,"endpoint":endpoint.to_string()})
        );
        let sample = parse(body, receipt.status, expected)?;
        // No untrusted header, raw body or error text retained.
        Ok(
            serde_json::json!({"endpoint":endpoint.to_string(), "path":"/environment", "plan_id":plan.plan_id, "play_id":receipt.active_play_id, "host_id":identity.host_id, "boot_id":identity.boot_id, "grant_id":grant.grant_id, "provider":provider.base_instance_id, "provider_generation":provider.provider_generation, "resource_generation":provider.resource_generation_id, "offer_generation":identity.offer_generation, "request_started_utc_ms":started,"received_utc_ms":received,"status":receipt.status,"encoded_response_bytes":receipt.response_bytes,"sample":sample}),
        )
    }

    #[test]
    fn selected_environment_typed_loopback_and_refusals() {
        let good = serde_json::json!({"role":FIXTURE.role,"build":FIXTURE.build,"configuration":FIXTURE.configuration,"samples":FIXTURE.prior_samples+1,"sampled_at_boot_ms":FIXTURE.prior_boot_ms+1,"temperature_centi_celsius":2150,"humidity_percent_q10":51200,"pressure_centi_pascal":10000000,"sensor_error":false,"body_member":false,"credentials":{"sentinel":"never-retain"}});
        let bytes = serde_json::to_vec(&good).unwrap();
        assert!(parse(&bytes, 200, &FIXTURE).is_ok());
        assert!(parse(&bytes, 302, &FIXTURE).is_err());
        assert!(parse(&bytes, 200, &FOREIGN).is_err());
        for (key, wrong) in [
            ("role", serde_json::json!("other")),
            ("configuration", serde_json::json!("other")),
            ("samples", serde_json::json!(FIXTURE.prior_samples)),
            (
                "sampled_at_boot_ms",
                serde_json::json!(FIXTURE.prior_boot_ms),
            ),
            ("sensor_error", serde_json::json!(true)),
            ("humidity_percent_q10", serde_json::json!(102401)),
            ("pressure_centi_pascal", serde_json::json!(0)),
        ] {
            let mut changed = good.clone();
            changed[key] = wrong;
            assert!(parse(&serde_json::to_vec(&changed).unwrap(), 200, &FIXTURE).is_err());
        }
        let mut missing = good.clone();
        missing
            .as_object_mut()
            .unwrap()
            .remove("temperature_centi_celsius");
        assert!(parse(&serde_json::to_vec(&missing).unwrap(), 200, &FIXTURE).is_err());
        let duplicate = format!(
            "{{\"samples\":1,{}",
            &String::from_utf8(bytes.clone()).unwrap()[1..]
        );
        assert!(parse(duplicate.as_bytes(), 200, &FIXTURE).is_err());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let mut conn = accept_before(&listener, Duration::from_secs(10));
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let request_wire = read_http_message(&mut conn).unwrap();
            let status = historical_environment_http_request::status(&request_wire, 512).unwrap();
            assert_ne!(
                historical_environment_http_request::status(
                    b"GET /environment HTTP/1.1\r\nContent-Length: 0\r\n\r\n",
                    512
                ),
                Some(200)
            );
            let body = if status == 200 { bytes.as_slice() } else { &[] };
            write!(
                conn,
                "HTTP/1.1 {status} Result\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            conn.write_all(body).unwrap();
        });
        let result = acquire(endpoint, &FIXTURE, "loopback").expect("typed selected loopback");
        server.join().unwrap();
        let rendered = result.to_string();
        assert!(!rendered.contains("credentials") && !rendered.contains("never-retain"));
        assert_eq!(result["sample"]["temperature_centi_celsius"], 2150);
    }
}
