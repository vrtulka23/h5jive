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

fn netcdf_protected_attribute(name: &str) -> bool {
    matches!(
        name,
        "coordinates"
            | "_FillValue"
            | "scale_factor"
            | "add_offset"
            | "missing_value"
            | "bounds"
            | "grid_mapping"
            | "axis"
            | "calendar"
    )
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
                        Ok(()) => self.show_notice(NoticeKind::Success, "Metadata change saved."),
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

    fn stage_metadata_edit(&mut self, selection: &Selection, edit: MetadataEdit) {
        if self
            .metadata
            .draft
            .as_ref()
            .is_some_and(|draft| draft.name != edit.name)
        {
            self.metadata.validation =
                Some("Apply or discard the staged change before staging another attribute.".into());
            return;
        }
        let file_path = &self.session.file_paths[selection.file];
        match validate_metadata_edit(file_path, &selection.path, &edit) {
            Ok(()) => {
                self.metadata.draft = Some(edit);
                self.metadata.validation = None;
            }
            Err(error) => self.metadata.validation = Some(error),
        }
    }

    fn start_metadata_edit(&mut self, selection: Selection) {
        let Some(edit) = self.metadata.draft.clone() else {
            return;
        };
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
        if let Err(error) = validate_metadata_edit(&file_path, &selection.path, &edit) {
            self.metadata.validation = Some(error);
            return;
        }
        if let Err(error) = self.session.files[selection.file].release_for_metadata_edit() {
            self.metadata.validation = Some(error.to_string());
            return;
        }
        let object_path = selection.path.clone();
        let options = OpenOptions {
            max_depth: self.settings.tree_max_depth,
            max_objects: self.settings.tree_max_objects,
        };
        let mut job = BackgroundJob::default();
        job.start(selection, move |_| {
            let outcome = apply_metadata_edit(&file_path, &object_path, &edit);
            let reopened =
                File::open_with_options(&file_path, options).map_err(|error| error.to_string());
            Ok((outcome, reopened))
        });
        self.metadata.edit_job = Some(job);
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
            self.metadata.load_job.cancel();
            self.metadata.snapshot = None;
            self.metadata.draft = None;
            self.metadata.selected_attribute = None;
            self.metadata.creating_attribute = false;
            self.metadata.editor_height = 0.0;
            self.metadata.validation = None;
        }
        if self.metadata.snapshot.is_none() && !self.metadata.load_job.is_busy() {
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
        let type_width = ui.calc_text_size("Other")[0] + 16.0;
        let name_width = snapshot
            .attributes
            .iter()
            .map(|attribute| ui.calc_text_size(&attribute.name)[0])
            .fold(ui.calc_text_size("Name")[0], f32::max)
            + 16.0;
        let name_width =
            name_width.min((ui.content_region_avail()[0] - 28.0 - type_width - 100.0).max(70.0));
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
                        let edited = self
                            .metadata
                            .draft
                            .as_ref()
                            .is_some_and(|draft| draft.name == attr.name)
                            || (selected && self.metadata.new_value != attr.value);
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
                            self.metadata.new_kind = KINDS
                                .iter()
                                .position(|kind| *kind == attr.kind)
                                .unwrap_or(0);
                        }
                        ui.table_next_column();
                        let editable = attr.editable
                            && (snapshot.format == MetadataFormat::Hdf5
                                || !netcdf_protected_attribute(&attr.name));
                        let reason = if editable {
                            "Editable attribute"
                        } else if let Some(reason) = &attr.read_only_reason {
                            reason
                        } else if attr.name == "_FillValue" {
                            "NetCDF locks _FillValue after variable creation."
                        } else {
                            "Read-only NetCDF convention attribute"
                        };
                        draw_access_icon(ui, editable);
                        ui.table_next_column();
                        ui.text(attr.kind.label());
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
                                    attr.name,
                                    attr.kind.label(),
                                    reason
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
        }
        item_tip(
            ui,
            self.settings.tutorial_tips,
            "Start a new scalar attribute.",
            "Create a scalar text or numeric attribute.",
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
            ui.input_text("Value", &mut self.metadata.new_value).build();
        }
        item_tip(
            ui,
            self.settings.tutorial_tips,
            "Enter the attribute value. It is validated against the selected type when staged.",
            "Enter the value to stage.",
        );
        let kinds = KINDS.iter().map(|kind| kind.label()).collect::<Vec<_>>();
        if existing.is_none() {
            ui.combo_simple_string("Type", &mut self.metadata.new_kind, &kinds);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Choose how the new scalar value will be stored. Existing attribute types cannot be changed here.",
                "Choose the new attribute's type.",
            );
        }
        if !editable {
            ui.text_wrapped(
                existing
                    .and_then(|attr| attr.read_only_reason.as_deref())
                    .unwrap_or(
                        "This attribute is an array or unsupported type and is read-only here.",
                    ),
            );
        }
        if protected {
            if self.metadata.new_name == "_FillValue" {
                ui.text_wrapped("NetCDF locks _FillValue after variable creation. Changing it requires a new file.");
            } else if self.metadata.new_name == "coordinates" {
                ui.text_wrapped("This NetCDF coordinate attribute requires a dedicated editor.");
            } else {
                ui.text_wrapped("This NetCDF convention attribute requires a dedicated editor.");
            }
        }
        if snapshot.format == MetadataFormat::Hdf5 && self.metadata.new_name == "_FillValue" {
            ui.text_wrapped("Changing this attribute does not rewrite stored cells or the dataset creation fill property.");
        }
        let stage_clicked = {
            let _disabled = ui.begin_disabled_with_cond(!editable || protected);
            ui.button("Stage attribute")
        };
        if stage_clicked {
            let kind = existing
                .map_or(KINDS[self.metadata.new_kind.min(KINDS.len() - 1)], |attr| {
                    attr.kind
                });
            self.stage_metadata_edit(
                &selection,
                MetadataEdit {
                    name: self.metadata.new_name.clone(),
                    value: self.metadata.new_value.clone(),
                    kind,
                    expected: existing.map(|attr| attr.value.clone()),
                },
            );
        }
        item_tip(
            ui,
            self.settings.tutorial_tips,
            "Validate and stage this attribute change for review. This does not write to the file yet.",
            "Stage an attribute change for review.",
        );
        if let Some(error) = &self.metadata.validation {
            ui.text_wrapped(error);
        }
        if let Some(draft) = self.metadata.draft.clone() {
            ui.separator();
            ui.text(format!("Review: {} ({})", draft.name, draft.kind.label()));
            ui.text_wrapped(format!(
                "Before: {}",
                draft.expected.as_deref().unwrap_or("<absent>")
            ));
            ui.text_wrapped(format!("After: {}", draft.value));
            ui.text_wrapped("Applying reloads the file and all views that depend on its metadata.");
            if ui.button("Apply metadata change") {
                self.start_metadata_edit(selection);
            }
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Write the reviewed change, then reopen the file and refresh dependent views.",
                "Write the reviewed attribute and reload affected views.",
            );
            ui.same_line();
            if ui.button("Discard draft") {
                self.metadata.draft = None;
                self.metadata.validation = None;
            }
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Remove the staged change without writing to the file.",
                "Discard the staged metadata change.",
            );
        }
        self.metadata.editor_height = (ui.cursor_pos_y() - editor_start + 4.0).max(1.0);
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
            heatmap: HeatmapState::new(),
            profile: ProfileState::new(),
            volume: VolumeState::new(&settings),
            geo: GeoState::new(&settings),
            settings,
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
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
