//! Request ordering is soft preparation policy, never an occupation grant.
use super::*;
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PoolWaitingClass {
    Interactive,
    Batch,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PoolWaitingPolicy {
    Fifo,
    /// Oldest aged operation first, then interactive before batch. Within
    /// either class prefer a different requester from the last admission.
    /// The sealed completion policy ranks workers for that exact operation.
    InteractiveRequesterTurnWithAging {
        maximum_bypasses: u8,
    },
    InteractiveWithAging {
        maximum_bypasses: u8,
    },
    RequesterTurnWithAging {
        maximum_bypasses: u8,
    },
}
impl PoolWaitingPolicy {
    pub(super) fn valid(self) -> bool {
        self.maximum_bypasses()
            .is_none_or(|n| (1..=32).contains(&n))
    }
    fn maximum_bypasses(self) -> Option<u8> {
        match self {
            Self::Fifo => None,
            Self::InteractiveWithAging { maximum_bypasses }
            | Self::InteractiveRequesterTurnWithAging { maximum_bypasses }
            | Self::RequesterTurnWithAging { maximum_bypasses } => Some(maximum_bypasses),
        }
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PoolWaitingChoiceReason {
    Fifo,
    Interactive,
    InteractiveRequesterTurn,
    RequesterTurn,
    Aged,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolWaitingCandidate {
    pub operation: PoolOperationId,
    pub requester: String,
    pub class: PoolWaitingClass,
    pub sequence: u64,
    pub bypasses: u8,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolWaitingDecision {
    pub policy: PoolWaitingPolicy,
    pub operation: PoolOperationId,
    pub reason: PoolWaitingChoiceReason,
    pub candidates: Vec<PoolWaitingCandidate>,
}
impl BoundedPoolWaiting {
    fn choice(&self) -> Option<(usize, PoolWaitingChoiceReason)> {
        let oldest = |predicate: &dyn Fn(&Entry) -> bool| {
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| e.as_ref().filter(|e| predicate(e)).map(|e| (i, e.sequence)))
                .min_by_key(|(_, sequence)| *sequence)
                .map(|(i, _)| i)
        };
        // A continuously waiting request can be bypassed at most the configured
        // threshold plus 31 older aged requests, regardless of later arrivals.
        if let Some(maximum) = self.policy.maximum_bypasses() {
            if let Some(i) = oldest(&|e| e.bypasses >= maximum) {
                return Some((i, PoolWaitingChoiceReason::Aged));
            }
        }
        match self.policy {
            PoolWaitingPolicy::InteractiveRequesterTurnWithAging { .. } => {
                let interactive = |e: &Entry| e.operation.class == PoolWaitingClass::Interactive;
                let turn = |e: &Entry| {
                    self.last_requester
                        .as_ref()
                        .is_some_and(|last| last != &e.operation.requester)
                };
                if let Some(i) = oldest(&|e| interactive(e) && turn(e)) {
                    return Some((i, PoolWaitingChoiceReason::InteractiveRequesterTurn));
                }
                if let Some(i) = oldest(&interactive) {
                    return Some((i, PoolWaitingChoiceReason::Interactive));
                }
                if let Some(i) = oldest(&turn) {
                    return Some((i, PoolWaitingChoiceReason::RequesterTurn));
                }
            }
            PoolWaitingPolicy::InteractiveWithAging { .. } => {
                if let Some(i) = oldest(&|e| e.operation.class == PoolWaitingClass::Interactive) {
                    return Some((i, PoolWaitingChoiceReason::Interactive));
                }
            }
            PoolWaitingPolicy::RequesterTurnWithAging { .. } => {
                if let Some(last) = &self.last_requester {
                    if let Some(i) = oldest(&|e| &e.operation.requester != last) {
                        return Some((i, PoolWaitingChoiceReason::RequesterTurn));
                    }
                }
            }
            PoolWaitingPolicy::Fifo => {}
        }
        oldest(&|_| true).map(|i| (i, PoolWaitingChoiceReason::Fifo))
    }
    pub(super) fn first(&self) -> Option<usize> {
        self.choice().map(|(i, _)| i)
    }
    pub(super) fn decision(&self) -> PoolWaitingDecision {
        let (index, reason) = self.choice().expect("checked pending operation");
        PoolWaitingDecision {
            policy: self.policy,
            operation: self.entries[index]
                .as_ref()
                .unwrap()
                .operation
                .operation
                .clone(),
            reason,
            candidates: self
                .entries
                .iter()
                .flatten()
                .map(|e| PoolWaitingCandidate {
                    operation: e.operation.operation.clone(),
                    requester: e.operation.requester.clone(),
                    class: e.operation.class,
                    sequence: e.sequence,
                    bypasses: e.bypasses,
                })
                .collect(),
        }
    }
    pub(super) fn completed_selection(&mut self, operation: &PoolOperationId) {
        for entry in self.entries.iter_mut().flatten() {
            if &entry.operation.operation == operation {
                self.last_requester = Some(entry.operation.requester.clone());
            } else {
                entry.bypasses = entry.bypasses.saturating_add(1);
            }
        }
    }
}
