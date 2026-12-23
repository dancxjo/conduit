use super::*;

#[test]
fn independent_root_grants_cannot_be_replayed_or_broadened() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("z"), b"other").unwrap();
    fs::write(temp.path().join("a"), b"selected").unwrap();
    let (lf, mut l, _list_owner) = admission_full(LIST_CALL);
    let (of, o, _open_owner) = admission_full(OPEN_CALL);
    l.authority.maximum_operations = 1;
    let lc = claim(&l);
    let oc = claim(&o);
    let mut owner = SelectedNamespace::new(
        provider(temp.path(), 1),
        Some(l.authority),
        Some(o.authority),
    )
    .unwrap();
    assert!(matches!(
        bind(&mut owner, &lf, l.scope.clone()),
        Err(NamespaceRefusal::Capability(
            BaseCapabilityRefusal::ScopeBroadening
        ))
    ));
    l.scope.maximum_operations = 1;
    let stale = bind_active_play(&lf.plan_id, &lf.host_id, &lf.boot_id, 2);
    assert!(matches!(
        owner.bind(&stale, &lf, &lf.placements[0].placement_id, l.scope.clone()),
        Err(NamespaceRefusal::WrongSelection)
    ));
    let mut list = bind(&mut owner, &lf, l.scope.clone()).unwrap();
    let entries = owner.list(&mut list, &lc).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].display_name, "a");
    let id = entries[0].entry_id.clone();
    assert!(bind(&mut owner, &lf, l.scope.clone()).is_err());
    let mut open = bind(&mut owner, &of, o.scope.clone()).unwrap();
    owner.revoke_authority(&l.scope.authority_grant_id);
    assert!(matches!(
        owner.list(&mut list, &lc),
        Err(NamespaceRefusal::Capability(BaseCapabilityRefusal::Revoked))
    ));
    let mut bytes = [0; 256];
    let n = owner.open_read(&mut open, &oc, &id, &mut bytes).unwrap();
    assert_eq!(&bytes[..n], b"selected");
    owner.revoke_authority(&o.scope.authority_grant_id);
    assert!(matches!(
        owner.open_read(&mut open, &oc, &id, &mut bytes),
        Err(NamespaceRefusal::Capability(BaseCapabilityRefusal::Revoked))
    ));
    assert!(bind(&mut owner, &of, o.scope).is_err());
}

#[test]
fn selection_requires_fresh_matching_grants_and_respects_prior_withdrawal() {
    let temp = tempfile::tempdir().unwrap();
    let root = || provider(temp.path(), 1);
    let (lf, l) = admission(LIST_CALL);
    let (of, o) = admission(OPEN_CALL);
    let mut used = root();
    let _ = issue(&mut used, LIST_CALL);
    assert!(SelectedNamespace::new(used, Some(l.authority.clone()), None).is_err());
    let mut duplicate = o.authority.clone();
    duplicate.grant.grant_id = l.authority.grant.grant_id.clone();
    assert!(SelectedNamespace::new(root(), Some(l.authority.clone()), Some(duplicate)).is_err());
    assert!(SelectedNamespace::new(root(), None, Some(l.authority.clone())).is_err());
    let mut stale = l.authority.clone();
    stale.resource_generation_id = ResourceGenerationId("root/2".into());
    assert!(matches!(
        SelectedNamespace::new(root(), Some(stale), None),
        Err(NamespaceRefusal::WrongRoot)
    ));
    let mut owner = SelectedNamespace::new(root(), Some(l.authority), None).unwrap();
    owner.revoke_authority(&l.scope.authority_grant_id);
    assert!(bind(&mut owner, &lf, l.scope).is_err());
    assert!(bind(&mut owner, &of, o.scope).is_err());
}
