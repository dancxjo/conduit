//! Borrowed raw envelopes and closed generic-family fences before owned decode.
use super::*;
use conduit_face::{
    json_model_preflight::{json_shape, native_face_json_shape, JsonModelShape},
    PlannedMaskPlot,
};

#[derive(Clone, Copy)]
pub(in crate::durable_host) struct ModelShapes {
    pub face: JsonModelShape,
    pub route: JsonModelShape,
    pub plan: JsonModelShape,
}
impl NativeRoute {
    /// Root funds this bounded inflater/workspace before entering. Owning
    /// models have not been deserialized when their census becomes available.
    pub(in crate::durable_host) fn preflight_models(&self) -> Result<ModelShapes, String> {
        let (face, route, _) = self.raw_snapshot()?;
        let face_shape =
            native_face_json_shape(face.get().as_bytes()).map_err(|error| error.code())?;
        let route_shape = json_shape(route.get().as_bytes()).map_err(|error| error.code())?;
        let route: wire::RawRoute<'_> = serde_json::from_str(route.get())
            .map_err(|error| format!("native route preparse:{error}"))?;
        let mask: wire::RawMask<'_> = serde_json::from_str(route.planned_mask.get())
            .map_err(|error| format!("native Mask preparse:{error}"))?;
        let (expanded, plan_shape) = PlannedMaskPlot::preflight_json_plan(
            mask.plan.encoding,
            mask.plan.expanded_bytes,
            mask.plan.zlib_hex,
        )?;
        PlannedMaskPlot::native_json_plan_preparation_bytes(&expanded)?;
        Ok(ModelShapes {
            face: face_shape,
            route: route_shape,
            plan: plan_shape,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_native_mask_plan_fits_preparse_and_presentation_memory() {
        use conduit_conduitos_mask_offer::{prepare_stage, Adapter};
        let stage = prepare_stage(
            Adapter::Native,
            &"host/native-mask-fixture".into(),
            &"boot/native-mask-fixture".into(),
            1,
            None,
        )
        .unwrap();
        let bytes = serde_json::to_vec(&stage.planned_mask.plan).unwrap();
        assert!(PlannedMaskPlot::native_json_plan_preparation_bytes(&bytes).is_ok());
        assert!(PlannedMaskPlot::generic_json_plan_preparation_bytes(&bytes).is_err());
        let plan = &stage.planned_mask.plan;
        let face = Face::new(
            1,
            conduit_face::FaceBasis {
                body_id: None,
                wake_id: None,
                source_document_id: Some(plan.source_document_id.clone()),
                checked_plot_id: Some(plan.checked_plot_id.clone()),
                expanded_plot_id: Some(plan.expanded_plot_id.clone()),
                plan_id: Some(plan.plan_id.clone()),
                active_play_id: None,
                sign_ids: Vec::new(),
            },
            vec![conduit_face::FaceSubject {
                identity: "fixture/root".into(),
                role: conduit_face::FaceRole::Document,
                name: "Native Mask fixture".into(),
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        let face_shape = native_face_json_shape(&serde_json::to_vec(&face).unwrap()).unwrap();
        let (peak, retained) =
            crate::durable_host::presentation::native_desktop_memory::NativeDesktopMemory::presentation_bytes(
                &face,
                &stage.planned_mask,
                (1024, 600),
                true,
                true,
                face_shape,
                json_shape(&bytes).unwrap(),
            )
            .unwrap();
        assert!(peak > retained);
    }
}
