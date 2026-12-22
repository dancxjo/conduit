//! Build the authored Pete conversation against selected Host offers.
use conduit_core::{BaseImplementationId, HostAdvertisement, Plan};
use conduit_planner::{ConnectionQueueLimits, PlacementChoices, PlanningOptions};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document, ExpandedCanonicalPlot,
    ProfileCatalog, StartupCatalog,
};

const SOURCE: &str = include_str!("../../../plots/pete-conversation/main.conduit");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeteCancellation {
    Local,
    Peer,
}

#[derive(Clone, Debug)]
pub enum PeteAudioOutcome<T> {
    Completed(T),
    Cancelled { by: PeteCancellation, delivered: T },
}

impl<T> PeteAudioOutcome<T> {
    pub fn into_parts(self) -> (T, Option<PeteCancellation>) {
        match self {
            Self::Completed(delivered) => (delivered, None),
            Self::Cancelled { by, delivered } => (delivered, Some(by)),
        }
    }
}

pub struct PeteConversation {
    plot: ExpandedCanonicalPlot,
}

impl PeteConversation {
    pub fn check() -> Result<Self, String> {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        conduit_text::install_text_catalogs(&mut startup, &mut profile)?;
        conduit_semantic_catalog::install_microphone_clip_catalogs(&mut startup, &mut profile)?;
        conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profile)?;
        conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile)?;
        conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile)?;
        conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profile)?;
        conduit_chat::install_body_chat_catalog(&mut startup, &mut profile)?;
        conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile)?;
        conduit_ai::install_model_text_catalog(&mut startup, &mut profile)?;

        let checked =
            check_syntax_document(&parse_syntax_document(SOURCE), &startup).map_err(|error| {
                format!("Pete conversation syntax: {} {}", error.code, error.message)
            })?;
        let plot =
            expand_canonical_plot(&checked, "pete-conversation", &profile).map_err(|error| {
                format!(
                    "Pete conversation expansion: {} {}",
                    error.code, error.message
                )
            })?;
        Ok(Self { plot })
    }

    pub fn expanded(&self) -> &ExpandedCanonicalPlot {
        &self.plot
    }

    /// Check a retained launch artifact against a fresh seal from the exact
    /// selected Hosts and grants before using any of its fragments.
    pub fn verify_saved_plan(&self, saved: &Plan, current: &Plan) -> Result<(), String> {
        if saved.source_document_id != self.plot.source_document_id
            || saved.checked_plot_id != self.plot.checked_plot_id
            || !conduit_core::verify_plan(saved)
        {
            return Err(
                "saved Pete conversation Plan does not match the checked Plot identity".into(),
            );
        }
        if saved != current {
            return Err(
                "saved Pete conversation Plan differs from the newly sealed selection".into(),
            );
        }
        Ok(())
    }

    /// Seal the checked graph using the caller's exact placements, Lines and
    /// grants. This step does not open or select a device on the caller's behalf.
    pub fn plan(
        &self,
        hosts: &[HostAdvertisement],
        placements: &PlacementChoices,
        bases: &[BaseImplementationId],
        options: PlanningOptions<'_>,
    ) -> Result<Plan, String> {
        let limits = self
            .plot
            .connections
            .iter()
            .map(|connection| {
                let byte_capacity = match connection.source_port_id.as_str() {
                    "clip" => 196 * 1_024,
                    "pcm" => conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
                    "audio" => 2_048,
                    "events" => conduit_tongues::MAXIMUM_RECOGNITION_EVENT_BYTES as u32,
                    _ if connection.sink_gear_id.as_str().ends_with("/capture") => 16,
                    _ => 4_096,
                };
                (
                    (
                        connection.source_gear_id.clone(),
                        connection.source_port_id.clone(),
                        connection.sink_gear_id.clone(),
                        connection.sink_port_id.clone(),
                    ),
                    ConnectionQueueLimits {
                        item_capacity: 1,
                        byte_capacity,
                    },
                )
            })
            .collect();
        conduit_planner::plan_expanded_canonical_with_connection_limits(
            &self.plot, hosts, placements, bases, options, &limits,
        )
        .map_err(|error| format!("Pete conversation Plan: {error}"))
    }
}
