//! Value-semantic immutable installed Kind and Type catalogue backing.
//!
//! Preparation clones the same checked Kind profiles for face/document
//! extensions and canonical expansion. Share immutable map/entry storage
//! where native atomic pointer custody exists; edits copy only a shared
//! index and replace its own entry. No global cache, mutable shared value,
//! identity-by-address, or additional semantic owner is introduced.
//! Initial installation on atomic targets now owns individual Arc headers
//! and map owners; a smaller repeated preparation peak is a measurement
//! question, not proof that initial installation or WASM has become cheaper.
use alloc::collections::BTreeMap;
#[cfg(target_has_atomic = "ptr")]
use alloc::sync::Arc;
use core::borrow::Borrow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CatalogSnapshotMap<K: Ord, V> {
    #[cfg(target_has_atomic = "ptr")]
    entries: Arc<BTreeMap<K, Arc<V>>>,
    // The unchanged inline representation for targets without pointer
    // atomics. In particular no Rc or extra heap indirection on those targets.
    #[cfg(not(target_has_atomic = "ptr"))]
    entries: BTreeMap<K, V>,
}

impl<K: Ord, V> Default for CatalogSnapshotMap<K, V> {
    fn default() -> Self {
        Self {
            #[cfg(target_has_atomic = "ptr")]
            entries: Arc::new(BTreeMap::new()),
            #[cfg(not(target_has_atomic = "ptr"))]
            entries: BTreeMap::new(),
        }
    }
}

impl<K: Ord, V> CatalogSnapshotMap<K, V> {
    pub(crate) fn contains_key<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.entries.contains_key(key)
    }

    pub(crate) fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        #[cfg(target_has_atomic = "ptr")]
        {
            self.entries.get(key).map(|value| value.as_ref())
        }
        #[cfg(not(target_has_atomic = "ptr"))]
        {
            self.entries.get(key)
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &V> {
        #[cfg(target_has_atomic = "ptr")]
        {
            self.entries.values().map(|value| value.as_ref())
        }
        #[cfg(not(target_has_atomic = "ptr"))]
        {
            self.entries.values()
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        #[cfg(target_has_atomic = "ptr")]
        {
            self.entries
                .iter()
                .map(|(key, value)| (key, value.as_ref()))
        }
        #[cfg(not(target_has_atomic = "ptr"))]
        {
            self.entries.iter()
        }
    }

    pub(crate) fn insert(&mut self, key: K, value: V)
    where
        K: Clone,
    {
        #[cfg(target_has_atomic = "ptr")]
        {
            // A clone copies the finite BTreeMap index and increments existing
            // immutable entry refs only if this map is actually mutated.
            // Replacing an entry cannot modify another catalogue's value.
            Arc::make_mut(&mut self.entries).insert(key, Arc::new(value));
        }
        #[cfg(not(target_has_atomic = "ptr"))]
        {
            self.entries.insert(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProfileCatalog;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;
    use conduit_core::{kind_id, CapabilityLimits, Kind, KindIdentity};

    #[test]
    fn immutable_snapshots_match_independent_ordered_maps_and_isolate_changes() {
        fn require_send_sync<T: Send + Sync>() {}
        require_send_sync::<CatalogSnapshotMap<u32, String>>();
        require_send_sync::<ProfileCatalog>();

        let mut original = CatalogSnapshotMap::default();
        original.insert(3, "old three".to_string());
        original.insert(1, "first".to_string());
        let mut changed = original.clone();
        assert_eq!(original, changed);
        #[cfg(target_has_atomic = "ptr")]
        assert!(Arc::ptr_eq(&original.entries, &changed.entries));

        changed.insert(2, "second".to_string());
        #[cfg(target_has_atomic = "ptr")]
        {
            assert!(!Arc::ptr_eq(&original.entries, &changed.entries));
            // Mutation copies only the index; other immutable values remain
            // shared even after extending the new catalogue.
            assert!(core::ptr::eq(
                original.get(&1).unwrap(),
                changed.get(&1).unwrap()
            ));
            assert!(core::ptr::eq(
                original.get(&3).unwrap(),
                changed.get(&3).unwrap()
            ));
        }
        changed.insert(3, "new three".to_string());
        assert_eq!(original.get(&3).map(String::as_str), Some("old three"));
        assert_eq!(changed.get(&3).map(String::as_str), Some("new three"));
        assert!(!original.contains_key(&2));
        assert!(changed.contains_key(&2));
        let mut independent = BTreeMap::new();
        independent.insert(3, "new three".to_string());
        independent.insert(2, "second".to_string());
        independent.insert(1, "first".to_string());
        assert_eq!(
            changed.values().collect::<Vec<_>>(),
            independent.values().collect::<Vec<_>>()
        );
        let mut separately_built = CatalogSnapshotMap::default();
        for (key, value) in independent {
            separately_built.insert(key, value);
        }
        assert_eq!(changed, separately_built);
        drop(changed);
        assert_eq!(
            original.values().map(String::as_str).collect::<Vec<_>>(),
            ["first", "old three"]
        );
        #[cfg(target_has_atomic = "ptr")]
        {
            assert_eq!(Arc::strong_count(&original.entries), 1);
            assert_eq!(Arc::strong_count(original.entries.get(&1).unwrap()), 1);
        }
    }

    fn kind(name: &str) -> Kind {
        Kind {
            kind_id: kind_id(name),
            kind_contract_revision: KindIdentity::from(alloc::format!("{name}@1")),
            startup_parameters: Vec::new(),
            shorthand: None,
            inputs: Vec::new(),
            outputs: Vec::new(),
            configuration: Vec::new(),
            semantic_laws: Vec::new(),
            limits: CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: 1,
                max_queue_bytes: 1,
            },
        }
    }

    #[test]
    fn actual_profile_extension_preserves_original_kind_truth_and_lookup() {
        let a = kind("snapshot/a");
        let b = kind("snapshot/b");
        let mut original = ProfileCatalog::new();
        original.insert_kind(a.clone()).unwrap();
        let mut extended = original.clone();
        extended.insert_kind(b.clone()).unwrap();
        assert_eq!(original.canonical_kind(&a.kind_id), Some(&a));
        assert_eq!(extended.canonical_kind(&b.kind_id), Some(&b));
        assert!(original.get(&b.kind_id).is_none());
        assert!(original.canonical_kind(&b.kind_id).is_none());
        assert_eq!(original.get(&a.kind_id), extended.get(&a.kind_id));
        assert_eq!(
            original.canonical_kind(&a.kind_id),
            extended.canonical_kind(&a.kind_id)
        );
        #[cfg(target_has_atomic = "ptr")]
        {
            assert!(core::ptr::eq(
                original.get(&a.kind_id).unwrap(),
                extended.get(&a.kind_id).unwrap()
            ));
            assert!(core::ptr::eq(
                original.canonical_kind(&a.kind_id).unwrap(),
                extended.canonical_kind(&a.kind_id).unwrap()
            ));
        }
        let before_duplicate = extended.clone();
        let mut changed_a = a.clone();
        changed_a.kind_contract_revision = KindIdentity::from("snapshot/a@2");
        assert!(extended.insert_kind(changed_a).is_err());
        assert_eq!(extended, before_duplicate);
        let mut independent = ProfileCatalog::new();
        independent.insert_kind(b.clone()).unwrap();
        independent.insert_kind(a.clone()).unwrap();
        assert_eq!(extended, independent);
        assert_eq!(extended.canonical_kinds().collect::<Vec<_>>(), [&a, &b]);
    }

    #[cfg(target_has_atomic = "ptr")]
    #[test]
    fn actual_profile_clone_keeps_read_trace_and_absent_kind_invalidation() {
        use crate::preparation_cache::read_trace::{CatalogueTable, TraceHandle};
        let a = kind("snapshot/a");
        let b = kind("snapshot/b");
        let mut original = ProfileCatalog::new();
        original.insert_kind(a.clone()).unwrap();
        let mut extended = original.clone();
        extended.insert_kind(b.clone()).unwrap();

        let trace = TraceHandle::new();
        let observed = original.traced(trace.clone());
        let clone = observed.clone();
        assert_eq!(clone.canonical_kind(&a.kind_id), Some(&a));
        assert!(clone.get(&b.kind_id).is_none());
        drop(clone);
        drop(observed);
        let reads = trace.reads().expect("all tracing clones retired");
        assert!(reads
            .iter()
            .any(|read| read.table == CatalogueTable::CanonicalKind
                && read.key == a.kind_id.as_str()));
        assert!(
            reads
                .iter()
                .any(|read| read.table == CatalogueTable::Projection
                    && read.key == b.kind_id.as_str())
        );
        assert!(original.same_read_context(&original.clone(), &reads));
        assert!(!original.same_read_context(&extended, &reads));

        let trace = TraceHandle::new();
        let observed = original.traced(trace.clone());
        assert_eq!(observed.canonical_kinds().collect::<Vec<_>>(), [&a]);
        drop(observed);
        // Whole enumeration conservatively rejects a narrow read set.
        assert!(trace.reads().is_none());
    }
}

#[cfg(test)]
#[path = "catalog_snapshot_storage/startup_tests.rs"]
mod startup_catalog_tests;
