//! The checked IMAGE's shared resident Face projection Base.
use super::*;
use conduit_std_offers::{
    AmbientFaceProjection, AMBIENT_CLOCK_SOURCE_IMPLEMENTATION, AMBIENT_HOME_FACE_BASE,
    AMBIENT_HOME_FACE_DRIVER, AMBIENT_HOME_SOURCE_IMPLEMENTATION,
    AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION,
};

pub(super) fn prepare(
    config: &StdHostConfig,
    image: &HostImage,
    initial: &InitialBases<'_>,
) -> Result<Option<BaseProviderEntry>, String> {
    let manifest = &image.manifest;
    let mut projections = manifest
        .implementations
        .iter()
        .filter_map(|id| AmbientFaceProjection::for_implementation(id));
    let ambient = projections.next();
    let chat = manifest
        .implementations
        .iter()
        .filter(|id| id.as_str() == conduit_std_offers::RESIDENT_CHAT_FACE_IMPLEMENTATION)
        .count();
    if ambient.is_none() && chat == 0 {
        return Ok(None);
    }
    let mut bases = manifest.base_selections.iter().filter(|base| {
        base.kind == AMBIENT_HOME_FACE_BASE && base.driver == AMBIENT_HOME_FACE_DRIVER
    });
    let base = bases
        .next()
        .ok_or("ambient Face requires its checked projection Base")?;
    let worker_id = ambient.map(|projection| match projection {
        AmbientFaceProjection::Home => AMBIENT_HOME_SOURCE_IMPLEMENTATION,
        AmbientFaceProjection::Clock => AMBIENT_CLOCK_SOURCE_IMPLEMENTATION,
        AmbientFaceProjection::Wallpaper => AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION,
    });
    if projections.next().is_some()
        || bases.next().is_some()
        || chat > 1
        || worker_id.is_some_and(|worker_id| {
            !initial.worker.as_ref().is_some_and(|worker| {
                worker.definition().base.implementation_id.as_str() == worker_id
            })
        })
    {
        return Err(
            "resident Face requires exact checked projections and their admitted workers".into(),
        );
    }
    let mut capabilities = Vec::with_capacity(2);
    if let Some(projection) = ambient {
        capabilities.push(projection.offer()?);
    }
    if chat == 1 {
        capabilities.push(conduit_std_offers::resident_chat_face_offer());
    }
    let mut resources = Vec::with_capacity(2);
    for class in [FACE_RESOURCE_CLASS, RUNTIME_MEMORY_RESOURCE_CLASS] {
        let units = capabilities
            .iter()
            .flat_map(|offer| &offer.resource_requirements)
            .filter(|requirement| requirement.class_id.as_str() == class)
            .try_fold(0_u32, |total, requirement| {
                total.checked_add(requirement.units)
            })
            .ok_or("resident Face resource demand overflow")?;
        let mut pools = manifest
            .resource_budgets
            .iter()
            .filter(|pool| pool.class == class && !initial.owns_native_pool(&pool.id));
        let pool = pools
            .next()
            .ok_or("resident Face requires its checked resource pool")?;
        if pools.next().is_some() || pool.slots < units || pool.bytes < u64::from(units) {
            return Err("resident Face resource pool is ambiguous or undersized".into());
        }
        resources.push(resource_offer(&pool.id, &pool.class, pool.slots));
    }
    Ok(Some(BaseProviderEntry {
        base_id: base.id.as_str().into(),
        provider_instance_id: format!(
            "{}/{}/ambient-home-face",
            config.host_id.as_str(),
            config.boot_id.as_str()
        )
        .into(),
        provider_generation: config.offer_generation.0,
        implementation_id: AMBIENT_HOME_FACE_DRIVER.into(),
        mechanism_family: AMBIENT_HOME_FACE_BASE.into(),
        enforcement_class: BaseEnforcementClass::Cooperative,
        lifecycle: BaseLifecycle::Ready,
        capabilities,
        resources,
    }))
}
