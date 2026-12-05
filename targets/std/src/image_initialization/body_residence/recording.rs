//! Initialize one selected recording profile with separately retained producer facts.
use super::*;
impl StdHost {
    /// This pins descriptive producer facts and the selected original directory
    /// authority. It does not authenticate a member, create a Line or grant an ACK.
    #[allow(clippy::too_many_arguments)]
    pub fn from_selected_recording_body_residence_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        source: &ExpandedAuthoringPlot,
        software: &[CapabilityOffer],
        state_root: &Path,
        selected: Arc<SelectedJsonSnapshotResidence>,
        producer: Arc<crate::RecordingSelection>,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let (owner, memory) = prepare(
            &config,
            image,
            catalog,
            checked,
            source,
            software,
            state_root,
            Some(selected),
            Some(producer),
        )?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                body_residence: Some(Arc::new(owner)),
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
    }
}
