//! One preparation-local installed catalog; no user Source receipts or Host truth cached.
use crate::installed_browser::{catalogs_for_face, FaceProfile};
use conduit_plot::{
    CanonicalBackCatalog, CheckedCordStage, CheckedSyntaxDocument, ProfileCatalog, StartupCatalog,
};
use std::borrow::Cow;

pub(super) struct DocumentCatalogs<'a> {
    pub(super) profile: Cow<'a, ProfileCatalog>,
    pub(super) backs: Cow<'a, CanonicalBackCatalog>,
}

#[derive(Default)]
pub(super) struct CatalogPreparation {
    #[cfg(test)]
    force_full_backs: bool,
    current: Option<(
        FaceProfile,
        StartupCatalog,
        ProfileCatalog,
        Option<CanonicalBackCatalog>,
    )>,
}
impl CatalogPreparation {
    #[cfg(test)]
    pub(super) fn with_full_backs_for_test() -> Self {
        Self {
            force_full_backs: true,
            ..Self::default()
        }
    }

    /// Reuse the same immutable face/profile Back catalog for ordinary
    /// documents, or retain a document-specific profile and full Backs if
    /// checked selector installation actually extends the profile.
    pub(super) fn get_for_document(
        &mut self,
        face: FaceProfile,
        document: &CheckedSyntaxDocument,
    ) -> Result<DocumentCatalogs<'_>, String> {
        let has_selectors = document
            .plots
            .iter()
            .flat_map(|plot| &plot.cords)
            .flat_map(|cord| &cord.stages)
            .any(|stage| matches!(stage, CheckedCordStage::StructuredSelector { .. }));
        if has_selectors {
            let (startup, base) = self.get(face)?;
            let mut profile = base.clone();
            crate::installed_browser::catalogs::install_checked_structured_selectors(
                document,
                &mut profile,
            )?;
            let backs = crate::installed_browser::backs(startup, &profile)?;
            return Ok(DocumentCatalogs {
                profile: Cow::Owned(profile),
                backs: Cow::Owned(backs),
            });
        }
        let full = {
            let (_, profile) = self.get(face)?;
            crate::installed_browser::catalogs::checked_requires_full_backs(document, profile)
        };
        #[cfg(test)]
        let full = full || self.force_full_backs;
        if full {
            let (_, profile, backs) = self.get_with_backs(face)?;
            return Ok(DocumentCatalogs {
                profile: Cow::Borrowed(profile),
                backs: Cow::Borrowed(backs),
            });
        }
        let (_, profile) = self.get(face)?;
        Ok(DocumentCatalogs {
            profile: Cow::Borrowed(profile),
            backs: Cow::Owned(CanonicalBackCatalog::new()),
        })
    }

    pub(super) fn get(
        &mut self,
        face: FaceProfile,
    ) -> Result<(&StartupCatalog, &ProfileCatalog), String> {
        if self.current.as_ref().is_none_or(|entry| entry.0 != face) {
            // Drop the previous profile before preparing a replacement. The
            // retained bound is one pair even for mixed face bundles.
            self.current = None;
            let (startup, profile) = catalogs_for_face(face)?;
            self.current = Some((face, startup, profile, None));
        }
        let (_, startup, profile, _) = self.current.as_ref().expect("prepared catalog");
        Ok((startup, profile))
    }

    pub(super) fn get_with_backs(
        &mut self,
        face: FaceProfile,
    ) -> Result<(&StartupCatalog, &ProfileCatalog, &CanonicalBackCatalog), String> {
        self.get(face)?;
        let (_, startup, profile, backs) = self.current.as_mut().expect("prepared catalog");
        if backs.is_none() {
            *backs = Some(crate::installed_browser::backs(startup, profile)?);
        }
        Ok((startup, profile, backs.as_ref().expect("prepared backs")))
    }
}
