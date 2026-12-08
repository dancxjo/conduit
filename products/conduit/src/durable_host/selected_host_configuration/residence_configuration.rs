//! Retained residence configuration and initialization for one Linux Boot.
use super::*;

impl Selection {
    pub(super) fn checked_residence(&self) -> Result<CheckedHostConfiguration, String> {
        use std::sync::Mutex;
        // Installation reads also occur while retaining a started or terminal
        // Play. Reuse the checked result for the single exact retained input;
        // a changed Source, IMAGE or producer selection requires a fresh check.
        static CHECKED: Mutex<Option<(Selection, CheckedHostConfiguration)>> = Mutex::new(None);
        let mut cached = CHECKED
            .lock()
            .map_err(|_| "residence validation cache unavailable")?;
        if let Some((selection, checked)) = cached.as_ref() {
            if selection == self {
                return Ok(checked.clone());
            }
        }
        let checked = self.prepare_residence()?.0.checked;
        *cached = Some((self.clone(), checked.clone()));
        Ok(checked)
    }

    pub(in crate::durable_host) fn initialize_residence(
        &self,
        config: conduit_std_host::StdHostConfig,
        root: &Path,
    ) -> Result<(StdHost, std::sync::Arc<body_residence::ResidenceSelection>), String> {
        let (prepared, producer) = self.prepare_residence()?;
        require_target(&prepared.checked, running_target_id()?)?;
        super::super::owner::validate_residence_workset(root, &prepared.source)?;
        body_residence::initialize_selected(
            config,
            &prepared.image,
            &prepared.catalog,
            &prepared.checked,
            &prepared.source,
            &prepared.software,
            producer,
        )
    }

    pub(super) fn prepare_residence(
        &self,
    ) -> Result<
        (
            residence_workset::Prepared,
            Option<std::sync::Arc<conduit_std_host::RecordingSelection>>,
        ),
        String,
    > {
        let source = self
            .residence_source
            .as_ref()
            .ok_or("explicit residence Source absent")?;
        let image = self.host_image.as_ref().ok_or("residence IMAGE absent")?;
        let producer = self
            .recording_producer
            .as_ref()
            .map(recording_producer::Selection::prepare)
            .transpose()?
            .map(std::sync::Arc::new);
        let prepared = residence_workset::prepare_selected(
            &self.source,
            source,
            Some(image),
            producer.as_deref(),
        )?;
        Ok((prepared, producer))
    }

    pub(super) fn from_residence_source(
        source: &str,
        path: &Path,
        supplied_image: Option<&conduit_host_make::HostImage>,
        recording_producer_path: Option<&Path>,
    ) -> Result<Self, String> {
        if path.extension().and_then(|v| v.to_str()) != Some("conduit") {
            return Err("residence Source requires a .conduit file".into());
        }
        let bytes = bounded_read(path, MAXIMUM_SOURCE_BYTES)?;
        let workset = std::str::from_utf8(&bytes).map_err(|_| "residence Source must be UTF-8")?;
        let recording_producer = recording_producer_path
            .map(recording_producer::Selection::load)
            .transpose()?;
        let producer = recording_producer
            .as_ref()
            .map(recording_producer::Selection::prepare)
            .transpose()?;
        let prepared = residence_workset::prepare_selected(
            source,
            workset,
            supplied_image,
            producer.as_ref(),
        )?;
        require_target(&prepared.checked, running_target_id()?)?;

        Ok(Self {
            source: canonical_host_configuration_conduit(prepared.checked.configuration())
                .map_err(|e| format!("canonical residence Host: {e:?}"))?,
            configuration_id: prepared.checked.configuration_id().into(),
            host_image: Some(prepared.image),
            residence_source: Some(workset.into()),
            recording_producer,
        })
    }
}
