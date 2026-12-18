//! Explicit checked entry selection shares one canonical expansion path.
use super::{dsp_source_backs_for, CanonicalSource};

impl CanonicalSource {
    // The library and binary compile this source boundary independently.
    #[allow(dead_code)]
    pub(crate) fn expand_entry_for_authoring(
        &self,
    ) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
        let checked = self.check()?;
        self.expand_checked_for_authoring(&checked, self.authored_entry_name()?)
    }

    #[allow(dead_code)] // Used by the binary owner; the library compiles this boundary independently.
    pub(crate) fn expand_named_for_authoring(
        &self,
        entry: &str,
    ) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
        let checked = self.check()?;
        self.expand_checked_for_authoring(&checked, entry)
    }

    #[allow(dead_code)] // Used by the installed native member planner.
    pub(crate) fn expand_member_recognition_back(
        &self,
        entry: &str,
    ) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
        let checked = self.check()?;
        let mut backs = dsp_source_backs_for(&checked)?.cloned().unwrap_or_default();
        conduit_tongues::install_single_shot_streaming_recognition_back(
            self.startup,
            self.profiles,
            &mut backs,
        )?;
        conduit_plot::expand_canonical_plot_for_authoring_with_backs(
            &checked,
            entry,
            self.profiles,
            &backs,
        )
        .map_err(|diagnostic| diagnostic.to_string())
    }

    fn expand_checked_for_authoring(
        &self,
        checked: &conduit_plot::CheckedSyntaxDocument,
        entry: &str,
    ) -> Result<conduit_plot::ExpandedAuthoringPlot, String> {
        let Some(backs) = dsp_source_backs_for(checked)? else {
            return conduit_plot::expand_canonical_plot_for_authoring(
                checked,
                entry,
                self.profiles,
            )
            .map_err(|diagnostic| diagnostic.to_string());
        };
        conduit_plot::expand_canonical_plot_for_authoring_with_backs(
            checked,
            entry,
            self.profiles,
            backs,
        )
        .map_err(|diagnostic| diagnostic.to_string())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_recognition_back_preserves_source_identity_and_maps_audio_cord() {
        let source = super::super::parse(
            r#"plot recognition-member (
    >> pcm: PcmFrames...|
) {
    recognize: speech/recognize-stream(language-request = {language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty)})
    pcm >> recognize.audio
}
"#,
        )
        .unwrap();
        let portable = source
            .expand_named_for_authoring("recognition-member")
            .unwrap();
        let native = source
            .expand_member_recognition_back("recognition-member")
            .unwrap();
        assert_eq!(
            portable.expanded.checked_plot_id,
            native.expanded.checked_plot_id
        );
        assert_eq!(
            portable.expanded.source_document_id,
            native.expanded.source_document_id
        );
        assert_ne!(
            portable.expanded.expanded_plot_id,
            native.expanded.expanded_plot_id
        );
        let [input] = native.input_bindings.as_slice() else {
            panic!("expected one recognition audio Fore");
        };
        assert_eq!(
            input.gear_id.as_str(),
            "recognition-member/recognize/window"
        );
        assert_eq!(input.gear_port_id.as_str(), "frames");
    }

    #[test]
    fn owned_capture_keeps_its_original_source_allocation() {
        let captured = String::from(include_str!("../../../../plots/clock/main.conduit"));
        let original = captured.as_ptr();
        let source = super::super::parse_owned(captured).unwrap();
        assert_eq!(source.source.as_ptr(), original);
        assert!(source.expand_entry_for_authoring().is_ok());
    }

    #[test]
    fn canonical_sources_share_immutable_catalogs_without_sharing_syntax() {
        let first =
            super::super::parse(include_str!("../../../../plots/clock/main.conduit")).unwrap();
        let second =
            super::super::parse(include_str!("../../../../plots/clock/main.conduit")).unwrap();
        assert!(core::ptr::eq(first.startup, second.startup));
        assert!(core::ptr::eq(first.profiles, second.profiles));
        assert_ne!(first.source.as_ptr(), second.source.as_ptr());
        assert!(first.expand_entry_for_authoring().is_ok());
        assert!(second.expand_entry_for_authoring().is_ok());
    }

    #[test]
    fn malformed_source_preserves_checker_diagnostic_before_entry_selection() {
        let source = super::super::parse("plot unfinished (").unwrap();
        let diagnostic = source.check().unwrap_err();
        assert_eq!(source.expand_entry_for_authoring().unwrap_err(), diagnostic);
        assert_eq!(
            source.expand_named_for_authoring("absent").unwrap_err(),
            diagnostic
        );
    }
}
