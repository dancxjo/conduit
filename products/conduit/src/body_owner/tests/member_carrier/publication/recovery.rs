//! A fresh process reads exactly the producer retirement retained by the Owner-route fixture.
use super::*;

pub(super) const CAPTURED_AT_BOOT_MS: u64 = 137;

pub(super) fn configure_recorder(root: &Path, host: &Path, source: &Path, producer: &Path) {
    if let Some(binary) = std::env::var_os("CONDUIT_RECORDING_PROOF_BIN") {
        let result = std::process::Command::new(binary)
            .args(["host", "service", "configure", "--state-dir"])
            .arg(root)
            .arg(host)
            .arg("--residence-source")
            .arg(source)
            .arg("--recording-producer")
            .arg(producer)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    } else {
        crate::durable_host::selected_host_configuration::configure_with_residence(
            root,
            Some(host),
            false,
            None,
            Some(source),
            Some(producer),
        )
        .unwrap();
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SamplerProof {
    host_id: HostId,
    boot_id: BootId,
    pub(super) plan_id: PlanId,
    pub(super) active_play_id: ActivePlayId,
    pub(super) reference: Vec<u8>,
    pub(super) sealed: String,
}

pub(super) fn sampler_generation(
    root: &Path,
    host: &HostId,
    boot: &BootId,
    available: bool,
) -> Option<SamplerProof> {
    let program = std::env::var_os("CONDUIT_RECORDING_SAMPLER_PROBE")?;
    let output = root.join("sampler-proof.json");
    let result = std::process::Command::new(program)
        .args([
            "--exact",
            "export_one_committed_sampler_generation",
            "--ignored",
        ])
        .env("CONDUIT_SAMPLER_PROOF_HOST", host.as_str())
        .env("CONDUIT_SAMPLER_PROOF_BOOT", boot.as_str())
        .env(
            "CONDUIT_SAMPLER_PROOF_CAPTURE",
            if available { "available" } else { "timeout" },
        )
        .env("CONDUIT_SAMPLER_PROOF_OUTPUT", &output)
        .output()
        .unwrap();
    assert!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"),
        "authored sampler probe failed: {}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr),
    );
    let evidence = crate::durable_host::bounded_read(&output, 12 * 1024).unwrap();
    let proof: SamplerProof = serde_json::from_slice(&evidence).unwrap();
    assert_eq!(&proof.host_id, host);
    assert_eq!(&proof.boot_id, boot);
    assert_eq!(
        bind_active_play(&proof.plan_id, host, boot, 0).active_play_id,
        proof.active_play_id
    );
    Some(proof)
}

pub(super) fn append_decoded_capture(
    snapshot: &mut PreparedRecordingSnapshot,
    contract: &ObservationContract,
) {
    let mut decoder =
        conduit_dht11_observation::PreparedSourceFrameDecoder::prepare(contract).unwrap();
    let result = decoder.decode(5, [50, 0, 20, 0, 70]).unwrap();
    let mut scratch = [0; conduit_dht11_observation::MAXIMUM_BYTES as usize];
    snapshot
        .append_observation_result(1, CAPTURED_AT_BOOT_MS, result, &mut scratch)
        .unwrap();
}

pub(super) fn verify_decoded_capture(
    context: RecordingContext<'_>,
    contract: &ObservationContract,
    content: &str,
) {
    let mut reader = PreparedRecordingReader::prepare(context, contract).unwrap();
    reader.read(content).unwrap();
    let sample = reader.sample(0).unwrap();
    assert_eq!(
        (sample.sequence, sample.sampled_at_boot_ms),
        (1, CAPTURED_AT_BOOT_MS)
    );
    assert_eq!(sample.disposition, RecordingDisposition::Available);
    let value = validate_canonical_structured_value(sample.observation.unwrap()).unwrap();
    let quantity = |field| {
        Quantity::decode(&value.record_field(field).unwrap().unwrap().value_node()[5..]).unwrap()
    };
    assert_eq!(quantity("temperature"), Quantity::new(20, Unit::Celsius));
    assert_eq!(quantity("humidity"), Quantity::new(50, Unit::Percent));
}

pub(super) fn initialize_retained_recorder(
    root: &Path,
    config: StdHostConfig,
) -> Result<
    (
        conduit_std_host::StdHost,
        std::sync::Arc<
            crate::durable_host::selected_host_configuration::body_residence::ResidenceSelection,
        >,
    ),
    String,
> {
    let installation = crate::durable_host::read_installation(&root.join("installation.json"))?;
    installation
        .selected_host_configuration
        .ok_or("retained configuration absent")?
        .initialize_residence(config, root)
}

pub(super) fn interrupt_after_recorder_effect(
    owner: &mut Owner,
    root: &Path,
    reference: &BoundedResourceRef,
    carrier: &LinkBindingId,
    payload: &[u8],
    signature: &[u8],
) {
    struct BeforeTerminalJournal;
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        owner.publish_member_recording_with_boundary(
            root,
            carrier,
            payload,
            signature,
            5000,
            |outcome| {
                assert!(matches!(
                    &outcome.completion,
                    crate::durable_host::owner::controller::ResidenceCompletion::Published(actual)
                        if actual == reference
                ));
                assert!(outcome
                    .report
                    .recording_commit_matches(&reference.encode().unwrap(), payload,)
                    .is_some());
                let attempt: serde_json::Value = serde_json::from_slice(
                    &std::fs::read(root.join("body/recording-attempt.json")).unwrap(),
                )
                .unwrap();
                assert_eq!(attempt["producer_signature"], serde_json::json!(signature));
                std::panic::resume_unwind(Box::new(BeforeTerminalJournal));
            },
        )
    }));
    assert!(matches!(interrupted, Err(marker) if marker.is::<BeforeTerminalJournal>()));
    assert!(matches!(
        state::load(root).unwrap().unwrap().body.state,
        conduit_body::BodyState::Awake { .. }
    ));
    let history = state::execution_history(root).unwrap();
    assert!(history["receipts"].as_array().unwrap().is_empty());
}

pub(super) fn verify_after_process_restart(
    state: &Path,
    reference: &BoundedResourceRef,
    previous_boot: Option<&BootId>,
) {
    std::fs::write(
        state.join("fixture-recovery-reference.bin"),
        reference.encode().unwrap(),
    )
    .unwrap();
    let mut process = std::process::Command::new(std::env::current_exe().unwrap());
    process
        .args([
            "--ignored",
            "fresh_producer_process_recovers_exact_retired_reference",
        ])
        .env("CONDUIT_RECORDING_RECOVERY_STATE", state)
        .env_remove("CONDUIT_RECORDING_PREVIOUS_BOOT");
    if let Some(boot) = previous_boot {
        process.env("CONDUIT_RECORDING_PREVIOUS_BOOT", boot.as_str());
    }
    let status = process.status().unwrap();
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
    if let Ok(previous) = std::env::var("CONDUIT_RECORDING_PREVIOUS_BOOT") {
        assert_ne!(credential.boot_id.as_str(), previous);
    }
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
