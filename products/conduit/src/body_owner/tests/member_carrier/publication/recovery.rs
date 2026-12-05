//! A fresh process reads exactly the producer retirement retained by the Owner-route fixture.
use super::*;

pub(super) fn verify_after_process_restart(
    state: &Path,
    reference: &BoundedResourceRef,
    previous_boot: &BootId,
) {
    std::fs::write(
        state.join("fixture-recovery-reference.bin"),
        reference.encode().unwrap(),
    )
    .unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "fresh_producer_process_recovers_exact_retired_reference",
        ])
        .env("CONDUIT_RECORDING_RECOVERY_STATE", state)
        .env("CONDUIT_RECORDING_PREVIOUS_BOOT", previous_boot.as_str())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[ignore = "spawned by the retained Recorder acceptance test"]
fn fresh_producer_process_recovers_exact_retired_reference() {
    let state =
        std::path::PathBuf::from(std::env::var_os("CONDUIT_RECORDING_RECOVERY_STATE").unwrap());
    let reference = BoundedResourceRef::decode(
        &std::fs::read(state.join("fixture-recovery-reference.bin")).unwrap(),
    )
    .unwrap();
    let installation =
        crate::durable_host::read_installation(&state.join("installation.json")).unwrap();
    let credential =
        crate::durable_host::membership::load_joined_credential(&state, &installation).unwrap();
    let previous = std::env::var("CONDUIT_RECORDING_PREVIOUS_BOOT").unwrap();
    assert_ne!(credential.boot_id.as_str(), previous);
    let plan: PlanId = "plan/recording-recovery-child".into();
    let play: ActivePlayId = "play/recording-recovery-child".into();
    let context = || RecordingContext {
        host: &credential.host_id,
        boot: &credential.boot_id,
        plan: &plan,
        play: &play,
    };
    let residence = RecordingResidence::open(&state).unwrap();
    let contract = ObservationContract::prepare().unwrap();
    assert!(matches!(
        residence
            .recover(context(), &contract, 1, &reference)
            .unwrap(),
        RecordingRecovery::Retired
    ));
    let mut unrelated = reference;
    unrelated.lifetime.version = ResourceVersionIdentity::from_digest([79; 32]);
    assert!(residence
        .recover(context(), &contract, 1, &unrelated)
        .is_err());
}
