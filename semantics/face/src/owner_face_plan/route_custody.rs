//! Encode shared exact Host offers once without weakening the child seals.
use super::{OwnerFaceChildRoute, MAX_OWNER_FACE_ROUTES};
use crate::{
    FaceBasis, FaceContentId, LocalOwnerMaskRouteSeal, PlannedMaskPlot, RemoteOwnerMaskRouteSeal,
};
use alloc::{borrow::Cow, boxed::Box, vec::Vec};
use conduit_body::BodyId;
use conduit_core::{AuthorityGrant, HostAdvertisement, PlanId};
use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CompactRoutes<'a> {
    owner_offers: Vec<Cow<'a, HostAdvertisement>>,
    routes: Vec<CompactRoute<'a>>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum CompactRoute<'a> {
    Local(Box<CompactLocalRoute<'a>>),
    Remote {
        seal: Cow<'a, Box<RemoteOwnerMaskRouteSeal>>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactLocalRoute<'a> {
    owner_offer: usize,
    route_plan_id: PlanId,
    body_id: BodyId,
    workload_revision: u64,
    face_id: FaceContentId,
    face_revision: u64,
    face_basis: FaceBasis,
    planned_mask: Cow<'a, PlannedMaskPlot>,
    authority_grants: Cow<'a, [AuthorityGrant]>,
}

impl<'a> CompactRoutes<'a> {
    pub(super) fn from_routes(routes: &'a [OwnerFaceChildRoute]) -> Self {
        let mut owner_offers: Vec<Cow<'a, HostAdvertisement>> = Vec::new();
        let routes = routes
            .iter()
            .map(|route| match route {
                OwnerFaceChildRoute::Local { seal } => {
                    let owner_offer = owner_offers
                        .iter()
                        .position(|offer| offer.as_ref() == &seal.owner_offer)
                        .unwrap_or_else(|| {
                            owner_offers.push(Cow::Borrowed(&seal.owner_offer));
                            owner_offers.len() - 1
                        });
                    CompactRoute::Local(Box::new(CompactLocalRoute {
                        owner_offer,
                        route_plan_id: seal.route_plan_id.clone(),
                        body_id: seal.body_id.clone(),
                        workload_revision: seal.workload_revision,
                        face_id: seal.face_id.clone(),
                        face_revision: seal.face_revision,
                        face_basis: seal.face_basis.clone(),
                        planned_mask: Cow::Borrowed(&seal.planned_mask),
                        authority_grants: Cow::Borrowed(&seal.authority_grants),
                    }))
                }
                OwnerFaceChildRoute::Remote { seal } => CompactRoute::Remote {
                    seal: Cow::Borrowed(seal),
                },
            })
            .collect();
        Self {
            owner_offers,
            routes,
        }
    }
}

pub(super) fn serialize<S>(routes: &[OwnerFaceChildRoute], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    CompactRoutes::from_routes(routes).serialize(serializer)
}

pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<Vec<OwnerFaceChildRoute>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Encoding<'a> {
        Compact(CompactRoutes<'a>),
        Legacy(Vec<OwnerFaceChildRoute>),
    }
    let compact = match Encoding::deserialize(deserializer)? {
        Encoding::Compact(compact) => compact,
        Encoding::Legacy(routes) if routes.len() <= MAX_OWNER_FACE_ROUTES => return Ok(routes),
        Encoding::Legacy(_) => return Err(D::Error::custom("too many owner Face routes")),
    };
    if compact.routes.len() > MAX_OWNER_FACE_ROUTES
        || compact.owner_offers.len() > compact.routes.len()
    {
        return Err(D::Error::custom("too many owner Face routes or offers"));
    }
    compact
        .routes
        .into_iter()
        .map(|route| match route {
            CompactRoute::Local(local) => {
                let CompactLocalRoute {
                    owner_offer,
                    route_plan_id,
                    body_id,
                    workload_revision,
                    face_id,
                    face_revision,
                    face_basis,
                    planned_mask,
                    authority_grants,
                } = *local;
                let owner_offer = compact
                    .owner_offers
                    .get(owner_offer)
                    .ok_or_else(|| D::Error::custom("missing exact owner Host offer"))?;
                Ok(OwnerFaceChildRoute::Local {
                    seal: Box::new(LocalOwnerMaskRouteSeal {
                        route_plan_id,
                        body_id,
                        workload_revision,
                        face_id,
                        face_revision,
                        face_basis,
                        owner_offer: owner_offer.as_ref().clone(),
                        planned_mask: planned_mask.into_owned(),
                        authority_grants: authority_grants.into_owned(),
                    }),
                })
            }
            CompactRoute::Remote { seal } => Ok(OwnerFaceChildRoute::Remote {
                seal: seal.into_owned(),
            }),
        })
        .collect()
}
