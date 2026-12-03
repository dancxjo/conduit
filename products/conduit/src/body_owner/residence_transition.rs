//! Stopped Root-owned workset adoption, using a genuinely initialized fresh Boot.
use super::{debug, state, Owner};
use crate::durable_host::selected_host_configuration::{
    body_residence::ResidenceSelection, Selection,
};
use conduit_body::{BodyBiographyEvidence, BodyState, ResidentPlot};
use conduit_plot::ExpandedAuthoringPlot;
use conduit_std_host::StdHost;
use std::{path::Path, sync::Arc};
impl Owner {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::durable_host) fn commit_stopped_residence_recovery(
        root: &Path,
        host: StdHost,
        selection: Arc<ResidenceSelection>,
        expected: BodyBiographyEvidence,
        source_text: &str,
        source: &ExpandedAuthoringPlot,
        prior: &Selection,
        replacement: &Selection,
    ) -> Result<(), String> {
        if expected.body.state != BodyState::Lulled || expected.body.workset.plots().len() != 1 {
            return Err("residence recovery adoption requires one Lulled retained Plot".into());
        }
        let mut owner = Self::resume(host, expected.clone())?;
        owner.restore_execution(root)?;
        let ad = owner.host.advertisement().clone();
        let old = expected.body.workset.plots()[0].clone();
        owner
            .session
            .remove_plot(
                owner.session.evidence().body.workload_revision,
                &old,
                &ad.host_id,
                &ad.boot_id,
            )
            .map_err(debug)?;
        let resident = ResidentPlot::new(
            source.expanded.source_document_id.clone(),
            source.expanded.checked_plot_id.clone(),
        );
        owner
            .session
            .admit_plot(
                owner.session.evidence().body.workload_revision,
                resident.clone(),
                &ad.host_id,
                &ad.boot_id,
            )
            .map_err(debug)?;
        owner.resident = Some(resident);
        owner.resident_name = Some(source.expanded.name.clone());
        owner.attach_residence(selection)?;
        // Prove the new initialized Host can plan exactly the new workset.
        // Discard this unexecuted proposal; no Wake/Play is published or run.
        let staged = owner.session.clone();
        owner.plan_selected_residence(source)?;
        owner.session = staged;
        let sources = state::WorksetSources::checked(
            owner.session.evidence(),
            vec![(source_text.into(), source.expanded.name.clone())],
        )?;
        state::retain_residence_revision(
            root,
            &mut owner.session,
            &expected,
            &sources,
            owner.last_execution.as_ref(),
            owner.admissions.as_ref(),
            prior,
            replacement,
        )
        // Dropping this unadvertised preparation Host retires its IMAGE. The
        // ordinary next startup must construct another genuine Boot.
    }
}
