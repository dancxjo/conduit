//! Real selected Pico acquisition and waits for the authored finite appliance.
//! This diagnostic is not Body membership, recorder ACK or physical acceptance.
extern crate alloc;
use crate::{probe_heap, usb_link::UsbLinkSession};
use alloc::boxed::Box;
use conduit_core as c;
use conduit_environment_runtime::appliance::{
    make_material::{ApplianceMakeMaterial, StagedMakeAppliance},
    ApplianceBack,
};
use conduit_environment_runtime::publication::PublicationAcquisition;
use conduit_kernel::{self as k, scheduler::SchedulerStatus};
use conduit_pulse_capture::{installation::*, owner::*, *};
use conduit_rp2040_pulse_capture::PicoPulseCapture;
use core::fmt::Write;
use embassy_rp::{clocks::RoscRng, peripherals::PIO1};
use embassy_time::{Duration, Instant, Timer};

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    let location = info.location();
    let (peak, retained, _) = probe_heap::ALLOCATOR.observation();
    crate::kernel_fault::record(
        3,
        peak,
        retained,
        0,
        0,
        location.map_or(0, |l| l.line()),
        location.map_or(0, |l| l.column()),
    );
    embassy_rp::rom_data::reset_to_usb_boot(0, 0);
    loop {
        cortex_m::asm::wfi();
    }
}

#[inline(never)]
fn stage(boot: &str) -> Box<StagedMakeAppliance> {
    // The only source of this document is the checked build output linked into
    // this independently trusted firmware artifact, never a USB/network input.
    let material: ApplianceMakeMaterial = serde_json::from_slice(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/appliance-material.json"
    )))
    .unwrap();
    // SAFETY: Root's firmware trust covers the complete compiled-in material.
    // Actual current-Boot possession is established separately below.
    Box::new(unsafe { material.stage_for_boot(boot.into()) }.unwrap())
}

include!(concat!(env!("OUT_DIR"), "/appliance-placements.rs"));
fn read_placement(
    id: &c::PlacementId,
) -> Result<c::PlannedGear, conduit_environment_runtime::appliance::preparation::PreparationRefusal>
{
    use conduit_environment_runtime::appliance::preparation::PreparationRefusal;
    let (_, bytes) = APPLIANCE_PLACEMENTS
        .iter()
        .find(|(key, _)| *key == id.as_str())
        .ok_or(PreparationRefusal::Source)?;
    serde_json::from_slice(bytes).map_err(|_| PreparationRefusal::Source)
}

pub async fn run(electrical: PicoPulseCapture<'static, PIO1, 0>, link: &mut UsbLinkSession) {
    Timer::after(Duration::from_secs(2)).await;
    if let Some(fault) = crate::kernel_fault::take() {
        link.wait_connection().await;
        let mut line = heapless::String::<256>::new();
        writeln!(line, "{{\"schema\":\"conduit.appliance-pico@1\",\"phase\":\"recovered-fault\",\"kind\":{},\"heap_peak\":{},\"heap_retained\":{}}}", fault[1], fault[2], fault[3]).unwrap();
        let _ = link.write_text(&line).await;
        loop {
            let _ = crate::bootsel::wait_for_request(link).await;
        }
    }
    let mut rng = RoscRng;
    let mut boot = heapless::String::<96>::new();
    write!(
        boot,
        "pico-appliance/{:016x}{:016x}",
        rng.next_u64(),
        rng.next_u64()
    )
    .unwrap();
    let identity = crate::appliance_native::identity(boot.as_str());
    // SAFETY: this Root exclusively owns the passed PIO1/SM0/DMA2/GP2 provider;
    // the existing Pico provider implements bounded failure and quiescence.
    let ready = unsafe {
        ReadyPulseBase::new(
            identity.clone(),
            PulseAttachment {
                generation: 1,
                resource_bytes: 64,
                limits: conduit_rp2040_pulse_capture::LIMITS,
            },
            electrical,
        )
    }
    .unwrap();
    let staged = stage(boot.as_str());
    // Root policy admits the same four operations as the existing non-HTTP
    // physical bench. Compiled Source cannot enlarge that native possession.
    assert_eq!(staged.count(), 4);
    let plan = staged.plan();
    let fragment = &plan.fragments[0];
    assert_eq!(fragment.host_id, identity.host_id);
    assert_eq!(fragment.boot_id, identity.boot_id);
    let active = c::bind_active_play(&plan.plan_id, &fragment.host_id, &fragment.boot_id, 0);
    let pulse = fragment
        .placements
        .iter()
        .find(|g| g.kind_id.as_str() == PULSE_READ_KIND)
        .unwrap();
    let (table, handle, claim) =
        crate::kernel_authority::possession(&identity, &plan.plan_id, &active);
    // bind_selected independently checks the actual retained provider, exact
    // selected Base/artifact/profile/resource and issued current-Play possession.
    let mut owner = ready
        .bind_selected(
            table,
            handle,
            claim,
            &PulseReadContract::prepare().unwrap(),
            conduit_plan_lowering::selected_operation::SelectedOperationPlan {
                fragment,
                lowered: &staged.layout().lowered,
                active: &active,
                placement_id: &pulse.placement_id,
            },
        )
        .unwrap();
    let timer = fragment
        .placements
        .iter()
        .find(|g| g.kind_id.as_str() == conduit_time::TICK_KIND)
        .unwrap();
    assert_eq!(
        timer.implementation_id.as_str(),
        "fixture/appliance/timer@1"
    );
    assert_eq!(timer.artifact_id.as_str(), "fixture/appliance/timer@1");
    assert_eq!(timer.host_calls.len(), 1);
    assert_eq!(
        timer.host_calls[0].contract_id.as_str(),
        c::WAIT_HOST_CALL_CONTRACT
    );
    // Native possession is now bound to the verified Plan. Retire the complete
    // contracts before initializing software or allocating the kernel.
    let consuming = (*staged).retire_plan();
    let mut prepared = consuming.prepare(read_placement).unwrap();
    let pulse_node = prepared.prepared.pulse_node;
    let tick_node = prepared.prepared.tick_node;
    let count = prepared.count;
    let period = prepared.period_ms;
    let k = &mut prepared.prepared;
    let (peak, retained, allocations) = probe_heap::ALLOCATOR.observation();
    let mut line = heapless::String::<384>::new();
    writeln!(line,"{{\"schema\":\"conduit.appliance-pico@1\",\"phase\":\"prepared\",\"material_bytes\":{},\"heap_peak\":{peak},\"heap_retained\":{retained},\"samples\":{count},\"period_ms\":{period}}}", include_bytes!(concat!(env!("OUT_DIR"), "/appliance-material.json")).len()).unwrap();
    // No reader is required to start or pace acquisition. USB writes are only
    // post-Play; all recurring work uses the pre-existing finite kernel.
    let prepared_line = line;
    probe_heap::ALLOCATOR.seal();
    let mut pending_timer: Option<(k::NodeId, k::RequestId, Instant)> = None;
    // This finite diagnostic checks that the authored sequential appliance
    // commits exactly one outcome before issuing its next electrical request.
    let mut publications = PublicationAcquisition::prepare(pulse_node);
    let mut acquisition = [None; 4];
    let mut calls = 0u64;
    let mut drained = false;
    for _ in 0..count * 2000 {
        if let Some((node, request, deadline)) = pending_timer {
            if Instant::now() >= deadline {
                k.kernel
                    .complete_host_call(
                        node,
                        request,
                        k::HostCallOutcome {
                            disposition: k::HostCallDisposition::Completed,
                            output: None,
                            failure: None,
                        },
                    )
                    .unwrap();
                pending_timer = None;
            }
        }
        let mut serviced = false;
        // Keep the next pulse in its admitted kernel slot until its predecessor
        // reaches the publication Back. Other Host Calls can still make progress.
        if let Some(request) = k.kernel.next_host_request_matching(|request| {
            request.node != pulse_node || !publications.has_pending()
        }) {
            serviced = true;
            let input = k.kernel.host_value(request.input.value).unwrap();
            let mut capture = None;
            let bytes = if request.node == pulse_node {
                calls += 1;
                let mut started = None;
                let bytes = owner
                    .invoke_observing_acquisition(
                        request.node,
                        request.call,
                        request.request,
                        input,
                        |node, id| {
                            assert_eq!(node, pulse_node);
                            assert_eq!(id, request.request);
                            started = Some(Instant::now().as_millis());
                        },
                    )
                    .await
                    .unwrap();
                capture = Some(started);
                Some(bytes)
            } else if request.node == tick_node {
                assert!(pending_timer.is_none());
                let duration = u64::from_le_bytes(input.try_into().unwrap());
                assert_eq!(duration, period);
                pending_timer = Some((
                    request.node,
                    request.request,
                    Instant::now() + Duration::from_millis(duration),
                ));
                continue;
            } else {
                k.selectors[usize::from(request.node.0)]
                    .as_mut()
                    .unwrap()
                    .select(input)
                    .unwrap()
            };
            let output = bytes.map(|bytes| {
                k::BoundedValueRef::new(k.kernel.store_host_value(bytes).unwrap(), 1024).unwrap()
            });
            k.kernel
                .complete_host_call(
                    request.node,
                    request.request,
                    k::HostCallOutcome {
                        disposition: k::HostCallDisposition::Completed,
                        output,
                        failure: None,
                    },
                )
                .unwrap();
            if let Some(started) = capture {
                publications
                    .complete_capture(request.node, request.request, started)
                    .unwrap();
            }
        }
        let status = k.kernel.step().unwrap();
        for driver in k.kernel.drivers() {
            let ApplianceBack::Publication(back) = driver else {
                continue;
            };
            let Some(snapshot) = back.snapshot() else {
                continue;
            };
            if snapshot.sequence <= publications.committed() {
                continue;
            }
            let capture = publications.commit(&snapshot).unwrap();
            let publication = capture.publication();
            acquisition[publication.channel.index()] = Some((
                publication.sequence,
                capture.request(),
                capture.sampled_at_boot_ms(),
            ));
        }
        match status {
            SchedulerStatus::Drained => {
                drained = true;
                break;
            }
            SchedulerStatus::Idle if !serviced => {
                if let Some((_, _, deadline)) = pending_timer {
                    Timer::at(deadline).await;
                }
            }
            _ => {}
        }
    }
    assert!(
        drained
            && !publications.has_pending()
            && publications.committed() == count
            && calls == count
            && u64::from(owner.inspection().completed_operations) == count
    );
    let (peak, retained, after) = probe_heap::ALLOCATOR.observation();
    assert_eq!(allocations, after);
    link.wait_connection().await;
    let _ = link.write_text(&prepared_line).await;
    let mut line = heapless::String::<384>::new();
    writeln!(line,"{{\"schema\":\"conduit.appliance-pico@1\",\"phase\":\"drained\",\"heap_peak\":{peak},\"heap_retained\":{retained},\"post_seal_allocations\":{},\"capture_operations\":{calls}}}", after - allocations).unwrap();
    let _ = link.write_text(&line).await;
    for driver in k.kernel.drivers() {
        if let ApplianceBack::Publication(back) = driver {
            if let Some(snapshot) = back.snapshot() {
                let mut line = heapless::String::<256>::new();
                writeln!(line,"{{\"schema\":\"conduit.appliance-pico@1\",\"phase\":\"retained-publication\",\"channel\":\"{}\",\"sequence\":{},\"canonical_bytes\":{}}}", snapshot.channel.kind_id(), snapshot.sequence, snapshot.canonical.len()).unwrap();
                let _ = link.write_text(&line).await;
                let (sequence, request, started) = acquisition[snapshot.channel.index()]
                    .expect("retained publication acquisition");
                assert_eq!(sequence, snapshot.sequence);
                if let Some(ticks) = started {
                    line.clear();
                    writeln!(line, r#"{{"schema":"conduit.appliance-pico@1","phase":"retained-acquisition","boot":"{boot}","sequence":{sequence},"pulse_request":{},"acquired_ms":{ticks}}}"#, request.0).unwrap();
                    let _ = link.write_text(&line).await;
                }
            }
        }
    }
    loop {
        let _ = crate::bootsel::wait_for_request(link).await;
    }
}
