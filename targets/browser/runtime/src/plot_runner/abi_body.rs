//! Bounded Body start input; execution and completions use the existing slot.
use super::*;
// Match the bounded 2 MiB proposal transfer, with host observations/framing separate.
pub(super) const BODY_INPUT_BYTES: usize = 2 * 1024 * 1024 + 64 * 1024;
thread_local! {
    pub(super) static BODY_INPUT: RefCell<Box<[u8]>> = RefCell::new(vec![0; BODY_INPUT_BYTES].into_boxed_slice());
}

#[no_mangle]
pub extern "C" fn conduit_browser_body_input_ptr() -> usize {
    BODY_INPUT.with(|input| input.borrow_mut().as_mut_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn conduit_browser_body_input_capacity() -> usize {
    BODY_INPUT_BYTES
}

/// Read-only execution support, distinct from the host's complete advertisement.
#[no_mangle]
pub extern "C" fn conduit_browser_body_capabilities() -> i32 {
    clear_output();
    write_output(&serde_json::json!({
        "schema": "conduit.browser/body-capabilities@1",
        "capability_ids": crate::installed_browser::execution_capability_ids(),
    }))
    .map(|()| STATUS_READY)
    .unwrap_or(ERROR_OUTPUT)
}

/// The trusted browser Host supplies exact resource observations. This does
/// not discover or acquire devices, grant permission, or implicitly replace Play.
#[no_mangle]
pub extern "C" fn conduit_browser_body_start(length: usize) -> i32 {
    clear_output();
    if length == 0 || length > BODY_INPUT_BYTES {
        return ERROR_INPUT;
    }
    if SESSION.with(|slot| slot.borrow().is_some()) {
        let _ = write_output(&super::super::refusal(
            "browser session is already active; retire it explicitly before Body start".into(),
        ));
        return ERROR_PREPARE;
    }
    let result = BODY_INPUT.with(|input| {
        let mut input = input.borrow_mut();
        let request =
            serde_json::from_slice::<super::super::body_start::BodyStartRequest>(&input[..length]);
        input[..length].fill(0);
        request
    });
    let request = match result {
        Ok(request) => request,
        Err(_) => return ERROR_INPUT,
    };
    let start = || -> Result<_, super::super::body_start::BodyStartRefusal> {
        #[cfg(feature = "creche-surface")]
        let selection = crate::workspace_runtime::selected_start::validate(
            &request.wake,
            &request.plan,
            &request.local_host_id,
            &request.local_boot_id,
            &request.source,
            request.body_evidence.as_ref(),
        )?;
        let prepared = super::super::body_start::prepare_dormant(request)?;
        #[cfg(feature = "creche-surface")]
        selection.require_current()?;
        #[cfg(not(feature = "creche-surface"))]
        let selection = ();
        let (session, started) = prepared.start()?;
        Ok((session, started, selection))
    };
    match start() {
        Ok((session, started, _selection)) => {
            if write_output(&started).is_err() {
                return ERROR_OUTPUT;
            }
            #[cfg(feature = "creche-surface")]
            {
                _selection.consume();
                super::super::workspace::record_start(&started.play);
            }
            if !matches!(&started.progress, super::super::TourProgress::Receipt(_)) {
                SESSION.with(|slot| *slot.borrow_mut() = Some(session));
            }
            STATUS_READY
        }
        Err(error) => {
            let _ = write_output(&super::super::protocol::refusal_with_rejections(
                error.message,
                error.rejections,
            ));
            ERROR_PREPARE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execution_capability_disclosure_is_exact_and_does_not_start_a_play() {
        assert!(SESSION.with(|slot| slot.borrow().is_none()));
        assert_eq!(conduit_browser_body_capabilities(), STATUS_READY);
        let value: serde_json::Value = OUTPUT.with(|output| {
            serde_json::from_slice(&output.borrow()[..conduit_tour_output_len()]).unwrap()
        });
        assert_eq!(value["schema"], "conduit.browser/body-capabilities@1");
        assert_eq!(
            value["capability_ids"],
            serde_json::to_value(crate::installed_browser::execution_capability_ids()).unwrap()
        );
        assert!(conduit_tour_output_len() <= 16 * 1024);
        assert!(SESSION.with(|slot| slot.borrow().is_none()));
    }

    #[test]
    fn complete_keymap_body_start_fits_control_input_and_retains_ordinary_completion_bound() {
        let request = super::super::super::body_start::tests::request_from_sources(&[
            include_str!("../../../../../plots/desk-telegraph/main.conduit"),
            include_str!("../../../../../plots/memory-lantern/keyboard-laboratory.conduit"),
        ]);
        let bytes = serde_json::to_vec(&request).unwrap();
        eprintln!(
            "measured complete keymap Body start: {} bytes, observations {} bytes",
            bytes.len(),
            serde_json::to_vec(&request.observations).unwrap().len()
        );
        assert!(bytes.len() > 256 * 1024);
        assert!(bytes.len() <= conduit_browser_body_input_capacity());
        assert_eq!(INPUT_BYTES, 8 * 1024);
        BODY_INPUT.with(|input| input.borrow_mut()[..bytes.len()].copy_from_slice(&bytes));
        assert_eq!(conduit_browser_body_start(bytes.len()), STATUS_READY);
        SESSION.with(|slot| {
            let session = slot.borrow_mut().take().unwrap();
            assert_eq!(session.cancel().unwrap().disposition, "cancelled");
        });
        assert_eq!(
            conduit_browser_body_start(BODY_INPUT_BYTES + 1),
            ERROR_INPUT
        );
    }

    #[test]
    fn body_start_uses_the_existing_slot_and_completion_abi() {
        let request = super::super::super::body_start::tests::request();
        let play = conduit_body::BodyPlayIdentity::bind(&request.plan, request.play_sequence);
        let bytes = serde_json::to_vec(&request).unwrap();
        assert!(bytes.len() <= conduit_browser_body_input_capacity());
        BODY_INPUT.with(|input| input.borrow_mut()[..bytes.len()].copy_from_slice(&bytes));
        assert_eq!(conduit_browser_body_start(bytes.len()), STATUS_READY);
        SESSION.with(|slot| {
            assert_eq!(
                slot.borrow().as_ref().unwrap().active_play_id,
                play.active_play_id
            )
        });
        assert_eq!(conduit_browser_body_start(bytes.len()), ERROR_PREPARE);
        SESSION.with(|slot| {
            assert_eq!(
                slot.borrow().as_ref().unwrap().active_play_id,
                play.active_play_id
            )
        });
        assert_eq!(conduit_tour_complete(), STATUS_READY);
        assert_eq!(conduit_tour_complete(), STATUS_READY);
        SESSION.with(|slot| assert!(slot.borrow().is_none()));
        let receipt: serde_json::Value = OUTPUT.with(|output| {
            serde_json::from_slice(&output.borrow()[..conduit_tour_output_len()]).unwrap()
        });
        assert_eq!(receipt["active_play_id"], play.active_play_id.as_str());
        assert_eq!(receipt["disposition"], "completed");
        #[cfg(feature = "creche-surface")]
        {
            // A terminal Play still has an actual, unacknowledged start receipt.
            super::super::super::workspace::require_started(&play).unwrap();
            super::super::super::workspace::acknowledge_start();
            assert!(super::super::super::workspace::require_started(&play).is_err());
        }
        assert_eq!(
            conduit_browser_body_start(BODY_INPUT_BYTES + 1),
            ERROR_INPUT
        );
    }
}
