//! Run the clock exchange over an existing protected frame carrier.
use super::*;

impl BodyClockLine {
    /// Bootstrap one authenticated correlation using caller-owned frame capacity.
    #[allow(clippy::too_many_arguments)]
    pub fn bootstrap_carrier(
        &mut self,
        membership: &BodyMembership,
        policy: &BodyClockSourcePolicy,
        session: &mut ProtectedSession,
        timer: &mut impl TimerAdapter,
        carrier: &mut impl ProtectedFrameCarrier,
        frame: &mut [u8],
        generation: u64,
    ) -> Result<(BodyTimeTracker, BodyClockRateEstimator), BodyClockLineRefusal> {
        let frame = frame_capacity(session, frame)?;
        let deadline = carrier_deadline(policy)?;
        let length = self.send_request(membership, policy, session, timer, frame)?;
        let response = carrier
            .send_frame(&frame[..length])
            .map_err(BodyClockLineRefusal::Carrier)
            .and_then(|()| receive_before(carrier, frame, deadline));
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                session.close();
                return Err(error);
            }
        };
        self.receive_initial_response(membership, policy, session, timer, response, generation)
    }

    /// Answer one clock request on an already authenticated carrier.
    #[allow(clippy::too_many_arguments)]
    pub fn respond_carrier(
        &mut self,
        membership: &BodyMembership,
        policy: &BodyClockSourcePolicy,
        session: &mut ProtectedSession,
        timer: &mut impl TimerAdapter,
        carrier: &mut impl ProtectedFrameCarrier,
        request: &mut [u8],
        response: &mut [u8],
        correlation: &BodyClockCorrelation,
    ) -> Result<(), BodyClockLineRefusal> {
        let request = frame_capacity(session, request)?;
        let response = frame_capacity(session, response)?;
        let deadline = carrier_deadline(policy)?;
        let request = match receive_before(carrier, request, deadline) {
            Ok(request) => request,
            Err(error) => {
                session.close();
                return Err(error);
            }
        };
        let length = self.respond(
            membership,
            policy,
            session,
            timer,
            request,
            correlation,
            response,
        )?;
        match carrier.send_frame(&response[..length]) {
            Ok(()) => Ok(()),
            Err(error) => {
                session.close();
                Err(BodyClockLineRefusal::Carrier(error))
            }
        }
    }
}

fn frame_capacity<'a>(
    session: &ProtectedSession,
    output: &'a mut [u8],
) -> Result<&'a mut [u8], BodyClockLineRefusal> {
    output
        .get_mut(..session.maximum_frame_bytes())
        .ok_or(BodyClockLineRefusal::Malformed)
}

fn receive_before<'a>(
    carrier: &mut impl ProtectedFrameCarrier,
    output: &'a mut [u8],
    deadline: Instant,
) -> Result<&'a [u8], BodyClockLineRefusal> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    let timeout = u32::try_from(remaining.as_millis()).map_err(|_| BodyClockLineRefusal::Stale)?;
    if timeout == 0 {
        return Err(BodyClockLineRefusal::Stale);
    }
    let size = carrier
        .receive_frame(output, timeout)
        .map_err(BodyClockLineRefusal::Carrier)?;
    output
        .get(..size)
        .filter(|frame| !frame.is_empty())
        .ok_or(BodyClockLineRefusal::Malformed)
}

fn carrier_deadline(policy: &BodyClockSourcePolicy) -> Result<Instant, BodyClockLineRefusal> {
    let timeout = clock_timeout(policy)?;
    Instant::now()
        .checked_add(timeout)
        .ok_or(BodyClockLineRefusal::Stale)
}
