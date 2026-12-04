//! Fixture-owned biography custody, separate from selected State/JSON files.
//! Archives preserve actual lifecycle evidence; they grant no producer authority.
use conduit_body::{
    Body, BodyBiographyArchiveSegment, BodyBiographyEvidence, BodyLifecycleEvent, BodyMembership,
    Wake,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::Path,
};

const CHECKPOINT: &str = "recording-history.json";
#[derive(Serialize, Deserialize)]
pub(super) struct History {
    evidence: BodyBiographyEvidence,
    // Oldest first, retaining every exact segment in this finite CPU fixture.
    archives: Vec<BodyBiographyArchiveSegment>,
}
impl History {
    pub(super) fn born(body: Body) -> Self {
        let membership = BodyMembership::new(body.body_id.clone()).unwrap();
        Self {
            evidence: BodyBiographyEvidence::born(body, membership, "Recorder CPU fixture".into())
                .unwrap(),
            archives: Vec::new(),
        }
    }
    pub(super) fn body(&self) -> &Body {
        &self.evidence.body
    }
    /// Supply the actual body AFTER workload changes, BEFORE creating its Wake.
    pub(super) fn before_wake(&mut self, body: Body) {
        assert!(body.events.starts_with(&self.evidence.body.events));
        let mut sequence = self.evidence.last_sequence();
        let additions: Vec<_> = body.events[self.evidence.body.events.len()..]
            .iter()
            .map(|event| {
                assert!(matches!(
                    event,
                    BodyLifecycleEvent::PlotAdmitted { .. }
                        | BodyLifecycleEvent::PlotRemoved { .. }
                ));
                sequence = sequence.checked_add(1).unwrap();
                (event.sign_id().clone(), sequence)
            })
            .collect();
        if additions.is_empty() {
            assert_eq!(body, self.evidence.body);
        } else {
            self.evidence
                .append_body_workload_events(body, &additions)
                .unwrap();
        }
    }
    /// Supply the genuine terminal Wake, including actual Started/terminal Signs,
    /// and the actual body produced by retain_after_lull for that same Wake.
    pub(super) fn after_run(&mut self, body: Body, terminal: Wake) {
        let sequence = self.evidence.last_sequence().checked_add(1).unwrap();
        self.evidence.append_wake(body, terminal, sequence).unwrap();
        self.assert_valid();
    }
    pub(super) fn assert_valid(&self) {
        self.evidence.validate().unwrap();
        let mut previous = None;
        for (index, segment) in self.archives.iter().enumerate() {
            segment.validate().unwrap();
            assert_eq!(segment.body_id, self.evidence.body_id);
            assert_eq!(segment.ordinal, index as u64 + 1);
            assert_eq!(segment.previous_digest, previous);
            previous = Some(segment.digest);
        }
        match self.archives.last() {
            Some(head) => head.validate_as_head_of(&self.evidence).unwrap(),
            None => assert!(self.evidence.compaction.is_none()),
        }
    }
    /// Archive completed Wakes, then (only if needed) exact workload history to
    /// leave twelve signs for three subsequent workload-change/Wake/lull rounds.
    /// Persist archives and active evidence as ONE synced checkpoint before the
    /// compacted body escapes. Call before the immutable-file inventory begins.
    pub(super) fn compact_and_checkpoint(&mut self, root: &Path) -> Body {
        let mut next: Self = serde_json::from_slice(&serde_json::to_vec(self).unwrap()).unwrap();
        while let Some(segment) = next.evidence.seal_oldest_terminal_wake().unwrap() {
            next.archives.push(segment);
        }
        while next.evidence.body.sign_ids.len() + 12 > conduit_body::MAX_BODY_SIGNS {
            let segment = next
                .evidence
                .seal_body_workload_history()
                .unwrap()
                .expect("actual archived history must make room without dropping evidence");
            next.archives.push(segment);
        }
        next.assert_valid();
        let temporary = root.join("recording-history.next");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .unwrap();
        file.write_all(&serde_json::to_vec(&next).unwrap()).unwrap();
        file.sync_all().unwrap();
        drop(file);
        fs::rename(&temporary, root.join(CHECKPOINT)).unwrap();
        File::open(root).unwrap().sync_all().unwrap();
        let loaded = Self::open(root);
        assert_eq!(loaded.evidence, next.evidence);
        assert_eq!(loaded.archives, next.archives);
        *self = loaded;
        self.body().clone()
    }
    pub(super) fn open(root: &Path) -> Self {
        let history: Self =
            serde_json::from_slice(&fs::read(root.join(CHECKPOINT)).unwrap()).unwrap();
        history.assert_valid();
        history
    }
}
