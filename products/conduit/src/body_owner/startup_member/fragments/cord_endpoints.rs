//! Resolve both ends of one selected Cord against the original prepared cohort.
use conduit_body::{BodyPlan, BodyPlayIdentity, PreparedBodyFragment, Wake};
use conduit_core::{ConnectionId, HostAdvertisement, PlanId};
use conduit_std_host::{FragmentPreparationReceipt, MemberFragmentPreparationReceipt};

type Endpoint = (usize, FragmentPreparationReceipt);

pub(super) fn resolve<'a>(
    wake: &Wake,
    plan: &BodyPlan,
    play: &BodyPlayIdentity,
    plot_plan: &PlanId,
    connection: &ConnectionId,
    participants: impl Iterator<
        Item = Result<(&'a HostAdvertisement, &'a MemberFragmentPreparationReceipt), String>,
    >,
) -> Result<(Endpoint, Endpoint), String> {
    let mut source = None;
    let mut sink = None;
    for (index, participant) in participants.enumerate() {
        let (advertisement, prepared) = participant?;
        let scope = PreparedBodyFragment::prepare_for_host(wake, plan, play, advertisement)
            .map_err(|_| "fragment Cord host no longer matches the proposal")?;
        for local in scope.local_fragments() {
            let fragment = local
                .map_err(|_| "ambiguous fragment Cord assignment")?
                .fragment();
            if &fragment.plan_id != plot_plan {
                continue;
            }
            for line in fragment
                .connections
                .iter()
                .filter(|cord| &cord.connection_id == connection)
                .filter_map(|cord| cord.selected_line.as_ref())
            {
                for (endpoint, slot) in [
                    (&line.binding.source, &mut source),
                    (&line.binding.sink, &mut sink),
                ] {
                    if endpoint.host_id != fragment.host_id || endpoint.boot_id != fragment.boot_id
                    {
                        continue;
                    }
                    let receipt = prepared
                        .fragments
                        .iter()
                        .find(|receipt| {
                            receipt.fragment_id == fragment.fragment_id
                                && receipt.play.plan_id == fragment.plan_id
                        })
                        .ok_or("member receipt omitted the exact Cord endpoint")?;
                    if slot.replace((index, receipt.clone())).is_some() {
                        return Err("member Cord endpoint appears more than once".into());
                    }
                }
            }
        }
    }
    Ok((
        source.ok_or("member Cord endpoint is absent")?,
        sink.ok_or("member Cord endpoint is absent")?,
    ))
}
