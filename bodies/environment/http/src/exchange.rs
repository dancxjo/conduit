//! HTTP caller outcomes, separate from ordinary client and socket retirement.
use crate::show_mailbox::HttpShowRefusal;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpExchangeRefusal {
    Client,
    Custody(HttpShowRefusal),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpServiceRefusal {
    SocketRetirement,
    Custody(HttpShowRefusal),
}
/// Absence/expiry can be served without observation facts. A custody refusal
/// cannot be converted into either an unavailable reading or a client error.
pub fn checked_response(
    response: Result<Option<heapless::String<2048>>, HttpShowRefusal>,
) -> Result<heapless::String<2048>, HttpExchangeRefusal> {
    response
        .map(|response| response.unwrap_or_else(crate::unavailable_response))
        .map_err(HttpExchangeRefusal::Custody)
}
/// Call only AFTER the same bounded close/reset/flush sequence for every
/// exchange. None denotes client timeout or no accepted client. Those outcomes
/// permit reuse only after confirmed socket retirement; custody never does.
pub fn finish_exchange(
    outcome: Option<Result<(), HttpExchangeRefusal>>,
    socket_retired: bool,
) -> Result<(), HttpServiceRefusal> {
    if !socket_retired {
        return Err(HttpServiceRefusal::SocketRetirement);
    }
    match outcome {
        Some(Err(HttpExchangeRefusal::Custody(reason))) => Err(HttpServiceRefusal::Custody(reason)),
        _ => Ok(()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{show_mailbox::HttpShowMailbox, HttpPublication};
    #[test]
    fn custody_failure_retires_service_after_cleanup_while_client_failures_allow_reuse() {
        let mailbox = HttpShowMailbox::new();
        let (mut producer, control) =
            HttpPublication::prepare(crate::tests::basis(), 2, 30, 200, &mailbox, 0).unwrap();
        // Actual initial reading and unavailable/expired response paths remain
        // serviceable; a bad client and timeout do not revoke the producer.
        assert!(checked_response(mailbox.response(true, 0, true))
            .unwrap()
            .contains("warming"));
        assert!(checked_response(mailbox.response(true, 200, true))
            .unwrap()
            .starts_with("HTTP/1.1 503"));
        for outcome in [Some(Ok(())), Some(Err(HttpExchangeRefusal::Client)), None] {
            assert_eq!(finish_exchange(outcome, true), Ok(()));
            assert!(mailbox.response(true, 1, true).unwrap().is_some());
        }
        // The network caller must carry the exact typed custody refusal across
        // cleanup, then execute its existing service-owner withdrawal branch.
        let refusal = checked_response(Err(HttpShowRefusal::Busy)).map(|_| ());
        let result = finish_exchange(Some(refusal), true);
        assert_eq!(
            result,
            Err(HttpServiceRefusal::Custody(HttpShowRefusal::Busy))
        );
        if result.is_err() {
            control.withdraw();
        }
        assert!(mailbox.response(true, 1, true).unwrap().is_none());
        assert_eq!(
            producer.publish(1, &[], 1),
            Err(crate::HttpPublicationRefusal::Show(
                HttpShowRefusal::Withdrawn
            ))
        );
        // An ordinary client failure cannot authorize reuse of an unretired
        // socket either; preserve the independently failed cleanup boundary.
        assert_eq!(
            finish_exchange(Some(Err(HttpExchangeRefusal::Client)), false),
            Err(HttpServiceRefusal::SocketRetirement)
        );
    }
}
