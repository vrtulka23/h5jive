use super::super::*;
use super::file_picker::*;
use crate::platform::directories::user_home_directory;

impl App {
    pub(super) fn open_file_picker(&mut self, slot: usize) {
        self.open_file_picker_for(
            FilePickerTarget::Input(slot),
            self.session.file_path_inputs[slot].clone(),
        );
    }

    pub(in crate::app) fn open_file_picker_for(
        &mut self,
        target: FilePickerTarget,
        current: String,
    ) {
        let current = PathBuf::from(current.trim());
        let directory = file_picker_directory(
            &current,
            user_home_directory(),
            std::env::current_dir().ok(),
        );
        let filename = if current.is_dir() {
            String::new()
        } else {
            current
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        self.session.file_picker = Some(make_file_picker_state(
            target,
            directory,
            filename,
            self.settings.show_hidden_files,
        ));
    }

    pub(super) fn draw_file_picker(&mut self, ui: &Ui) {
        const POPUP: &str = "File picker###file_picker";
        let Some(picker) = self.session.file_picker.as_mut() else {
            return;
        };
        if picker.needs_open {
            ui.open_popup(POPUP);
            picker.needs_open = false;
        }
        let mut opened = true;
        let mut navigate = None;
        let mut chosen = None;
        let mut setting_error = None;
        if let Some(_popup) = ui
            .begin_modal_popup_config(POPUP)
            .opened(&mut opened)
            .begin()
        {
            ui.set_window_size_with_cond([640.0, 520.0], Condition::FirstUseEver);
            ui.text(picker.target.title());
            ui.separator();
            let icon_button_size = ui.frame_height() + 6.0;
            if draw_dialog_button(ui, "##file_picker_refresh", [icon_button_size; 2]) {
                navigate = Some(picker.directory.clone());
            }
            draw_file_picker_refresh_icon(ui, &self.settings.palette);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Refresh current folder",
                "Rescan this folder if a file was added outside H5Jive.",
            );
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            if draw_dialog_button(ui, "##file_picker_new_folder", [icon_button_size; 2]) {
                picker.creating_folder = !picker.creating_folder;
                picker.error = None;
            }
            draw_file_picker_new_folder_icon(ui, &self.settings.palette);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Create a folder",
                "Create a new folder here and open it in the picker.",
            );
            let selected_file = picker.selected.as_ref().filter(|path| {
                picker
                    .entries
                    .iter()
                    .any(|entry| &entry.path == *path && !entry.is_directory)
            });
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            let _delete_disabled = ui.begin_disabled_with_cond(selected_file.is_none());
            if draw_dialog_button(ui, "##file_picker_delete", [icon_button_size; 2]) {
                picker.pending_delete = selected_file.cloned();
                picker.error = None;
            }
            draw_file_picker_delete_icon(ui, &self.settings.palette, selected_file.is_some());
            drop(_delete_disabled);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Delete the selected file",
                "Select a file in the list, then confirm its deletion. Folders cannot be deleted here.",
            );
            let path_text = display_path(&picker.directory);
            let path_width = ui.calc_text_size(&path_text)[0];
            let delete_right = ui.item_rect_max()[0];
            let content_right = ui.cursor_screen_pos()[0] + ui.content_region_avail()[0];
            if path_width <= content_right - delete_right - PANEL_GAP {
                ui.same_line_with_spacing(0.0, PANEL_GAP);
                ui.align_text_to_frame_padding();
                ui.text_wrapped(&path_text);
            } else {
                ui.text_wrapped(&path_text);
            }
            if picker.creating_folder {
                ui.set_next_item_width((ui.content_region_avail()[0] - 150.0).max(120.0));
                ui.input_text("##file_picker_folder_name", &mut picker.new_folder_name)
                    .build();
                ui.same_line();
                if draw_dialog_button(ui, "Create##file_picker_folder", [0.0, 0.0]) {
                    match create_file_picker_folder(&picker.directory, &picker.new_folder_name) {
                        Ok(path) => navigate = Some(path),
                        Err(error) => picker.error = Some(error),
                    }
                }
                ui.same_line();
                if draw_dialog_button(ui, "Cancel##file_picker_folder", [0.0, 0.0]) {
                    picker.creating_folder = false;
                    picker.new_folder_name.clear();
                    picker.error = None;
                }
            }
            let mut show_hidden_files = self.settings.show_hidden_files;
            if ui.checkbox("Show hidden files", &mut show_hidden_files) {
                if let Err(error) = self.settings.set_show_hidden_files(show_hidden_files) {
                    self.settings.show_hidden_files = show_hidden_files;
                    setting_error = Some(format!("Could not save hidden-files setting: {error}"));
                }
                navigate = Some(picker.directory.clone());
            }
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Include hidden files and folders",
                "Show entries whose names start with a dot. The choice is saved in settings/user/overrides.dip.",
            );
            if let Some(path) = picker.pending_delete.clone() {
                ui.separator();
                ui.text_wrapped(format!("Permanently delete {}?", display_path(&path)));
                if draw_dialog_button(ui, "Delete file##file_picker_confirm_delete", [0.0, 0.0]) {
                    match delete_file_picker_selection(
                        picker,
                        &path,
                        &self.session.file_paths,
                        &std::array::from_fn(|slot| {
                            self.session.file_open_jobs[slot].key().cloned()
                        }),
                    ) {
                        Ok(()) => {
                            if path
                                .file_name()
                                .is_some_and(|name| name == picker.filename.as_str())
                            {
                                picker.filename.clear();
                            }
                            navigate = Some(picker.directory.clone());
                        }
                        Err(error) => picker.error = Some(error),
                    }
                    picker.pending_delete = None;
                }
                ui.same_line();
                if draw_dialog_button(ui, "Keep file##file_picker_cancel_delete", [0.0, 0.0]) {
                    picker.pending_delete = None;
                }
            }
            if let Some(error) = &picker.error {
                ui.text_wrapped(error);
            }
            ui.separator();
            let entries_height = if picker.target.is_save() {
                let style = ui.clone_style();
                let spacing = style.item_spacing()[1];
                -(style.separator_size()
                    + ui.text_line_height()
                    + 2.0 * ui.frame_height()
                    + 4.0 * spacing)
            } else {
                0.0
            };
            ui.child_window("##file_picker_entries")
                .size([0.0, entries_height])
                .build(ui, || {
                    for entry in &picker.entries {
                        let selected = picker.selected.as_ref() == Some(&entry.path);
                        let icon_position = ui.cursor_screen_pos();
                        ui.dummy([17.0, ui.text_line_height()]);
                        draw_file_picker_icon(
                            ui,
                            icon_position,
                            entry.is_directory,
                            &self.settings.palette,
                        );
                        ui.same_line_with_spacing(0.0, 3.0);
                        let clicked = ui
                            .selectable_config(&entry.label)
                            .selected(selected)
                            .build();
                        let hovered = ui.is_item_hovered();
                        item_tip(
                            ui,
                            self.settings.tutorial_tips,
                            "",
                            if entry.is_directory {
                                "Click to highlight; double-click to open this folder."
                            } else {
                                "Click to highlight; double-click to open this file."
                            },
                        );
                        if clicked {
                            picker.selected = Some(entry.path.clone());
                            picker.pending_delete = None;
                            picker.error = None;
                        }
                        if hovered && ui.is_mouse_double_clicked(dear_app::imgui::MouseButton::Left)
                        {
                            if entry.is_directory {
                                navigate = Some(entry.path.clone());
                            } else {
                                if picker.target.is_save() {
                                    picker.filename = entry.label.clone();
                                } else {
                                    chosen = Some((picker.target, entry.path.clone()));
                                    ui.close_current_popup();
                                }
                            }
                        }
                    }
                });
            if picker.target.is_save() {
                ui.separator();
                ui.text("File name");
                ui.set_next_item_width(ui.content_region_avail()[0].max(120.0));
                ui.input_text("##picker_save_name", &mut picker.filename)
                    .build();
                if draw_dialog_button(ui, "Use path", [0.0, 0.0]) {
                    let name = picker.filename.trim();
                    if name.is_empty()
                        || name == "."
                        || name == ".."
                        || name.contains('/')
                        || name.contains('\\')
                    {
                        picker.error = Some("Enter a filename without folder separators".into());
                    } else {
                        let path = picker.directory.join(name);
                        if picker.target.accepts(&path) {
                            chosen = Some((picker.target, path));
                            ui.close_current_popup();
                        } else {
                            picker.error =
                                Some("Choose a filename with the expected extension".into());
                        }
                    }
                }
            }
        } else if !ui.is_popup_open(POPUP) {
            picker.needs_open = true;
        }
        if let Some(directory) = navigate {
            let mut next = make_file_picker_state(
                picker.target,
                directory,
                picker.filename.clone(),
                self.settings.show_hidden_files,
            );
            next.needs_open = false;
            if let Some(error) = setting_error {
                next.error = Some(error);
            }
            self.session.file_picker = Some(next);
        } else if let Some((target, path)) = chosen {
            self.session.file_picker = None;
            match target {
                FilePickerTarget::Input(slot) => {
                    self.session.file_path_inputs[slot] = display_path(&path);
                    self.load_file_slot(slot);
                }
                FilePickerTarget::ViewExport => {
                    if let Some(dialog) = self.session.export_dialog.as_mut() {
                        dialog.path = display_path(&path);
                    }
                }
                FilePickerTarget::RecipeExport => {
                    if let Some(dialog) = self.session.export_recipe_dialog.as_mut() {
                        dialog.path = display_path(&path);
                    }
                }
                FilePickerTarget::SpectrumExport(pane) => {
                    if pane == self.pane.spectrum.id {
                        self.pane.spectrum.export_path = display_path(&path);
                    } else {
                        self.with_inactive_view_state(|app| {
                            if app.pane.spectrum.id == pane {
                                app.pane.spectrum.export_path = display_path(&path);
                            }
                        });
                    }
                }
                FilePickerTarget::ManipulationOutput => self
                    .workspace
                    .plugins
                    .set_picker_path(target, display_path(&path)),
                FilePickerTarget::SubsetOutput => self
                    .workspace
                    .plugins
                    .set_picker_path(target, display_path(&path)),
                FilePickerTarget::DataPatternInput | FilePickerTarget::DataPatternOutput => self
                    .workspace
                    .plugins
                    .set_picker_path(target, display_path(&path)),
            }
        } else if !opened {
            self.session.file_picker = None;
        }
    }
}
