//! Complete contribution comparison using the same emitter in finite chunks.
mod index;
#[cfg(test)]
mod lookup_work;
use super::{graph_face, PatchbayApplicationPort};
use alloc::{format, vec::Vec};
use conduit_body::BodyId;
use conduit_face::{
    Face, FaceContributionBasis, FaceFragment, FaceFragmentError, FaceRelationshipKind,
};
use index::ContentIndex;

impl PatchbayApplicationPort {
    /// Compare authoritative projection without retaining a second whole graph.
    /// The caller still validates the complete Face and acknowledged Show.
    pub fn matches_face_contribution(
        &self,
        face: &Face,
        basis: FaceContributionBasis,
        body: &BodyId,
        actions_admitted: bool,
    ) -> bool {
        self.check_contribution(Some(face), basis, body, actions_admitted)
            .unwrap_or(false)
    }
    pub(super) fn validate_projection_bounds(
        &self,
        basis: FaceContributionBasis,
        body: &BodyId,
    ) -> Result<(), super::PatchbayFaceProjectionError> {
        self.check_contribution(None, basis, body, true).map(|_| ())
    }
    fn check_contribution(
        &self,
        face: Option<&Face>,
        basis: FaceContributionBasis,
        body: &BodyId,
        actions_admitted: bool,
    ) -> Result<bool, super::PatchbayFaceProjectionError> {
        let base = self.face_fragment_with_graph(basis, body, actions_admitted, false)?;
        let Some(index) = self.selected_plot else {
            return Ok(face.is_none_or(|face| contains(face, &base)));
        };
        // Cheap unindexed refusals precede the one invocation-local index.
        // The same exact-value index checks both base and appended graph facts.
        if face.is_some_and(|face| !contains_other(face, &base)) {
            return Ok(false);
        }
        let indexed = face
            .map(ContentIndex::new)
            .transpose()
            .map_err(super::PatchbayFaceProjectionError::InvalidFragment)?;
        if indexed
            .as_ref()
            .is_some_and(|index| !contains_indexed(index, &base))
        {
            return Ok(false);
        }
        let mut counts = [
            base.relationships.len(),
            base.properties.len(),
            base.text.len(),
            base.disclosures.len(),
        ];
        let mut bounds_error = None;
        let mut checked_subjects = 0;
        let mut subject_order = SubjectOrder::default();
        let mut next_disclosure = 0;
        let body = format!("body/{}", body.as_str());
        // Source subjects already belong to the observation. Seeding these
        // preserves the shared emitter's existing subject/disclosure decision.
        let mut subjects = base.subjects;
        let mut relationships = Vec::new();
        let mut properties = Vec::new();
        let mut texts = Vec::new();
        let mut disclosures = Vec::new();
        let matches = graph_face::append_checkpointed(
            &self.plots[index].graph,
            &body,
            &mut graph_face::Content {
                subjects: &mut subjects,
                relationships: &mut relationships,
                properties: &mut properties,
                texts: &mut texts,
                disclosures: &mut disclosures,
            },
            |content| {
                let planned = |identity: &str| {
                    #[cfg(test)]
                    lookup_work::query(identity);
                    let Some(checked_plot_id) = identity.strip_prefix("plot/") else {
                        return false;
                    };
                    self.plots.iter().any(|plot| {
                        #[cfg(test)]
                        lookup_work::entry(identity);
                        plot.plan_id.is_some()
                            && checked_plot_id == plot.graph.checked_plot_id.as_str()
                    })
                };
                #[cfg(test)]
                lookup_work::subject_checkpoint(content.subjects.len());
                let mut planned_subject = |subject: &conduit_face::FaceSubject| {
                    #[cfg(test)]
                    lookup_work::subject_query();
                    planned(&subject.identity)
                };
                if checked_subjects == 0 {
                    content.subjects.retain(|subject| !planned_subject(subject));
                } else {
                    // The emitter only appends or reuses unchanged subjects.
                    // Prior retained entries were already filtered and checked;
                    // a planned identity in the new tail still fails closed.
                    let Some(tail) = content.subjects.get(checked_subjects..) else {
                        bounds_error = Some(FaceFragmentError::InvalidIdentity);
                        return false;
                    };
                    if tail.iter().any(&mut planned_subject) {
                        bounds_error = Some(FaceFragmentError::InvalidIdentity);
                        return false;
                    }
                }
                content
                    .disclosures
                    .retain(|disclosure| !planned(&disclosure.subject));
                content.relationships.retain(|relation| {
                    !(relation.source == body
                        && relation.kind == FaceRelationshipKind::Contains
                        && self.plots.iter().any(|plot| {
                            relation.target.strip_prefix("plot/")
                                == Some(plot.graph.checked_plot_id.as_str())
                        }))
                });
                for (index, additional) in [
                    content.relationships.len(),
                    content.properties.len(),
                    content.texts.len(),
                    content.disclosures.len(),
                ]
                .into_iter()
                .enumerate()
                {
                    counts[index] += additional;
                }
                bounds_error = [
                    (
                        content.subjects.len(),
                        conduit_face::MAX_FACE_SUBJECTS,
                        FaceFragmentError::TooManySubjects,
                    ),
                    (
                        counts[0],
                        conduit_face::MAX_FACE_RELATIONSHIPS,
                        FaceFragmentError::TooManyRelationships,
                    ),
                    (
                        counts[1],
                        conduit_face::MAX_FACE_PROPERTIES,
                        FaceFragmentError::TooManyProperties,
                    ),
                    (
                        counts[2],
                        conduit_face::MAX_FACE_TEXT_ITEMS,
                        FaceFragmentError::TooManyTextItems,
                    ),
                    (
                        counts[3],
                        conduit_face::MAX_FACE_DISCLOSURES,
                        FaceFragmentError::TooManyDisclosures,
                    ),
                ]
                .into_iter()
                .find_map(|(count, maximum, error)| (count > maximum).then_some(error));
                if bounds_error.is_some() {
                    return false;
                }
                if let Err(error) = subject_order.validate_tail(content.subjects, checked_subjects)
                {
                    bounds_error = Some(error);
                    return false;
                }
                let new_subjects = &content.subjects[checked_subjects..];
                let matches = face.zip(indexed.as_ref()).is_none_or(|(face, indexed)| {
                    indexed.subjects.contains_all(new_subjects)
                        && indexed.relationships.contains_all(content.relationships)
                        && indexed.properties.contains_all(content.properties)
                        && content.texts.iter().all(|item| face.text.contains(item))
                        && content.disclosures.iter().all(|item| {
                            contains_from(&face.disclosures, item, &mut next_disclosure)
                        })
                        && face
                            .actions
                            .iter()
                            .filter(|action| {
                                new_subjects.iter().any(|s| s.identity == action.target)
                            })
                            .all(|action| base.actions.contains(action))
                });
                checked_subjects = content.subjects.len();
                // Endpoint visibility is emitter state: keep the finite subject
                // identities so later Cords emit the exact Connects relations.
                content.relationships.clear();
                content.properties.clear();
                content.texts.clear();
                content.disclosures.clear();
                matches
            },
        );
        if let Some(error) = bounds_error {
            Err(super::PatchbayFaceProjectionError::InvalidFragment(error))
        } else {
            Ok(matches)
        }
    }
}

// An adjacent disclosure often follows the last match. Try that entry first,
// then scan in the original order so reordered facts cost at most one extra
// complete comparison. No entry needs to be checked twice.
fn contains_from<T: PartialEq>(values: &[T], value: &T, next: &mut usize) -> bool {
    if values.get(*next) == Some(value) {
        *next += 1;
        return true;
    }
    let Some((offset, _)) = values
        .iter()
        .enumerate()
        .find(|(offset, entry)| *offset != *next && *entry == value)
    else {
        return false;
    };
    *next = offset + 1;
    true
}

/// Index the emitter's append-only subject identities by exact string order.
struct SubjectOrder {
    offsets: [u16; conduit_face::MAX_FACE_SUBJECTS],
}
impl Default for SubjectOrder {
    fn default() -> Self {
        Self {
            offsets: [0; conduit_face::MAX_FACE_SUBJECTS],
        }
    }
}
impl SubjectOrder {
    fn validate_tail(
        &mut self,
        subjects: &[conduit_face::FaceSubject],
        checked: usize,
    ) -> Result<(), FaceFragmentError> {
        let tail = subjects
            .get(checked..)
            .ok_or(FaceFragmentError::InvalidIdentity)?;
        if tail.iter().any(|subject| {
            subject.identity.is_empty() || subject.identity.len() > conduit_face::MAX_FACE_ID_BYTES
        }) {
            return Err(FaceFragmentError::InvalidIdentity);
        }
        if subjects.len() > self.offsets.len() {
            return Err(FaceFragmentError::TooManySubjects);
        }
        for (offset, subject) in (checked..).zip(tail) {
            let index = match self.offsets[..offset].binary_search_by(|prior| {
                subjects[usize::from(*prior)]
                    .identity
                    .cmp(&subject.identity)
            }) {
                Ok(_) => return Err(FaceFragmentError::DuplicateSubject),
                Err(index) => index,
            };
            self.offsets.copy_within(index..offset, index + 1);
            self.offsets[index] =
                u16::try_from(offset).map_err(|_| FaceFragmentError::TooManySubjects)?;
        }
        Ok(())
    }
}

fn contains_indexed(index: &ContentIndex<'_>, fragment: &FaceFragment) -> bool {
    index.subjects.contains_all(&fragment.subjects)
        && index.relationships.contains_all(&fragment.relationships)
        && index.properties.contains_all(&fragment.properties)
}
fn contains_other(face: &Face, fragment: &FaceFragment) -> bool {
    macro_rules! included {
        ($field:ident) => {
            fragment
                .$field
                .iter()
                .all(|item| face.$field.contains(item))
        };
    }
    included!(composition)
        && included!(text)
        && included!(actions)
        && included!(disclosures)
        && included!(temporal_references)
        && included!(temporal_facts)
        && face
            .actions
            .iter()
            .filter(|action| {
                fragment
                    .subjects
                    .iter()
                    .any(|s| s.identity == action.target)
            })
            .all(|action| fragment.actions.contains(action))
}
fn contains(face: &Face, fragment: &FaceFragment) -> bool {
    macro_rules! included {
        ($field:ident) => {
            fragment
                .$field
                .iter()
                .all(|item| face.$field.contains(item))
        };
    }
    included!(subjects)
        && included!(relationships)
        && included!(composition)
        && included!(properties)
        && included!(text)
        && included!(actions)
        && included!(disclosures)
        && included!(temporal_references)
        && included!(temporal_facts)
        && face
            .actions
            .iter()
            .filter(|action| {
                fragment
                    .subjects
                    .iter()
                    .any(|s| s.identity == action.target)
            })
            .all(|action| fragment.actions.contains(action))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{ActivePlayId, CheckedPlotId, PlanId};
    #[test]
    fn disclosure_cursor_checks_ordered_and_reordered_exact_values() {
        let values = [("one", 0), ("two", 1), ("three", 2)];
        let mut next = 0;
        assert!(contains_from(&values, &values[0], &mut next));
        assert_eq!(next, 1);
        assert!(contains_from(&values, &values[2], &mut next));
        assert_eq!(next, values.len());
        assert!(contains_from(&values, &values[1], &mut next));
        assert_eq!(next, 2);
        assert!(contains_from(&values, &values[1], &mut next));
        assert!(!contains_from(&values, &("two", 2), &mut next));
        assert_eq!(next, 2);
    }
    #[test]
    fn reordered_disclosure_adds_at_most_one_comparison() {
        use core::cell::Cell;
        struct Counted<'a>(u8, &'a Cell<usize>);
        impl PartialEq for Counted<'_> {
            fn eq(&self, other: &Self) -> bool {
                self.1.set(self.1.get() + 1);
                self.0 == other.0
            }
        }
        let comparisons = Cell::new(0);
        let values = core::array::from_fn::<_, 16, _>(|i| Counted(i as u8, &comparisons));
        let mut next = 0;
        for (offset, query) in values.iter().enumerate().rev() {
            comparisons.set(0);
            assert!(contains_from(&values, query, &mut next));
            assert!(comparisons.get() <= offset + 2);
        }
    }
    #[test]
    fn later_checkpoint_cannot_reuse_an_earlier_identity_with_changed_facts() {
        use conduit_face::{FaceRole, FaceSubject};
        let mut subjects = alloc::vec![FaceSubject {
            identity: "gear/first".into(),
            role: FaceRole::Gear,
            name: "First".into(),
        }];
        let mut order = SubjectOrder::default();
        order.validate_tail(&subjects, 0).unwrap();
        subjects.push(FaceSubject {
            identity: "port/second".into(),
            role: FaceRole::Port,
            name: "Second".into(),
        });
        order.validate_tail(&subjects, 1).unwrap();
        // Collision crosses a checkpoint and differs in non-identity facts.
        subjects.push(FaceSubject {
            identity: "gear/first".into(),
            role: FaceRole::Port,
            name: "Forged".into(),
        });
        assert_eq!(
            order.validate_tail(&subjects, 2),
            Err(FaceFragmentError::DuplicateSubject)
        );
        subjects[2].identity.clear();
        assert_eq!(
            order.validate_tail(&subjects, 2),
            Err(FaceFragmentError::InvalidIdentity)
        );
        assert_eq!(
            order.validate_tail(&subjects[..1], 2),
            Err(FaceFragmentError::InvalidIdentity)
        );
    }
    #[test]
    fn chunked_bounds_preserve_full_fragment_capacity_refusal() {
        let plans = conduit_patchbay_workbench_conformance::patchbay_mask_plans().unwrap();
        let mut port = PatchbayApplicationPort::open(
            &plans.direct_expanded,
            plans.direct.plan_id,
            PlanId::from("body-plan/bounds"),
        )
        .unwrap();
        let body: BodyId = serde_json::from_str("\"body/bounds\"").unwrap();
        let basis = FaceContributionBasis {
            checked_plot_id: CheckedPlotId::from("checked/bounds"),
            plan_id: PlanId::from("plan/bounds"),
            active_play_id: ActivePlayId::from("play/bounds"),
            required_interaction_context: None,
        };
        // Exercise aggregate capacity with repeated graph facts. This deliberately
        // malformed test graph is not admitted into any product or runtime.
        let original = port.plots[0].graph.clone();
        let mut cord = original.cords[0].clone();
        cord.source_port = "absent/source".into();
        cord.sink_port = "absent/sink".into();
        port.plots[0].graph.cords = (0..conduit_face::MAX_FACE_PROPERTIES / 6 + 1)
            .map(|index| {
                let mut cord = cord.clone();
                cord.identity = format!("bounds/cord/{index}");
                cord
            })
            .collect();
        let full = port.face_fragment(basis.clone(), &body, true).unwrap_err();
        assert_eq!(
            full,
            super::super::PatchbayFaceProjectionError::InvalidFragment(
                FaceFragmentError::TooManyProperties
            )
        );
        assert_eq!(
            port.validate_projection_bounds(basis.clone(), &body),
            Err(full)
        );
        // Duplicate Source declarations are invalid even when every count fits.
        // Bypass preparation only to compare both validators' refusal contract.
        port.plots[0].graph = original.clone();
        port.plots[0].plan_id = None;
        port.plots.push(super::super::PatchbayActivePlot {
            graph: original,
            title: "Duplicate Source".into(),
            checked_plot_id: port.plots[0].checked_plot_id.clone(),
            plan_id: None,
            state: super::super::PatchbayActivePlotState::CheckedSource,
            focused: false,
        });
        let full = port.face_fragment(basis.clone(), &body, true).unwrap_err();
        assert_eq!(
            full,
            super::super::PatchbayFaceProjectionError::InvalidFragment(
                FaceFragmentError::DuplicateSubject
            )
        );
        assert_eq!(port.validate_projection_bounds(basis, &body), Err(full));
    }
}

#[cfg(test)]
mod base_index_tests;
