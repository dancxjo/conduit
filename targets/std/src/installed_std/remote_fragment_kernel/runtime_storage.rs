//! Requested allocations to install an already lowered remote runtime.
use super::*;

impl InstalledRemoteFragment {
    /// Covers the ordinary drivers, scheduler, session bindings and retained
    /// metadata for the measured Tick profiles. Protected channel and transport
    /// ownership and pre-existing lowering have separate backing.
    #[allow(dead_code)] // The selected IMAGE reservation will consume this layout.
    pub(crate) fn runtime_preparation_bytes(
        fragment: &PlanFragment,
        lowered: &LoweredPlanFragment,
        retention: RemoteSignRetention,
    ) -> Result<usize, String> {
        if lowered.identity.plan_id != fragment.plan_id
            || lowered.identity.fragment_id != fragment.fragment_id
        {
            return Err("remote runtime backing requires the exact lowered fragment".into());
        }
        validate_profile(lowered)?;
        let mut bytes = Self::scheduler_owned_backing_bytes(fragment, lowered, retention)?;
        let mut add = |amount: usize| {
            bytes = bytes
                .checked_add(amount)
                .ok_or("remote runtime backing overflow")?;
            Ok::<_, &str>(())
        };
        add(preparation::ordinary_driver_preparation_bytes(fragment)?)?;
        add(RemoteCordSessions::owned_layout(fragment, lowered)?.retained_owned_bytes)?;
        // The measured profiles do not prepare provider placement copies,
        // optional output adapters, or a durable Text-generation store.
        add("value/text".len())?;
        // bind_active_play returns the digest and three owned identity strings.
        add(64)?;
        add(fragment.plan_id.as_str().len())?;
        add(fragment.host_id.as_str().len())?;
        add(fragment.boot_id.as_str().len())?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
        StartupCatalog,
    };

    #[test]
    fn measured_tick_runtime_matches_post_lowering_layout() {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        conduit_time::install_time_every_catalog(&mut startup, &mut profile).unwrap();
        conduit_semantic_catalog::install_tick_face_catalog(&mut startup, &mut profile).unwrap();
        let source = include_str!("../../../../../plots/clock/main.conduit");
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let expanded = expand_canonical_plot(&checked, "clock-demo", &profile).unwrap();
        let host = crate::StdHost::new();
        let plan = host.plan_expanded_local(&expanded).unwrap();
        let fragment = &plan.fragments[0];
        let lowered = lower_plan_fragment(fragment).unwrap();
        let retention = RemoteSignRetention::default();
        let layout_probe = crate::allocation_probe::begin();
        let expected =
            InstalledRemoteFragment::runtime_preparation_bytes(fragment, &lowered, retention)
                .unwrap();
        assert_eq!(layout_probe.finish_bytes(), 0);
        let preparation_probe = crate::allocation_probe::begin();
        let _runtime =
            InstalledRemoteFragment::prepare_lowered(fragment, lowered, 1, retention).unwrap();
        assert_eq!(preparation_probe.finish_bytes(), expected);
    }
}
