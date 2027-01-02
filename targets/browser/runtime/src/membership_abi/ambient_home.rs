//! Explicit selection of the composed ambient profile for one browser Boot.
use super::*;
use conduit_core::HostAdvertisement;

const ERROR_PROFILE: i32 = -267;

#[derive(Default)]
struct Selection {
    admitted: Option<(HostId, BootId)>,
    exported: bool,
    combined: bool,
}

thread_local! {
    static SELECTION: RefCell<Selection> = RefCell::new(Selection::default());
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Admission {
    host_id: HostId,
    boot_id: BootId,
    #[serde(default)]
    combined: bool,
}

pub(super) fn reset() {
    SELECTION.with(|state| *state.borrow_mut() = Selection::default());
}

pub(super) fn freeze() {
    SELECTION.with(|state| state.borrow_mut().exported = true);
}

pub(crate) fn apply_selection(advertisement: &mut HostAdvertisement, require_export: bool) {
    let selected = SELECTION.with(|state| {
        let state = state.borrow();
        let matches = (!require_export || state.exported)
            && state.admitted.as_ref().is_some_and(|(host, boot)| {
                host == &advertisement.host_id && boot == &advertisement.boot_id
            });
        matches.then_some(state.combined)
    });
    if let Some(combined) = selected {
        crate::installed_browser::select_ambient_home(advertisement, combined);
    }
}

#[no_mangle]
pub extern "C" fn conduit_browser_membership_ambient_home_admit(length: u32) -> i32 {
    clear_output();
    if length == 0 || length as usize > INPUT_CAPACITY {
        return ERROR_INPUT;
    }
    let request: Admission =
        match INPUT.with(|input| serde_json::from_slice(&input.borrow()[..length as usize])) {
            Ok(request) => request,
            Err(_) => return ERROR_PROFILE,
        };
    IDENTITY.with(|identity| {
        let identity = identity.borrow();
        let Some(identity) = identity.as_ref() else {
            return ERROR_NOT_INITIALIZED;
        };
        if &request.host_id != identity.host_id() || &request.boot_id != identity.boot_id() {
            return ERROR_PROFILE;
        }
        SELECTION.with(|state| {
            let mut state = state.borrow_mut();
            if state.exported || state.admitted.is_some() {
                return ERROR_PROFILE;
            }
            state.combined = request.combined;
            state.admitted = Some((request.host_id, request.boot_id));
            STATUS_READY
        })
    })
}

#[cfg(all(test, feature = "plot-runner", feature = "creche-surface"))]
pub(crate) fn select_for_body_test(host: &HostId, boot: &BootId) {
    let mut bytes = [host.as_str().as_bytes(), boot.as_str().as_bytes()].concat();
    bytes.extend_from_slice(&[7; KEY_BYTES]);
    INPUT.with(|input| input.borrow_mut()[..bytes.len()].copy_from_slice(&bytes));
    assert_eq!(
        conduit_browser_membership_initialize(
            host.as_str().len() as u32,
            boot.as_str().len() as u32
        ),
        STATUS_READY
    );
    let bytes = serde_json::to_vec(&serde_json::json!({"host_id":host,"boot_id":boot})).unwrap();
    INPUT.with(|input| input.borrow_mut()[..bytes.len()].copy_from_slice(&bytes));
    assert_eq!(
        conduit_browser_membership_ambient_home_admit(bytes.len() as u32),
        STATUS_READY
    );
    assert_eq!(conduit_browser_membership_advertisement(), STATUS_READY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_semantic_catalog::AMBIENT_HOME_FACE_KIND;

    const HOST: &str = "browser/home";

    fn initialize(boot: &str) {
        let mut bytes = [HOST.as_bytes(), boot.as_bytes()].concat();
        bytes.extend_from_slice(&[7; KEY_BYTES]);
        INPUT.with(|input| input.borrow_mut()[..bytes.len()].copy_from_slice(&bytes));
        assert_eq!(
            conduit_browser_membership_initialize(HOST.len() as u32, boot.len() as u32),
            STATUS_READY
        );
    }

    fn admit(boot: &str) -> i32 {
        let bytes =
            serde_json::to_vec(&serde_json::json!({"host_id": HOST, "boot_id": boot})).unwrap();
        INPUT.with(|input| input.borrow_mut()[..bytes.len()].copy_from_slice(&bytes));
        conduit_browser_membership_ambient_home_admit(bytes.len() as u32)
    }

    fn current_body_offer_has_home(boot: &str) -> bool {
        let mut offer =
            crate::installed_browser::membership_advertisement(HOST.into(), boot.into());
        apply_selection(&mut offer, true);
        has_home(&offer)
    }

    fn has_home(offer: &HostAdvertisement) -> bool {
        offer
            .capabilities
            .iter()
            .any(|back| back.kind_id.as_str() == AMBIENT_HOME_FACE_KIND)
    }

    #[test]
    fn home_membership_and_body_use_the_same_frozen_boot_selection() {
        initialize("boot/first");
        assert_eq!(admit("boot/other"), ERROR_PROFILE);
        assert_eq!(admit("boot/first"), STATUS_READY);
        assert!(!current_body_offer_has_home("boot/first"));
        assert_eq!(conduit_browser_membership_advertisement(), STATUS_READY);
        let exported = OUTPUT.with(|output| {
            serde_json::from_slice(
                &output.borrow()[..conduit_browser_membership_output_len() as usize],
            )
            .unwrap()
        });
        assert!(has_home(&exported));
        assert!(current_body_offer_has_home("boot/first"));
        assert!(!current_body_offer_has_home("boot/other"));
        assert_eq!(admit("boot/first"), ERROR_PROFILE);

        initialize("boot/second");
        assert!(!current_body_offer_has_home("boot/first"));
        assert!(!current_body_offer_has_home("boot/second"));
        assert_eq!(conduit_browser_membership_advertisement(), STATUS_READY);
        assert_eq!(admit("boot/second"), ERROR_PROFILE);
    }
}
