//! One installed inventory of concrete projectors over the same contribution shell.
use super::{
    ambient_home_route::AmbientHomeRoute,
    back::InstalledBack,
    quantity_observation_route::{QuantityObservationProjector, QuantityObservationRoute},
    reported_generation_route::{
        PreparedIndependentRecordingHistoryFace, ReportedGenerationPairRoute,
        ReportedGenerationProjector, ReportedGenerationRoute,
    },
    resident_chat_route::{ResidentChatProjector, ResidentChatRoute},
    InstalledScheduler,
};
use crate::body_execution::face_contribution::{
    BodyFaceContributionObserver, FaceContributionContext,
};
use conduit_core::PlannedGear;
use conduit_kernel::scheduler::HostCallRequest;

// Keep the selected route inline in its finite inventory. Preflight charges
// size_of::<Self>() (including variant padding), and the actual IMAGE visitor
// measures that same Vec capacity. Boxing would add a separate heap owner.
#[allow(clippy::large_enum_variant)]
pub(super) enum InstalledFaceRoute {
    Ambient(AmbientHomeRoute),
    Chat(ResidentChatRoute),
    Quantity(QuantityObservationRoute),
    Reported(ReportedGenerationRoute),
    ReportedPair(ReportedGenerationPairRoute),
}
macro_rules! route_method {
    ($name:ident (&self) -> $result:ty) => {
        pub(super) fn $name(&self) -> $result {
            match self {
                Self::Ambient(route) => route.$name(),
                Self::Chat(route) => route.$name(),
                Self::Quantity(route) => route.$name(),
                Self::Reported(route) => route.$name(),
                Self::ReportedPair(route) => route.$name(),
            }
        }
    };
}
impl InstalledFaceRoute {
    pub(super) fn prepare(
        context: FaceContributionContext<'_>,
        placement: &PlannedGear,
        back: &InstalledBack,
    ) -> Result<Self, String> {
        if placement.implementation_id.as_str()
            == conduit_std_offers::RESIDENT_CHAT_FACE_IMPLEMENTATION
        {
            let InstalledBack::FaceContribution(back) = back else {
                return Err("resident Chat publication has no matching installed Back".into());
            };
            let play = context.play.clone();
            return ResidentChatRoute::prepare(
                context,
                back.observation(),
                conduit_core::face_data_label(&placement.configuration)?,
                (
                    conduit_std_offers::RESIDENT_CHAT_PROJECT_CALL,
                    conduit_std_offers::RESIDENT_CHAT_CUSTODY_CALL,
                ),
                || Ok(ResidentChatProjector(play)),
            )
            .map(Self::Chat);
        }
        if placement.implementation_id.as_str()
            == conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
        {
            let InstalledBack::ReportedGenerationFace(back) = back else {
                return Err(
                    "paired reported generation Face call has no matching installed Back".into(),
                );
            };
            return ReportedGenerationPairRoute::prepare(
                context,
                back.observation(),
                super::reported_generation_factory::label(placement)?,
                (
                    conduit_std_offers::REPORTED_GENERATION_PAIR_PROJECT_CALL,
                    conduit_std_offers::REPORTED_GENERATION_PAIR_CUSTODY_CALL,
                ),
                PreparedIndependentRecordingHistoryFace::prepare,
            )
            .map(Self::ReportedPair);
        }
        if placement.implementation_id.as_str()
            == conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION
        {
            let InstalledBack::ReportedGenerationFace(back) = back else {
                return Err("reported generation Face call has no matching installed Back".into());
            };
            return ReportedGenerationRoute::prepare(
                context,
                back.observation(),
                super::reported_generation_factory::label(placement)?,
                (
                    conduit_std_offers::REPORTED_GENERATION_PROJECT_CALL,
                    conduit_std_offers::REPORTED_GENERATION_CUSTODY_CALL,
                ),
                ReportedGenerationProjector::prepare,
            )
            .map(Self::Reported);
        }
        if placement.implementation_id.as_str()
            == conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION
        {
            let InstalledBack::FaceContribution(back) = back else {
                return Err("quantity Face call has no matching installed Back".into());
            };
            return QuantityObservationRoute::prepare(
                context,
                back.observation(),
                super::quantity_observation_factory::label(placement)?,
                (
                    conduit_std_offers::QUANTITY_OBSERVATION_PROJECT_CALL,
                    conduit_std_offers::QUANTITY_OBSERVATION_CUSTODY_CALL,
                ),
                QuantityObservationProjector::prepare,
            )
            .map(Self::Quantity);
        }
        let InstalledBack::AmbientHome(back) = back else {
            return Err("Home Face project call has no installed Home Back".into());
        };
        AmbientHomeRoute::prepare(
            context,
            back.observation(),
            super::ambient_home_factory::label(placement)?,
            super::ambient_home_factory::projection(placement)?,
        )
        .map(Self::Ambient)
    }
    pub(super) fn preparation_backing_bound(
        body: &conduit_body::BodyPlan,
        plot: &conduit_body::BodyPlotPlan,
        fragment: &conduit_core::PlanFragment,
        placement: &PlannedGear,
    ) -> Result<usize, String> {
        let (bound, inline) = if placement.implementation_id.as_str()
            == conduit_std_offers::RESIDENT_CHAT_FACE_IMPLEMENTATION
        {
            (
                ResidentChatRoute::preparation_backing_bound(
                    body,
                    plot,
                    fragment,
                    placement,
                    conduit_core::face_data_label(&placement.configuration)?.len(),
                    conduit_std_offers::RESIDENT_CHAT_WORKSPACE_BYTES,
                    conduit_std_offers::RESIDENT_CHAT_FRAGMENT_BYTES,
                )?,
                core::mem::size_of::<ResidentChatRoute>(),
            )
        } else if placement.implementation_id.as_str()
            == conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION
        {
            let workspace =
                conduit_semantic_catalog::reported_generation_face_workspace_bytes()? as usize;
            if ReportedGenerationProjector::workspace_bytes()? > workspace {
                return Err(
                    "reported generation projector exceeds its declared preparation profile".into(),
                );
            }
            (
                ReportedGenerationRoute::preparation_backing_bound(
                    body,
                    plot,
                    fragment,
                    placement,
                    super::reported_generation_factory::label(placement)?.len(),
                    workspace,
                    super::reported_generation_route::fragment_backing_bound(),
                )?,
                core::mem::size_of::<ReportedGenerationRoute>(),
            )
        } else if placement.implementation_id.as_str()
            == conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
        {
            let workspace =
                conduit_semantic_catalog::reported_generation_pair_face_workspace_bytes()? as usize;
            let projector = PreparedIndependentRecordingHistoryFace::prepare()?;
            let required = projector
                .retained_backing_bytes()
                .and_then(|bytes| bytes.checked_add(projector.projection_workspace_bytes()?))
                .ok_or("paired reported generation projector backing overflow")?;
            if required > workspace {
                return Err(
                    "paired reported generation projector exceeds its declared preparation profile"
                        .into(),
                );
            }
            (
                ReportedGenerationPairRoute::preparation_backing_bound(
                    body,
                    plot,
                    fragment,
                    placement,
                    super::reported_generation_factory::label(placement)?.len(),
                    workspace,
                    projector.fragment_backing_bound(),
                )?,
                core::mem::size_of::<ReportedGenerationPairRoute>(),
            )
        } else if placement.implementation_id.as_str()
            == conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION
        {
            (
                QuantityObservationRoute::preparation_backing_bound(
                    body,
                    plot,
                    fragment,
                    placement,
                    super::quantity_observation_factory::label(placement)?.len(),
                    conduit_semantic_catalog::quantity_observation_face_workspace_bytes()? as usize,
                    conduit_face::quantity_observation_snapshot_fragment_backing_bound(),
                )?,
                core::mem::size_of::<QuantityObservationRoute>(),
            )
        } else {
            (
                AmbientHomeRoute::preparation_backing_bound(body, plot, fragment, placement)?,
                core::mem::size_of::<AmbientHomeRoute>(),
            )
        };
        bound
            .checked_add(core::mem::size_of::<Self>().saturating_sub(inline))
            .ok_or_else(|| "Face route inventory backing overflow".into())
    }
    pub(super) fn attach_image_memory(
        &mut self,
        memory: &crate::kernel_preparation::ImageMemoryLease,
    ) {
        match self {
            Self::Ambient(route) => route.attach_image_memory(memory),
            Self::Chat(route) => route.attach_image_memory(memory),
            Self::Quantity(route) => route.attach_image_memory(memory),
            Self::Reported(route) => route.attach_image_memory(memory),
            Self::ReportedPair(route) => route.attach_image_memory(memory),
        }
    }
    pub(super) fn dispatch(
        &mut self,
        kernel: &mut InstalledScheduler,
        request: HostCallRequest,
    ) -> Result<(), String> {
        match self {
            Self::Ambient(route) => route.dispatch(kernel, request),
            Self::Chat(route) => route.dispatch(kernel, request),
            Self::Quantity(route) => route.dispatch(kernel, request),
            Self::Reported(route) => route.dispatch(kernel, request),
            Self::ReportedPair(route) => route.dispatch(kernel, request),
        }
    }
    pub(super) fn poll(
        &mut self,
        kernel: &mut InstalledScheduler,
        observer: &mut dyn BodyFaceContributionObserver,
    ) -> Result<bool, String> {
        match self {
            Self::Ambient(route) => route.poll(kernel, observer),
            Self::Chat(route) => route.poll(kernel, observer),
            Self::Quantity(route) => route.poll(kernel, observer),
            Self::Reported(route) => route.poll(kernel, observer),
            Self::ReportedPair(route) => route.poll(kernel, observer),
        }
    }
    pub(super) fn handles(&self, request: HostCallRequest) -> bool {
        match self {
            Self::Ambient(route) => route.handles(request),
            Self::Chat(route) => route.handles(request),
            Self::Quantity(route) => route.handles(request),
            Self::Reported(route) => route.handles(request),
            Self::ReportedPair(route) => route.handles(request),
        }
    }
    route_method!(additional_backing_bytes(&self) -> Result<usize, String>);
    route_method!(escaped_backing_bytes(&self) -> Result<usize, String>);
    route_method!(is_pending(&self) -> bool);
    route_method!(is_retired(&self) -> bool);
}
