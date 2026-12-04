//! Preparation funding for the selected recording Back, not storage authority.
use super::*;

#[test]
fn prepared_recording_back_stays_inside_its_explicit_heap_receipt() {
    let contract = ObservationContract::prepare().unwrap();
    // The combined canonical prefix bounds all four identifiers; 128 bytes
    // each is not necessarily a valid combination. Exercise the largest
    // jointly admissible equal-length context, not an impossible shape.
    let width = (1..=128)
        .rev()
        .find(|&width| {
            let host: c::HostId = "h".repeat(width).into();
            let boot: c::BootId = "b".repeat(width).into();
            let plan: c::PlanId = "p".repeat(width).into();
            let play: c::ActivePlayId = "a".repeat(width).into();
            PreparedRecordingSnapshot::content_bytes(
                RecordingContext {
                    host: &host,
                    boot: &boot,
                    plan: &plan,
                    play: &play,
                },
                &contract,
                MAXIMUM_CHUNK_SAMPLES,
            )
            .is_ok()
        })
        .unwrap();
    assert!(width < 128);
    let long_host: c::HostId = "h".repeat(width).into();
    let long_boot: c::BootId = "b".repeat(width).into();
    let long_plan: c::PlanId = "p".repeat(width).into();
    let long_play: c::ActivePlayId = "a".repeat(width).into();
    for long in [false, true] {
        for samples in [1, MAXIMUM_CHUNK_SAMPLES] {
            let context = || {
                if long {
                    RecordingContext {
                        host: &long_host,
                        boot: &long_boot,
                        plan: &long_plan,
                        play: &long_play,
                    }
                } else {
                    super::context()
                }
            };
            let extent =
                PreparedRecordingSnapshot::content_bytes(context(), &contract, samples).unwrap();
            let reference = c::BoundedResourceRef {
                identity: c::ResourceSemanticIdentity::from_digest([1; 32]),
                content_profile: c::kind_id("text/json-utf8@1"),
                access_class: "resource/snapshot@1".into(),
                extent: c::ResourceExtent {
                    bytes: extent as u64,
                    items: Some(1),
                },
                lifetime: c::ResourceLifetime {
                    version: c::ResourceVersionIdentity::from_digest([2; 32]),
                    expires_at: long.then(|| c::TemporalInstant {
                        ticks: 1000,
                        scale: c::TemporalScale::Milliseconds,
                        clock_basis: "c".repeat(c::MAXIMUM_TEMPORAL_IDENTITY_BYTES),
                        resolution_ticks: 1,
                        uncertainty_ticks: 0,
                    }),
                },
            };
            let bound =
                RecordingSnapshotBack::preparation_backing_bound(&contract, &reference).unwrap();
            let ((back, observer), allocation) = allocation_probe::observe(|| {
                RecordingSnapshotBack::prepare(context(), &contract, samples, &reference).unwrap()
            });
            assert!(
                allocation.peak_bytes <= bound,
                "{allocation:?} exceeds {bound}"
            );
            assert!(back.retained_backing_bytes().unwrap() <= bound);
            assert_eq!(observer.encoded_reference(), reference.encode().unwrap());
        }
    }
    let invalid = c::BoundedResourceRef {
        identity: c::ResourceSemanticIdentity::from_digest([1; 32]),
        content_profile: c::kind_id(""),
        access_class: "resource/snapshot@1".into(),
        extent: c::ResourceExtent {
            bytes: 1,
            items: Some(1),
        },
        lifetime: c::ResourceLifetime {
            version: c::ResourceVersionIdentity::from_digest([2; 32]),
            expires_at: None,
        },
    };
    assert!(RecordingSnapshotBack::preparation_backing_bound(&contract, &invalid).is_none());
}
