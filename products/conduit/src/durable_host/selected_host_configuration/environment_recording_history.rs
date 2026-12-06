//! Explicit original recording JSON selection; all read custody stays in Root.
use super::snapshot_read::ReadBinding;
use conduit_core::AuthorityGrant;
use conduit_host_make::{CheckedHostConfiguration, HostImage};
use conduit_linux_snapshot_store::SnapshotDirectory;
use conduit_std_host::{
    environment_recording_history::{
        CheckedEnvironmentRecordingHistory, CheckedEnvironmentRecordingPairHistory,
    },
    StdHost, StdHostConfig,
};

pub(super) fn selected(checked: &CheckedHostConfiguration) -> bool {
    initialized(
        checked,
        conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_BASE,
    ) || initialized(
        checked,
        conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE,
    )
}

fn initialized(checked: &CheckedHostConfiguration, kind: &str) -> bool {
    checked
        .configuration()
        .bases
        .iter()
        .any(|base| base.kind == kind && base.initialization.is_some())
}

pub(super) fn validate(checked: &CheckedHostConfiguration) -> Result<(), String> {
    use conduit_std_offers::{
        ENVIRONMENT_RECORDING_HISTORY_BASE as SOURCE,
        ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE as PAIR_SOURCE,
        REPORTED_GENERATION_FACE_BASE as FACE, REPORTED_GENERATION_PAIR_FACE_BASE as PAIR_FACE,
    };
    match (
        initialized(checked, SOURCE),
        initialized(checked, PAIR_SOURCE),
        initialized(checked, FACE),
        initialized(checked, PAIR_FACE),
    ) {
        (true, false, true, false) => {
            let parameters = CheckedEnvironmentRecordingHistory::from_configuration(checked)?;
            if parameters.directory.is_none() || parameters.reference.is_none() {
                return Err("installed environment recording requires an explicit directory and original JSON snapshot reference".into());
            }
        }
        (false, true, false, true) => {
            CheckedEnvironmentRecordingPairHistory::from_configuration(checked)?;
        }
        _ => return Err(
            "installed recording History requires one matching Source and quantity Face profile"
                .into(),
        ),
    }
    Ok(())
}
pub(super) fn initialize(
    config: StdHostConfig,
    image: &HostImage,
    checked: &CheckedHostConfiguration,
) -> Result<StdHost, String> {
    validate(checked)?;
    if initialized(
        checked,
        conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE,
    ) {
        let pair = CheckedEnvironmentRecordingPairHistory::from_configuration(checked)?;
        let [first, second] = pair.recordings();
        let [first_directory, second_directory] =
            [open_directory(&first)?, open_directory(&second)?];
        let first_read = ReadBinding::authorize_named(
            &config,
            &first_directory,
            first.reference.ok_or("first recording reference absent")?,
            "environment-recording-first",
        )?;
        let second_read = ReadBinding::authorize_named(
            &config,
            &second_directory,
            second
                .reference
                .ok_or("second recording reference absent")?,
            "environment-recording-second",
        )?;
        let source_use = source_use(
            &config,
            conduit_std_offers::environment_recording_pair_history_offer()?,
            "environment-recording-pair-history",
        )?;
        // SAFETY: Root has two held descriptors, independently authorizes their
        // exact current read bindings, and selects the separate Source-use grant.
        return unsafe {
            StdHost::from_selected_environment_recording_pair_history_image(
                config,
                image,
                &conduit_workspace_make::catalog(),
                checked,
                source_use,
                [first_read.capture(), second_read.capture()],
            )
        };
    }
    let parameters = CheckedEnvironmentRecordingHistory::from_configuration(checked)?;
    // Configuration expresses local operator intent. Opening this exact existing
    // directory acquires descriptor custody; producer IDs do not authorize IO.
    let directory = open_directory(&parameters)?;
    let read = ReadBinding::authorize(
        &config,
        &directory,
        parameters.reference.ok_or("recording reference absent")?,
    )?;
    let source_use = source_use(
        &config,
        conduit_std_offers::environment_recording_history_offer()?,
        "environment-recording-history",
    )?;
    // SAFETY: the selected local operator configuration authorizes this readonly
    // capture; Root retains actual directory custody/current independent read
    // grants and the separate Source-use grant. Constructor funds all capture
    // work before IO and retains only frozen bytes. No producer trust, durable
    // residence, publication ACK or restart continuity is inferred.
    unsafe {
        StdHost::from_selected_environment_recording_history_image(
            config,
            image,
            &conduit_workspace_make::catalog(),
            checked,
            source_use,
            read.capture(),
        )
    }
}

fn open_directory(
    parameters: &CheckedEnvironmentRecordingHistory<'_>,
) -> Result<SnapshotDirectory, String> {
    let path = parameters.directory.ok_or("recording directory absent")?;
    SnapshotDirectory::open_selected(std::path::Path::new(path))
        .map_err(|why| format!("open selected environment-recording directory: {why}"))
}

fn source_use(
    config: &StdHostConfig,
    offer: conduit_core::CapabilityOffer,
    selection: &str,
) -> Result<AuthorityGrant, String> {
    let [requirement] = offer.authority_requirements.as_slice() else {
        return Err("environment recording requires one compiled Source-use grant".into());
    };
    Ok(AuthorityGrant {
        grant_id: format!("{}/{selection}-use", config.boot_id.as_str()).into(),
        contract_id: requirement.contract_id.clone(),
        host_call_contract_id: requirement.host_call_contract_id.clone(),
        subject_kind: offer.kind_id,
        host_id: config.host_id.clone(),
        boot_id: config.boot_id.clone(),
        capability_id: offer.capability_id,
    })
}
