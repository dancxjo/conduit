use super::*;

/// One selected root with independent, single-issuance Host grants. Preparation
/// and binding belong to the trusted owner. Dispatch receives no issuer, file
/// descriptor, or way to replace the retained authority with Plan facts.
pub struct SelectedNamespace {
    root: ScopedNamespace,
    list: Option<BaseCapabilityAuthority>,
    open: Option<BaseCapabilityAuthority>,
}

impl SelectedNamespace {
    /// Consume a fresh descriptor-backed snapshot. Either operation may be
    /// absent. No capability previously issued by the raw provider may survive.
    pub fn new(
        root: ScopedNamespace,
        list: Option<BaseCapabilityAuthority>,
        open: Option<BaseCapabilityAuthority>,
    ) -> Result<Self, NamespaceRefusal> {
        if root.retired || root.capabilities.inspections().next().is_some() {
            return Err(NamespaceRefusal::Unavailable);
        }
        let count = u16::from(list.is_some()) + u16::from(open.is_some());
        if count == 0 || count > root.limits.maximum_capabilities {
            return Err(NamespaceRefusal::InvalidBounds);
        }
        if matches!((&list,&open), (Some(a),Some(b)) if a.grant.grant_id == b.grant.grant_id) {
            return Err(BaseCapabilityRefusal::AuthorityMismatch.into());
        }
        for (authority, operation) in [(&list, LIST_CALL), (&open, OPEN_CALL)] {
            let Some(a) = authority else { continue };
            if a.grant.host_id != root.host
                || a.grant.boot_id != root.boot
                || a.base_instance_id != root.binding.provider_instance_id
                || a.base_provider_generation != root.binding.provider_generation
                || a.resource_pool_id != root.root
                || a.resource_generation_id != root.generation
            {
                return Err(NamespaceRefusal::WrongRoot);
            }
            if a.operation_contract_id.as_str() != operation
                || a.grant.host_call_contract_id != a.operation_contract_id
            {
                return Err(NamespaceRefusal::UnsupportedOperation);
            }
        }
        Ok(Self { root, list, open })
    }

    /// The owner supplies its current Play independently of the requested
    /// scope. A successful binding spends this grant's entire issuance slot,
    /// even when the requested operation budget is smaller than the ceiling.
    pub fn bind(
        &mut self,
        active: &ActivePlayIdentity,
        fragment: &PlanFragment,
        placement: &PlacementId,
        scope: BaseCapabilityScope,
    ) -> Result<NamespaceCapability, NamespaceRefusal> {
        if !active.has_canonical_id()
            || active.active_play_id != scope.active_play_id
            || active.plan_id != scope.plan_id
            || active.host_id != self.root.host
            || active.boot_id != self.root.boot
        {
            return Err(NamespaceRefusal::WrongSelection);
        }
        let slot = match scope.operation_contract_id.as_str() {
            LIST_CALL => &mut self.list,
            OPEN_CALL => &mut self.open,
            _ => return Err(NamespaceRefusal::UnsupportedOperation),
        };
        let authority = slot
            .as_ref()
            .ok_or(BaseCapabilityRefusal::AuthorityMismatch)?
            .clone();
        let handle = self.root.issue(
            CapabilityIssueRequest { scope, authority },
            fragment,
            placement,
        )?;
        *slot = None;
        Ok(handle)
    }

    pub fn revoke_authority(&mut self, id: &AuthorityGrantId) {
        for slot in [&mut self.list, &mut self.open] {
            if slot.as_ref().is_some_and(|a| &a.grant.grant_id == id) {
                *slot = None;
            }
        }
        self.root.capabilities.revoke_authority(id);
    }

    pub fn revoke_play(&mut self, play: &ActivePlayId) {
        self.root.revoke_play(play);
    }

    pub fn list(
        &mut self,
        handle: &mut NamespaceCapability,
        claim: &BaseOperationClaim,
    ) -> Result<&[NamespaceEntry], NamespaceRefusal> {
        self.root.list(handle, claim)
    }

    pub fn open_read(
        &mut self,
        handle: &mut NamespaceCapability,
        claim: &BaseOperationClaim,
        entry: &ResourceEntryId,
        output: &mut [u8],
    ) -> Result<usize, NamespaceRefusal> {
        self.root.open_read(handle, claim, entry, output)
    }
}
