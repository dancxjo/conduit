//! Initialize explicitly selected Ambient equipment through the ordinary Host.
use conduit_core::AuthorityGrant;
use conduit_host_make::{CheckedHostConfiguration, HostImage};
use conduit_std_host::{
    ambient_home_observation::{AmbientPhotoSource, CheckedAmbientHomeSource},
    ambient_wallpaper::{
        acquisition::{prepare_current_public_deck, PreparationError},
        observation::WallpaperPreparation,
    },
    StdHost, StdHostConfig,
};
use conduit_std_offers::{
    ambient_clock_source_offer, ambient_home_source_offer, ambient_wallpaper_source_offer,
    AMBIENT_CLOCK_SOURCE_IMPLEMENTATION, AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION,
};

#[cfg(target_os = "linux")]
#[path = "ambient/source_cache.rs"]
mod source_cache;
#[cfg(target_os = "linux")]
pub(in crate::durable_host) use source_cache::{retained_source_cache, RetainedSourceCache};

#[cfg(not(target_os = "linux"))]
pub(in crate::durable_host) struct RetainedSourceCache;

pub(super) fn selected(checked: &CheckedHostConfiguration) -> bool {
    checked.configuration().bases.iter().any(|base| {
        base.kind == conduit_std_offers::AMBIENT_HOME_SOURCE_BASE && base.initialization.is_some()
    })
}

pub(super) struct OwnerEquipment<'a> {
    pub compiler: Option<conduit_std_host::ImageImmediateSource<'a>>,
    pub cpu: Option<conduit_std_host::SelectedCpuWorkspace>,
    pub creche: Option<conduit_std_host::ImageCrecheSlot<'a>>,
    pub recognizer: Option<conduit_std_host::hosted_speech_recognition::WhisperSpeechAdapter>,
    pub body: Option<&'a conduit_body::BodyId>,
}

pub(super) fn initialize(
    config: StdHostConfig,
    image: &HostImage,
    checked: &CheckedHostConfiguration,
    playback: Option<&conduit_std_host::hosted_audio::HostedPlaybackSelection>,
    cache: Option<RetainedSourceCache>,
    equipment: OwnerEquipment<'_>,
) -> Result<StdHost, String> {
    let (grant, prepare_deck) = prepare_provider(&config, checked, cache)?;
    // The locally selected checked configuration explicitly admits the exact
    // worker endpoint and photo source. The Host reserves their bounded backing
    // before invoking the cooperative worker factory.
    unsafe {
        StdHost::from_selected_ambient_owner_image_with_speech(
            config,
            image,
            &conduit_workspace_make::catalog(),
            checked,
            playback,
            grant,
            prepare_deck,
            equipment.compiler,
            equipment.cpu,
            equipment.creche,
            equipment.recognizer,
            equipment.body,
        )
    }
}

pub(in crate::durable_host) fn prepare_provider(
    config: &StdHostConfig,
    checked: &CheckedHostConfiguration,
    cache: Option<RetainedSourceCache>,
) -> Result<
    (
        AuthorityGrant,
        impl FnOnce() -> Result<WallpaperPreparation, String> + 'static,
    ),
    String,
> {
    let source = CheckedAmbientHomeSource::from_configuration(checked)?;
    let offer = match source.implementation {
        AMBIENT_CLOCK_SOURCE_IMPLEMENTATION => ambient_clock_source_offer()?,
        AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION => ambient_wallpaper_source_offer()?,
        _ => ambient_home_source_offer()?,
    };
    let [requirement] = offer.authority_requirements.as_slice() else {
        return Err("checked Ambient worker requires one exact provider grant".into());
    };
    let grant = AuthorityGrant {
        grant_id: format!("{}/ambient-provider", config.boot_id.as_str()).into(),
        contract_id: requirement.contract_id.clone(),
        host_call_contract_id: requirement.host_call_contract_id.clone(),
        subject_kind: offer.kind_id,
        host_id: config.host_id.clone(),
        boot_id: config.boot_id.clone(),
        capability_id: offer.capability_id,
    };
    let photo_source = source.photo_source;
    if (photo_source == AmbientPhotoSource::RetainedCache) != cache.is_some() {
        return Err("selected Ambient source requires its exact retained cache policy".into());
    }
    Ok((grant, move || match photo_source {
        AmbientPhotoSource::Disabled => Ok(WallpaperPreparation::NotPrepared),
        AmbientPhotoSource::NasaApod => Ok(prepare_photos()),
        AmbientPhotoSource::RetainedCache => {
            #[cfg(target_os = "linux")]
            {
                cache.ok_or("retained source cache absent")?.load()
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = cache;
                Err("retained Ambient source cache requires Linux".into())
            }
        }
    }))
}

fn prepare_photos() -> WallpaperPreparation {
    match prepare_current_public_deck() {
        Ok(deck) => WallpaperPreparation::Ready(Box::new(deck)),
        Err(error) => {
            eprintln!("Ambient photo preparation unavailable: {error:?}");
            match error {
                PreparationError::ProviderRateLimited => WallpaperPreparation::ProviderRateLimited,
                _ => WallpaperPreparation::ProviderUnavailable,
            }
        }
    }
}

#[cfg(all(target_os = "linux", feature = "native-display"))]
pub(super) fn initialize_with_display(
    config: StdHostConfig,
    image: &HostImage,
    checked: &CheckedHostConfiguration,
    parameters: conduit_workspace_make::CheckedNativeMaskInitialization,
    output: &mut conduit_linux_display::Scanout<'_>,
    playback: Option<&conduit_std_host::hosted_audio::HostedPlaybackSelection>,
    cache: Option<RetainedSourceCache>,
) -> Result<StdHost, String> {
    let (grant, prepare_deck) = prepare_provider(&config, checked, cache)?;
    // The same checked local selection admits provider access in both paths.
    unsafe {
        StdHost::from_selected_ambient_home_and_native_mask_image(
            config,
            image,
            &conduit_workspace_make::catalog(),
            checked,
            parameters,
            output,
            playback,
            grant,
            prepare_deck,
        )
    }
}
