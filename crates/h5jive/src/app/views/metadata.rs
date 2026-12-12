use super::super::*;
use dear_app::imgui::MouseButton;
use h5jive_data::MetadataAttribute;

const KINDS: &[MetadataKind] = &[
    MetadataKind::Text,
    MetadataKind::I8,
    MetadataKind::U8,
    MetadataKind::I16,
    MetadataKind::U16,
    MetadataKind::I32,
    MetadataKind::U32,
    MetadataKind::I64,
    MetadataKind::U64,
    MetadataKind::F32,
    MetadataKind::F64,
];

fn display_attribute_value(attribute: &MetadataAttribute, decimals: usize) -> String {
    match attribute.kind {
        MetadataKind::F32 | MetadataKind::F64 => attribute
            .value
            .parse::<f64>()
            .map(|value| format_value(value, decimals))
            .unwrap_or_else(|_| attribute.value.clone()),
        // Preserve exact integer digits, including i64/u64 values outside f64 precision.
        _ => attribute.value.clone(),
    }
}

fn display_attribute_kind(attribute: &MetadataAttribute) -> String {
    if let Some(fixed) = attribute.fixed_string {
        format!("{} (fixed {} B)", attribute.kind.label(), fixed.length)
    } else if attribute.shape.is_empty() {
        attribute.kind.label().into()
    } else {
        format!(
            "{}[{}]",
            attribute.kind.label(),
            attribute
                .shape
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("×")
        )
    }
}

fn netcdf_protected_attribute(name: &str) -> bool {
    matches!(name, "scale_factor" | "add_offset" | "calendar")
}

fn draw_access_icon(ui: &Ui, editable: bool) {
    ui.dummy([18.0, ui.text_line_height()]);
    let min = ui.item_rect_min();
    let center = [min[0] + 9.0, min[1] + ui.text_line_height() * 0.5];
    let color = ui.style_color(StyleColor::Text);
    let draw = ui.get_window_draw_list();
    if editable {
        draw.add_line(
            [center[0] - 5.0, center[1] + 4.0],
            [center[0] + 4.0, center[1] - 5.0],
            color,
        )
        .thickness(2.0)
        .build();
        draw.add_line(
            [center[0] - 6.0, center[1] + 6.0],
            [center[0] - 2.0, center[1] + 5.0],
            color,
        )
        .build();
    } else {
        draw.add_rect(
            [center[0] - 5.0, center[1] - 1.0],
            [center[0] + 5.0, center[1] + 6.0],
            color,
        )
        .build();
        draw.add_line(
            [center[0] - 3.0, center[1] - 1.0],
            [center[0] - 3.0, center[1] - 5.0],
            color,
        )
        .build();
        draw.add_line(
            [center[0] - 3.0, center[1] - 5.0],
            [center[0] + 3.0, center[1] - 5.0],
            color,
        )
        .build();
        draw.add_line(
            [center[0] + 3.0, center[1] - 5.0],
            [center[0] + 3.0, center[1] - 1.0],
            color,
        )
        .build();
    }
}

impl App {
    pub(crate) fn poll_metadata_jobs(&mut self) {
        if let Some((selection, result)) = self
            .metadata
            .load_job
            .poll("Metadata reader stopped unexpectedly")
        {
            if self.metadata.selection.as_ref() == Some(&selection) {
                if let Err(error) = &result {
                    self.show_notice(
                        NoticeKind::Error,
                        format!("Could not read metadata: {error}"),
                    );
                }
                self.metadata.snapshot = Some(result);
            }
        }
        let finished = self.metadata.edit_job.as_mut().and_then(|job| {
            job.poll("Metadata writer stopped unexpectedly. Reload the file before retrying.")
        });
        if let Some((selection, result)) = finished {
            self.metadata.edit_job = None;
            let slot = selection.file;
            match result {
                Ok((outcome, reopened)) => {
                    match reopened {
                        Ok(file) => {
                            self.session.files[slot] = file;
                            self.reset_file_selection();
                            if find_entry(&self.session.files[slot].tree, &selection.path).is_some()
                            {
                                self.session.selection = Some(selection);
                                self.refresh_selection();
                            }
                            self.workspace.plugins.invalidate();
                        }
                        Err(error) => self.show_notice(
                            NoticeKind::Error,
                            format!("Could not reopen file after editing metadata: {error}"),
                        ),
                    }
                    match outcome {
                        Ok(()) => self.show_notice(NoticeKind::Success, "Metadata saved."),
                        Err(error) => self.show_notice(
                            NoticeKind::Error,
                            format!("Could not save metadata: {error}"),
                        ),
                    }
                }
                Err(error) => self.show_notice(NoticeKind::Error, error),
            }
        }
    }

    fn start_metadata_edit(&mut self, selection: &Selection, edit: MetadataEdit) {
        let validation_edit = edit.clone();
        self.start_metadata_write(
            selection,
            move |file_path, object_path| {
                validate_metadata_edit(file_path, object_path, &validation_edit)
            },
            move |file_path, object_path| apply_metadata_edit(file_path, object_path, &edit),
        );
    }

    fn start_metadata_delete(&mut self, selection: &Selection, deletion: MetadataDelete) {
        let validation_deletion = deletion.clone();
        self.start_metadata_write(
            selection,
            move |file_path, object_path| {
                validate_metadata_delete(file_path, object_path, &validation_deletion)
            },
            move |file_path, object_path| apply_metadata_delete(file_path, object_path, &deletion),
        );
    }

    fn start_metadata_write<V, W>(&mut self, selection: &Selection, validate: V, write: W)
    where
        V: FnOnce(&std::path::Path, &str) -> Result<(), String>,
        W: FnOnce(&std::path::Path, &str) -> Result<(), String> + Send + 'static,
    {
        if self.metadata.edit_job.is_some()
            || self.dataset.cell_edit_job.is_some()
            || self.dataset.bulk_replace_job.is_some()
            || !self.dataset.pending_cell_edits.is_empty()
            || self.workspace.plugins.is_busy()
            || self
                .session
                .file_open_jobs
                .iter()
                .any(BackgroundJob::is_busy)
        {
            self.metadata.validation =
                Some("Finish other file operations and pending cell edits first.".into());
            return;
        }
        let file_path = self.session.file_paths[selection.file].clone();
        if self
            .session
            .file_paths
            .iter()
            .enumerate()
            .any(|(slot, path)| slot != selection.file && same_file(path, &file_path))
        {
            self.metadata.validation = Some("The same file is open in both slots. Replace the other slot before editing metadata.".into());
            return;
        }
        if let Err(error) = validate(&file_path, &selection.path) {
            self.metadata.validation = Some(error);
            return;
        }
        if let Err(error) = self.session.files[selection.file].release_for_metadata_edit() {
            self.metadata.validation = Some(error.to_string());
            return;
        }
        let object_path = selection.path.clone();
        let selection = selection.clone();
        let options = OpenOptions {
            max_depth: self.settings.tree_max_depth,
            max_objects: self.settings.tree_max_objects,
        };
        let mut job = BackgroundJob::default();
        job.start(selection, move |_| {
            let outcome = write(&file_path, &object_path);
            let reopened =
                File::open_with_options(&file_path, options).map_err(|error| error.to_string());
            Ok((outcome, reopened))
        });
        self.metadata.edit_job = Some(job);
        self.metadata.validation = None;
        self.reset_file_selection();
    }

    pub(crate) fn draw_metadata_view(&mut self, ui: &Ui) {
        let Some(selection) = self.session.selection.clone() else {
            ui.text_wrapped(
                "Select a file, group, or dataset in the tree to inspect its metadata.",
            );
            return;
        };
        if self.metadata.selection.as_ref() != Some(&selection) {
            self.metadata.selection = Some(selection.clone());
            self.metadata.load_job.reset();
            self.metadata.snapshot = None;
            self.metadata.selected_attribute = None;
            self.metadata.creating_attribute = false;
            self.metadata.editor_height = 0.0;
            self.metadata.validation = None;
        }
        if self.metadata.snapshot.is_none()
            && !self.metadata.load_job.is_busy()
            && !self.metadata.load_job.is_cancelled_for(&selection)
        {
            let file_path = self.session.file_paths[selection.file].clone();
            let path = selection.path.clone();
            self.metadata.load_job.start(selection.clone(), move |_| {
                inspect_metadata(&file_path, &path)
            });
        }
        let Some(snapshot) = self.metadata.snapshot.clone() else {
            return;
        };
        let snapshot = match snapshot {
            Ok(snapshot) => snapshot,
            Err(error) => {
                ui.text_wrapped(format!("Metadata unavailable: {error}"));
                return;
            }
        };
        let editor_open =
            self.metadata.creating_attribute || self.metadata.selected_attribute.is_some();
        let editor_height = if !editor_open {
            0.0
        } else if self.metadata.editor_height > 0.0 {
            self.metadata.editor_height
        } else {
            190.0
        };
        let table_height =
            (ui.content_region_avail()[1] - ui.frame_height_with_spacing() - editor_height)
                .max(100.0);
        let type_width = snapshot
            .attributes
            .iter()
            .map(|attribute| ui.calc_text_size(display_attribute_kind(attribute))[0])
            .fold(ui.calc_text_size("Other")[0], f32::max)
            + 16.0;
        let name_width = snapshot
            .attributes
            .iter()
            .map(|attribute| ui.calc_text_size(&attribute.name)[0])
            .fold(ui.calc_text_size("Name")[0], f32::max)
            + 16.0;
        let name_width =
            name_width.min((ui.content_region_avail()[0] - 28.0 - type_width - 100.0).max(70.0));
        let origin = ui.cursor_screen_pos();
        self.session.figure_rect = [
            origin[0],
            origin[1],
            ui.content_region_avail()[0],
            table_height,
        ];
        ui.child_window("##metadata_attribute_list")
            .size([0.0, table_height])
            .build(ui, || {
                if let Some(_table) = ui.begin_table_with_flags(
                    "##metadata_rows",
                    4,
                    TableOptions::new()
                        .flags(
                            TableFlags::ROW_BG | TableFlags::BORDERS_INNER_H | TableFlags::SCROLL_Y,
                        )
                        .sizing_policy(TableSizingPolicy::FixedFit),
                ) {
                    ui.table_setup_column_fixed_width("", TableColumnFlags::NONE, 28.0);
                    ui.table_setup_column_fixed_width("Type", TableColumnFlags::NONE, type_width);
                    ui.table_setup_column_fixed_width("Name", TableColumnFlags::NONE, name_width);
                    ui.table_setup_column_stretch_weight("Value", TableColumnFlags::NONE, 1.0);
                    ui.table_headers_row();
                    for attr in &snapshot.attributes {
                        ui.table_next_row();
                        let hovered = ui.table_get_hovered_row().row() == ui.table_get_row_index();
                        let selected =
                            self.metadata.selected_attribute.as_deref() == Some(attr.name.as_str());
                        let edited = selected && self.metadata.new_value != attr.value;
                        if edited || selected {
                            let accent = self.settings.palette.accent;
                            ui.table_set_row_bg0_color([
                                accent[0],
                                accent[1],
                                accent[2],
                                if edited { 0.24 } else { 0.10 },
                            ]);
                        }
                        if hovered && ui.is_mouse_clicked(MouseButton::Left) {
                            self.metadata.selected_attribute = Some(attr.name.clone());
                            self.metadata.creating_attribute = false;
                            self.metadata.validation = None;
                            self.metadata.new_name = attr.name.clone();
                            self.metadata.new_value = attr.value.clone();
                            self.metadata.new_array = !attr.shape.is_empty();
                            self.metadata.new_kind = KINDS
                                .iter()
                                .position(|kind| *kind == attr.kind)
                                .unwrap_or(0);
                        }
                        ui.table_next_column();
                        let fill_shape_ok = attr.name != "_FillValue" || attr.shape.is_empty();
                        let editable = attr.editable
                            && fill_shape_ok
                            && (snapshot.format == MetadataFormat::Hdf5
                                || !netcdf_protected_attribute(&attr.name));
                        let reason = if editable {
                            "Editable attribute"
                        } else if let Some(reason) = &attr.read_only_reason {
                            reason
                        } else if attr.name == "_FillValue" {
                            "This _FillValue attribute has an unsupported shape or type."
                        } else {
                            "Read-only NetCDF convention attribute"
                        };
                        draw_access_icon(ui, editable);
                        ui.table_next_column();
                        let kind_label = display_attribute_kind(attr);
                        ui.text(&kind_label);
                        ui.table_next_column();
                        ui.text(&attr.name);
                        ui.table_next_column();
                        ui.text_wrapped(display_attribute_value(
                            attr,
                            self.settings.display_decimals,
                        ));
                        if hovered {
                            show_plain_tip(
                                ui,
                                &format!(
                                    "{} ({})\n{}\nClick to inspect this attribute.",
                                    attr.name, kind_label, reason
                                ),
                            );
                        }
                    }
                }
            });
        if ui.button("New attribute") {
            self.metadata.selected_attribute = None;
            self.metadata.creating_attribute = true;
            self.metadata.validation = None;
            self.metadata.new_name.clear();
            self.metadata.new_value.clear();
            self.metadata.new_kind = 0;
            self.metadata.new_array = false;
        }
        item_tip(
            ui,
            self.settings.tutorial_tips,
            "Start a new scalar or one-dimensional array attribute.",
            "Create a scalar or array attribute.",
        );
        if !self.metadata.creating_attribute && self.metadata.selected_attribute.is_none() {
            self.metadata.editor_height = 0.0;
            return;
        }
        let editor_start = ui.cursor_pos_y();
        ui.separator();
        let existing = snapshot
            .attributes
            .iter()
            .find(|attr| Some(attr.name.as_str()) == self.metadata.selected_attribute.as_deref());
        let protected = snapshot.format != MetadataFormat::Hdf5
            && netcdf_protected_attribute(&self.metadata.new_name);
        let editable = existing.is_none_or(|attr| attr.editable);
        let fixed_string = existing.and_then(|attr| attr.fixed_string);
        if existing.is_none() {
            ui.input_text("Name", &mut self.metadata.new_name).build();
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Enter the name of the new attribute.",
                "Name the new attribute.",
            );
        }
        {
            let _disabled = ui.begin_disabled_with_cond(!editable || protected);
            let multiline = self.metadata.new_value.contains('\n')
                || fixed_string.is_some_and(|fixed| fixed.length > 128);
            if multiline {
                let width = ui.content_region_avail()[0];
                ui.input_text_multiline("Value", &mut self.metadata.new_value, [width, 90.0])
                    .build();
            } else {
                ui.input_text("Value", &mut self.metadata.new_value).build();
            }
        }
        item_tip(
            ui,
            self.settings.tutorial_tips,
            "Enter the attribute value. It is validated against the selected type when applied.",
            "Enter the value to apply.",
        );
        if let Some(fixed) = fixed_string {
            ui.text_wrapped(format!(
                "Stored as fixed-length {} text: {} of {} bytes used.",
                fixed.encoding_label(),
                self.metadata.new_value.len(),
                fixed.length
            ));
        }
        let kinds = KINDS.iter().map(|kind| kind.label()).collect::<Vec<_>>();
        if existing.is_none() {
            ui.combo_simple_string("Type", &mut self.metadata.new_kind, &kinds);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Choose how the new scalar value will be stored. Existing attribute types cannot be changed here.",
                "Choose the new attribute's type.",
            );
            ui.checkbox("Array (1-D)", &mut self.metadata.new_array);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Create a one-dimensional numeric or text array. Numeric values may be separated by commas or spaces; text values use double quotes.",
                "Create a one-dimensional array attribute.",
            );
        }
        let selected_kind = existing
            .map_or(KINDS[self.metadata.new_kind.min(KINDS.len() - 1)], |attr| {
                attr.kind
            });
        if !editable {
            ui.text_wrapped(
                existing
                    .and_then(|attr| attr.read_only_reason.as_deref())
                    .unwrap_or("This attribute has an unsupported type and is read-only here."),
            );
        }
        if protected {
            ui.text_wrapped("This NetCDF convention attribute requires a dedicated editor.");
        }
        if matches!(
            self.metadata.new_name.as_str(),
            "_FillValue" | "missing_value"
        ) {
            ui.text_wrapped(
                "Applying this change updates the missing marker and replaces every stored value equal to the previous marker in this dataset.",
            );
        }
        let fill_array = self.metadata.new_name == "_FillValue"
            && existing.map_or(self.metadata.new_array, |attr| !attr.shape.is_empty());
        if fill_array {
            ui.text_wrapped("_FillValue must remain a scalar numeric attribute.");
        }
        let fixed_error =
            fixed_string.and_then(|fixed| fixed.validate_value(&self.metadata.new_value).err());
        if existing.is_some_and(|attr| !attr.shape.is_empty()) {
            ui.text_wrapped(format!(
                "Array values use [value, value, ...] for numbers or [\"text\", \"text\"] for text and must keep the original {} shape.",
                display_attribute_kind(existing.unwrap())
            ));
        } else if existing.is_none() && self.metadata.new_array {
            ui.text_wrapped(
                "Array values use [value, value, ...] for numbers or [\"text\", \"text\"] for text. A one-dimensional array is created.",
            );
        }
        let apply_clicked = {
            let _disabled = ui.begin_disabled_with_cond(
                !editable || protected || fill_array || fixed_error.is_some(),
            );
            ui.button("Apply attribute")
        };
        if apply_clicked {
            self.start_metadata_edit(
                &selection,
                MetadataEdit {
                    name: self.metadata.new_name.clone(),
                    value: self.metadata.new_value.clone(),
                    kind: selected_kind,
                    array: existing.map_or(self.metadata.new_array, |attr| !attr.shape.is_empty()),
                    expected: existing.map(|attr| attr.value.clone()),
                },
            );
        }
        item_tip(
            ui,
            self.settings.tutorial_tips,
            "Validate and write this attribute, then reopen the file and refresh dependent views.",
            "Write the attribute and reload affected views.",
        );
        if let Some(attribute) = existing {
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            let delete_clicked = {
                let _disabled = ui.begin_disabled_with_cond(!editable || protected);
                ui.button("Delete attribute")
            };
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Delete this attribute after a confirmation prompt.",
                "Delete the selected attribute.",
            );
            if delete_clicked {
                self.metadata.validation = None;
                self.metadata.pending_delete = Some(PendingMetadataDelete {
                    selection: selection.clone(),
                    deletion: MetadataDelete {
                        name: attribute.name.clone(),
                        expected: attribute.value.clone(),
                    },
                });
            }
        }
        if let Some(error) = &fixed_error {
            ui.text_wrapped(error);
        }
        if let Some(error) = &self.metadata.validation {
            ui.text_wrapped(error);
        }
        self.metadata.editor_height = (ui.cursor_pos_y() - editor_start + 4.0).max(1.0);
    }

    pub(crate) fn draw_metadata_delete_dialog(&mut self, ui: &Ui) {
        const POPUP: &str = "Delete attribute###metadata_delete";
        let Some(pending) = self.metadata.pending_delete.clone() else {
            return;
        };
        if !ui.is_popup_open(POPUP) {
            ui.open_popup(POPUP);
        }
        let mut opened = true;
        if let Some(_popup) = ui
            .begin_modal_popup_config(POPUP)
            .opened(&mut opened)
            .flags(WindowFlags::ALWAYS_AUTO_RESIZE)
            .begin()
        {
            ui.text_wrapped(format!(
                "Delete attribute \"{}\" from {}?",
                pending.deletion.name, pending.selection.path
            ));
            ui.text_wrapped(
                "This removes only the attribute. Dataset values are not changed, and the action cannot be undone.",
            );
            if draw_dialog_button(ui, "Delete attribute##metadata_confirm_delete", [0.0, 0.0]) {
                self.metadata.pending_delete = None;
                ui.close_current_popup();
                self.start_metadata_delete(&pending.selection, pending.deletion);
            }
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            if draw_dialog_button(ui, "Cancel##metadata_cancel_delete", [0.0, 0.0]) {
                self.metadata.pending_delete = None;
                ui.close_current_popup();
            }
        }
        if !opened {
            self.metadata.pending_delete = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_table_formats_floats_without_rounding_integers() {
        let attribute = |value: &str, kind| MetadataAttribute {
            name: "value".into(),
            value: value.into(),
            kind,
            shape: vec![],
            fixed_string: None,
            editable: true,
            read_only_reason: None,
        };
        assert_eq!(
            display_attribute_value(&attribute("9.969209968386869e36", MetadataKind::F64), 4),
            "9.9692e36"
        );
        assert_eq!(
            display_attribute_value(&attribute("12.34567", MetadataKind::F32), 4),
            "12.3457"
        );
        assert_eq!(
            display_attribute_value(&attribute("18446744073709551615", MetadataKind::U64), 4),
            "18446744073709551615"
        );
        assert_eq!(
            display_attribute_value(&attribute("12.34567", MetadataKind::Text), 4),
            "12.34567"
        );
        let array = MetadataAttribute {
            name: "limits".into(),
            value: "[1, 2, 3, 4, 5, 6]".into(),
            kind: MetadataKind::I32,
            shape: vec![2, 3],
            fixed_string: None,
            editable: true,
            read_only_reason: None,
        };
        assert_eq!(display_attribute_kind(&array), "i32[2×3]");
    }

    #[test]
    fn metadata_view_renders_a_selected_dataset() {
        let path =
            std::env::temp_dir().join(format!("h5jive_metadata_view_{}.h5", std::process::id()));
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<f32>()
            .shape([2])
            .create("values")
            .unwrap();
        drop(file);
        let settings = Settings::load().unwrap();
        let selection = Selection {
            file: 0,
            path: "/values".into(),
        };
        let snapshot = inspect_metadata(&path, &selection.path).unwrap();
        let mut app = App {
            session: SessionState::new(
                vec![File::open(&path).unwrap()],
                &[(path.clone(), None)],
                Some(selection.clone()),
            ),
            workspace: WorkspaceState::new(&settings, Some(ViewMode::Metadata)),
            dataset: DatasetState::new(),
            metadata: MetadataState {
                selection: Some(selection),
                snapshot: Some(Ok(snapshot)),
                ..MetadataState::default()
            },
            heatmap: HeatmapState::new(&settings),
            profile: ProfileState::new(&settings),
            volume: VolumeState::new(&settings),
            geo: GeoState::new(&settings),
            settings,
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
        };
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        ui.window("Metadata smoke")
            .size([1100.0, 850.0], Condition::Always)
            .build(|| {
                app.draw_metadata_view(ui);
            });
        assert_eq!(app.metadata.editor_height, 0.0);
        drop(app);
        std::fs::remove_file(path).unwrap();
    }
}
