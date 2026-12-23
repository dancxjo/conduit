//! Host preparation of the exact checked Mask and its compositor custody.
use super::*;

enum Selection<'a> {
    Ordinary,
    OrdinaryCollection,
    Layout(
        &'a str,
        &'a str,
        conduit_conduitos_mask_offer::NativeMaskStorageProfile,
    ),
    Owner(&'a RemoteOwnerMaskRouteSeal),
    Creche(
        conduit_face::CrecheComponentRecipe,
        conduit_face::ComponentVisualSelection,
        conduit_face::VisualTypography,
        bool,
        conduit_conduitos_mask_offer::NativeMaskStorageProfile,
    ),
}

impl NativeFaceMask {
    /// Narrow this prepared Mask before its first Show when the Host has no
    /// admitted local input provider. Face facts and owner actions stay intact.
    pub fn without_local_input(mut self) -> Result<Self, NativeFaceMaskError> {
        if self.scene.is_some() || self.session.is_some() {
            return Err(NativeFaceMaskError::Face);
        }
        self.local_input_available = false;
        Ok(self)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_with_owner_route(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            None,
        )
    }

    /// Select the existing Collection forwarding and Mask storage before Play.
    /// This does not enlarge Standard/owner/Crèche profiles or infer capacity
    /// from incoming Face data. The caller admits this workspace explicitly.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_collection(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_selected(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            Selection::OrdinaryCollection,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_with_owner_route(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        route: Option<&RemoteOwnerMaskRouteSeal>,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_selected(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            route.map_or(Selection::Ordinary, Selection::Owner),
        )
    }

    /// Prepare a local checked layout document before any Face arrives.
    /// The caller selects storage explicitly. A remote owner still requires
    /// its sealed route and cannot select a document through this entrance.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_layout_document(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        source: &str,
        root: &str,
        profile: conduit_conduitos_mask_offer::NativeMaskStorageProfile,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_selected(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            provider.entry.base_id.clone(),
            surface_id,
            provider,
            Selection::Layout(source, root, profile),
        )
    }

    /// The local zero-Body encounter selects an authored Crèche Mask root.
    /// Its geometry is checked through the same compiler, planner and resource
    /// admission as every other configured native Mask.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_creche(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        recipe: conduit_face::CrecheComponentRecipe,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_creche_selected(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            recipe,
            conduit_face::ComponentVisualSelection::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_creche_selected(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        recipe: conduit_face::CrecheComponentRecipe,
        selection: conduit_face::ComponentVisualSelection,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_creche_typographic(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            recipe,
            selection,
            conduit_face::VisualTypography::Editorial,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_creche_typographic(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        recipe: conduit_face::CrecheComponentRecipe,
        selection: conduit_face::ComponentVisualSelection,
        typography: conduit_face::VisualTypography,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_selected(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            Selection::Creche(
                recipe,
                selection,
                typography,
                false,
                conduit_conduitos_mask_offer::NativeMaskStorageProfile::Standard,
            ),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_creche_navy(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        recipe: conduit_face::CrecheComponentRecipe,
        selection: conduit_face::ComponentVisualSelection,
        typography: conduit_face::VisualTypography,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_selected(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            Selection::Creche(
                recipe,
                selection,
                typography,
                true,
                conduit_conduitos_mask_offer::NativeMaskStorageProfile::Standard,
            ),
        )
    }

    /// Explicit local Collection deployment, selected before any Face arrives.
    /// Typography and recipe change meaning/appearance, never storage admission.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_collection_creche(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        recipe: conduit_face::CrecheComponentRecipe,
        selection: conduit_face::ComponentVisualSelection,
        typography: conduit_face::VisualTypography,
        navy: bool,
    ) -> Result<Self, NativeFaceMaskError> {
        Self::prepare_selected(
            host_id,
            boot_id,
            offer_generation,
            build_id,
            display_base_id,
            surface_id,
            provider,
            Selection::Creche(
                recipe,
                selection,
                typography,
                navy,
                conduit_conduitos_mask_offer::NativeMaskStorageProfile::Collection,
            ),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_selected(
        host_id: HostId,
        boot_id: BootId,
        offer_generation: OfferGeneration,
        build_id: &str,
        display_base_id: HostBaseId,
        surface_id: &str,
        provider: &NativeSurfaceProvider,
        selection: Selection<'_>,
    ) -> Result<Self, NativeFaceMaskError> {
        let collection = matches!(
            &selection,
            Selection::OrdinaryCollection
                | Selection::Layout(
                    ..,
                    conduit_conduitos_mask_offer::NativeMaskStorageProfile::Collection
                )
                | Selection::Creche(
                    ..,
                    conduit_conduitos_mask_offer::NativeMaskStorageProfile::Collection
                )
        );
        if (collection || matches!(&selection, Selection::Layout(..)))
            && (display_base_id != provider.entry.base_id
                || provider.entry.provider_generation == 0
                || provider.entry.lifecycle != conduit_core::BaseLifecycle::Ready
                || !provider.entry.resources.iter().any(|resource| {
                    resource.class_id.as_str() == conduit_face::SHOW_RESOURCE_CLASS
                        && resource.capacity_units > 0
                }))
        {
            return Err(NativeFaceMaskError::Plan);
        }
        let local_creche_preferences = matches!(&selection, Selection::Creche(..));
        let producer = producer::Producer::prepare(
            collection,
            host_id.clone(),
            boot_id.clone(),
            offer_generation,
            build_id,
        )
        .map_err(NativeFaceMaskError::Producer)?;
        let mut component_configuration = None;
        let mask = match selection {
            Selection::Layout(source, root, profile) => {
                let offer = conduit_conduitos_mask_offer::native_layout_host_advertisement(
                    &host_id,
                    &boot_id,
                    offer_generation.0,
                    &provider.entry,
                    profile,
                );
                let (stage, configuration) =
                    conduit_conduitos_mask_offer::prepare_layout_component_document(
                        &offer, source, root, profile,
                    )
                    .map_err(|_| NativeFaceMaskError::Plan)?;
                component_configuration = Some(configuration);
                stage
            }
            Selection::Owner(route) => {
                let offer = crate::product_bases::native_mask_host_advertisement(
                    &host_id,
                    &boot_id,
                    offer_generation.0,
                    provider,
                );
                route
                    .validate_mask_host_offer(&offer)
                    .map_err(|_| NativeFaceMaskError::Plan)?;
                let selected = conduit_face::ComponentVisualSelection::from_todo_root(
                    &route.planned_mask.mask.plot_name,
                );
                let local = if let Some((selection, recipe)) = selected {
                    let (stage, configuration) =
                        conduit_conduitos_mask_offer::prepare_selected_component_stage_from_offer(
                            &offer, selection, recipe,
                        )
                        .map_err(|_| NativeFaceMaskError::Plan)?;
                    component_configuration = Some(configuration);
                    stage
                } else {
                    conduit_conduitos_mask_offer::prepare_stage_from_offer(
                        conduit_conduitos_mask_offer::Adapter::Native,
                        &offer,
                    )
                    .map_err(|_| NativeFaceMaskError::Plan)?
                };
                if route.planned_mask != local.planned_mask {
                    return Err(NativeFaceMaskError::Plan);
                }
                MaskStage {
                    planned_mask: route.planned_mask.clone(),
                }
            }
            Selection::Creche(recipe, selection, typography, navy, profile) => {
                let offer = conduit_conduitos_mask_offer::native_layout_host_advertisement(
                    &host_id,
                    &boot_id,
                    offer_generation.0,
                    &provider.entry,
                    profile,
                );
                if profile == conduit_conduitos_mask_offer::NativeMaskStorageProfile::Collection {
                    let (stage, configuration) = conduit_conduitos_mask_offer::prepare_collection_creche_visual_stage_from_offer(
                        &offer, selection, recipe, typography, navy,
                    ).map_err(|_| NativeFaceMaskError::Plan)?;
                    component_configuration = Some(configuration);
                    stage
                } else {
                    let prepare = if navy {
                        conduit_conduitos_mask_offer::prepare_navy_creche_stage_from_offer
                    } else {
                        conduit_conduitos_mask_offer::prepare_typographic_creche_stage_from_offer
                    };
                    let (stage, configuration) = prepare(&offer, recipe, selection, typography)
                        .map_err(|_| NativeFaceMaskError::Plan)?;
                    component_configuration = Some(configuration);
                    stage
                }
            }
            Selection::OrdinaryCollection => {
                let offer = conduit_conduitos_mask_offer::collection_native_host_advertisement(
                    &host_id,
                    &boot_id,
                    offer_generation.0,
                    &provider.entry,
                );
                conduit_conduitos_mask_offer::prepare_collection_stage_from_offer(&offer)
                    .map_err(|_| NativeFaceMaskError::Plan)?
            }
            Selection::Ordinary => prepare_stage(
                Adapter::Native,
                &host_id,
                &boot_id,
                1,
                Some(&provider.entry),
            )
            .map_err(|_| NativeFaceMaskError::Plan)?,
        };
        let show = mask.planned_mask.show_placement();
        #[allow(unused_mut)]
        let mut compositor = NativeCompositor::admitted(
            CompositorAdmission::new(
                host_id,
                boot_id,
                offer_generation,
                show.implementation_id.clone(),
                display_base_id.clone(),
                alloc::vec![show.placement_id.clone()],
                alloc::vec![surface_id.into()],
            )
            .map_err(NativeFaceMaskError::Compositor)?,
        );
        #[cfg(all(target_arch = "x86_64", target_os = "none"))]
        if let Some(owner) = provider.display_owner.as_ref() {
            compositor
                .attach_display_owner(owner.clone())
                .map_err(NativeFaceMaskError::Compositor)?;
        }
        Ok(Self {
            producer,
            mask,
            compositor,
            display_base_id,
            surface_id: surface_id.into(),
            scene: None,
            input_refusal: None,
            session: None,
            publication: None,
            surface_admitted: false,
            interaction_admitted: true,
            local_input_available: true,
            local_creche_preferences,
            component_configuration,
            visual_look: None,
            look_preferences: preferences::NativeLookPreferences::default(),
            visual_constraints: conduit_face::VisualUserConstraints {
                forced_colors: false,
                reduced_motion: true,
                minimum_text_scale_percent: 100,
                maximum_supported_text_scale_percent: 200,
            },
            component_fallback: None,
            encounter_pending: false,
            reading_settle_enabled: false,
        })
    }
}

impl super::NativeFaceMask {
    /// # Safety
    /// The containing Root retains a current independently admitted physical
    /// input owner. Data or a copied readiness record cannot justify this.
    /// A fresh Show must be presented before delivering any input.
    pub(crate) unsafe fn admit_local_pointer_for_root(
        &mut self,
    ) -> Result<(), super::NativeFaceMaskError> {
        if self.session.is_some() || self.scene.is_some() || self.surface_admitted {
            return Err(super::NativeFaceMaskError::Face);
        }
        self.local_input_available = true;
        Ok(())
    }
    pub(crate) fn retire_local_pointer_for_root(&mut self) {
        self.local_input_available = false;
    }
}
