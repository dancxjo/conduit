use super::{
    generation_transport::test_support::{Response, Server},
    work_budget::tests::finite_adapter_fixture,
    HostedLocalModelAdapter,
};
use conduit_core::PoolRealizationHealth;
use std::{sync::mpsc, thread, time::Duration};

const INVENTORY: &str = r#"{"models":[]}"#;

#[test]
fn stalled_pool_health_observation_releases_provider_connection() {
    let server = Server::start([Response::Hold(INVENTORY)]);
    let mut adapter = finite_adapter_fixture();
    adapter.endpoint = server.endpoint.clone();
    let (complete, result) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || complete.send(adapter.current_pool_health()).unwrap());

    let request = server.request();
    let observed = result.recv_timeout(Duration::from_secs(3));
    if observed.is_err() {
        // Let a regressed long-lived client retire before reporting failure.
        server.send_late();
    }
    worker.join().unwrap();

    assert!(request.starts_with("GET /api/tags "));
    assert_eq!(observed.unwrap(), PoolRealizationHealth::Unavailable);
    assert_eq!(
        server.closed.recv_timeout(Duration::from_secs(1)).unwrap(),
        0
    );
}

#[test]
fn pool_health_requires_the_selected_model_digest() {
    const EXACT: &str = r#"{"models":[{"name":"fixture:latest","digest":"fixture@1","size":1,"details":{"family":"fixture","parameter_size":"tiny","quantization_level":"fixture"}}]}"#;
    const CHANGED: &str = r#"{"models":[{"name":"fixture:latest","digest":"fixture@2","size":1,"details":{"family":"fixture","parameter_size":"tiny","quantization_level":"fixture"}}]}"#;
    let server = Server::start([Response::Json(EXACT), Response::Json(CHANGED)]);
    let mut adapter = finite_adapter_fixture();
    adapter.endpoint = server.endpoint.clone();

    assert_eq!(adapter.current_pool_health(), PoolRealizationHealth::Ready);
    assert_eq!(
        adapter.current_pool_health(),
        PoolRealizationHealth::Unavailable
    );
}
