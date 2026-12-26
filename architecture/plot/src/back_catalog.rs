use crate::prelude::*;
use crate::{CheckedCanonicalPlot, CheckedSyntaxDocument};
use alloc::collections::BTreeMap;
use conduit_core::{CheckedPlotId, Kind, KindId, PlotBack, SourceDocumentId};

pub const MAXIMUM_CANONICAL_BACKS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalBackDefinition {
    pub realization: PlotBack,
    pub plot: CheckedCanonicalPlot,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CanonicalBackCatalog {
    backs: BTreeMap<KindId, CanonicalBackDefinition>,
    contexts: BTreeMap<KindId, CanonicalBackContext>,
}

/// The exact checked owner includes private Types, laws, literals and helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanonicalBackContext {
    pub(crate) document: CheckedSyntaxDocument,
    pub(crate) catalog: Option<crate::ProfileCatalog>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanonicalBackError {
    LimitExceeded,
    MissingPlot(String),
    DuplicateKind(String),
    FaceMismatch(String),
    StaleSourceDocument {
        expected: SourceDocumentId,
        actual: SourceDocumentId,
    },
    StaleCheckedPlot {
        expected: CheckedPlotId,
        actual: CheckedPlotId,
    },
}

impl CanonicalBackCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(
        &mut self,
        kind: &Kind,
        document: &CheckedSyntaxDocument,
        plot_name: &str,
    ) -> Result<(), CanonicalBackError> {
        self.insert_checked(kind, document, plot_name)
    }

    /// Retain the admitted primitive contracts used by a Source owner as well
    /// as its checked lexical context. They do not leak into the caller catalogue.
    pub fn insert_with_catalog(
        &mut self,
        kind: &Kind,
        document: &CheckedSyntaxDocument,
        plot_name: &str,
        catalog: &crate::ProfileCatalog,
    ) -> Result<(), CanonicalBackError> {
        self.insert_checked(kind, document, plot_name)?;
        self.contexts
            .get_mut(&kind.kind_id)
            .expect("inserted Back context")
            .catalog = Some(catalog.clone());
        Ok(())
    }

    /// Installs a Back only when the whole checked front is equal, including
    /// exact startup parameter names, types, and default presence.
    pub fn insert_with_startup(
        &mut self,
        kind: &Kind,
        startup: &[conduit_core::FrontStartupParameter],
        document: &CheckedSyntaxDocument,
        plot_name: &str,
    ) -> Result<(), CanonicalBackError> {
        if startup != kind.startup_parameters {
            return Err(CanonicalBackError::FaceMismatch(
                kind.kind_id.as_str().into(),
            ));
        }
        self.insert_checked(kind, document, plot_name)
    }

    /// Installs a reviewed Back only when the caller's admitted content
    /// identities still name these exact checked bytes. A catalog refresh may
    /// not silently retarget an existing realization choice to a newer Plot.
    pub fn insert_exact(
        &mut self,
        kind: &Kind,
        startup: &[conduit_core::FrontStartupParameter],
        document: &CheckedSyntaxDocument,
        plot_name: &str,
        expected_source_document_id: &SourceDocumentId,
        expected_checked_plot_id: &CheckedPlotId,
    ) -> Result<(), CanonicalBackError> {
        if &document.source_document_id != expected_source_document_id {
            return Err(CanonicalBackError::StaleSourceDocument {
                expected: expected_source_document_id.clone(),
                actual: document.source_document_id.clone(),
            });
        }
        let plot = document
            .plots
            .iter()
            .find(|plot| plot.name == plot_name)
            .ok_or_else(|| CanonicalBackError::MissingPlot(plot_name.into()))?;
        if &plot.checked_plot_id != expected_checked_plot_id {
            return Err(CanonicalBackError::StaleCheckedPlot {
                expected: expected_checked_plot_id.clone(),
                actual: plot.checked_plot_id.clone(),
            });
        }
        if startup != kind.startup_parameters {
            return Err(CanonicalBackError::FaceMismatch(
                kind.kind_id.as_str().into(),
            ));
        }
        self.insert_checked(kind, document, plot_name)
    }

    fn insert_checked(
        &mut self,
        kind: &Kind,
        document: &CheckedSyntaxDocument,
        plot_name: &str,
    ) -> Result<(), CanonicalBackError> {
        if self.backs.len() >= MAXIMUM_CANONICAL_BACKS {
            return Err(CanonicalBackError::LimitExceeded);
        }
        let plot = document
            .plots
            .iter()
            .find(|plot| plot.name == plot_name)
            .cloned()
            .ok_or_else(|| CanonicalBackError::MissingPlot(plot_name.into()))?;
        if kind.validate().is_err() || plot.checked_front() != kind.checked_front() {
            return Err(CanonicalBackError::FaceMismatch(
                kind.kind_id.as_str().into(),
            ));
        }
        let realization = PlotBack {
            invocation_path: String::new(),
            kind_id: kind.kind_id.clone(),
            kind_contract_revision: kind.kind_contract_revision.clone(),
            source_document_id: document.source_document_id.clone(),
            checked_plot_id: plot.checked_plot_id.clone(),
        };
        if self.backs.contains_key(&kind.kind_id) {
            return Err(CanonicalBackError::DuplicateKind(
                kind.kind_id.as_str().into(),
            ));
        }
        self.contexts.insert(
            kind.kind_id.clone(),
            CanonicalBackContext {
                document: document.clone(),
                catalog: None,
            },
        );
        self.backs.insert(
            kind.kind_id.clone(),
            CanonicalBackDefinition { realization, plot },
        );
        Ok(())
    }

    /// Verify an installed inventory's exact semantic Kind set without
    /// allocating or exposing its private Source contexts. The expected set
    /// must contain each Kind once; a missing, extra or duplicate ID refuses.
    pub fn has_exact_kinds(&self, expected: &[&str]) -> bool {
        self.backs.len() == expected.len()
            && self.contexts.len() == expected.len()
            && expected.iter().enumerate().all(|(index, kind)| {
                !expected[..index].contains(kind)
                    && self.backs.keys().any(|actual| actual.as_str() == *kind)
                    && self.contexts.keys().any(|actual| actual.as_str() == *kind)
            })
    }

    /// Borrow the exact checked definition admitted for this Kind. Face
    /// preparation uses this custody record to follow a selected invocation;
    /// it does not replace compiler expansion or planner applicability checks.
    pub fn checked_definition(&self, kind: &KindId) -> Option<&CanonicalBackDefinition> {
        self.backs.get(kind)
    }

    pub(crate) fn context(&self, kind: &KindId) -> Option<&CanonicalBackContext> {
        self.contexts.get(kind)
    }

    pub(crate) fn get(&self, kind: &KindId) -> Option<&CanonicalBackDefinition> {
        self.backs.get(kind)
    }
}
