//! Commands, outcomes, and refusals for the mechanical Face reader.

use conduit_face::{
    Face, FaceCursor, FaceInteraction, FaceInteractionRefusal, FaceNavigation, FaceProjection,
    FaceReadingRefusal, FaceRole, FaceUtterancePlanError, ManifestationLifecycle, MaskShow,
};

use super::SpokenTurnReceipt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderProjection {
    pub speech: ProjectionSpeech,
    pub navigation: FaceNavigation,
    pub projection: FaceProjection,
    pub cursor: FaceCursor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionSpeech {
    Exact,
    Graph,
    CivilMinute,
    BodyName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReaderCommand {
    Help,
    /// Give the same concise Face-derived opening as the direct spoken Mask.
    Summary,
    ReadAll,
    ReadProjection(Box<ReaderProjection>),
    /// Read the currently primary Item subjects without selected-detail spill.
    ReadCurrentItems,
    /// Speak primary clauses of the requested role on the acknowledged Face.
    ReadRole(FaceRole),
    ReadCurrentTime,
    ReadBodyName,
    /// Begin a finite page of primary items from the current Face.
    ReadItemPage,
    /// Continue that exact Face selection; refuse after a revision change.
    MoreItems,
    Next,
    Previous,
    Repeat,
    NextSubject,
    PreviousSubject,
    NextAction,
    PreviousAction,
    NextRole(FaceRole),
    PreviousRole(FaceRole),
    FocusSubject(String),
    /// Move to an action offered by this exact Face without invoking it.
    FocusAction(String),
    Stop,
    /// Set one complete typed value on the action currently in focus.
    Edit {
        argument: String,
        value: Vec<u8>,
    },
    Activate,
}

impl ReaderCommand {
    /// Resolve an explicit English request for a semantic reading. Other
    /// questions continue through the Body's offered conversation action.
    pub fn requested_reading(text: &str) -> Option<Self> {
        let request = text.trim().trim_end_matches(['?', '.', '!']).trim_end();
        let request = match request.get(..6) {
            Some(prefix) if prefix.eq_ignore_ascii_case("please") => {
                let tail = &request[6..];
                if tail.starts_with(|character: char| character.is_whitespace() || character == ',')
                {
                    tail.trim_start_matches(|character: char| {
                        character.is_whitespace() || character == ','
                    })
                } else {
                    request
                }
            }
            _ => request,
        };
        let request = match request
            .rsplit_once(|character: char| character.is_whitespace() || character == ',')
        {
            Some((head, suffix)) if suffix.eq_ignore_ascii_case("please") => head
                .trim_end_matches(|character: char| character.is_whitespace() || character == ','),
            _ => request,
        };
        if request.eq_ignore_ascii_case("read the clock") {
            return Some(Self::ReadRole(FaceRole::Semantic(conduit_core::kind_id(
                "time/civil-observation",
            ))));
        }
        if [
            "what is your name",
            "what's your name",
            "what’s your name",
            "what is your full name",
            "what's your full name",
            "what’s your full name",
        ]
        .iter()
        .any(|phrase| request.eq_ignore_ascii_case(phrase))
        {
            return Some(Self::ReadBodyName);
        }
        [
            "what time is it",
            "what time is it now",
            "what time is it right now",
            "what is the current time",
            "what is the time",
            "what's the time",
            "what’s the time",
            "what's the current time",
            "what’s the current time",
            "can you tell me the time",
            "could you tell me the time",
            "tell me the time",
            "what time is it here",
        ]
        .iter()
        .any(|phrase| request.eq_ignore_ascii_case(phrase))
        .then_some(Self::ReadCurrentTime)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpokenFaceRefusal {
    InvalidFace(FaceUtterancePlanError),
    StaleFace,
    StaleShow,
    UnavailableShow,
    EmptyFace,
    NoActionInFocus,
    UnknownSubject,
    UnknownAction,
    UnknownArgument,
    UnsupportedValueKind,
    InvalidValue,
    VoiceBound,
    SpeechPressure,
    SpeechReceipt,
    Interaction(FaceInteractionRefusal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderResult {
    pub interaction: Option<FaceInteraction>,
    pub reading: bool,
    pub focused_clause: usize,
    pub cancel_stream_identity: Option<String>,
    pub interrupted: Option<SpokenTurnReceipt>,
}

/// A deterministic text readout for an attached screen reader or terminal.
/// No synthesis, audio output, or spoken Show completion is implied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpokenTextReadout {
    pub face_id: String,
    pub face_revision: u64,
    pub show_id: String,
    pub clauses: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) enum Reading {
    Clauses {
        current: Option<usize>,
        offset: usize,
        speech: ProjectionSpeech,
    },
    Message {
        text: String,
        offset: usize,
    },
}

pub(super) fn reading_refusal(refusal: FaceReadingRefusal) -> SpokenFaceRefusal {
    match refusal {
        FaceReadingRefusal::InvalidFace(error) => SpokenFaceRefusal::InvalidFace(error),
        FaceReadingRefusal::EmptyFace => SpokenFaceRefusal::EmptyFace,
        FaceReadingRefusal::StaleFace => SpokenFaceRefusal::StaleFace,
        FaceReadingRefusal::UnknownAction => SpokenFaceRefusal::UnknownAction,
        FaceReadingRefusal::UnknownSubject => SpokenFaceRefusal::UnknownSubject,
        FaceReadingRefusal::InvalidProjection => SpokenFaceRefusal::InvalidValue,
    }
}

pub(super) fn check_show(face: &Face, show: &MaskShow) -> Result<(), SpokenFaceRefusal> {
    show.validate(face)
        .map_err(|_| SpokenFaceRefusal::StaleShow)?;
    if show.show.lifecycle != ManifestationLifecycle::Available {
        return Err(SpokenFaceRefusal::UnavailableShow);
    }
    Ok(())
}

#[cfg(test)]
mod request_tests {
    use super::ReaderCommand;

    #[test]
    fn polite_local_clock_questions_keep_the_same_semantic_reading() {
        for request in [
            "Please tell me the time.",
            "PLEASE, what time is it here?",
            "What time is it !",
            "What time is it right now, please?",
            "Tell me the time please.",
        ] {
            assert_eq!(
                ReaderCommand::requested_reading(request),
                Some(ReaderCommand::ReadCurrentTime)
            );
        }
        for request in [
            "Please don't tell me the time.",
            "Please tell me the time in Tokyo.",
            "What time is it in Tokyo, please?",
            "pleasetell me the time",
        ] {
            assert_eq!(ReaderCommand::requested_reading(request), None);
        }
    }
}
