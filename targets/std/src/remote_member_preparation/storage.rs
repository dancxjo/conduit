//! Backing for the member receipt and the collection it describes.
use super::*;
use core::mem::size_of;

pub(super) fn member_preparation_bytes(
    scope: PreparedBodyFragment<'_>,
    count: usize,
) -> Result<usize, String> {
    let mut bytes = ImageMemoryLease::owned_backing_bytes();
    let mut add = |amount: usize| {
        bytes = bytes
            .checked_add(amount)
            .ok_or("member preparation backing overflow")?;
        Ok::<_, &str>(())
    };
    add(count
        .checked_mul(size_of::<AdmittedRemoteFragment>())
        .ok_or("member runtime collection backing overflow")?)?;
    add(count
        .checked_mul(size_of::<FragmentPreparationReceipt>())
        .ok_or("member receipt collection backing overflow")?)?;
    let global = scope.play();
    for field in [
        global.active_play_id.as_str(),
        global.body_id.as_str(),
        global.wake_id.as_str(),
        global.plan_id.as_str(),
        scope.fragment().host_id.as_str(),
        scope.fragment().boot_id.as_str(),
    ] {
        add(field.len())?;
    }
    for scope in scope.local_fragments().flatten() {
        let fragment = scope.fragment();
        add(crate::InstalledRemoteFragment::member_clock_face_backing_bytes(scope)?)?;
        add(64)?;
        for field in [
            fragment.fragment_id.as_str(),
            fragment.plan_id.as_str(),
            fragment.host_id.as_str(),
            fragment.boot_id.as_str(),
        ] {
            add(field.len())?;
        }
    }
    Ok(bytes)
}
