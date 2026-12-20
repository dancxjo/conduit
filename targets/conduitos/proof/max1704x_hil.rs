//! Physical Linux I²C proof independent of platform-specific unit fixtures.

extern crate alloc;

#[cfg(target_os = "linux")]
use conduit_core::*;
#[cfg(target_os = "linux")]
use conduit_i2c_transaction::contract::I2C_MAXIMUM_BYTES;
#[cfg(target_os = "linux")]
use conduitos::protocol_source;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
#[path = "../src/i2c_base/factory/tests/common.rs"]
mod custody;
#[cfg(target_os = "linux")]
#[path = "../src/protocol_kernel_fixture.rs"]
mod fixture;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use conduit_composite::KernelCompositeStatus;
    use conduit_i2c_transaction::linux::LinuxI2cProvider;
    use conduit_planner::{
        PlanningOptions, default_expanded_placements,
        plan_expanded_authoring_with_connection_limits,
    };
    use conduit_plot::{
        PortableExpressionProgram, check_syntax_document, expand_canonical_plot_for_authoring,
        parse_syntax_document,
    };
    use conduitos::{
        expression_host_call,
        i2c_base::{
            contract::{I2C_CALL, I2cContract},
            installation::{I2C_AUTHORITY, I2C_IMPLEMENTATION, I2cNativeIdentity, ReadyI2cBase},
            owner::I2cAttachment,
        },
        protocol_play::PreparedProtocolPlay,
    };
    use std::{collections::BTreeMap, fs::OpenOptions};

    pub(super) fn run() {
        let path = std::env::var_os("CONDUIT_PROOF_I2C_DEVICE").expect("assign the proof bus");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        // The proof operator assigns a dedicated bounded synchronous adapter.
        let provider = unsafe { LinuxI2cProvider::from_owned_attachment(file) }.unwrap();
        let contract = I2cContract::prepare().unwrap();
        let identity = I2cNativeIdentity {
            host_id: "host/max1704x-hil".into(),
            boot_id: "boot/max1704x-hil".into(),
            base_id: "base/max1704x-hil".into(),
            provider_instance_id: "provider/max1704x-hil".into(),
            provider_generation: 1,
            resource_pool_id: "resource/max1704x-hil".into(),
            resource_generation_id: ResourceGenerationId("max1704x-hil".into()),
            envelope_id: "envelope/max1704x-hil".into(),
            artifact_id: "artifact/linux-i2c-dev".into(),
        };
        let ready = unsafe {
            ReadyI2cBase::new(
                identity.clone(),
                I2cAttachment {
                    generation: 1,
                    minimum_address: 0x36,
                    maximum_address: 0x36,
                    resource_bytes: 32,
                },
                provider,
            )
        }
        .unwrap();
        let (startup, profile) = contract.catalogs();
        let source = include_str!("../../../plots/device-protocols/max1704x.conduit");
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let plot =
            expand_canonical_plot_for_authoring(&checked, "max1704x-read", &profile).unwrap();
        let mut host = HostAdvertisement {
            declared_name: None,
            protocol_version: PROTOCOL_VERSION,
            host_id: identity.host_id.clone(),
            boot_id: identity.boot_id.clone(),
            offer_generation: OfferGeneration(1),
            profile: "profile/max1704x-hil".into(),
            bases: vec![],
            resources: vec![],
            capabilities: vec![],
            planner_capabilities: vec![],
        };
        ready.append_to_advertisement(&mut host, &contract).unwrap();
        let bus = host.capabilities[0].clone();
        for gear in &plot.expanded.gears {
            if let [entry] = gear.configuration.as_slice() {
                let ConfigurationValue::Text(program) = &entry.value else {
                    panic!("checked expression");
                };
                host.capabilities.push(
                    expression_host_call::offer(
                        &PortableExpressionProgram::from_canonical_hex(program).unwrap(),
                        PortTemporal::Flow { closes: true },
                    )
                    .unwrap(),
                );
            }
        }
        let grant = AuthorityGrant {
            grant_id: "grant/max1704x-hil".into(),
            contract_id: I2C_AUTHORITY.into(),
            host_call_contract_id: I2C_CALL.into(),
            subject_kind: bus.kind_id.clone(),
            host_id: identity.host_id.clone(),
            boot_id: identity.boot_id.clone(),
            capability_id: bus.capability_id.clone(),
        };
        let hosts = [host];
        let placements = default_expanded_placements(&plot.expanded, &hosts).unwrap();
        let queues = fixture::queue_limits(&plot, &hosts, &placements, I2C_MAXIMUM_BYTES);
        let plan = plan_expanded_authoring_with_connection_limits(
            &plot,
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: I2C_MAXIMUM_BYTES,
                authority_grants: std::slice::from_ref(&grant),
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &queues.connections,
            &queues.boundaries,
        )
        .unwrap();
        let fragment = &plan.fragments[0];
        let scope = BaseCapabilityScope {
            host_id: identity.host_id,
            boot_id: identity.boot_id,
            base_instance_id: identity.provider_instance_id,
            base_provider_generation: identity.provider_generation,
            plan_id: plan.plan_id.clone(),
            active_play_id: bind_active_play(
                &plan.plan_id,
                &fragment.host_id,
                &fragment.boot_id,
                0,
            )
            .active_play_id,
            authority_grant_id: grant.grant_id,
            authority_contract_id: grant.contract_id,
            capability_id: grant.capability_id,
            implementation_id: I2C_IMPLEMENTATION.into(),
            operation_contract_id: grant.host_call_contract_id,
            subject_kind: grant.subject_kind,
            resource_pool_id: identity.resource_pool_id,
            resource_generation_id: identity.resource_generation_id,
            envelope_id: identity.envelope_id,
            maximum_parameter_bytes: I2C_MAXIMUM_BYTES,
            maximum_result_bytes: I2C_MAXIMUM_BYTES,
            maximum_work_units: 1,
            maximum_in_flight: 1,
            maximum_operations: 1,
        };
        let (table, handle, claim) = custody::possession(scope);
        let mut external = bus;
        external.host_calls.clear();
        external.resource_requirements.clear();
        let definition = fixture::definition(plan, external);
        let input = definition.boundary.input_fronts[0].external_port.clone();
        let output = definition.boundary.output_fronts[0].external_port.clone();
        let mut play =
            PreparedProtocolPlay::prepare(definition, ready, table, handle, claim).unwrap();
        play.start().unwrap();
        play.admit_input(
            &input.port_id,
            0,
            &ValuePayload {
                value_kind: input.value_kind,
                encoded: vec![],
            },
        )
        .unwrap();
        play.close_input(&input.port_id).unwrap();
        let mut value = ValuePayload {
            value_kind: output.value_kind,
            encoded: Vec::with_capacity(I2C_MAXIMUM_BYTES as usize),
        };
        for _ in 0..64 {
            play.step().unwrap();
            if let Some(sequence) = play.output_into(&output.port_id, &mut value).unwrap() {
                assert_eq!(sequence, 0);
                assert_reading(&value.encoded);
                play.complete_output(&output.port_id, sequence).unwrap();
                for _ in 0..16 {
                    if play.step().unwrap() == KernelCompositeStatus::Complete {
                        return;
                    }
                }
                panic!("sealed MAX1704x Play did not complete after delivery");
            }
        }
        panic!("sealed MAX1704x Play did not publish its reading");
    }

    fn assert_reading(encoded: &[u8]) {
        let value = StructuredInfoValue::from_canonical_bytes(encoded).unwrap();
        let StructuredInfoValueShape::Variant {
            tag: "sampled",
            payload,
        } = value.shape()
        else {
            panic!("gauge transaction produced {value:?}");
        };
        let StructuredInfoValueShape::Record(fields) = payload.shape() else {
            panic!("missing gauge quantities");
        };
        for (name, minimum, maximum) in [
            ("microvolts", 2_000_000, 5_000_000),
            ("soc_256ths_percent", 0, 110 * 256),
        ] {
            let field = fields.iter().find(|field| field.name() == name).unwrap();
            let StructuredInfoValueShape::Leaf(bytes) = field.value().shape() else {
                panic!("expected scalar");
            };
            let value = u64::from_le_bytes(bytes.try_into().unwrap());
            assert!((minimum..=maximum).contains(&value));
            println!("{name}={value}");
        }
    }
}
#[cfg(target_os = "linux")]
fn main() {
    linux::run();
}
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("MAX1704x HIL requires a Linux Host");
    std::process::exit(1);
}
