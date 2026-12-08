//! Assemble graphics and exact Face hits from an already admitted document.
use super::*;

impl NativeFaceScene {
    /// Actual admitted display bounds, for read-only cursor/hit observation.
    pub fn bounds(&self) -> LayoutRect {
        self.screen
    }

    pub fn frame(&self) -> Result<FaceFrame<'_>, FaceSceneError> {
        if self.input.shelf_open {
            return self.shelf_frame();
        }
        let mut frame = self.frame_at_page(self.page)?;
        self.append_shelf_handle(&mut frame.scene)?;
        Ok(frame)
    }

    /// Render one existing reading page without changing selection or input.
    /// Alternate pages carry no interactive hits or provisional focus hints.
    pub fn frame_at_page(&self, page: usize) -> Result<FaceFrame<'_>, FaceSceneError> {
        if page >= self.pages() {
            return Err(FaceSceneError::InvalidExtent);
        }
        let active = page == self.page;
        if let Some(picture) = self.picture_page_at_page(page)? {
            return Ok(picture);
        }
        let mut chrome = chrome::Chrome::prepare_selected(
            self.screen,
            self.text_scale_percent,
            self.typography,
        )?;
        if !self.showing_diagram {
            chrome.reserve_top(self.header_top)?;
        }
        if self.showing_diagram
            && (chrome.top != layout::HEADER
                || self.screen.height - chrome.bottom != layout::FOOTER)
        {
            // Independent Patchbay topology retains its admitted geometry.
            // The same Face remains readable through F2/Details.
            return Err(FaceSceneError::InvalidExtent);
        }
        let mut scene = GraphicsScene::empty();
        push(
            &mut scene,
            GraphicsCommand::rect(
                self.screen,
                self.screen,
                GraphicsPaintRole::Background,
                GraphicsShapeStyle::Fill,
            ),
        )?;
        let heading = chrome.encounter_heading(
            &self.face,
            self.showing_details,
            self.showing_diagram,
            self.text_scale_percent,
        );
        push(
            &mut scene,
            GraphicsCommand::text(
                chrome.heading,
                self.screen,
                GraphicsPaintRole::Accent,
                heading,
            )
            .and_then(|command| command.with_text_role(chrome.heading_role)),
        )?;
        let page_marker = if chrome.compact {
            alloc::format!("{}/{}", page + 1, self.pages())
        } else {
            alloc::format!("{} / {}", page + 1, self.pages())
        };
        push(
            &mut scene,
            GraphicsCommand::text(
                chrome.marker,
                self.screen,
                GraphicsPaintRole::Muted,
                &page_marker,
            )
            .and_then(|command| command.with_text_role(GraphicsTextRole::Label)),
        )?;
        push(
            &mut scene,
            GraphicsCommand::rect(
                LayoutRect {
                    x: chrome.footer.x,
                    y: (chrome.top - 4) as i16,
                    width: chrome.footer.width,
                    height: 2,
                },
                self.screen,
                GraphicsPaintRole::Accent,
                GraphicsShapeStyle::Fill,
            ),
        )?;
        let mut hits = Vec::with_capacity(layout::MAX_PAGE_ROWS);
        if self.showing_diagram {
            diagram::append(
                &mut scene,
                &self.face,
                self.screen,
                page,
                self.look_corners.map(|c| c.panel),
            )?;
        }
        let editor_visible = self.interaction_admitted
            && !self.showing_details
            && !self.showing_diagram
            && text_editor::append_with_chrome(
                &mut scene,
                &self.face,
                self.screen,
                self.text_scale_percent,
                self.typography,
                &chrome,
                self.look_corners.map(|c| c.control),
            )?;
        if !editor_visible && !self.showing_diagram && !self.showing_details {
            layout::append_region_surfaces(
                &mut scene,
                self.rows(),
                page,
                self.screen,
                self.look_corners.map(|c| c.panel),
            )?;
            for row in self.rows().iter().filter(|row| row.page == page) {
                layout::append_panel_chrome(
                    &mut scene,
                    row,
                    self.screen,
                    self.look_corners.map(|c| c.panel),
                )?;
            }
        }
        let mut focus_marked = false;
        let mut continuation = None;
        for row in self
            .rows()
            .iter()
            .filter(|row| !editor_visible && !self.showing_diagram && row.page == page)
        {
            continuation = LayoutContinuation::merge(continuation, row.continuation);
            let available = self.interaction_admitted
                && row.control.is_some_and(|control| {
                    self.face.actions[control.action]
                        .availability
                        .is_available()
                });
            let focused = active
                && self.pressed_control().is_none()
                && ((available && row.control == self.focus)
                    || (!focus_marked && self.graph_subject_focused(row.subject_index)));
            let pressed = active && available && row.control == self.pressed_control();
            let outline = if focused || pressed {
                GraphicsPaintRole::Focus
            } else {
                row.paint
            };
            layout::append_row_chrome(
                &mut scene,
                row,
                self.screen,
                outline,
                self.showing_details,
                (focused || pressed) && !focus_marked,
                layout::RowChromeMetrics {
                    pressed,
                    focus_marker_width: self.focus_marker_width,
                    control_radius: self.look_corners.map(|c| c.control),
                },
            )?;
            focus_marked |= focused || pressed;
            super::boolean_choice::append(&mut scene, row, self.screen)?;
            super::semantic_icons::append(&mut scene, row, self.screen)?;
            if let Some(index) = row.plot {
                quantity_series::append(
                    &mut scene,
                    &self.quantity_series[usize::from(index.get() - 1)],
                    row.text_bounds(),
                    self.screen,
                )?;
            } else {
                push(
                    &mut scene,
                    GraphicsCommand::text(
                        row.text_bounds(),
                        self.screen,
                        row.text_paint(),
                        &row.text,
                    )
                    .and_then(|command| command.with_text_role(row.role)),
                )?;
            }
            if available && active {
                let control = row.control.ok_or(FaceSceneError::UnknownControl)?;
                let action = &self.face.actions[control.action];
                hits.push(FaceHit {
                    bounds: row.bounds,
                    control,
                    action,
                    argument: control.argument.map(|index| &action.arguments[index]),
                });
            }
        }
        let preview = if active && self.local_notice.is_none() {
            self.input
                .preview(self.focus, &chrome, self.text_scale_percent)?
        } else {
            None
        };
        let look_hint = (self.local_creche_preferences
            && self.local_input_available
            && self.interaction_admitted
            && !self.showing_details
            && !self.showing_diagram
            && !editor_visible)
            .then(|| chrome.creche_preferences_hint(self.text_scale_percent))
            .flatten()
            .map(String::from);
        let show_look_hint = look_hint.is_some();
        let footer = self
            .local_notice
            .clone()
            .or(preview)
            .or(look_hint)
            .unwrap_or_else(|| {
                if !self.local_input_available {
                    if chrome.compact {
                        chrome::NO_LOCAL_INPUT_COMPACT.into()
                    } else {
                        chrome::NO_LOCAL_INPUT.into()
                    }
                } else if editor_visible {
                    if chrome.compact {
                        chrome::EDITOR_COMPACT_FOOTER.into()
                    } else {
                        chrome::EDITOR_FOOTER.into()
                    }
                } else if self.showing_details
                    && self
                        .graph_reading
                        .as_ref()
                        .is_some_and(|reading| reading.active)
                {
                    if self.shelf_available() {
                        "Swipe to read".into()
                    } else if chrome.compact {
                        "Tab subject · Esc graph".into()
                    } else {
                        "Tab next subject · Shift+Tab previous · PgUp/PgDn facts · Esc graph".into()
                    }
                } else if chrome.compact && !self.showing_diagram {
                    if self.interaction_admitted {
                        "PgDn · F2".into()
                    } else {
                        "Read only · F2".into()
                    }
                } else if self.showing_diagram {
                    diagram::link_notice(&self.face, self.screen, page, self.shelf_available())
                } else if !self.interaction_admitted && self.has_diagram() {
                    "Read only · PgUp/PgDn pages · F2 facts · F3 Patchbay".into()
                } else if !self.interaction_admitted {
                    "Read only · PgUp/PgDn pages · F2 facts".into()
                } else if self.showing_details && self.has_diagram() {
                    "Alt+Left/Right subjects · PgUp/PgDn · F3 graph".into()
                } else if self.showing_details {
                    "PgUp/PgDn pages · Tab next · F2 return".into()
                } else if self.has_diagram() {
                    "Tab next · Enter act · F2 inspect · F3 Patchbay".into()
                } else {
                    "PgUp/PgDn pages · Tab next · Enter act · F2 inspect".into()
                }
            });
        if let Some(controls) = self.page_controls_at_page(page)? {
            if active {
                self.append_page_controls(&mut scene, controls, chrome.compact, show_look_hint)?;
            } else {
                self.append_page_controls_for_page(
                    &mut scene,
                    controls,
                    chrome.compact,
                    show_look_hint,
                    page,
                )?;
            }
        } else {
            chrome.admit_footer(&footer, self.text_scale_percent)?;
            // Touch chrome spends this command on Views. In particular, a
            // saturated diagram keeps its admitted cards, ports and paths.
            if !self.touch_shelf_enabled || !self.local_input_available {
                push(
                    &mut scene,
                    GraphicsCommand::rect(
                        LayoutRect {
                            x: SPACE_XL as i16,
                            y: (chrome.bottom + 2) as i16,
                            width: self.screen.width - SPACE_XL * 2,
                            height: 2,
                        },
                        self.screen,
                        GraphicsPaintRole::Border,
                        GraphicsShapeStyle::Fill,
                    ),
                )?;
            }
            let bounds = chrome.footer;
            push(
                &mut scene,
                GraphicsCommand::text(bounds, self.screen, GraphicsPaintRole::Muted, &footer)
                    .and_then(|command| command.with_text_role(GraphicsTextRole::Label)),
            )?;
        }
        Ok(FaceFrame {
            continuation,
            scene,
            face_id: &self.face.identity,
            revision: self.face.revision,
            page,
            pages: self.pages(),
            hits,
        })
    }
}
