//! Bounded Tour ABI effects, receipts, and manifestation decoding.

use crate::source_interaction::SourceInteractionEvidence;
use conduit_core::{FaceIdentity, SignIdentity};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct IndicatorSegment {
    pub(super) level: bool,
    pub(super) units: u8,
}

#[derive(Debug, Serialize)]
pub(super) struct TourEffect {
    pub(super) schema: &'static str,
    pub(super) effect_kind: &'static str,
    pub(super) source_document_id: String,
    pub(super) checked_plot_id: String,
    pub(super) expanded_plot_id: String,
    pub(super) plan_id: String,
    pub(super) fragment_id: String,
    pub(super) active_play_id: String,
    pub(super) face_id: String,
    pub(super) placement_id: String,
    pub(super) host_id: String,
    pub(super) boot_id: String,
    pub(super) face_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) data_label: Option<String>,
    /// An authored semantic insertion point at the end of the current text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) insertion_caret: Option<bool>,
    pub(super) observation_sequence: u32,
    pub(super) realization: &'static str,
    pub(super) expanded_gears: Vec<TourGearEvidence>,
    pub(super) realization_backs: Vec<TourBackEvidence>,
    pub(super) unit_millis: u16,
    pub(super) segments: Vec<IndicatorSegment>,
    pub(super) text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) local_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) application_view: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) wallpaper:
        Option<crate::installed_browser::ambient_wallpaper_face::WallpaperPresentation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) source_interaction: Option<SourceInteractionEvidence>,
}

#[derive(Debug, Serialize)]
pub(super) struct TourTimerEffect {
    pub(super) schema: &'static str,
    pub(super) effect_kind: &'static str,
    pub(super) source_document_id: String,
    pub(super) checked_plot_id: String,
    pub(super) expanded_plot_id: String,
    pub(super) plan_id: String,
    pub(super) fragment_id: String,
    pub(super) active_play_id: String,
    pub(super) placement_id: String,
    pub(super) host_id: String,
    pub(super) boot_id: String,
    pub(super) request_sequence: u32,
    pub(super) duration_millis: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) source_interaction: Option<SourceInteractionEvidence>,
}

#[derive(Debug, Serialize)]
pub(super) struct TourKeyEventEffect {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) editor: Option<crate::installed_browser::text_editor::EditorDocument>,
    pub(super) schema: &'static str,
    pub(super) effect_kind: &'static str,
    pub(super) source_document_id: String,
    pub(super) checked_plot_id: String,
    pub(super) expanded_plot_id: String,
    pub(super) plan_id: String,
    pub(super) fragment_id: String,
    pub(super) active_play_id: String,
    pub(super) placement_id: String,
    pub(super) host_id: String,
    pub(super) boot_id: String,
    pub(super) request_sequence: u32,
    pub(super) maximum_output_bytes: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) source_interaction: Option<SourceInteractionEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) choice: Option<crate::installed_browser::saved_choice::SavedChoiceConfiguration>,
}

#[derive(Debug, Serialize)]
pub(super) struct TourButtonTransitionEffect {
    pub(super) schema: &'static str,
    pub(super) effect_kind: &'static str,
    pub(super) source_document_id: String,
    pub(super) checked_plot_id: String,
    pub(super) expanded_plot_id: String,
    pub(super) plan_id: String,
    pub(super) fragment_id: String,
    pub(super) active_play_id: String,
    pub(super) placement_id: String,
    pub(super) host_id: String,
    pub(super) boot_id: String,
    pub(super) request_sequence: u32,
    pub(super) maximum_output_bytes: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) source_interaction: Option<SourceInteractionEvidence>,
}

mod host_effect;
pub(super) use host_effect::{DocumentEffect, TourAudioIoEffect, TourHostEffect};

#[derive(Clone, Debug, Serialize)]
pub(super) struct TourGearEvidence {
    pub(super) gear_id: String,
    pub(super) kind_id: String,
    pub(super) implementation_id: String,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct TourBackEvidence {
    pub(super) invocation_path: String,
    pub(super) kind_id: String,
    pub(super) checked_plot_id: String,
}

#[derive(Debug, Serialize)]
pub(super) struct TourReceipt {
    pub(super) schema: &'static str,
    pub(super) disposition: &'static str,
    pub(super) active_play_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) face_id: Option<String>,
    pub(super) terminal_sign_id: String,
    pub(super) timer_completions: u32,
    pub(super) manifestation_completions: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) kernel_signs: Option<super::session_signs::KernelSignEvidence>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(super) enum TourProgress {
    Cancellation {
        schema: &'static str,
        effect_kind: &'static str,
        active_play_id: String,
        placement_id: String,
        request_sequence: u32,
    },
    Effect(Box<TourHostEffect>),
    Receipt(Box<TourReceipt>),
    Waiting {
        schema: &'static str,
        disposition: &'static str,
        active_play_id: String,
        pending_effects: usize,
        timer_completions: u32,
        manifestation_completions: u32,
    },
}

#[derive(Debug, Serialize)]
pub(crate) struct TourRefusal {
    pub(super) schema: &'static str,
    pub(super) disposition: &'static str,
    pub(super) category: &'static str,
    pub(super) message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) rejections: Vec<conduit_body::WakeRejectionEvidence>,
}

pub(crate) fn refusal(message: String) -> TourRefusal {
    let category = if message.contains("finite browser execution envelope")
        || message.contains("limit")
        || message.contains("Limit")
        || message.contains("bound")
        || message.contains("exceed")
        || message.contains("maximum")
        || message.contains("capacity")
    {
        "browser-bound"
    } else if message.starts_with("parse ") || message.starts_with("check ") {
        "type-or-source"
    } else if message.starts_with("expand recursive ") {
        "recursive-expansion"
    } else if message.starts_with("expand ") {
        "type-or-source"
    } else if message.starts_with("place ") {
        "missing-implementation-or-placement"
    } else if message.contains("authority") || message.contains("Authority") {
        "authority"
    } else if message.contains("resource") || message.contains("Resource") {
        "resource"
    } else {
        "planning-or-preparation"
    };
    TourRefusal {
        schema: "conduit.tour/refusal@1",
        disposition: "refused-before-play",
        category,
        message,
        rejections: Vec::new(),
    }
}

pub(crate) fn refusal_with_rejections(
    message: String,
    rejections: Vec<conduit_body::WakeRejectionEvidence>,
) -> TourRefusal {
    let mut refusal = refusal(message);
    refusal.rejections = rejections;
    refusal
}

pub(super) fn receipt(
    disposition: &'static str,
    active_play_id: &conduit_core::ActivePlayId,
    face: Option<&FaceIdentity>,
    sign: &SignIdentity,
    timer_completions: u32,
    manifestation_completions: u32,
) -> TourReceipt {
    TourReceipt {
        schema: "conduit.tour/manifestation-receipt@3",
        disposition,
        active_play_id: active_play_id.as_str().into(),
        face_id: face.map(|identity| identity.face_id.as_str().into()),
        terminal_sign_id: sign.sign_id.as_str().into(),
        timer_completions,
        manifestation_completions,
        kernel_signs: None,
    }
}

#[derive(Debug, Serialize)]
pub(super) struct SnapshotEffect {
    pub schema: &'static str,
    pub effect_kind: &'static str,
    pub source_document_id: String,
    pub checked_plot_id: String,
    pub expanded_plot_id: String,
    pub plan_id: String,
    pub fragment_id: String,
    pub active_play_id: String,
    pub placement_id: String,
    pub host_id: String,
    pub boot_id: String,
    pub request_sequence: u32,
    pub key: String,
    pub record: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_interaction: Option<SourceInteractionEvidence>,
}
