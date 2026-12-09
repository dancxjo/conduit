//! One installed inventory of concrete projectors over the same contribution shell.
use super::{
    ambient_home_route::AmbientHomeRoute,
    back::InstalledBack,
    quantity_observation_route::{QuantityObservationProjector, QuantityObservationRoute},
    reported_generation_route::{
        PreparedIndependentRecordingHistoryFace, ReportedGenerationPairRoute,
        ReportedGenerationProjector, ReportedGenerationRoute,
    },
    InstalledScheduler,
};
use crate::body_execution::face_contribution::{
    BodyFaceContributionObserver, FaceContributionContext,
};
use conduit_core::PlannedGear;
use conduit_kernel::scheduler::HostCallRequest;
use conduit_plan_lowering::lowering::LoweredHostCall;
use conduit_std_offers::AmbientFaceProjection;

// Keep the selected route inline in its finite inventory. Preflight charges
// size_of::<Self>() (including variant padding), and the actual IMAGE visitor
// measures that same Vec capacity. Boxing would add a separate heap owner.
#[allow(clippy::large_enum_variant)]
pub(super) enum InstalledFaceRoute {
    Ambient(AmbientHomeRoute),
    Quantity(QuantityObservationRoute),
    Reported(ReportedGenerationRoute),
    ReportedPair(ReportedGenerationPairRoute),
}
macro_rules! route_method {
    ($name:ident (&self) -> $result:ty) => {
        pub(super) fn $name(&self) -> $result {
            match self {
                Self::Ambient(route) => route.$name(),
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
        back: &InstalledBack,
    ) -> Result<Self, String> {
        let partition = context.partition;
        let placement_id = partition
            .placement_for_node(context.node)
            .ok_or("Face contribution project call has no lowered placement")?;
        let placement = context
            .plan
            .plots
            .iter()
            .filter(|plot| plot.plan.plan_id == partition.plan_id)
            .flat_map(|plot| &plot.plan.fragments)
            .filter(|fragment| fragment.fragment_id == partition.fragment_id)
            .flat_map(|fragment| &fragment.placements)
            .find(|placement| &placement.placement_id == placement_id)
            .ok_or("Face contribution placement is absent from the current Body Plan")?;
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
            let InstalledBack::QuantityObservationFace(back) = back else {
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
            Self::Quantity(route) => route.poll(kernel, observer),
            Self::Reported(route) => route.poll(kernel, observer),
            Self::ReportedPair(route) => route.poll(kernel, observer),
        }
    }
    pub(super) fn handles(&self, request: HostCallRequest) -> bool {
        match self {
            Self::Ambient(route) => route.handles(request),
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

fn is_ambient_call(operation: &LoweredHostCall) -> bool {
    [
        AmbientFaceProjection::Home,
        AmbientFaceProjection::Clock,
        AmbientFaceProjection::Wallpaper,
    ]
    .into_iter()
    .any(|projection| {
        let (project, custody) = projection.calls();
        (match operation.call.0 {
            0 => operation.contract_id.as_str() == project,
            1 => operation.contract_id.as_str() == custody,
            _ => false,
        }) && operation
            .target_kind
            .as_ref()
            .is_some_and(|kind| kind.as_str() == projection.kind())
            && operation.maximum_in_flight == 1
            && operation.binding.maximum_input_bytes == projection.input_bytes()
            && operation.binding.maximum_output_bytes == 0
    })
}

pub(super) fn is_face_contribution_call(operation: &LoweredHostCall) -> bool {
    if is_ambient_call(operation) {
        return true;
    }
    let contracts = [
        (
            conduit_semantic_catalog::QUANTITY_OBSERVATION_FACE_KIND,
            conduit_std_offers::QUANTITY_OBSERVATION_PROJECT_CALL,
            conduit_std_offers::QUANTITY_OBSERVATION_CUSTODY_CALL,
        ),
        (
            conduit_semantic_catalog::REPORTED_GENERATION_FACE_KIND,
            conduit_std_offers::REPORTED_GENERATION_PROJECT_CALL,
            conduit_std_offers::REPORTED_GENERATION_CUSTODY_CALL,
        ),
        (
            conduit_semantic_catalog::REPORTED_GENERATION_PAIR_FACE_KIND,
            conduit_std_offers::REPORTED_GENERATION_PAIR_PROJECT_CALL,
            conduit_std_offers::REPORTED_GENERATION_PAIR_CUSTODY_CALL,
        ),
    ];
    // Factories validate the complete exact offers before Play. Classification
    // never reconstructs a schema or admits another operation.
    contracts.into_iter().any(|(kind, project, custody)| {
        let expected = match operation.call.0 {
            0 => project,
            1 => custody,
            _ => return false,
        };
        operation.contract_id.as_str() == expected
            && operation
                .target_kind
                .as_ref()
                .is_some_and(|target| target.as_str() == kind)
            && operation.maximum_in_flight == 1
            && operation.binding.maximum_output_bytes == 0
    })
}
