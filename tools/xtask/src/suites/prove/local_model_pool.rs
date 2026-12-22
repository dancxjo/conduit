use crate::{process::Step, proof::ProofClass};

pub const PROVE_LOCAL_MODEL_POOL_STEPS: &[Step] = &[
    Step::typed(
        "prove.local-model-pool.plan-play",
        "Prove two exact llm/generate Hosts use bounded in-Plan selection, refusal, and fresh replanning truth",
        "cargo",
        &["test", "-p", "conduit-planner", "--test", "local_model_pool", "--test", "replan_triggers"],
        None,
        None,
        Some(ProofClass::HostedIntegration),
        &[],
    ),
    Step::typed(
        "prove.local-model-pool.selection",
        "Prove finite capacity, current multi-resource observations, provider loss, stale truth, and sealed-envelope refusal",
        "cargo",
        &["test", "-p", "conduit-kernel", "--test", "shared_pool_selection"],
        None,
        None,
        Some(ProofClass::DeterministicUnit),
        &[],
    ),
    Step::typed(
        "prove.local-model-pool.paired-dispatch",
        "Exercise checked selection, bidirectional sessions and independent release with two deterministic workers",
        "cargo",
        &["test", "--locked", "-p", "conduit-std-host", "--test", "paired_model_dispatch"],
        None,
        None,
        Some(ProofClass::HostedIntegration),
        &[],
    ),
];
