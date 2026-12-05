//! Prepared browser backing for the composed Ambient Home observation.
use super::{observation::PreparedObservation, CivilClockReply};
use crate::browser_wallpaper::BrowserWallpaperObservation;
use conduit_core::validate_canonical_structured_value as canonical;
use conduit_semantic_catalog::PreparedAmbientHomeComposition;

pub(crate) struct PreparedHomeObservation {
    clock: PreparedObservation,
    wallpaper: BrowserWallpaperObservation,
    home: PreparedAmbientHomeComposition,
}

impl PreparedHomeObservation {
    pub(crate) fn prepare(timezone: String, wallpaper: &[u8]) -> Result<Self, String> {
        let types = conduit_semantic_catalog::prepare_ambient_display_types()?;
        Ok(Self {
            clock: PreparedObservation::prepare(timezone)?,
            wallpaper: BrowserWallpaperObservation::prepare(wallpaper)?,
            home: PreparedAmbientHomeComposition::prepare(&types)?,
        })
    }

    pub(crate) fn prepared_heap_bytes(&self) -> usize {
        self.clock.prepared_heap_bytes()
            + self.wallpaper.prepared_heap_bytes()
            + self.home.prepared_heap_bytes()
    }

    pub(crate) fn encoded(&self) -> &[u8] {
        self.home.encoded()
    }

    pub(crate) fn compose(&mut self, reply: CivilClockReply<'_>) -> Result<&[u8], String> {
        let instant = reply.observed_at_unix_ms;
        let clock = canonical(self.clock.compose(reply)?).map_err(debug_error)?;
        let wallpaper = canonical(self.wallpaper.observe_at(instant)).map_err(debug_error)?;
        self.home.compose(clock, wallpaper).map_err(debug_error)
    }
}

fn debug_error(error: impl std::fmt::Debug) -> String {
    format!("browser Home observation: {error:?}")
}

#[test]
fn one_browser_sample_composes_clock_and_truthful_wallpaper_absence() {
    use conduit_face::FaceContributionBasis;

    let mut prepared = PreparedHomeObservation::prepare(
        "America/Los_Angeles".into(),
        br#"{"reason":"provider-unavailable"}"#,
    )
    .unwrap();
    let backing = prepared.prepared_heap_bytes();
    assert!(backing >= conduit_semantic_catalog::AMBIENT_HOME_OBSERVATION_BYTES as usize);
    let basis = FaceContributionBasis {
        checked_plot_id: "plot/ambient-home".into(),
        plan_id: "plan/ambient-home".into(),
        active_play_id: "play/ambient-home".into(),
        required_interaction_context: None,
    };
    let projector = conduit_semantic_catalog::PreparedAmbientFaces::prepare().unwrap();
    let mut names = Vec::new();
    for elapsed_seconds in [0, 1] {
        let local_time = if elapsed_seconds == 0 {
            "01:00:00"
        } else {
            "01:00:01"
        };
        let instant = 1_793_523_600_876 + elapsed_seconds * 1_000;
        let bytes = prepared
            .compose(CivilClockReply {
                observed_at_unix_ms: instant,
                utc_offset_minutes: -480,
                local_date: "2026-11-01",
                local_time,
            })
            .unwrap();
        let canonical_home = canonical(bytes).unwrap();
        let clock = canonical_home
            .record_field("clock_weather")
            .unwrap()
            .unwrap();
        assert_eq!(
            clock
                .record_field("observed_at_unix_ms")
                .unwrap()
                .unwrap()
                .primitive_bytes("value/u64")
                .unwrap(),
            &instant.to_le_bytes()
        );
        let wallpaper = canonical_home.record_field("wallpaper").unwrap().unwrap();
        assert_eq!(wallpaper.variant_tag().unwrap(), "unavailable");
        let face = projector
            .home_canonical_observation(basis.clone(), bytes)
            .unwrap();
        names.push(
            face.subjects
                .into_iter()
                .map(|subject| subject.identity)
                .collect::<Vec<_>>(),
        );
        assert_eq!(prepared.prepared_heap_bytes(), backing);
    }
    assert_eq!(names[0], names[1]);
}
