use super::super::*;

fn centered_input_padding(text_width: f32, cell_width: f32, frame_padding: [f32; 2]) -> [f32; 2] {
    [
        ((cell_width - text_width) * 0.5).max(frame_padding[0]),
        frame_padding[1],
    ]
}

impl App {
    pub(super) fn cell_edit_footer_height(&self, ui: &Ui) -> f32 {
        if self.dataset.pending_cell_edits.is_empty() {
            0.0
        } else {
            ui.frame_height_with_spacing() + 2.0 * ui.clone_style().item_spacing()[1] + 4.0
        }
    }

    pub(super) fn draw_cell_edit_footer(
        &mut self,
        ui: &Ui,
        selection: &Selection,
        followed_by_controls: bool,
    ) {
        if self.dataset.pending_cell_edits.is_empty() {
            return;
        }
        ui.separator();
        self.draw_cell_edit_bar(ui, selection);
        if followed_by_controls {
            ui.separator();
        }
    }

    pub(super) fn draw_cell_edit_bar(&mut self, ui: &Ui, selection: &Selection) {
        let count = self
            .dataset
            .pending_cell_edits
            .keys()
            .filter(|key| key.file == selection.file && key.path == selection.path)
            .count();
        let elsewhere = self.dataset.pending_cell_edits.len() - count;
        if count == 0 && elsewhere == 0 {
            return;
        }
        if count > 0 {
            let status = format!(
                "{count} pending {} in File {}",
                if count == 1 { "change" } else { "changes" },
                if selection.file == 0 { "A" } else { "B" }
            );
            let origin = ui.cursor_screen_pos();
            let available = ui.content_region_avail()[0];
            let button_width = ui.calc_text_size("Apply changes")[0] + 24.0;
            let buttons_width = 2.0 * button_width + PANEL_GAP;
            ui.align_text_to_frame_padding();
            ui.text_colored(self.settings.palette.accent, &status);
            if ui.calc_text_size(&status)[0] + buttons_width + PANEL_GAP <= available {
                ui.same_line();
                ui.set_cursor_screen_pos([origin[0] + available - buttons_width, origin[1]]);
            }
            let discard =
                ui.button_with_size("Discard##cell_edits", [button_width, ui.frame_height()]);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "",
                "Drop staged edits in this dataset without writing them.",
            );
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            let apply = ui.button_with_size(
                "Apply changes##cell_edits",
                [button_width, ui.frame_height()],
            );
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "",
                "Write the highlighted changes to the file.",
            );
            if discard {
                self.dataset
                    .pending_cell_edits
                    .retain(|key, _| key.file != selection.file || key.path != selection.path);
                self.dataset.cell_editor = None;
            }
            if apply && !discard {
                self.start_cell_edit_job(selection);
            }
        } else if elsewhere > 0 {
            ui.text(format!(
                "{elsewhere} pending {} in another dataset. Return there to apply or discard.",
                if elsewhere == 1 { "change" } else { "changes" }
            ));
        }
    }

    pub(super) fn draw_editable_cell(
        &mut self,
        ui: &Ui,
        key: CellKey,
        displayed: EditableCellValue<'_>,
        decimals: usize,
        palette: &Palette,
        width: f32,
    ) {
        let staged = self.dataset.pending_cell_edits.get(&key).cloned();
        let physical_values = self.dataset.numeric_packing.is_some()
            && self.workspace.value_visibility.encoding == h5jive_data::ValueEncoding::Physical;
        let cell_width = (width - 2.0 * TABLE_CELL_PADDING[0]).max(40.0);
        let cell_height = ui.frame_height();
        let editing = self
            .dataset
            .cell_editor
            .as_ref()
            .is_some_and(|editor| editor.key == key);
        if editing {
            let editor = self.dataset.cell_editor.as_mut().unwrap();
            if editor.focus {
                ui.set_keyboard_focus_here();
                editor.focus = false;
            }
            let frame_padding = ui.clone_style().frame_padding();
            let input_padding = centered_input_padding(
                ui.calc_text_size(&editor.text)[0],
                cell_width,
                frame_padding,
            );
            ui.set_next_item_width(cell_width);
            let submitted = {
                let _padding = ui.push_style_var(StyleVar::FramePadding(input_padding));
                ui.input_text(
                    format!("##edit_{:?}_{}_{}", key.coordinates, key.file, key.path),
                    &mut editor.text,
                )
                .auto_select_all(true)
                .enter_returns_true(true)
                .build()
            };
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "",
                "Press Enter to stage this value; use Fill, NaN, +Inf, or -Inf where supported.",
            );
            let cancelled = ui.is_item_deactivated() && !submitted;
            if submitted {
                let editor = self.dataset.cell_editor.take().unwrap();
                match self.session.files[key.file].validate_cell_edit(&key.path, &editor.text) {
                    Ok(replacement) => {
                        if replacement == editor.original {
                            self.dataset.pending_cell_edits.remove(&key);
                        } else {
                            self.dataset.pending_cell_edits.insert(
                                key,
                                PendingCellEdit {
                                    original: editor.original,
                                    replacement,
                                },
                            );
                        }
                    }
                    Err(err) => {
                        self.show_notice(NoticeKind::Error, err.to_string());
                        self.dataset.cell_editor = Some(CellEditor {
                            focus: true,
                            ..editor
                        });
                    }
                }
            } else if cancelled {
                self.dataset.cell_editor = None;
            }
            return;
        }
        let (special, label) = match displayed {
            EditableCellValue::Numeric { value, fill_value } => {
                let special = staged
                    .as_ref()
                    .and_then(|edit| edit.replacement.parse::<f64>().ok())
                    .map_or_else(
                        || SpecialValue::from_value(value, fill_value),
                        |replacement| SpecialValue::from_value(replacement, fill_value),
                    );
                let label = if let Some(special) = special {
                    special.label().to_owned()
                } else if let Some(edit) = &staged {
                    edit.replacement.clone()
                } else {
                    format_value(value, decimals)
                };
                (special, label)
            }
            EditableCellValue::Text(value) => (
                None,
                staged
                    .as_ref()
                    .map_or_else(|| value.to_owned(), |edit| edit.replacement.clone()),
            ),
        };
        let _color =
            special.map(|special| ui.push_style_color(StyleColor::Text, special.color(palette)));
        if staged.is_some() {
            ui.table_set_cell_bg_color(
                [
                    palette.accent[0],
                    palette.accent[1],
                    palette.accent[2],
                    0.24,
                ],
                ui.table_get_column_index().unwrap(),
            );
        }
        let _button_color = ui.push_style_color(StyleColor::Button, [0.0, 0.0, 0.0, 0.0]);
        let _button_border = ui.push_style_var(StyleVar::FrameBorderSize(0.0));
        let _center_align = ui.push_style_var(StyleVar::ButtonTextAlign([0.5, 0.5]));
        let clicked = ui.button_with_size(
            format!(
                "{label}##cell_{:?}_{}_{}",
                key.coordinates, key.file, key.path
            ),
            [cell_width, cell_height],
        );
        let hovered = ui.is_item_hovered();
        if hovered {
            ui.set_mouse_cursor(Some(if physical_values {
                MouseCursor::NotAllowed
            } else {
                MouseCursor::TextInput
            }));
        }
        item_tip(
            ui,
            self.settings.tutorial_tips,
            "",
            if physical_values {
                "Switch to Stored values to edit exact stored samples."
            } else {
                "Click to edit this cell. Press Enter to stage the change."
            },
        );
        if clicked {
            if physical_values {
                self.show_notice(
                    NoticeKind::Info,
                    "Switch to Stored values to edit exact stored samples.",
                );
                return;
            }
            match self.session.files[key.file].cell_text(&key.path, &key.coordinates) {
                Ok(original) => {
                    let text = if let Some(special) = special {
                        special.label().to_owned()
                    } else {
                        staged
                            .as_ref()
                            .map_or_else(|| original.clone(), |edit| edit.replacement.clone())
                    };
                    let original = staged.map_or(original, |edit| edit.original);
                    self.dataset.cell_editor = Some(CellEditor {
                        key,
                        original,
                        text,
                        focus: true,
                    });
                }
                Err(err) => self.show_notice(NoticeKind::Error, err.to_string()),
            }
        }
    }

    pub(crate) fn draw_pending_selection_dialog(&mut self, ui: &Ui) {
        const POPUP: &str = "Pending cell edits##switch_dataset";
        if self.session.queued_selection.is_some() && self.dataset.cell_edit_job.is_none() {
            ui.open_popup(POPUP);
        }
        if let Some(_popup) = ui
            .begin_modal_popup_config(POPUP)
            .flags(WindowFlags::ALWAYS_AUTO_RESIZE)
            .begin()
        {
            let Some(current) = self.session.selection.clone() else {
                self.session.queued_selection = None;
                ui.close_current_popup();
                return;
            };
            ui.text_wrapped("This dataset has staged cell changes. Apply or discard them before switching datasets.");
            let button_width = ui.calc_text_size("Apply changes")[0] + 24.0;
            let button_size = [button_width, ui.frame_height()];
            if draw_dialog_button(ui, "Apply changes##switch_dataset", button_size) {
                self.start_cell_edit_job(&current);
                if self.dataset.cell_edit_job.is_some() {
                    ui.close_current_popup();
                }
            }
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            if draw_dialog_button(ui, "Discard##switch_dataset", button_size) {
                self.dataset
                    .pending_cell_edits
                    .retain(|key, _| key.file != current.file || key.path != current.path);
                self.dataset.cell_editor = None;
                self.session.selection = self.session.queued_selection.take();
                self.refresh_selection();
                ui.close_current_popup();
            }
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            if draw_dialog_button(ui, "Cancel##switch_dataset", button_size) {
                self.session.queued_selection = None;
                ui.close_current_popup();
            }
        }
    }

    pub(crate) fn start_cell_edit_job(&mut self, selection: &Selection) {
        if self.dataset.cell_edit_job.is_some()
            || self.dataset.bulk_replace_job.is_some()
            || self.workspace.plugins.is_busy()
            || self
                .session
                .file_open_jobs
                .iter()
                .any(BackgroundJob::is_busy)
        {
            self.show_notice(
                NoticeKind::Error,
                "Wait for file operations to finish before applying edits.",
            );
            return;
        }
        let slot = selection.file;
        let file_path = self.session.file_paths[slot].clone();
        if self
            .session
            .file_paths
            .iter()
            .enumerate()
            .any(|(other, path)| {
                other != slot
                    && std::fs::canonicalize(path).ok() == std::fs::canonicalize(&file_path).ok()
            })
        {
            self.show_notice(
                NoticeKind::Error,
                "The same file is open in both slots. Replace the other slot before applying edits.",
            );
            return;
        }
        let mut entries = self
            .dataset
            .pending_cell_edits
            .iter()
            .filter(|(key, _)| key.file == slot && key.path == selection.path)
            .map(|(key, edit)| (key.clone(), edit.clone()))
            .collect::<Vec<_>>();
        entries.sort_by(|a, b| a.0.coordinates.cmp(&b.0.coordinates));
        if entries.is_empty() {
            return;
        }
        let keys = entries.iter().map(|(key, _)| key.clone()).collect();
        let edits = entries
            .into_iter()
            .map(|(key, edit)| CellEdit {
                coordinates: key.coordinates,
                original: edit.original,
                replacement: edit.replacement,
            })
            .collect::<Vec<_>>();
        if let Err(err) = self.session.files[slot].release_for_edit() {
            self.show_notice(NoticeKind::Error, err.to_string());
            return;
        }
        let path = selection.path.clone();
        let worker_path = path.clone();
        let options = OpenOptions {
            max_depth: self.settings.tree_max_depth,
            max_objects: self.settings.tree_max_objects,
        };
        let mut job = BackgroundJob::default();
        job.start((), move |_| {
            let outcome = File::apply_cell_edits(&file_path, &worker_path, &edits);
            let reopened =
                File::open_with_options(&file_path, options).map_err(|err| err.to_string());
            Ok((outcome, reopened))
        });
        self.dataset.cell_editor = None;
        self.dataset.cell_edit_job = Some(CellEditJob {
            file: slot,
            path,
            restore_selection: self.session.selection.clone(),
            keys,
            job,
        });
        self.reset_file_selection();
    }

    pub(crate) fn poll_cell_edit_job(&mut self) {
        let result = self.dataset.cell_edit_job.as_mut().and_then(|job| {
            job.job
                .poll("Edit worker stopped unexpectedly. Reload the file before retrying.")
        });
        match result {
            Some((_, Ok((outcome, reopened)))) => {
                let job = self.dataset.cell_edit_job.take().unwrap();
                for key in job.keys.iter().take(outcome.applied) {
                    self.dataset.pending_cell_edits.remove(key);
                }
                match reopened {
                    Ok(file) => {
                        self.session.files[job.file] = file;
                        self.reset_file_selection();
                        if let Some(selection) = job.restore_selection.filter(|selection| {
                            selection.file < self.session.files.len()
                                && find_entry(
                                    &self.session.files[selection.file].tree,
                                    &selection.path,
                                )
                                .is_some()
                        }) {
                            self.session.selection = Some(selection);
                            self.refresh_selection();
                        }
                        self.workspace.plugins.invalidate();
                    }
                    Err(err) => {
                        self.show_notice(
                            NoticeKind::Error,
                            format!("Could not reopen file after editing: {err}"),
                        );
                    }
                }
                let succeeded = outcome.error.is_none();
                match outcome.error {
                    Some(err) => self.show_notice(
                        NoticeKind::Error,
                        format!(
                            "Applied {} of {} changes to {}: {err}",
                            outcome.applied,
                            job.keys.len(),
                            job.path
                        ),
                    ),
                    None => self.show_notice(
                        NoticeKind::Success,
                        format!("Applied {} changes to {}", outcome.applied, job.path),
                    ),
                }
                if succeeded {
                    if let Some(next) = self.session.queued_selection.take() {
                        self.session.selection = Some(next);
                        self.refresh_selection();
                    }
                } else {
                    self.session.queued_selection = None;
                }
            }
            Some((_, Err(error))) => {
                self.dataset.cell_edit_job = None;
                self.show_notice(NoticeKind::Error, error);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::centered_input_padding;

    #[test]
    fn centered_input_padding_matches_the_button_text_center() {
        let text_width = 42.0;
        let cell_width = 160.0;
        let frame_padding = [4.0, 3.0];
        let padding = centered_input_padding(text_width, cell_width, frame_padding);

        assert_eq!(padding[1], frame_padding[1]);
        assert!((padding[0] + text_width * 0.5 - cell_width * 0.5).abs() < 0.01);
    }

    #[test]
    fn centered_input_padding_keeps_overflowing_text_inside_the_frame() {
        let frame_padding = [4.0, 3.0];
        let padding = centered_input_padding(200.0, 160.0, frame_padding);

        assert_eq!(padding, frame_padding);
    }
}
