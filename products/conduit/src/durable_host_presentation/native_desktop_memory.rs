//! Closed managed model/Scene policy; transport, SDL and fixed Base stores are
//! separately selected. All shapes must belong to the exact preflighted bytes
//! subsequently decoded, including the native Plan family fence.
use conduit_face::{
    json_model_preflight::{face_model_preparation_bytes, JsonModelShape},
    Face, MaskShow, PlannedMaskPlot, RemoteOwnerMaskRouteSeal,
};
use conduit_plan_lowering::{
    fragment_set::{lower_local_fragment_set_layout_from_plans, FragmentSetBounds},
    lowering::{KernelStorageProfile, FIXED_KERNEL_STORAGE_PORTS_PER_NODE},
};
use conduitos::native_face_scene::NativeFaceScene;
use std::mem::size_of;

pub(in crate::durable_host) struct NativeDesktopMemory;
fn sum(values: impl IntoIterator<Item = usize>) -> Result<usize, String> {
    values.into_iter().try_fold(0usize, |n, v| {
        n.checked_add(v)
            .ok_or_else(|| "native managed memory overflow".into())
    })
}
fn times(n: usize, copies: usize) -> Result<usize, String> {
    n.checked_mul(copies)
        .ok_or_else(|| "native managed memory overflow".into())
}
fn face_bytes(shape: JsonModelShape) -> Result<usize, String> {
    face_model_preparation_bytes(shape).ok_or_else(|| "native Face model memory overflow".into())
}
fn plan_bytes(shape: JsonModelShape) -> Result<usize, String> {
    PlannedMaskPlot::json_plan_model_preparation_bytes(shape)
        .ok_or_else(|| "native Plan model memory overflow".into())
}
// A canonical serializer can escape every source string byte into six bytes.
// Every object field may be a20-digit integer; scalar arrays are independently
// counted. Punctuation and quote pairs are charged per field/array element.
fn json_bytes(s: JsonModelShape) -> Result<usize, String> {
    sum([
        times(s.string_source_bytes, 6)?,
        times(s.objects, 2)?,
        times(s.arrays, 2)?,
        times(s.object_fields, 24)?,
        times(s.object_or_string_array_elements, 4)?,
        times(s.numeric_array_elements, 22)?,
    ])
}
// MaskShow owns 23 strings before Signs (including two PlotIdentity triples).
// Each Sign owns ten. Native metadata clones individual Face and expanded
// Mask Plan strings. Locally generated identities are fixed digests or
// bounded target/Sign names, so no field needs the whole string inventory.
fn show_metadata(face: JsonModelShape, plan: JsonModelShape) -> Result<usize, String> {
    let longest = face
        .largest_string_source_bytes
        .max(plan.largest_string_source_bytes)
        .max(conduit_face::MAX_FACE_ID_BYTES)
        .max(conduit_face::MAX_MANIFESTATION_TARGET_BYTES);
    sum([
        size_of::<MaskShow>(),
        times(longest, 23 + 3 * 10)?,
        (2 * 3 + 4) * size_of::<conduit_face::ManifestationSign>(),
    ])
}
impl NativeDesktopMemory {
    /// One decoded Snapshot plus its acknowledged Show, which owns a second
    /// Plan. Route shape includes compressed metadata; expanded Plan is charged
    /// separately. The Plan largest-cell inventory also bounds plain route IDs,
    /// host Bases and admitted Lines. Construction labels are accounted as Text.
    pub(in crate::durable_host) fn model_bytes(
        face: JsonModelShape,
        route: JsonModelShape,
        plan: JsonModelShape,
    ) -> Result<usize, String> {
        sum([
            face_bytes(face)?,
            times(plan_bytes(route)?, 2)?,
            times(plan_bytes(plan)?, 2)?,
            show_metadata(face, plan)?,
            size_of::<RemoteOwnerMaskRouteSeal>(),
            PlannedMaskPlot::json_wire_preparation_bytes(),
        ])
    }

    /// Additional owners above the separately retained decoded model. Shapes
    /// must describe that exact model, before any semantic mutation.
    pub(in crate::durable_host) fn presentation_bytes(
        face: &Face,
        planned: &PlannedMaskPlot,
        (width, height): (u16, u16),
        picture_frame: bool,
        localized_weather: bool,
        face_shape: JsonModelShape,
        plan_shape: JsonModelShape,
    ) -> Result<(usize, usize), String> {
        let scene = if picture_frame {
            NativeFaceScene::picture_frame_preparation_memory(
                face,
                width,
                height,
                localized_weather,
            )
        } else {
            NativeFaceScene::default_preparation_memory(face, width, height)
        }
        .map_err(|e| e.code().to_string())?;
        let f = face_bytes(face_shape)?;
        let mask = &planned.mask;
        let mut mask_bytes = sum([
            size_of::<conduit_face::MaskPlot>(),
            mask.plot_name.len(),
            mask.plot_identity.source_document_id.0.len(),
            mask.plot_identity.checked_plot_id.0.len(),
            mask.plot_identity.expanded_plot_id.0.len(),
        ])?;
        for boundary in [
            &mask.face_input,
            &mask.interaction_output,
            &mask.show_output,
        ] {
            mask_bytes = sum([
                mask_bytes,
                boundary.front_port_id.0.len(),
                boundary.gear_id.0.len(),
                boundary.gear_port_id.0.len(),
            ])?;
        }
        let p = sum([plan_bytes(plan_shape)?, mask_bytes])?;
        let show = show_metadata(face_shape, plan_shape)?;
        let lowering = lower_local_fragment_set_layout_from_plans(
            &[&planned.plan],
            KernelStorageProfile::new(FIXED_KERNEL_STORAGE_PORTS_PER_NODE)
                .map_err(|_| "native kernel memory profile")?,
            FragmentSetBounds {
                fragments: 1,
                nodes: 4,
                // The borrowed lowering also counts the local Show resource Cord.
                cords: 7,
                queue_slots: u16::MAX,
                value_bytes: u32::MAX,
                sign_items: 96,
                sign_bytes: u32::MAX,
            },
        )
        .map_err(|e| format!("native lowering memory profile:{e:?}"))?;
        // Pending Face serializer, Show serializer and local output overlap.
        // Vec moving growth keeps old and new allocations until relocation.
        let serializer = sum([
            times(json_bytes(face_shape)?, 3)?,
            times(json_bytes(plan_shape)?, 3)?,
            times(show, 3)?,
            PlannedMaskPlot::json_wire_preparation_bytes(),
        ])?;
        // Scene Face + renderer Face survive; the factory/scene-factory handoff
        // temporarily holds a third. Three Plan/Show owners cover prepared,
        // completed and repaint transitions while prior Show is retained.
        let retained = sum([
            scene.retained_bytes,
            times(f, 2)?,
            times(p, 3)?,
            times(show, 3)?,
            serializer,
            Self::retirement_bytes(planned)?,
        ])?;
        let peak = sum([
            retained,
            f,
            scene.preparation_peak_bytes,
            lowering.peak_owned_bytes,
        ])?;
        Ok((peak, retained))
    }

    /// Sign entries and remote lifecycle storage are inline in FixedSignLog.
    /// Only receipt IDs and the boxed evidence owner need extra heap residence.
    pub(in crate::durable_host) fn retirement_bytes(
        planned: &PlannedMaskPlot,
    ) -> Result<usize, String> {
        let ids = planned.plan.plan_id.0.len();
        sum([
            size_of::<conduitos::product_bases::RetiredNativeMaskEvidence>(),
            ids,
            ids,
            20 + "native-mask-play/".len(),
            // Face/Show IDs use the Face fence; Base/surface IDs conservatively
            // use the entire checked expanded-Plan wire ceiling each.
            2 * conduit_face::MAX_FACE_ID_BYTES + 2 * 256 * 1024,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shape_arithmetic_refuses_overflow() {
        assert!(NativeDesktopMemory::model_bytes(
            JsonModelShape::default(),
            JsonModelShape::default(),
            JsonModelShape::default()
        )
        .is_ok());
        assert!(NativeDesktopMemory::model_bytes(
            JsonModelShape {
                string_source_bytes: usize::MAX,
                ..Default::default()
            },
            JsonModelShape::default(),
            JsonModelShape::default()
        )
        .is_err());
    }
}
