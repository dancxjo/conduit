//! Explicit local speech equipment selection arguments.
use clap::Args;
use std::path::PathBuf;

/// Exact local equipment selected for every fresh installed Host Boot.
#[derive(Debug, Default, Args)]
pub(crate) struct InstalledSpeechOptions {
    /// Select a currently observed speaker and verified eSpeak NG provider.
    #[arg(long, group = "selected_speech_mode", requires_all = ["speaker_card", "speaker_device", "speech_executable", "speech_data", "speech_engine", "speech_language_coverage"])]
    pub(crate) selected_speech: bool,
    /// Select the verified voice and retained WAV artifacts without a speaker.
    #[arg(long, group = "selected_speech_mode", requires_all = ["speech_executable", "speech_data", "speech_engine", "speech_language_coverage"])]
    pub(crate) selected_artifact_speech: bool,
    /// Select Ryan through an exact Piper runtime and retain WAV artifacts.
    #[arg(long, group = "selected_speech_mode", requires_all = ["speech_executable", "speech_data", "speech_language_coverage"], conflicts_with_all = ["speech_voice", "speech_engine"])]
    pub(crate) selected_ryan_artifact_speech: bool,
    /// Select Ryan through an exact Piper runtime and an observed direct speaker.
    #[arg(long, group = "selected_speech_mode", requires_all = ["speaker_card", "speaker_device", "speech_executable", "speech_data"], conflicts_with_all = ["speech_voice", "speech_engine"])]
    pub(crate) selected_ryan_speech: bool,
    /// Remove a previously retained speech selection on reinstall.
    #[arg(long, conflicts_with_all = ["selected_speech", "selected_artifact_speech", "selected_ryan_artifact_speech", "selected_ryan_speech"])]
    pub(crate) without_selected_speech: bool,
    #[arg(long, requires = "selected_speech_mode", conflicts_with_all = ["selected_artifact_speech", "selected_ryan_artifact_speech"])]
    pub(crate) speaker_card: Option<String>,
    #[arg(long, requires = "selected_speech_mode", conflicts_with_all = ["selected_artifact_speech", "selected_ryan_artifact_speech"])]
    pub(crate) speaker_device: Option<u16>,
    #[arg(long, requires = "selected_speech_mode")]
    pub(crate) speech_executable: Option<PathBuf>,
    #[arg(long, requires = "selected_speech_mode")]
    pub(crate) speech_data: Option<PathBuf>,
    #[arg(long, requires = "selected_speech_mode", num_args = 1..)]
    pub(crate) speech_engine: Vec<PathBuf>,
    #[arg(long, requires = "selected_speech_mode")]
    pub(crate) speech_voice: Option<String>,
    /// Native LanguageCoverage for the exact provider. Direct Ryan defaults to its reviewed English mapping.
    #[arg(long, requires = "selected_speech_mode")]
    pub(crate) speech_language_coverage: Option<PathBuf>,
    /// Maximum retained speech artifacts for the explicitly selected equipment.
    #[arg(long, requires_all = ["selected_speech_mode", "speech_artifact_maximum_bytes"])]
    pub(crate) speech_artifact_maximum_artifacts: Option<usize>,
    /// Maximum retained WAV bytes; per-Play synthesis limits remain fixed.
    #[arg(long, requires_all = ["selected_speech_mode", "speech_artifact_maximum_artifacts"])]
    pub(crate) speech_artifact_maximum_bytes: Option<u64>,
}

/// Explicit local synthesis and speaker selection for a screen-free session.
#[derive(Debug, Default, Args)]
pub(crate) struct BirthSpeechOptions {
    /// Speak through one selected, currently discovered ALSA speaker.
    #[arg(long, requires_all = ["speaker_card", "speaker_device", "screen_free_voice"])]
    pub(crate) speak: bool,
    /// Installed Piper package directory containing the Ryan ONNX model and configuration.
    #[arg(long, group = "screen_free_voice", requires_all = ["speak", "ryan_python"], conflicts_with_all = ["speech_executable", "speech_data", "speech_engine", "speech_voice", "speech_language_coverage"])]
    pub(crate) ryan_runtime: Option<PathBuf>,
    /// Exact Python interpreter for the selected Piper installation.
    #[arg(long, requires = "ryan_runtime")]
    pub(crate) ryan_python: Option<PathBuf>,
    /// ALSA card ID from `conduit body speech-options`.
    #[arg(long, requires = "speak")]
    pub(crate) speaker_card: Option<String>,
    /// ALSA device number on the selected card.
    #[arg(long, requires = "speak")]
    pub(crate) speaker_device: Option<u16>,
    /// Exact installed eSpeak NG executable.
    #[arg(long, group = "screen_free_voice", requires_all = ["speak", "speech_data", "speech_engine", "speech_language_coverage"])]
    pub(crate) speech_executable: Option<PathBuf>,
    /// Exact installed espeak-ng-data directory.
    #[arg(long, requires = "speak")]
    pub(crate) speech_data: Option<PathBuf>,
    /// Exact eSpeak NG engine library and any same-directory dependencies.
    #[arg(long, requires = "speak", num_args = 1..)]
    pub(crate) speech_engine: Vec<PathBuf>,
    /// Voice within the selected installed data tree (default: en-us).
    #[arg(long, requires = "speak")]
    pub(crate) speech_voice: Option<String>,
    /// Native LanguageCoverage for the exact provider. Direct Ryan defaults to its reviewed English mapping.
    #[arg(long, requires = "speak")]
    pub(crate) speech_language_coverage: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    #[derive(Parser)]
    struct SelectionCommand {
        #[command(flatten)]
        speech: InstalledSpeechOptions,
    }
    #[derive(Parser)]
    struct ScreenFreeCommand {
        #[command(flatten)]
        speech: BirthSpeechOptions,
    }

    #[test]
    fn installed_ryan_selects_one_artifact_provider() {
        let args = [
            "conduit",
            "--selected-ryan-artifact-speech",
            "--speech-executable",
            "/runtime/python",
            "--speech-data",
            "/runtime/piper",
            "--speech-language-coverage",
            "/runtime/coverage.native",
        ];
        assert!(
            SelectionCommand::try_parse_from(args)
                .unwrap()
                .speech
                .selected_ryan_artifact_speech
        );
        assert!(SelectionCommand::try_parse_from(
            args.into_iter()
                .chain(["--speech-engine", "/espeak/engine"]),
        )
        .is_err());
    }

    #[test]
    fn installed_ryan_direct_requires_the_exact_speaker() {
        let args = [
            "conduit",
            "--selected-ryan-speech",
            "--speech-executable",
            "/runtime/python",
            "--speech-data",
            "/runtime/piper",
            "--speech-language-coverage",
            "/runtime/coverage.native",
        ];
        assert!(SelectionCommand::try_parse_from(args).is_err());
        let with_speaker =
            args.into_iter()
                .chain(["--speaker-card", "Device", "--speaker-device", "0"]);
        assert!(
            SelectionCommand::try_parse_from(with_speaker)
                .unwrap()
                .speech
                .selected_ryan_speech
        );
    }

    #[test]
    fn ryan_requires_a_speaker_and_excludes_other_providers() {
        let arguments = [
            "screen-free",
            "--speak",
            "--speaker-card",
            "PCH",
            "--speaker-device",
            "0",
            "--ryan-runtime",
            "/voice",
            "--ryan-python",
            "/usr/bin/python3",
        ];
        assert!(ScreenFreeCommand::try_parse_from(arguments)
            .unwrap()
            .speech
            .ryan_runtime
            .is_some());
        assert!(ScreenFreeCommand::try_parse_from(&arguments[..8]).is_err());
        assert!(ScreenFreeCommand::try_parse_from(
            arguments
                .into_iter()
                .chain(["--speech-executable", "/usr/bin/espeak-ng"])
        )
        .is_err());
    }

    #[test]
    fn artifact_speech_requires_provider_without_inventing_speaker() {
        let provider = [
            "--speech-executable",
            "/bin/espeak-ng",
            "--speech-data",
            "/data",
            "--speech-engine",
            "/lib/engine.so",
            "--speech-language-coverage",
            "coverage.native",
        ];
        let parse = |flags: &[&str]| {
            SelectionCommand::try_parse_from(
                std::iter::once("selection")
                    .chain(flags.iter().copied())
                    .chain(provider),
            )
        };
        let selected = parse(&["--selected-artifact-speech"]).unwrap().speech;
        assert!(selected.selected_artifact_speech);
        assert!(!selected.selected_speech);
        assert!(selected.speaker_card.is_none());
        assert!(selected.speaker_device.is_none());
        for flags in [
            vec![],
            vec!["--selected-speech"],
            vec!["--selected-artifact-speech", "--selected-speech"],
            vec!["--selected-artifact-speech", "--without-selected-speech"],
            vec!["--selected-artifact-speech", "--speaker-card", "card"],
        ] {
            assert!(parse(&flags).is_err(), "{flags:?}");
        }
        assert!(
            SelectionCommand::try_parse_from(["selection", "--selected-artifact-speech"]).is_err()
        );
        assert!(SelectionCommand::try_parse_from(["selection"]).is_ok());
    }
    #[test]
    fn artifact_retention_cli_requires_selection_and_both_bounds() {
        let base = [
            "selection",
            "--selected-artifact-speech",
            "--speech-executable",
            "/bin/espeak-ng",
            "--speech-data",
            "/data",
            "--speech-engine",
            "/lib/engine.so",
            "--speech-language-coverage",
            "coverage.native",
        ];
        let selected = SelectionCommand::try_parse_from(base.into_iter().chain([
            "--speech-artifact-maximum-artifacts",
            "128",
            "--speech-artifact-maximum-bytes",
            "800000000",
        ]))
        .unwrap()
        .speech;
        assert_eq!(selected.speech_artifact_maximum_artifacts, Some(128));
        assert_eq!(selected.speech_artifact_maximum_bytes, Some(800_000_000));
        assert!(SelectionCommand::try_parse_from(
            base.into_iter()
                .chain(["--speech-artifact-maximum-artifacts", "128"])
        )
        .is_err());
        assert!(SelectionCommand::try_parse_from([
            "selection",
            "--speech-artifact-maximum-artifacts",
            "128",
            "--speech-artifact-maximum-bytes",
            "800000000"
        ])
        .is_err());
        assert!(SelectionCommand::try_parse_from(base.into_iter().chain([
            "--speech-artifact-maximum-artifacts",
            "-1",
            "--speech-artifact-maximum-bytes",
            "800000000"
        ]))
        .is_err());
    }
}
