//! Recipe export UI actions owned by `App`.
use super::*;

impl App {
    pub(in crate::app) fn figure_recipe_export_supported(&self) -> bool {
        if self.session.pending_export.is_some() || self.session.screenshot.is_some() {
            return false;
        }
        if self.workspace.workspace_mode == WorkspaceMode::PluginLab {
            return self.workspace.plugins.help_plugin_key(&self.settings)
                == Some("value_comparison");
        }
        let supported_view = match self.pane.view {
            ViewMode::Slice2d => true,
            ViewMode::Profiles1d | ViewMode::Spatial3d => !self.selected_rgb_composite(),
            ViewMode::WorldMap | ViewMode::Globe => true,
            _ => false,
        };
        self.workspace.workspace_mode == WorkspaceMode::DataInspector
            && self.workspace.dual_view.is_none()
            && supported_view
            && self.session.selection.is_some()
    }

    pub(in crate::app) fn figure_recipe_export_available(&self) -> bool {
        if !self.figure_recipe_export_supported() {
            return false;
        }
        if self.workspace.workspace_mode == WorkspaceMode::PluginLab {
            return self.workspace.plugins.value_comparison_preview_ready();
        }
        if self.pane.view == ViewMode::Profiles1d {
            return profile_export_readiness(self).is_ok();
        }
        if self.pane.view == ViewMode::Spatial3d {
            return spatial3d_export_readiness(self).is_ok();
        }
        if self.pane.view == ViewMode::WorldMap {
            return geo_export_readiness(self, ViewMode::WorldMap).is_ok();
        }
        if self.pane.view == ViewMode::Globe {
            return geo_export_readiness(self, ViewMode::Globe).is_ok();
        }
        let Some(selection) = self.session.selection.as_ref() else {
            return false;
        };
        if self.pane.selection_key.as_ref() != Some(selection) {
            return false;
        }
        if self.selected_rgb_composite() {
            self.pane.rgb.has_ready_image()
        } else {
            self.pane.heatmap.applied_slice.is_some()
        }
    }

    pub(in crate::app) fn open_export_recipe_dialog(&mut self) {
        let stem = self
            .session
            .selection
            .as_ref()
            .and_then(|selection| selection.path.rsplit('/').find(|part| !part.is_empty()))
            .unwrap_or("figure");
        let stem = stem
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '-' {
                    character
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let kind = if self.workspace.workspace_mode == WorkspaceMode::PluginLab
            && self.workspace.plugins.help_plugin_key(&self.settings) == Some("value_comparison")
        {
            "value-comparison"
        } else if self.pane.view == ViewMode::Profiles1d {
            "profile"
        } else if self.pane.view == ViewMode::Spatial3d {
            "3d-projection"
        } else if self.pane.view == ViewMode::WorldMap {
            "world-map"
        } else if self.pane.view == ViewMode::Globe {
            "globe"
        } else if self.selected_rgb_composite() {
            "rgb"
        } else {
            "2d-slice"
        };
        let filename = exported_recipe_filename(&stem, kind);
        self.session.export_recipe_dialog = Some(ExportRecipeDialog {
            path: display_path(&self.settings.figure_export_directory.join(filename)),
            message: FigureRecipe::export_readiness(self).err(),
        });
    }

    pub(in crate::app) fn draw_export_recipe_dialog(&mut self, ui: &Ui) {
        let Some(dialog) = self.session.export_recipe_dialog.as_mut() else {
            return;
        };
        let mut opened = true;
        let mut save = false;
        let mut save_path = None;
        let mut close = false;
        let mut browse_path = None;
        ui.window("Export figure recipe")
            .size([660.0, 180.0], Condition::FirstUseEver)
            .opened(&mut opened)
            .build(|| {
                ui.text("Export the active figure selection as a versioned DIPL recipe.");
                ui.text("Run it windowlessly with: h5jive plot RECIPE [--output PATH] [--timeout DURATION]");
                if file_path_field(
                    ui,
                    "recipe_export",
                    &mut dialog.path,
                    ui.content_region_avail()[0],
                ) {
                    browse_path = Some(dialog.path.clone());
                }
                if draw_dialog_button(ui, "Export recipe", [0.0, 0.0]) {
                    save = true;
                    save_path = Some(dialog.path.clone());
                }
                ui.same_line();
                if draw_dialog_button(ui, "Close", [0.0, 0.0]) {
                    close = true;
                }
                if let Some(message) = &dialog.message {
                    ui.text_wrapped(message);
                }
            });
        if !opened || close {
            self.session.export_recipe_dialog = None;
            return;
        }
        if save {
            let path_text = save_path.unwrap_or_default();
            match self.save_exported_recipe(&path_text) {
                Ok(path) => {
                    self.session.export_recipe_dialog = None;
                    self.show_notice(
                        NoticeKind::Success,
                        format!("Exported figure recipe {}", display_path(&path)),
                    );
                }
                Err(error) => {
                    if let Some(dialog) = self.session.export_recipe_dialog.as_mut() {
                        dialog.message = Some(error);
                    }
                }
            }
        }
        if let Some(path) = browse_path {
            let path = recipe_dialog_path_from_input(&path, &self.settings.figure_export_directory)
                .map(|path| display_path(&path))
                .unwrap_or_else(|_| display_path(&self.settings.figure_export_directory));
            self.open_file_picker_for(FilePickerTarget::RecipeExport, path);
        }
    }

    fn save_exported_recipe(&mut self, path_text: &str) -> Result<PathBuf, String> {
        let path =
            recipe_dialog_path_from_input(path_text, &self.settings.figure_export_directory)?;
        if path.exists() {
            return Err("That file already exists. Choose a new recipe filename.".into());
        }
        if let Some(parent) = path.parent().filter(|parent| !parent.is_dir()) {
            return Err(format!(
                "The recipe folder does not exist: {}",
                display_path(parent)
            ));
        }
        let recipe_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("figure-recipe");
        let recipe = FigureRecipe::from_app(self, recipe_dir, stem)?;
        let output = ExportFormat::from_key(&self.settings.figure_export_format)
            .unwrap_or(ExportFormat::Png)
            .extension();
        let mut recipe = recipe;
        recipe.output = recipe_output_name(&path, output);
        let dipl = recipe.to_dipl()?;
        let reparsed = FigureRecipe::parse_str(&dipl)
            .map_err(|error| format!("Exported recipe failed validation: {error}"))?;
        if reparsed.kind != recipe.kind || reparsed.version != recipe.version {
            return Err("Exported recipe did not preserve its version and kind".into());
        }
        publish_recipe_file(&path, &dipl)?;
        Ok(path)
    }
}
