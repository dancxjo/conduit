//! Installed owner orchestration of its already sealed face wardrobe.
use super::{
    face_wardrobe::{OwnerFaceWardrobe, OwnerFaceWardrobeError},
    Owner,
};
#[cfg(unix)]
use conduit_face::MaskWardrobeAction;
use conduit_face::{
    CurrentOwnerFaceRoute, LocalOwnerMaskRouteSeal, MaskShow, RemoteOwnerMaskRouteSeal,
};
#[cfg(unix)]
use serde_json::{json, Value};

impl Owner {
    pub(crate) fn admit_browser_face_route(
        &mut self,
        seal: &RemoteOwnerMaskRouteSeal,
    ) -> Result<(), String> {
        let face = self.local_face_snapshot()?;
        let local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        if !current.iter().any(|route| {
            matches!(route,
                CurrentOwnerFaceRoute::Remote { seal: found, .. }
                    if found.route_plan_id == seal.route_plan_id
            )
        }) {
            return Err("browser face route is no longer current".into());
        }
        if let Some(wardrobe) = &mut self.face_wardrobe {
            wardrobe
                .admit_or_replace(&self.session, &face, &current)
                .map_err(wardrobe_error)?;
        } else {
            let mask = seal.planned_mask.mask.plot_identity.clone();
            self.face_wardrobe = Some(
                OwnerFaceWardrobe::seal(
                    &self.session,
                    &face,
                    &current,
                    vec![mask.clone()],
                    vec![mask],
                )
                .map_err(wardrobe_error)?,
            );
        }
        Ok(())
    }

    pub(crate) fn acknowledge_selected_browser_show(
        &mut self,
        seal: &RemoteOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        let face = self.local_face_snapshot()?;
        let local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        self.face_wardrobe
            .as_mut()
            .ok_or("owner face wardrobe is not admitted")?
            .acknowledge_selected_show(&self.session, &face, &current, &seal.route_plan_id, show)
            .map_err(wardrobe_error)
    }

    pub(crate) fn select_component_face_route(
        &mut self,
        seal: &RemoteOwnerMaskRouteSeal,
    ) -> Result<(), String> {
        let face = self.local_face_snapshot()?;
        let local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        self.face_wardrobe
            .as_mut()
            .ok_or("owner face wardrobe is not admitted")?
            .select_plot(
                &self.session,
                &face,
                &current,
                &seal.planned_mask.mask.plot_identity,
                &seal.route_plan_id,
            )
            .map_err(wardrobe_error)
    }

    pub(crate) fn admit_native_face_route(
        &mut self,
        seal: &RemoteOwnerMaskRouteSeal,
    ) -> Result<(), String> {
        let face = self.local_face_snapshot()?;
        let local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        if !current.iter().any(|route| {
            matches!(route,
                CurrentOwnerFaceRoute::Remote { seal: found, .. }
                    if found.route_plan_id == seal.route_plan_id
            )
        }) {
            return Err("native face route is no longer current".into());
        }
        if let Some(wardrobe) = &mut self.face_wardrobe {
            wardrobe
                .admit_or_replace(&self.session, &face, &current)
                .map_err(wardrobe_error)?;
        } else {
            let mask = seal.planned_mask.mask.plot_identity.clone();
            self.face_wardrobe = Some(
                OwnerFaceWardrobe::seal(
                    &self.session,
                    &face,
                    &current,
                    vec![mask.clone()],
                    vec![mask],
                )
                .map_err(wardrobe_error)?,
            );
        }
        Ok(())
    }

    pub(crate) fn acknowledge_selected_native_show(
        &mut self,
        seal: &RemoteOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        let face = self.local_face_snapshot()?;
        let local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        self.face_wardrobe
            .as_mut()
            .ok_or("owner face wardrobe is not admitted")?
            .acknowledge_selected_show(&self.session, &face, &current, &seal.route_plan_id, show)
            .map_err(wardrobe_error)
    }

    pub(crate) fn validate_selected_native_show(&mut self, show: &MaskShow) -> Result<(), String> {
        if self.selected_owner_show()? != *show {
            return Err("native Mask Show differs from selected owner Show".into());
        }
        Ok(())
    }

    pub(crate) fn selected_owner_show(&mut self) -> Result<MaskShow, String> {
        let face = self.local_face_snapshot()?;
        let local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        let selected = self
            .face_wardrobe
            .as_mut()
            .ok_or("owner face wardrobe is not admitted")?
            .selected_show(&self.session, &face, &current)
            .map_err(wardrobe_error)?;
        Ok(selected.clone())
    }

    /// The installed owner keeps the Body-lifetime wardrobe. The attached
    /// terminal supplies only its already sealed local route and actual Show.
    #[cfg(unix)]
    pub(crate) fn acknowledge_attached_terminal_show(
        &mut self,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        self.validate_attached_terminal_route(seal, show)?;
        let face = self.local_face_snapshot()?;
        let witness = super::local_carrier_witness::AttachedLocalRoute::terminal(
            &self.host,
            &self.session,
            &face,
            seal,
        )?;
        self.acknowledge_attached_local_show(&face, seal, show, witness, false)
    }

    #[cfg(unix)]
    pub(super) fn acknowledge_attached_local_show(
        &mut self,
        face: &conduit_face::Face,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
        witness: super::local_carrier_witness::AttachedLocalRoute,
        select: bool,
    ) -> Result<(), String> {
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            Some(seal),
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            face,
            super::super::super::current_time_millis()?,
        );
        if let Some(wardrobe) = &mut self.face_wardrobe {
            wardrobe
                .admit_or_replace(&self.session, face, &current)
                .map_err(wardrobe_error)?;
        } else {
            let mask = seal.planned_mask.mask.plot_identity.clone();
            self.face_wardrobe = Some(
                OwnerFaceWardrobe::seal(
                    &self.session,
                    face,
                    &current,
                    vec![mask.clone()],
                    vec![mask],
                )
                .map_err(wardrobe_error)?,
            );
        }
        let wardrobe = self
            .face_wardrobe
            .as_mut()
            .expect("just admitted owner wardrobe");
        if select {
            wardrobe
                .select_plot(
                    &self.session,
                    face,
                    &current,
                    &seal.planned_mask.mask.plot_identity,
                    &seal.route_plan_id,
                )
                .map_err(wardrobe_error)?;
        }
        if wardrobe
            .control()
            .selected
            .as_ref()
            .is_some_and(|selected| {
                selected.route_id == format!("route/{}", seal.route_plan_id.as_str())
            })
        {
            wardrobe
                .acknowledge_selected_show(&self.session, face, &current, &seal.route_plan_id, show)
                .map_err(wardrobe_error)?;
        }
        self.attached_local_route = Some(witness);
        Ok(())
    }

    #[cfg(unix)]
    pub(crate) fn attached_terminal_wardrobe_report(
        &mut self,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
        basis_revision: u64,
        action: Option<MaskWardrobeAction>,
    ) -> Result<Value, String> {
        self.validate_attached_terminal_route(seal, show)?;
        let face = self.local_face_snapshot()?;
        let current_local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        if current_local != Some(seal) {
            return Err("attached terminal Show differs from selected owner Show".into());
        }
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            current_local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        let wardrobe = self
            .face_wardrobe
            .as_mut()
            .ok_or("owner face wardrobe is not admitted")?;
        let (reconciliation, transition) = if let Some(action) = action {
            let transition = wardrobe
                .apply(&self.session, &face, &current, basis_revision, action)
                .map_err(wardrobe_error)?;
            (transition.reconciliation.clone(), Some(transition))
        } else {
            (
                wardrobe
                    .reconcile(&self.session, &face, &current)
                    .map_err(wardrobe_error)?,
                None,
            )
        };
        let admitted = wardrobe
            .plan()
            .admit_current_routes(&self.session, &face, &current)
            .map_err(|error| format!("owner wardrobe routes: {error:?}"))?;
        let show_id = match wardrobe.selected_show(&self.session, &face, &current) {
            Ok(selected_show) if selected_show == show => Some(show.show_id.as_str()),
            Ok(_) | Err(OwnerFaceWardrobeError::ShowNotAcknowledged) => None,
            Err(error) => return Err(wardrobe_error(error)),
        };
        let selected = wardrobe.control().selected.as_ref();
        Ok(json!({
            "schema": "conduit.body/attached-terminal-wardrobe@1",
            "scope": "owner-body",
            "durable": false,
            "body_id": seal.body_id,
            "face_id": seal.face_id,
            "face_revision": seal.face_revision,
            "host_id": seal.owner_offer.host_id,
            "boot_id": seal.owner_offer.boot_id,
            "offer_generation": seal.owner_offer.offer_generation.0,
            "route_plan_id": seal.route_plan_id,
            "owner_plan_id": wardrobe.plan().plan_id,
            "wardrobe": wardrobe.control().scoped_wardrobe.wardrobe,
            "admitted_routes": admitted.routes(),
            "selected": selected,
            "show_id": show_id,
            "fresh_show_required": selected.is_some() && show_id.is_none(),
            "reconciliation": reconciliation,
            "transition": transition,
            "unadmitted_masks": "other Mask routes require current sealed Host and Line witnesses",
        }))
    }

    #[cfg(unix)]
    pub(crate) fn validate_selected_terminal_show(
        &mut self,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        let face = self.local_face_snapshot()?;
        let current_local = Self::current_attached_local_route(
            &self.host,
            self.attached_local_route.as_ref(),
            &self.session,
            &face,
        )?;
        if current_local != Some(seal) {
            return Err("attached terminal Show differs from selected owner Show".into());
        }
        let speech = Self::current_direct_spoken_route(
            &self.host,
            self.direct_spoken_route.as_ref(),
            self.direct_spoken_template.as_ref(),
            &self.session,
            &face,
        )?;
        let llm_speech = Self::current_llm_spoken_route(
            &self.host,
            self.llm_spoken_route.as_ref(),
            &self.session,
            &face,
        )?;
        let current = Self::current_face_routes_with_native_and_speech(
            self.host.advertisement(),
            self.pending_browser.as_ref(),
            current_local,
            self.pending_native_mask.as_ref(),
            speech,
            llm_speech,
            &self.session,
            &face,
            super::super::super::current_time_millis()?,
        );
        let wardrobe = self
            .face_wardrobe
            .as_mut()
            .ok_or("owner face wardrobe is not admitted")?;
        let selected = wardrobe
            .selected_show(&self.session, &face, &current)
            .map_err(wardrobe_error)?;
        if selected != show {
            return Err("attached terminal Show differs from selected owner Show".into());
        }
        Ok(())
    }

    #[cfg(unix)]
    pub(crate) fn forget_attached_terminal_show(&mut self, seal: &LocalOwnerMaskRouteSeal) {
        if self
            .attached_local_route
            .as_ref()
            .is_some_and(|witness| witness.matches_terminal(seal))
        {
            self.attached_local_route = None;
        }
        if let Some(wardrobe) = &mut self.face_wardrobe {
            wardrobe.forget_show_for(&seal.route_plan_id);
        }
    }
}

pub(crate) fn wardrobe_error(error: OwnerFaceWardrobeError) -> String {
    format!("owner face wardrobe refused: {error:?}")
}
