//! Opt-in capture and selection proof. The operator relays bounded test records
//! over stdin between two workers and a coordinator. Only two fixed proof
//! requests are permitted. No user content or installed credentials are used.
//!
//! The relay supplies one a and one b advertisement to the coordinator,
//! returns the two realization envelopes in that order, then delivers one
//! snapshot from each worker in the same order. Only POOL records are data.
//! The relay owns the process deadline. These captures are evaluated at each
//! producer's recorded instant. Replaying them cannot establish present health.
//! Both workers negotiate the selected sessions and execute one operation each.
//! After both requests, relay each tagged worker record in arrival order.
//! Return one coordinator record to that sender for Result and Terminal.
//! Released requires no reply. Never wait on the other worker to forward one.
//! All three live roles require CONDUIT_PROOF_OLLAMA_DIGEST with the same
//! preselected lowercase SHA-256 hex identity, independent of discovery.
//! Repeat envelope through release three times. Two controlled calibration
//! rounds time each fixed request on both Hosts. The mixed round uses those
//! exact-request adapter durations. The relay is outside production transport.
use conduit_core::*;
use conduit_kernel::{shared_pool::MemberKey, NodeId};
use conduit_plan_lowering::shared_pool_runtime::*;
use conduit_planner::resource_cost::*;
use conduit_std_host::{
    hosted_local_model::*, LocalModelPoolDemand, StdHost, StdHostComposition, StdHostConfig,
    ThreadTimer, TimerAdapter,
};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Read};

#[allow(dead_code)]
#[path = "../../../architecture/planner/tests/common/local_model_pool.rs"]
mod fixture;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    hard: PoolRealizationObservation,
    prior: ModelExecutionReport,
    current: ModelExecutionReport,
    now: MonotonicInstant,
}

fn emit(value: &impl Serialize) {
    let line = serde_json::to_string(value).unwrap();
    assert!(line.len() < 1_048_576);
    println!("POOL {line}");
}

fn receive<T: serde::de::DeserializeOwned>() -> T {
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .take(1_048_576)
        .read_line(&mut line)
        .unwrap();
    assert!(
        line.ends_with('\n'),
        "missing or overlong pool fixture record"
    );
    serde_json::from_str(&line).unwrap()
}

fn sign(host: &HostAdvertisement, stage: &str) -> SignId {
    format!("pair/{}/{stage}", host.boot_id.as_str()).into()
}
const METRIC: &str = "proof/paired-model-service@1";

fn pinned_digest() -> String {
    let digest = std::env::var("CONDUIT_PROOF_OLLAMA_DIGEST")
        .expect("supply the independently selected model digest to each live proof role");
    assert!(
        digest.len() == 64
            && digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "expected 64 lowercase hexadecimal digits"
    );
    digest
}

#[test]
#[ignore = "requires explicit worker identity, loopback Ollama and the paired proof coordinator"]
fn capture_worker() {
    let id = std::env::var("CONDUIT_PROOF_WORKER").unwrap();
    assert!(matches!(id.as_str(), "a" | "b"));
    let expected = pinned_digest();
    let model = std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap();
    let discovery =
        OllamaDiscovery::discover_at(&std::env::var("CONDUIT_PROOF_OLLAMA").unwrap(), &model)
            .unwrap();
    let digest = discovery.model_content_identity.clone();
    assert_eq!(
        digest, expected,
        "discovered model differs from the proof pin"
    );
    let adapter = discovery
        .initialize(4096, vec![LocalModelKindProfile::Generate])
        .unwrap();
    let mut host = StdHost::new_with_local_model(
        StdHostConfig {
            host_id: format!("proof/worker-{id}").into(),
            boot_id: format!("proof/worker-{id}/{}", std::process::id()).into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
        Box::new(adapter),
    )
    .unwrap();
    let ad = host.advertisement();
    emit(&(digest, ad));
    for round in 0..3 {
        let member: PoolRealizationEnvelope = receive();
        emit(&capture(&host, &member, round, &mut ThreadTimer, || {
            std::thread::sleep(std::time::Duration::from_millis(1))
        }));
        sessions::worker(&mut host, &member);
    }
}

fn capture(
    host: &StdHost,
    member: &PoolRealizationEnvelope,
    round: usize,
    timer: &mut impl TimerAdapter,
    pace: impl FnOnce(),
) -> Snapshot {
    let ad = host.advertisement();
    assert_eq!(ad.host_id, member.host_id);
    let resources = (0..member.resources.len())
        .map(|i| sign(ad, &format!("{round}/resource/{i}")))
        .collect::<Vec<_>>();
    let hard = host
        .observe_local_model_pool_realization(
            member,
            sign(ad, &format!("{round}/health")),
            &resources,
        )
        .unwrap();
    let mut sampler = ModelCostSampler::admit(
        ad,
        &member.capability_id,
        ModelCostSamplingPolicy {
            validity_microseconds: 1_000_000,
            maximum_sampling_microseconds: 500_000,
            minimum_interval_microseconds: 1000,
            maximum_attempts: 2,
        },
    )
    .unwrap();
    let artifact = ArtifactId::from(METRIC);
    let revision = CostCalibrationRevision::new(&artifact, 1).unwrap();

    let mut sample = |stage| {
        host.observe_local_model_execution(
            &mut sampler,
            &sign(ad, &format!("{round}/{stage}")),
            revision,
            timer,
        )
        .unwrap()
        .report()
        .unwrap()
    };
    let prior = sample("prior");
    pace();
    let current = sample("current");
    let now = timer
        .monotonic_observation(&ad.host_id, &ad.boot_id)
        .unwrap();
    Snapshot {
        hard,
        prior,
        current,
        now,
    }
}

#[test]
#[ignore = "requires two independently captured worker records on stdin"]
fn coordinate_workers() {
    assert_eq!(
        std::env::var("CONDUIT_PROOF_WORKER").as_deref(),
        Ok("coordinator"),
        "requires a bounded paired proof relay"
    );
    let expected = pinned_digest();
    let (digest, a): (String, HostAdvertisement) = receive();
    let (second, b): (String, HostAdvertisement) = receive();
    assert_eq!(digest, expected);
    assert_eq!(digest, second);
    assert_ne!(a.host_id, b.host_id);
    coordinate(a, b, &expected, None);
}
#[path = "paired_model_dispatch/exchange.rs"]
mod exchange;
#[path = "paired_model_dispatch/sessions.rs"]
mod sessions;

fn coordinate(
    a: HostAdvertisement,
    b: HostAdvertisement,
    digest: &str,
    mut workers: Option<&mut [StdHost; 2]>,
) {
    let plot = fixture::expanded();
    let hosts = [fixture::consumer_host(&plot.gears[0].checked_front()), a, b];
    let plan = sessions::plan(&plot, &hosts);
    assert!(verify_plan(&plan));
    let members = &plan.fragments[0].shared_pools[0].realization_envelope;
    assert_eq!(members.len(), 2);
    let ordered = [1, 2].map(|i| {
        members
            .iter()
            .find(|r| r.host_id == hosts[i].host_id)
            .unwrap()
    });
    for member in ordered {
        assert_eq!(
            member.artifact_id.as_str(),
            format!("{}/{digest}", conduit_ai::LOCAL_MODEL_ARTIFACT)
        );
        assert_eq!(
            member.implementation_id.as_str(),
            conduit_ai::LOCAL_MODEL_IMPLEMENTATION
        );
    }
    let pool_id = &plan.fragments[0].shared_pools[0].pool_id;
    let mut pool =
        HostedSharedPool::<2, 256, 32>::new(&plan, 0, pool_id.clone(), NodeId(10), 1).unwrap();
    let mut samples = selection::Samples::default();
    for round in 0..3 {
        let records = if let Some(pair) = workers.as_ref() {
            [0, 1].map(|i| {
                let record = capture(
                    &pair[i],
                    ordered[i],
                    round,
                    &mut Clock(i as u64 * 10_000_000 + round as u64 * 100_000),
                    || {},
                );
                serde_json::from_slice(&serde_json::to_vec(&record).unwrap()).unwrap()
            })
        } else {
            for member in ordered {
                emit(member);
            }
            [receive(), receive()]
        };
        // Make the deterministic lane exercise reverse routing regardless of
        // test-process timer resolution. Only live roles use measured samples.
        if round == 2 && workers.is_some() {
            samples.use_fixture_times();
        }
        selection::compare(
            &plan,
            &hosts,
            &records,
            workers.as_deref_mut(),
            &mut pool,
            round,
            &mut samples,
        );
    }
}

#[path = "paired_model_dispatch/selection.rs"]
mod selection;

#[path = "../../../architecture/planner/tests/common/local_model.rs"]
mod providers;

struct Controlled(conduit_ai::LocalModelOffer);
impl HostedLocalModelAdapter for Controlled {
    fn offer(&self) -> &conduit_ai::LocalModelOffer {
        &self.0
    }
    fn current_pool_health(&self) -> PoolRealizationHealth {
        PoolRealizationHealth::Ready
    }
    fn execute(
        &mut self,
        _: &PlannedGear,
        input: &[u8],
        output: &mut Vec<u8>,
    ) -> LocalModelAdapterTerminal {
        use conduit_ai::*;
        let contract = llm_contract(LLM_GENERATE_KIND).unwrap();
        let result = ModelDerivedResult {
            provenance: ModelResultProvenance::ModelDerived,
            payload_kind: contract.result_payload_kind.as_str().into(),
            payload: b"fixture".to_vec(),
            implementation_identity: format!(
                "{}/{}",
                LOCAL_MODEL_IMPLEMENTATION, self.0.identity.model_content_identity
            ),
            request_identity: "fixture/request".into(),
            run_identity: "fixture/run".into(),
            confidence: None,
            disposition: ModelResultDisposition::Produced,
            determinism: self.0.determinism,
            accounting: ModelWorkAccounting {
                input_bytes: input.len() as u64,
                context_items: 1,
                output_bytes: 7,
                work_units: 1,
                history_items: 0,
            },
        };
        serde_json::to_writer(output, &result).unwrap();
        LocalModelAdapterTerminal::Produced
    }
}
struct Clock(u64);
impl TimerAdapter for Clock {
    fn wait(&mut self, _: std::time::Duration) {
        panic!("unexpected wait")
    }
    fn monotonic_observation(&mut self, host: &HostId, boot: &BootId) -> Option<MonotonicInstant> {
        self.0 += 1000;
        let clock = MonotonicClockIdentity::new(
            host.clone(),
            boot.clone(),
            "fixture/time".into(),
            TemporalScale::Microseconds,
            1,
            1,
        )
        .unwrap();
        Some(MonotonicInstant::new(self.0, clock).unwrap())
    }
}

#[test]
fn independent_worker_clocks_and_occupation_reach_one_dispatcher() {
    let mut model =
        providers::local_model_provider("paired", 1, (1, 1, 1), LocalModelKindProfile::Generate)
            .provider;
    model.limits.work = conduit_ai::LlmWorkBounds::new(4096, 1, 4096, 4096, 0).unwrap();
    let mut workers = ["a", "b"].map(|id| {
        StdHost::new_with_local_model(
            StdHostConfig {
                host_id: format!("proof/{id}").into(),
                boot_id: format!("proof/{id}/boot").into(),
                offer_generation: OfferGeneration(1),
            },
            StdHostComposition::minimal(),
            Box::new(Controlled(model.clone())),
        )
        .unwrap()
    });
    let [a, b] = workers.each_ref().map(|w| w.advertisement().clone());
    coordinate(
        a,
        b,
        &model.identity.model_content_identity,
        Some(&mut workers),
    );
}
