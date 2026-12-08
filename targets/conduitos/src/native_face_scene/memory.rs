//! Requested heap for the admitted flat and Picture Frame Structure readers.
//! Face ownership, Mask Plan/Show ownership, serializers, lowering, fixed kernel
//! and raster stores are separate. This is not allocator metadata or RSS.
use super::*;
use conduit_face::{
    FaceCompositionKind, FaceCompositionRelation, FacePropertyValue, FaceRole, FaceUtteranceClause,
};
use core::mem::size_of;
#[path = "memory/contracts.rs"]
mod contracts;
#[path = "memory/graph.rs"]
mod graph;
#[path = "memory/provenance.rs"]
mod provenance;
#[path = "memory/text.rs"]
mod text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSceneMemory {
    /// Scene-owned rows/text, local notice and runtime frame/input workspace.
    pub retained_bytes: usize,
    /// Additional preparation high water including temporary utterance/document owners.
    pub preparation_peak_bytes: usize,
    /// Included in both fields; two pages may coexist during stitched drawing.
    pub frame_scratch_bytes: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeSceneMemoryRefusal {
    Unsupported,
    Overflow,
    Extent,
}
impl NativeSceneMemoryRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unsupported => "native-scene-memory-profile-unsupported",
            Self::Overflow => "native-scene-memory-overflow",
            Self::Extent => "native-scene-memory-extent",
        }
    }
}
type Result<T> = core::result::Result<T, NativeSceneMemoryRefusal>;
fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b).ok_or(NativeSceneMemoryRefusal::Overflow)
}
fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b).ok_or(NativeSceneMemoryRefusal::Overflow)
}
fn sum(values: impl IntoIterator<Item = usize>) -> Result<usize> {
    values.into_iter().try_fold(0, add)
}
// Pinned alloc Vec growth: at most doubling plus the minimum initial allocation.
// Three lengths include the old allocation during a moving reallocation.
fn vector_peak<T>(items: usize) -> Result<usize> {
    mul(add(mul(items, 3)?, 8)?, size_of::<T>())
}
fn vector_retained<T>(items: usize) -> Result<usize> {
    mul(add(mul(items, 2)?, 4)?, size_of::<T>())
}
fn string_capacity(bytes: usize, strings: usize) -> Result<usize> {
    add(mul(bytes, 2)?, mul(strings, 8)?)
}

impl NativeFaceScene {
    /// Memory for the built-in Picture Frame, including viewer-local weather
    /// wording when a regional temperature preference was selected.
    pub fn picture_frame_preparation_memory(
        face: &Face,
        width: u16,
        height: u16,
        localized_weather: bool,
    ) -> Result<NativeSceneMemory> {
        let mut scene =
            Self::reader_preparation_memory(face, width, height, localized_weather, true)?;
        // Date, time and weather Strings plus the immutable image key. Overlay
        // text uses the graphics text ceiling, including the weather fallback.
        let overlay = sum([
            string_capacity(3 * conduit_face::MAX_GRAPHICS_TEXT_BYTES, 3)?,
            2 * conduit_face::MAX_FACE_ID_BYTES,
        ])?;
        scene.retained_bytes = add(scene.retained_bytes, overlay)?;
        // The selected reader prepares its document directly. Picture Frame
        // compositions can partition controls into a second primary layout
        // and extend existing rows, so keep the extra allowance for that case.
        let layouts = if face.composition.is_empty() { 1 } else { 2 };
        scene.preparation_peak_bytes = sum([
            mul(scene.preparation_peak_bytes, layouts)?,
            mul(conduit_face::MAX_LOOK_BYTES, 8)?,
            overlay,
        ])?;
        Ok(scene)
    }

    /// Allocation-free admission input for `prepare_with_input` at default100%
    /// Editorial metrics. No configured recipe/Look, graph, quantity-series,
    /// argument drafts or generated contract formatter is admitted by this receipt.
    /// Content references remain readable metadata; the default Scene has no
    /// PicturePage and this receipt grants no image pixel access.
    pub fn default_preparation_memory(
        face: &Face,
        width: u16,
        height: u16,
    ) -> Result<NativeSceneMemory> {
        Self::reader_preparation_memory(face, width, height, false, false)
    }

    fn reader_preparation_memory(
        face: &Face,
        width: u16,
        height: u16,
        localized_weather: bool,
        picture_frame: bool,
    ) -> Result<NativeSceneMemory> {
        if width < 320 || height < 240 || width > 16_384 || height > 16_384 {
            return Err(NativeSceneMemoryRefusal::Extent);
        }
        // The standard Ambient Home contributes at most two rhetorical
        // relations. They affect reading order and Details only. The fixed
        // Picture Frame never realizes a configured component layout.
        if (!picture_frame && !face.composition.is_empty())
            || face.composition.len() > 2
            || face.composition.iter().any(|relation| {
                !matches!(
                    relation.kind,
                    FaceCompositionKind::Subordinate | FaceCompositionKind::Associate
                )
            })
        {
            return Err(NativeSceneMemoryRefusal::Unsupported);
        }
        let structure = picture_frame && graph::has_subjects(face);
        if !cfg!(target_has_atomic = "ptr")
            || (!structure && graph::has_subjects(face))
            || face.subjects.iter().any(|s|
                matches!(&s.role, FaceRole::Semantic(k) if k.as_str()==conduit_face::QUANTITY_SERIES_ROLE))
            || face.properties.iter().any(|p| match &p.value {
                FacePropertyValue::ValueContract(_) => !structure,
                FacePropertyValue::TypedValue{contract,..} => !contract.constraints.is_empty()
                    || matches!(conduit_core::primitive_info_kind(contract.value_kind.as_str()),
                        Some(conduit_core::PrimitiveInfoKind::MathematicalValue|conduit_core::PrimitiveInfoKind::MathematicalAngle)),
                _=>false,
            }) {
            return Err(NativeSceneMemoryRefusal::Unsupported);
        }
        let counts = text::census(face, localized_weather, structure)?;
        let graph = graph::census(face)?;
        let detail_bytes = add(counts.detail_bytes, graph.detail_bytes)?;
        if detail_bytes > layout::MAX_DOCUMENT_BYTES {
            return Err(NativeSceneMemoryRefusal::Unsupported);
        }
        let primary_rows = counts.primary_bytes.min(layout::MAX_ROWS);
        let detail_rows = detail_bytes.min(layout::MAX_ROWS);
        let row_text = add(counts.primary_bytes, detail_bytes)?;
        let rows = sum([
            vector_retained::<layout::Row>(primary_rows)?,
            vector_retained::<layout::Row>(detail_rows)?,
            row_text,
        ])?;
        // Default frame has a twenty-hit Vec, a two-usize page marker and a
        // bounded footer/notice String. GraphicsScene's48 commands are inline.
        let one_frame = sum([
            mul(layout::MAX_PAGE_ROWS, size_of::<FaceHit<'static>>())?,
            string_capacity(2 * 20 + " / ".len(), 1)?,
            string_capacity(conduit_face::MAX_GRAPHICS_TEXT_BYTES, 1)?,
        ])?;
        let frame_scratch_bytes = mul(add(one_frame, graph.frame)?, 2)?;
        // A submitted interaction owns
        // five identity strings, one named next-focus identity, its box and one
        // fixed8192-byte encoded occurrence. Notice storage is at most96 bytes.
        let input = sum([
            96,
            size_of::<FaceInteraction>(),
            6 * conduit_face::MAX_FACE_ID_BYTES,
            conduit_face::MAX_FACE_INTERACTION_BYTES,
            counts.input,
        ])?;
        let retained_bytes = sum([rows, input, frame_scratch_bytes, graph.retained])?;
        // The utterance planner's stable sorting and subject ordering tables,
        // its three context partitions, and final clause extension are separate
        // owners. Charge all phase backings, even where their lifetimes do not overlap.
        let clauses = counts.clauses;
        let utterance_tables = sum([
            vector_peak::<FaceUtteranceClause>(clauses)?,
            vector_retained::<FaceUtteranceClause>(clauses)?,
            vector_retained::<FaceUtteranceClause>(clauses)?,
            3 * 4 * size_of::<FaceUtteranceClause>(),
            mul(2 * clauses, size_of::<(usize, usize)>())?,
            // Retained sorter references plus a same-size stable-sort scratch.
            mul(
                2 * face.composition.len(),
                size_of::<&FaceCompositionRelation>(),
            )?,
            mul(3 * face.subjects.len(), size_of::<String>())?,
        ])?;
        let provenance_ids = mul(
            sum([
                face.subjects.len(),
                face.actions.len(),
                mul(counts.arguments, 2)?,
                face.composition.len(),
            ])?,
            conduit_face::MAX_FACE_ID_BYTES,
        )?;
        let utterance_strings = sum([
            string_capacity(counts.detail_bytes, clauses)?,
            provenance_ids,
            mul(face.subjects.len(), conduit_face::MAX_FACE_ID_BYTES)?,
            conduit_face::MAX_FACE_ID_BYTES,
        ])?;
        let documents = sum([
            vector_peak::<document::Item>(counts.primary_items)?,
            vector_peak::<document::Item>(add(clauses, graph.detail_items)?)?,
            string_capacity(counts.primary_bytes, counts.primary_items)?,
            string_capacity(detail_bytes, add(clauses, graph.detail_items)?)?,
        ])?;
        let row_growth = mul(primary_rows.max(detail_rows), size_of::<layout::Row>())?;
        let preparation_peak_bytes = sum([
            retained_bytes,
            utterance_tables,
            utterance_strings,
            documents,
            row_growth,
            provenance::workspace()?,
            counts.format_scratch,
            graph.preparation,
        ])?;
        Ok(NativeSceneMemory {
            retained_bytes,
            preparation_peak_bytes,
            frame_scratch_bytes,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_frame_covers_the_home_composition_without_changing_the_face() {
        let mut original = super::super::tests::face(7);
        for action in &mut original.actions {
            action.arguments.clear();
        }
        let original = original.with_composition(vec![]).unwrap();
        let without =
            NativeFaceScene::picture_frame_preparation_memory(&original, 1024, 600, true).unwrap();
        let first = FaceCompositionRelation {
            identity: "home/composition/0".into(),
            source: "a-field".into(),
            target: "z-first".into(),
            kind: FaceCompositionKind::Subordinate,
        };
        let second = FaceCompositionRelation {
            identity: "home/composition/1".into(),
            kind: FaceCompositionKind::Associate,
            ..first.clone()
        };
        let face = original
            .with_composition(vec![first.clone(), second.clone()])
            .unwrap();
        assert_eq!(
            NativeFaceScene::default_preparation_memory(&face, 1024, 600),
            Err(NativeSceneMemoryRefusal::Unsupported)
        );
        let with =
            NativeFaceScene::picture_frame_preparation_memory(&face, 1024, 600, true).unwrap();
        assert!(with.retained_bytes > without.retained_bytes);
        assert!(with.preparation_peak_bytes > without.preparation_peak_bytes);
        let look = conduit_face::picture_frame_expression().unwrap();
        let scene =
            NativeFaceScene::prepare_picture_frame(face.clone(), 1024, 600, true, &look, None)
                .unwrap();
        assert_eq!(scene.face(), &face);
        for wording in [
            "Friendly name supports A readable encounter.",
            "Consider Friendly name in connection with A readable encounter.",
        ] {
            assert!(scene.details.iter().any(|row| row.text == wording));
        }
        let unsupported_kind = face
            .clone()
            .with_composition(vec![FaceCompositionRelation {
                kind: FaceCompositionKind::RevealAfter,
                ..first.clone()
            }])
            .unwrap();
        let too_many = face
            .with_composition(vec![
                first.clone(),
                second,
                FaceCompositionRelation {
                    identity: "home/composition/2".into(),
                    ..first
                },
            ])
            .unwrap();
        for unsupported in [unsupported_kind, too_many] {
            assert_eq!(
                NativeFaceScene::picture_frame_preparation_memory(&unsupported, 1024, 600, true),
                Err(NativeSceneMemoryRefusal::Unsupported)
            );
        }
    }

    #[test]
    fn default_flat_policy_is_finite_and_does_not_admit_argument_or_graph_families() {
        let mut face = super::super::tests::face(7);
        assert_eq!(
            NativeFaceScene::default_preparation_memory(&face, 640, 480),
            Err(NativeSceneMemoryRefusal::Unsupported)
        );
        for a in &mut face.actions {
            a.arguments.clear();
        }
        let memory = NativeFaceScene::default_preparation_memory(&face, 640, 480).unwrap();
        assert!(memory.preparation_peak_bytes >= memory.retained_bytes);
        assert!(memory.frame_scratch_bytes > 0);
        face.subjects[0].role = FaceRole::Gear;
        assert_eq!(
            NativeFaceScene::default_preparation_memory(&face, 640, 480),
            Err(NativeSceneMemoryRefusal::Unsupported)
        );
    }
}
