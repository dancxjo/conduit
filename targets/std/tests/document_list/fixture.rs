//! Same authored source, authority-aware plan and committed sink for both List suites.
use super::*;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const SOURCE: &str = include_str!("../../../../proof/fixtures/plots/document-list.conduit");
pub(super) fn limits() -> ListLimits {
    ListLimits {
        entries: 8,
        name_bytes: 256,
        result_bytes: MAX_OUTPUT,
        worker_bytes: 3 * 1024 * 1024,
    }
}
pub(super) fn checked() -> ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    declare(&mut startup, &mut profiles).unwrap();
    let doc = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    expand_canonical_plot_for_authoring(&doc, "document-list", &profiles).unwrap()
}
pub(super) fn plan(
    host: &StdHost,
    plot: &ExpandedAuthoringPlot,
    grants: &[AuthorityGrant],
    input: u32,
    output: u32,
) -> Result<Plan, String> {
    plan_for(host, plot, grants, input, output, "listing")
}
pub(super) fn plan_for(
    host: &StdHost,
    plot: &ExpandedAuthoringPlot,
    grants: &[AuthorityGrant],
    input: u32,
    output: u32,
    port: &str,
) -> Result<Plan, String> {
    let hosts = [host.advertisement().clone()];
    let placements =
        default_expanded_placements(&plot.expanded, &hosts).map_err(|e| format!("{e:?}"))?;
    let limits = [
        (PortDirection::Input, "request", input),
        (PortDirection::Output, port, output),
    ]
    .into_iter()
    .map(|(direction, id, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: id.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    plan_expanded_authoring_with_options(
        plot,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: input.max(output),
            authority_grants: grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .map_err(|e| format!("{e:?}"))
}
#[derive(Default)]
pub(super) struct Capture {
    pub(super) committed: Option<(ActivePlayIdentity, ExternalForeDelivery)>,
    pub(super) full: bool,
}
impl ExternalForeOutputAdapter for Capture {
    fn deliver(&mut self, _: ExternalForeDelivery) -> Result<(), String> {
        panic!("missing commit witness")
    }
    fn deliver_committed(
        &mut self,
        w: CommittedForeValue<'_>,
        v: ExternalForeDelivery,
    ) -> Result<(), String> {
        if self.full {
            return Err("listing consumer full".into());
        }
        assert_eq!(v.front_port_id.as_str(), "listing");
        assert_eq!(w.sequence(), 0);
        assert_eq!(w.bytes(), v.bytes.as_ref());
        assert_eq!(w.scope().fore.front_port_id, v.front_port_id);
        assert!(self
            .committed
            .replace((w.scope().play.clone(), v))
            .is_none());
        Ok(())
    }
}
pub(super) fn retire(host: &mut StdHost) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match host.retire_native_source_worker() {
            Ok(source) => {
                assert!(source.provider.is_some());
                break;
            }
            Err(e) => {
                assert!(Instant::now() < deadline, "{e}");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    assert!(host.native_source_planning_grant().is_none());
    assert!(host.native_source_worker_inspection().is_none());
}

pub(super) fn field<'a>(v: &'a StructuredInfoValue, key: &str) -> &'a StructuredInfoValue {
    let StructuredInfoValueShape::Record(fields) = v.shape() else {
        panic!("expected record")
    };
    fields.iter().find(|f| f.name() == key).unwrap().value()
}
pub(super) fn text<'a>(v: &'a StructuredInfoValue, key: &str) -> &'a str {
    let StructuredInfoValueShape::Leaf(bytes) = field(v, key).shape() else {
        panic!("expected text")
    };
    std::str::from_utf8(bytes).unwrap()
}
