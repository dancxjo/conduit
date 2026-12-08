//! Heap-free Mask reading state across replacement of the exact same document.
use super::*;
use sha2::{Digest, Sha256};

/// This is not a Show, action, credential or portable navigation authority.
/// Its private document key includes the exact Face and both measured row sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeReadingPosition {
    document: [u8; 32],
    typography: Typography,
    page: usize,
    details: bool,
    diagram: bool,
    graph_subject: Option<usize>,
    graph_page: usize,
    shelf_open: bool,
    picture_page: Option<[u8; 32]>,
}

fn rect(digest: &mut Sha256, value: LayoutRect) {
    digest.update(value.x.to_le_bytes());
    digest.update(value.y.to_le_bytes());
    digest.update(value.width.to_le_bytes());
    digest.update(value.height.to_le_bytes());
}

impl NativeFaceScene {
    fn reading_document_key(&self) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update(b"conduit.native-reading-position@1");
        digest.update(self.face.identity.as_str().len().to_le_bytes());
        digest.update(self.face.identity.as_str().as_bytes());
        digest.update(self.face.revision.to_le_bytes());
        rect(&mut digest, self.screen);
        digest.update(self.text_scale_percent.to_le_bytes());
        digest.update(self.header_top.to_le_bytes());
        digest.update(self.focus_marker_width.to_le_bytes());
        digest.update([
            self.interaction_admitted as u8,
            self.local_input_available as u8,
            self.local_creche_preferences as u8,
        ]);
        if let Some(corners) = self.look_corners {
            digest.update([1, corners.control, corners.panel]);
        } else {
            digest.update([0]);
        }
        for rows in [&self.primary, &self.details] {
            digest.update(rows.len().to_le_bytes());
            for row in rows {
                digest.update(row.page.to_le_bytes());
                rect(&mut digest, row.bounds);
                rect(&mut digest, row.text_bounds());
                digest.update([row.role as u8, row.region_start() as u8]);
                digest.update(row.region_inset.to_le_bytes());
                digest.update([row.region.is_some() as u8, row.region.unwrap_or(0)]);
                if let Some(bounds) = row.panel_bounds {
                    digest.update([1]);
                    rect(&mut digest, bounds);
                } else {
                    digest.update([0]);
                }
                digest.update(row.text.len().to_le_bytes());
                digest.update(row.text.as_bytes());
            }
        }
        digest.finalize().into()
    }

    // Picture Frame pages can outlive changing clock and weather wording.
    fn picture_page_key(&self, row: Option<&layout::Row>) -> Option<[u8; 32]> {
        self.picture_frame.as_ref()?;
        let body = self.face.basis.body_id.as_ref()?;
        let mut digest = Sha256::new();
        digest.update(b"conduit.picture-frame-page@1");
        for value in [body.as_str(), &self.face.interaction_context.identity] {
            digest.update(value.len().to_le_bytes());
            digest.update(value.as_bytes());
        }
        rect(&mut digest, self.screen);
        digest.update(self.text_scale_percent.to_le_bytes());
        if let Some(row) = row {
            let subject = self.face.subjects.get(row.subject_index?)?;
            digest.update([1, row.role as u8]);
            digest.update(subject.identity.as_bytes());
        } else {
            digest.update([0]);
        }
        Some(digest.finalize().into())
    }

    /// Bounded preparation work visits the existing finite document without
    /// allocating or retaining any old Face/Show owners. Drafts are not cursors.
    pub fn reading_position(&self) -> Option<NativeReadingPosition> {
        if self.has_pending_input() || self.local_notice.is_some() {
            return None;
        }
        let graph = self.graph_reading.as_ref().filter(|reading| reading.active);
        if graph.is_some() && !self.touch_shelf_enabled {
            return None;
        }
        let graph_subject = graph
            .and_then(|_| self.graph_navigation())
            .and_then(|(_, cursor)| cursor.focus.as_deref())
            .and_then(|identity| {
                self.face
                    .subjects
                    .iter()
                    .position(|subject| subject.identity == identity)
            });
        Some(NativeReadingPosition {
            document: self.reading_document_key(),
            typography: self.typography,
            page: self.page,
            details: self.showing_details,
            diagram: self.showing_diagram,
            graph_subject,
            graph_page: graph.map_or(0, |reading| reading.diagram_page),
            shelf_open: self.input.shelf_open,
            picture_page: if self.showing_details {
                None
            } else {
                match self.page {
                    0 => self.picture_page_key(None),
                    page => self
                        .primary
                        .iter()
                        .find(|row| row.page == page)
                        .and_then(|row| self.picture_page_key(Some(row))),
                }
            },
        })
    }

    /// Restore only after a fresh Scene has been prepared under its own custody.
    /// Ordinary reading keeps its exact document key. Picture Frame can also
    /// follow an unambiguous page anchor within the same Body and view.
    pub fn restore_reading_position(&mut self, position: NativeReadingPosition) -> bool {
        if self.showing_diagram
            || self
                .graph_reading
                .as_ref()
                .is_some_and(|reading| reading.active)
            || self.has_pending_input()
            || self.local_notice.is_some()
            || self.typography != position.typography
        {
            return false;
        }
        let same_document = self.reading_document_key() == position.document;
        if position.diagram || position.graph_subject.is_some() {
            if !same_document || !self.has_diagram() {
                return false;
            }
            if position.diagram {
                self.show_diagram(true);
                if !self.showing_diagram {
                    return false;
                }
                self.page = position.page.min(self.pages() - 1);
            } else if let Some(subject) = position.graph_subject {
                let Some(subject) = self.face.subjects.get(subject) else {
                    return false;
                };
                let identity = subject.identity.clone();
                if self
                    .inspect_subject(&self.face.identity.clone(), self.face.revision, &identity)
                    .is_err()
                {
                    return false;
                }
                if let Some(reading) = self.graph_reading.as_mut() {
                    reading.diagram_page = position.graph_page;
                }
            }
            self.input.shelf_open = position.shelf_open;
            return true;
        }
        let rows = if position.details {
            &self.details
        } else {
            &self.primary
        };
        let pages = rows.iter().map(|row| row.page + 1).max().unwrap_or(1);
        let page = if same_document {
            position.page
        } else if let Some(key) = position.picture_page {
            let mut matches = core::iter::once((0, None))
                .chain(self.primary.iter().enumerate().filter_map(|(index, row)| {
                    (index == 0 || self.primary[index - 1].page != row.page)
                        .then_some((row.page, Some(row)))
                }))
                .filter_map(|(page, row)| {
                    (self.picture_page_key(row) == Some(key)).then_some(page)
                });
            let Some(page) = matches.next() else {
                return false;
            };
            if matches.next().is_some() {
                return false;
            }
            page
        } else {
            return false;
        };
        if page >= pages {
            return false;
        }
        // Device history remains authoritative for physical press edges.
        // Cancel only the pending tap; a held sample cannot acquire a new one.
        self.cancel_pointer_gesture();
        self.input.shelf_open = same_document && position.shelf_open;
        self.showing_details = position.details;
        self.page = page;
        self.focus = None;
        if let Some(reading) = self.graph_reading.as_mut() {
            reading.active = false;
        }
        true
    }
}
