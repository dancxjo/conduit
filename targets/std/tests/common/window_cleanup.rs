//! Recover between individual authorized removals without querying the
//! remaining withdrawn samples or keeping an in-memory deletion cursor.
use super::*;
use crate::gallery_current;
use conduit_body::BodyBiographyEvidence;
use std::path::Path;
pub(super) fn deletion(
    c: &VectorIndexContract,
    m: &ExactVectorManifest,
    selections: &[(SelectedJsonSnapshotResidence, PlannedGear)],
    source: &str,
) -> PreparedPagedRevision {
    let auth = VectorIndexAuthorization {
        authority_identity: "proof/remove".into(),
        authority: VectorIndexAuthority {
            query: false,
            delete: true,
            insert: false,
            upsert: false,
            maintain: false,
        },
    };
    let handle = VectorIndexState::new(c.clone(), vec![auth.clone()])
        .unwrap()
        .handle(&auth.authority_identity)
        .unwrap();
    PreparedPagedRevision::prepare(
        c,
        m.root().reference(),
        m,
        selections,
        auth,
        &handle,
        format!("remove/{source}"),
        ExactVectorChange::Delete(source),
    )
    .unwrap()
}

pub(super) fn withdraw_remaining(
    root: &Path,
    mut contract: VectorIndexContract,
    mut prior: BoundedResourceRef,
    current: Current,
    mut biography: BodyBiographyEvidence,
    policy: &mut window_current::QueryPolicy,
) {
    let mut owner = Current {
        consent_revision: current.consent_revision + 1,
        binding_revision: current.binding_revision + 1,
        consent_current: [false; 2],
        bindings: [None, None],
        ..current
    };
    let snapshots = root.join("snapshots");
    for (sequence, expected) in [(22, 2), (25, 1), (28, 0)] {
        let bytes = serde_json::to_vec(&owner).unwrap();
        gallery_current::commit(
            root,
            &Current::reference(&bytes),
            &bytes,
            Some((&prior, biography, sequence)),
        );
        let (latest, json, history) = gallery_current::recover(root, sequence + 1);
        prior = latest;
        biography = history;
        owner = Current::open(&prior, &json).unwrap();
        assert_eq!(owner.bindings, [None, None]);
        assert_eq!(owner.consent_current, [false; 2]);
        let boot = format!("cleanup/{sequence}");
        let storage = |r: &BoundedResourceRef, write| {
            let limit = conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES;
            (
                selection::selection(&snapshots, &boot, write, r.clone(), limit),
                selection::binding(&boot, write, r.clone(), limit).0,
            )
        };
        let reference = BoundedResourceRef::decode(&owner.manifest).unwrap();
        let (reader, gear) = storage(&reference, false);
        let manifest = ExactVectorManifest::read(&contract, &reader, &gear).unwrap();
        let reads: Vec<_> = manifest.pages().iter().map(|r| storage(r, false)).collect();
        assert!(manifest
            .sources_for_value(&contract, &prior, &reads, "slot/1")
            .is_err());
        let remaining = manifest
            .sources_for_value(&contract, &reference, &reads, "slot/1")
            .unwrap();
        assert_eq!(remaining.len(), expected);
        assert_eq!(manifest.pages().len(), expected);
        assert!(policy
            .with_search(&owner, &manifest, || panic!(
                "opened after final withdrawal"
            ))
            .is_none());
        if remaining.is_empty() {
            assert_eq!(owner.indexed_consent_revision, owner.consent_revision);
            return;
        }
        assert!(manifest
            .sources_for_value(&contract, &reference, &reads[1..], "slot/1")
            .is_err());
        let revision = deletion(&contract, &manifest, &reads, &remaining[0]);
        let receipt = revision.proposed_mutation();
        assert_eq!(receipt.source_identity, remaining[0]);
        assert_eq!(receipt.prior_generation, contract.generation);
        contract.generation = receipt.generation;
        for page in revision
            .pages()
            .iter()
            .chain(std::iter::once(revision.manifest().root()))
        {
            let (writer, gear) = storage(page.reference(), true);
            page.publish(&writer, &gear).unwrap();
        }
        owner.manifest = revision.manifest().root().reference().encode().unwrap();
        if receipt.item_count == 0 {
            owner.indexed_consent_revision = owner.consent_revision;
        }
    }
    panic!("withdrawal did not finish");
}
