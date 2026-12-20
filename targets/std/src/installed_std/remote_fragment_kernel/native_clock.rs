//! Dispatch the protected fragment's selected native Ambient Source.
use super::*;
use crate::selected_native_source::PreparedNativeSource;
use conduit_kernel::{scheduler::HostCallCancellation, HostCallId};

pub(super) struct NativeClock {
    pub(super) source: PreparedNativeSource<'static>,
    pending: Option<HostCallRequest>,
    cancellation: bool,
}

impl NativeClock {
    pub(super) fn new(source: PreparedNativeSource<'static>) -> Self {
        Self {
            source,
            pending: None,
            cancellation: false,
        }
    }
}

pub(crate) fn selected(placement: &conduit_core::PlannedGear) -> bool {
    matches!(
        placement.implementation_id.as_str(),
        conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
    )
}

impl InstalledRemoteFragment {
    pub(crate) fn selected_native_clock(
        fragment: &PlanFragment,
    ) -> Result<Option<&conduit_core::PlannedGear>, String> {
        let mut selected = fragment.placements.iter().filter(|gear| selected(gear));
        let clock = selected.next();
        if selected.next().is_some() {
            return Err("member native clock requires one selected Source placement".into());
        }
        Ok(clock)
    }

    pub(crate) fn bind_native_clock(
        &mut self,
        host: &mut crate::StdHost,
        wake: &conduit_body::Wake,
        scope: conduit_body::PreparedBodyFragment<'_>,
    ) -> Result<(), String> {
        let fragment = scope.fragment();
        let Some(placement) = Self::selected_native_clock(fragment)? else {
            return Ok(());
        };
        if self.native_clock.is_some() {
            return Err("member native clock is already bound".into());
        }
        let owner = host
            .native_source
            .take()
            .ok_or("member native clock has no retained provider")?;
        match owner.prepare_owned_body(
            &host.base_registry,
            &host.advertisement,
            fragment,
            &self.lowered,
            (wake, scope.plan(), scope.play()),
        ) {
            Ok(source) => {
                self.native_clock = Some(NativeClock::new(source));
                Ok(())
            }
            Err((owner, error)) => {
                host.native_source = Some(owner);
                Err(format!(
                    "native clock {}: {error}",
                    placement.placement_id.as_str()
                ))
            }
        }
    }

    pub(crate) fn has_native_clock(&self) -> bool {
        self.native_clock.is_some()
    }

    pub(crate) fn native_clock_retiring(&mut self) -> Result<bool, String> {
        let Some(clock) = self.native_clock.as_mut() else {
            return Ok(false);
        };
        if clock.source.is_pending() {
            clock.source.cancel();
            clock.cancellation = true;
            clock.source.poll()?;
        }
        Ok(clock.source.is_pending())
    }

    pub(crate) fn dispatch_native_clock(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        let Some(clock) = self
            .native_clock
            .as_mut()
            .filter(|clock| request.node == clock.source.node && request.call == HostCallId(0))
        else {
            return Ok(false);
        };
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read member clock input: {error:?}"))?;
        if clock.source.read(request, input)?.is_some() {
            return Err("selected member clock was expected to use a pending worker".into());
        }
        clock.pending = Some(request);
        Ok(true)
    }

    pub(crate) fn cancel_native_clock(&mut self, cancellation: HostCallCancellation) -> bool {
        let Some(clock) = self.native_clock.as_mut() else {
            return false;
        };
        if !clock.pending.is_some_and(|request| {
            request.node == cancellation.node
                && request.call == cancellation.call
                && request.request == cancellation.request
        }) {
            return false;
        }
        clock.source.cancel();
        clock.cancellation = true;
        true
    }

    pub(crate) fn poll_native_clock(&mut self) -> Result<bool, String> {
        let Some(clock) = self.native_clock.as_mut() else {
            return Ok(false);
        };
        let Some(request) = clock.pending else {
            return Ok(false);
        };
        let output = match clock.source.poll()? {
            Some((actual, bytes)) if actual == request => {
                let value = self
                    .scheduler
                    .store_host_value(bytes)
                    .map_err(|error| format!("store member clock observation: {error:?}"))?;
                Some(
                    BoundedValueRef::new(value, clock.source.output_bytes())
                        .map_err(|error| format!("bound member clock observation: {error:?}"))?,
                )
            }
            Some(_) => {
                return Err("member clock completion differs from its pending request".into())
            }
            None => {
                if !clock.cancellation || clock.source.is_pending() {
                    return Ok(false);
                }
                None
            }
        };
        let disposition = if output.is_some() {
            HostCallDisposition::Completed
        } else {
            HostCallDisposition::Cancelled
        };
        clock.pending = None;
        self.complete_host_call(
            request,
            HostCallOutcome {
                disposition,
                output,
                failure: None,
            },
        )?;
        Ok(true)
    }

    pub(crate) fn restore_native_clock(
        &mut self,
    ) -> Result<Option<crate::selected_native_source::InitializedNativeSource>, String> {
        let Some(clock) = self.native_clock.as_mut() else {
            return Ok(None);
        };
        if clock.source.is_pending() {
            return Err("member clock source cancellation is still pending".into());
        }
        let owner = clock.source.restore_owner()?;
        self.native_clock = None;
        Ok(Some(owner))
    }
}
