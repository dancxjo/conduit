//! Borrowed raw envelopes and closed generic-family fences before owned decode.
use super::*;
use conduit_face::{
    json_model_preflight::{generic_face_json_shape, json_shape, JsonModelShape},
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
            generic_face_json_shape(face.get().as_bytes()).map_err(|error| error.code())?;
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
