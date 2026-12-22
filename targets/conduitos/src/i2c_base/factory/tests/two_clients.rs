extern crate std;
use super::*;
use crate::protocol_source::{
    PreparedProtocolEntry, ProtocolSourcePackage, ProtocolSpecializationRequest as Request,
    ProtocolValueReference,
};
use alloc::{sync::Arc, vec::Vec};
use std::sync::Mutex;
struct Bus(Arc<Mutex<Vec<u8>>>);
impl I2cProvider for Bus {
    fn transact(
        &mut self,
        request: &I2cTransaction<'_>,
        input: &mut [u8],
    ) -> Result<usize, I2cDisposition> {
        assert_eq!(request.write(), &[0x10]);
        assert!(input.is_empty());
        self.0.lock().unwrap().push(request.address());
        match request.address() {
            0x70 => Ok(0),
            0x71 => Err(I2cDisposition::NotAcknowledged),
            _ => panic!("unplanned address"),
        }
    }
    fn revoke(&mut self) {}
}
fn request(ty: &StructuredInfoType, address: u8) -> ValuePayload {
    let StructuredInfoTypeShape::Record { fields, .. } = ty.shape() else {
        panic!()
    };
    let value = StructuredInfoValue::record(
        ty.clone(),
        fields
            .iter()
            .map(|f| {
                let ty = f.value_type();
                let value = match f.name() {
                    "address" => StructuredInfoValue::leaf(ty.clone(), vec![address]),
                    "read" => StructuredInfoValue::leaf(ty.clone(), vec![0]),
                    "write" => {
                        let element = StructuredInfoType::leaf(kind_id("value/u8")).unwrap();
                        StructuredInfoValue::sequence(
                            ty.clone(),
                            vec![StructuredInfoValue::leaf(element, vec![0x10]).unwrap()],
                        )
                    }
                    _ => panic!(),
                }
                .unwrap();
                StructuredFieldValue::new(f.name(), value).unwrap()
            })
            .collect(),
    )
    .unwrap();
    ValuePayload {
        value_kind: ty.profile().unwrap().value_kind().clone(),
        encoded: value.canonical_bytes().unwrap(),
    }
}
#[test]
fn two_clients_keep_their_own_bus_results_across_early_close() {
    run(false);
}

#[test]
fn both_clients_retain_success_and_failure_while_outputs_wait() {
    run(true);
}

fn run(pressured: bool) {
    let reference = |name: &str| ProtocolValueReference {
        type_name: name.into(),
        maximum_bytes: 4096,
    };
    let package = ProtocolSourcePackage::compile(
        include_str!("../../../../../../plots/device-protocols/i2c-two-clients.conduit").into(),
        &[
            Request::Merge {
                value: reference("TaggedRequest"),
            },
            Request::ExactZip {
                left: reference("Caller"),
                right: reference("I2cResult"),
            },
        ],
    )
    .unwrap();
    let source =
        PreparedProtocolEntry::prepare(&serde_json::to_vec(&package).unwrap(), "two-client-i2c")
            .unwrap();
    let ty = source.input_schema(&port_id("first")).unwrap();
    let mut output = ValuePayload {
        value_kind: source
            .output_schema(&port_id("first-result"))
            .unwrap()
            .profile()
            .unwrap()
            .value_kind()
            .clone(),
        encoded: Vec::with_capacity(4096),
    };
    let count = if pressured { 4 } else { 2 };
    let trace = Arc::new(Mutex::new(Vec::with_capacity(count)));
    let mut play = common::prepare_bus(source, Bus(trace.clone()), count as u32);
    play.start().unwrap();
    let inputs = [
        ("second", 0x71),
        ("first", 0x70),
        ("first", 0x71),
        ("second", 0x70),
    ];
    for (index, &(name, address)) in inputs[..count].iter().enumerate() {
        let port = port_id(name);
        let sequence = if index < 2 { 0 } else { 1 };
        play.admit_input(&port, sequence, &request(&ty, address))
            .unwrap();
        if !pressured || index >= 2 {
            play.close_input(&port).unwrap();
        }
        for _ in 0..64 {
            play.step().unwrap();
        }
    }
    // Keep both first replies pending while the later transactions progress.
    if pressured {
        for name in ["first-result", "second-result"] {
            assert_eq!(
                play.output_into(&port_id(name), &mut output).unwrap(),
                Some(0)
            );
            let original = output.clone();
            for _ in 0..64 {
                play.step().unwrap();
            }
            assert_eq!(
                play.output_into(&port_id(name), &mut output).unwrap(),
                Some(0)
            );
            assert_eq!(output, original);
        }
    }
    let mut seen = [0usize; 2];
    for _ in 0..512 {
        let status = play.step().unwrap();
        for (index, name) in ["first-result", "second-result"].into_iter().enumerate() {
            let port = port_id(name);
            if let Some(seq) = play.output_into(&port, &mut output).unwrap() {
                assert_eq!(seq as usize, seen[index]);
                let expected = if index == seen[index] {
                    "completed"
                } else {
                    "not-acknowledged"
                };
                let value = StructuredInfoValue::from_canonical_bytes(&output.encoded).unwrap();
                assert!(
                    matches!(value.shape(),StructuredInfoValueShape::Variant{tag,..} if tag==expected)
                );
                seen[index] += 1;
                play.complete_output(&port, seq).unwrap();
            }
        }
        if status == conduit_composite::KernelCompositeStatus::Complete {
            assert_eq!(seen, [count / 2; 2]);
            assert_eq!(
                trace.lock().unwrap().as_slice(),
                &[0x71, 0x70, 0x71, 0x70][..count]
            );
            return;
        }
    }
    panic!("bus failed to drain, seen={seen:?}");
}
