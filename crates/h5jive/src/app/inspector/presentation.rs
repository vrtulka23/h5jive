//! Pane-local presentation choices. Source selection remains independent of
//! display-only RGB recipes, including during table and metadata inspection.
use super::*;

#[derive(Clone, Default)]
struct ColorChoice {
    rgb: bool,
    recipe: Option<h5jive_data::DerivedRecipe>,
}

pub(in crate::app) struct PresentationState {
    source: Option<(Selection, DatasetVersion)>,
    choices: Vec<h5jive_data::DerivedRecipe>,
    color: ColorChoice,
    saved: HashMap<Selection, ColorChoice>,
}

impl PresentationState {
    pub(in crate::app) fn new(settings: &Settings) -> Self {
        Self {
            source: None,
            choices: Vec::new(),
            color: ColorChoice {
                rgb: settings.rgb.default_rgb,
                recipe: None,
            },
            saved: HashMap::new(),
        }
    }
}

impl App {
    /// Apply a launch-only color choice after discovery, without changing defaults.
    pub(in crate::app) fn apply_startup_color(
        &mut self,
        mapping: &StartupMapping,
    ) -> Result<(), String> {
        if matches!(mapping, StartupMapping::Scalar) {
            if self.source_is_rgb_only() {
                return Err(
                    "the selected source exposes only RGB, without a scalar mapping".into(),
                );
            }
            self.set_rgb_color(false);
            return Ok(());
        }
        let label = if let StartupMapping::Preset(name) = mapping {
            Some(
                self.settings
                    .rgb
                    .preset_labels
                    .get(name)
                    .map(String::as_str)
                    .or_else(|| {
                        self.settings
                            .rgb
                            .presets
                            .iter()
                            .find(|preset| preset.label().eq_ignore_ascii_case(name))
                            .map(|preset| preset.label())
                    })
                    .ok_or_else(|| format!("unknown or disabled RGB preset {name:?}"))?,
            )
        } else {
            None
        };
        if self.source_is_rgb_only() {
            let fixed = self
                .session
                .selection
                .as_ref()
                .and_then(|source| h5jive_data::DerivedRecipe::from_path(&source.path));
            if label.is_some_and(|label| {
                fixed
                    .as_ref()
                    .and_then(|recipe| recipe.arguments().first())
                    .map(String::as_str)
                    != Some(label)
            }) {
                return Err("the selected source exposes a different fixed RGB composite".into());
            }
        } else {
            let choices = &self.pane.presentation.choices;
            let index = if let Some(label) = label {
                choices.iter().position(|recipe| {
                    matches!(recipe.operation_id(), "rgb_named" | "rgb_product")
                        && recipe.arguments().first().map(String::as_str) == Some(label)
                })
            } else {
                self.pane
                    .presentation
                    .color
                    .recipe
                    .as_ref()
                    .and_then(|recipe| choices.iter().position(|choice| choice == recipe))
            }
            .ok_or_else(|| {
                "the requested RGB mapping is unavailable for the selected dataset".to_owned()
            })?;
            self.set_rgb_preset(index);
        }
        self.set_rgb_color(true);
        Ok(())
    }

    pub(in crate::app) fn refresh_color_source(&mut self) {
        let source = self.session.selection.clone().map(|selection| {
            let version = self.dataset_version(selection.file);
            (selection, version)
        });
        if self.pane.presentation.source == source {
            return;
        }
        let state = &mut self.pane.presentation;
        if let Some((old, _)) = state.source.take() {
            state.saved.insert(old, state.color.clone());
        }
        state.choices.clear();
        state.color = ColorChoice {
            rgb: self.settings.rgb.default_rgb,
            recipe: None,
        };
        if let Some((selection, _)) = &source {
            state.choices = self.session.files[selection.file]
                .rgb_presentations(&selection.path, &self.settings.rgb.presets);
            if let Some(saved) = state.saved.get(selection) {
                state.color = saved.clone();
            }
            if !state
                .color
                .recipe
                .as_ref()
                .is_some_and(|recipe| state.choices.contains(recipe))
            {
                state.color.recipe = state
                    .choices
                    .iter()
                    .find(|recipe| {
                        recipe.label().split(" [").next()
                            == Some(self.settings.rgb.default_preset.as_str())
                    })
                    .or_else(|| state.choices.first())
                    .cloned();
            }
        }
        state.source = source;
    }

    /// Actual source identity is never replaced with a display recipe. Only
    /// graphical consumers that support RGB request the effective selection.
    pub(in crate::app) fn display_selection(&self) -> Option<Selection> {
        let mut selection = self.session.selection.clone()?;
        if matches!(
            self.pane.view,
            ViewMode::Slice2d | ViewMode::WorldMap | ViewMode::Globe
        ) && self.pane.presentation.color.rgb
            && self
                .pane
                .presentation
                .source
                .as_ref()
                .map(|(source, _)| source)
                == Some(&selection)
        {
            if let Some(recipe) = &self.pane.presentation.color.recipe {
                selection.path = recipe.path();
            }
        }
        Some(selection)
    }

    pub(in crate::app) fn source_is_rgb_only(&self) -> bool {
        self.session.selection.as_ref().is_some_and(|selection| {
            self.session.files[selection.file].derived_semantics(&selection.path)
                == Some(h5jive_data::DerivedSemantics::Rgb)
        })
    }

    pub(in crate::app) fn set_rgb_color(&mut self, rgb: bool) {
        if self.pane.presentation.color.rgb == rgb {
            return;
        }
        self.pane.presentation.color.rgb = rgb;
        self.invalidate_color_presentation();
    }

    pub(in crate::app) fn set_rgb_preset(&mut self, index: usize) {
        let Some(recipe) = self.pane.presentation.choices.get(index).cloned() else {
            return;
        };
        if self.pane.presentation.color.recipe.as_ref() != Some(&recipe) {
            self.pane.presentation.color.recipe = Some(recipe);
            self.invalidate_color_presentation();
        }
    }

    fn invalidate_color_presentation(&mut self) {
        self.pane.rgb.invalidate();
        self.pane.spectrum.invalidate();
        self.pane.hover_tip.reset();
        self.pane.geo.map_job.reset();
        self.pane.geo.map_cache = None;
        self.pane.geo.map_preview_cache = None;
        self.pane.geo.map_overview_cache = None;
        self.pane.geo.map_plane = None;
        self.pane
            .geo
            .map_load_generation
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(in crate::app) fn draw_mapping_icons(&mut self, ui: &Ui, height: f32, gap: f32) {
        let image_view = matches!(
            self.pane.view,
            ViewMode::Slice2d | ViewMode::WorldMap | ViewMode::Globe
        );
        let scalar_view =
            image_view || matches!(self.pane.view, ViewMode::Spatial3d | ViewMode::Profiles1d);
        let origin = ui.cursor_screen_pos();
        let rgb_only = self.source_is_rgb_only();
        let numeric = self.session.selection.as_ref().is_some_and(|selection| {
            find_entry(&self.session.files[selection.file].tree, &selection.path).is_some_and(
                |entry| {
                    matches!(&entry.kind, Kind::Dataset { shape, numeric: true }
                    if (1..=4).contains(&shape.len()) && !shape.contains(&0))
                },
            )
        });
        if self.pane.view == ViewMode::Profiles1d && numeric && !rgb_only {
            self.draw_plot_mapping_icons(ui, height, gap);
            return;
        }
        let image_view = image_view && match self.pane.view {
            ViewMode::Slice2d => self.session.selection.as_ref().is_some_and(|selection| {
                find_entry(&self.session.files[selection.file].tree, &selection.path).is_some_and(|entry| {
                    matches!(&entry.kind, Kind::Dataset { shape, numeric: true } if (2..=4).contains(&shape.len()) && !shape.contains(&0))
                })
            }),
            ViewMode::WorldMap | ViewMode::Globe => self.selected_geo_source().is_some(),
            _ => false,
        };
        let scalar_view = if matches!(
            self.pane.view,
            ViewMode::Slice2d | ViewMode::WorldMap | ViewMode::Globe
        ) {
            image_view
        } else {
            scalar_view
        };
        let fixed_recipe = self
            .session
            .selection
            .as_ref()
            .filter(|_| rgb_only)
            .and_then(|selection| h5jive_data::DerivedRecipe::from_path(&selection.path));
        // Preserve configured ordering and widget IDs when contextual choices
        // are filtered. The row itself always occupies the same height.
        let mut options = vec![("color_scalar".to_owned(), "Scalar".to_owned(), None)];
        for (index, preset) in self.settings.rgb.presets.iter().enumerate() {
            let recipe = fixed_recipe
                .iter()
                .chain(self.pane.presentation.choices.iter())
                .find(|recipe| {
                    matches!(recipe.operation_id(), "rgb_named" | "rgb_product")
                        && recipe
                            .arguments()
                            .first()
                            .is_some_and(|label| label == preset.label())
                })
                .cloned();
            options.push((
                format!("color_preset_{index}"),
                preset.label().to_owned(),
                recipe,
            ));
        }
        // Ordinary sources offer only configured presets and the automatic
        // three-band image fallback. Explicit legacy sources keep their fixed
        // RGB indicator without becoming additional choices on the source cube.
        let generic = fixed_recipe
            .as_ref()
            .filter(|recipe| {
                !self.settings.rgb.presets.iter().any(|preset| {
                    matches!(recipe.operation_id(), "rgb_named" | "rgb_product")
                        && recipe
                            .arguments()
                            .first()
                            .is_some_and(|label| label == preset.label())
                })
            })
            .cloned()
            .or_else(|| {
                self.pane
                    .presentation
                    .choices
                    .iter()
                    .find(|recipe| recipe.operation_id() == "rgb")
                    .cloned()
            });
        options.push(("color_rgb".to_owned(), "RGB".to_owned(), generic));
        let scalar_enabled = scalar_view && numeric && !rgb_only;
        if !self.settings.show_unavailable_mappings {
            options.retain(|(id, _, recipe)| {
                if id == "color_scalar" {
                    scalar_enabled
                } else {
                    image_view && recipe.is_some()
                }
            });
        }
        let available = ui.content_region_avail()[0];
        if options.is_empty() {
            let disabled = ui.begin_disabled();
            ui.button_with_size(
                "No mapping##mapping_unavailable",
                [available.max(1.0), height],
            );
            drop(disabled);
            let bottom = ui.item_rect_max();
            screenshots::record_region(
                "inspection_mapping",
                [origin[0], origin[1], bottom[0], bottom[1]],
            );
            item_tip_allowing_disabled(
                ui,
                self.settings.tutorial_tips,
                "Mapping: no applicable mapping for this selection and view.",
                "Choose a numeric dataset and a graphical view to map its values.",
            );
            return;
        }
        let width =
            ((available - gap * (options.len() - 1) as f32) / options.len() as f32).max(1.0);
        let rgb_active = image_view && self.selected_rgb_composite();
        for (index, (id, label, recipe)) in options.into_iter().enumerate() {
            let rgb = id != "color_scalar";
            if index != 0 {
                ui.same_line_with_spacing(0.0, gap);
            }
            let enabled = if rgb {
                image_view && recipe.is_some()
            } else {
                scalar_enabled
            };
            let selected = enabled
                && if rgb {
                    rgb_active
                        && recipe.as_ref()
                            == fixed_recipe.as_ref().or(self
                                .pane
                                .presentation
                                .color
                                .recipe
                                .as_ref())
                } else {
                    !rgb_active
                };
            let disabled = (!enabled).then(|| ui.begin_disabled());
            let clicked = ui.invisible_button(&id, [width, height]);
            let min = ui.item_rect_min();
            let max = ui.item_rect_max();
            let abbreviation: String = label
                .split_whitespace()
                .filter_map(|word| word.chars().next())
                .take(3)
                .flat_map(char::to_uppercase)
                .collect();
            draw_color_presentation_icon(
                ui,
                rgb,
                (rgb && id != "color_rgb").then_some(abbreviation.as_str()),
                min,
                max,
                selected,
                ui.is_item_hovered() && enabled,
                &self.settings.palette,
            );
            drop(disabled);
            if !enabled {
                draw_unavailable_control(ui, min, max, &self.settings);
            }
            screenshots::record_region(&id, [min[0], min[1], max[0], max[1]]);
            if clicked && enabled {
                if let Some(recipe) = &recipe {
                    if let Some(index) = self
                        .pane
                        .presentation
                        .choices
                        .iter()
                        .position(|choice| choice == recipe)
                    {
                        self.set_rgb_preset(index);
                    }
                }
                self.set_rgb_color(rgb);
            }
            let detail = if enabled {
                if rgb_only {
                    "This source exposes a fixed RGB image."
                } else if rgb {
                    "Display this RGB composite of the source bands."
                } else {
                    "Display a single source field; images use the scalar colormap and plots use line colors."
                }
            } else if !image_view && rgb {
                "Choose Plane, Map, or Globe to display an RGB image."
            } else if !scalar_view {
                "Scalar mapping applies to Plot, Plane, Map, Space, and Globe."
            } else if rgb_only && !rgb {
                "This source exposes only an RGB image, without a scalar field."
            } else if rgb {
                "This source has no matching composite. Presets are configured in viewer.rgb.presets."
            } else {
                "Select a numeric dataset in a graphical view."
            };
            let bands = recipe
                .as_ref()
                .map(|recipe| format!("\n{}", recipe.label()))
                .unwrap_or_default();
            item_tip_allowing_disabled(ui, self.settings.tutorial_tips, &format!("Mapping: {label}. {detail}{bands}"),
                "Select how source fields become visible. The available mappings depend on the dataset and view; source values remain unchanged.");
        }
        let bottom = ui.item_rect_max();
        screenshots::record_region(
            "inspection_mapping",
            [origin[0], origin[1], bottom[0], bottom[1]],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::recipe::{FigureRecipe, FigureRecipeKind};
    use h5jive_data::{DerivedRecipe, TempWorkspace};

    fn cube_app(overrides: &str) -> (TempWorkspace, App) {
        raster_app(
            overrides,
            5,
            "wavelength = {479, 569, 658, 700, 847}\nwavelength units = nm\n",
        )
    }

    fn raster_app(overrides: &str, bands: usize, wavelengths: &str) -> (TempWorkspace, App) {
        let workspace = TempWorkspace::new("cube-presentation-test").unwrap();
        let path = workspace.path().join("scene.bsq");
        std::fs::write(
            workspace.path().join("scene.hdr"),
            format!(
                "ENVI\nsamples = 2\nlines = 2\nbands = {bands}\ndata type = 4\ninterleave = bsq\n\
                 {wavelengths}\
                 map info = {{Geographic Lat/Lon, 1, 1, 10, 50, 0.01, 0.01, WGS-84, units=Degrees}}\n"
            ),
        )
        .unwrap();
        std::fs::write(
            &path,
            (0..bands * 4)
                .flat_map(|value| (value as f32).to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let settings = Settings::for_screenshot(overrides).unwrap();
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.rgb.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let source = Selection {
            file: 0,
            path: "/scene/data".into(),
        };
        let mut app = App {
            session: SessionState::new(vec![file], &[(path, None)], Some(source)),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, ViewMode::Slice2d),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        };
        app.refresh_selected_view();
        (workspace, app)
    }

    #[test]
    fn startup_color_mappings_override_defaults_and_reject_unavailable_presets() {
        let (_workspace, mut app) = cube_app(
            "viewer.rgb.default_color = \"rgb\"\nviewer.rgb.default_preset = \"True Color\"\nviewer.rgb.presets[false_color_vegetation].label = \"Vegetation choice\"\n",
        );
        let source = app.session.selection.clone();
        for flag in ["--view-plane", "--view-map", "--view-globe"] {
            for mapping in [
                "scalar",
                "rgb",
                "preset:false_color_vegetation",
                "preset:Vegetation choice",
            ] {
                let (_, requested, _) = parse_startup_args(&[
                    flag.into(),
                    "--mapping".into(),
                    mapping.into(),
                    "scene.bsq:/scene/data".into(),
                ])
                .unwrap();
                app.apply_startup_view(&requested.unwrap()).unwrap();
                app.refresh_selected_view();
                assert_eq!(app.pane.presentation.color.rgb, mapping != "scalar");
                if mapping.starts_with("preset:") {
                    assert_eq!(
                        app.pane
                            .presentation
                            .color
                            .recipe
                            .as_ref()
                            .unwrap()
                            .arguments()[0],
                        "Vegetation choice"
                    );
                }
                assert_eq!(app.session.selection, source);
                assert!(app.settings.rgb.default_rgb);
                assert_eq!(app.settings.rgb.default_preset, "True Color");
            }
        }
        for mapping in ["preset:missing", "preset:swir_geology"] {
            let (_, requested, _) = parse_startup_args(&[
                "--view-plane".into(),
                "--mapping".into(),
                mapping.into(),
                "scene.bsq:/scene/data".into(),
            ])
            .unwrap();
            assert!(app.apply_startup_view(&requested.unwrap()).is_err());
        }
        let (_, requested, _) = parse_startup_args(&[
            "--view-space".into(),
            "--mapping=scalar".into(),
            "scene.bsq:/scene/data".into(),
        ])
        .unwrap();
        app.apply_startup_view(&requested.unwrap()).unwrap();
        assert_eq!(app.pane.view, ViewMode::Spatial3d);
        assert!(!app.pane.presentation.color.rgb);
        let (_disabled_workspace, mut disabled) =
            cube_app("viewer.rgb.presets[false_color_vegetation].enabled = false\n");
        let (_, requested, _) = parse_startup_args(&[
            "--view-plane".into(),
            "--mapping=preset:false_color_vegetation".into(),
            "scene.bsq:/scene/data".into(),
        ])
        .unwrap();
        assert!(disabled.apply_startup_view(&requested.unwrap()).is_err());
        let (_workspace, mut generic) = raster_app("", 3, "");
        let (_, requested, _) = parse_startup_args(&[
            "--view-plane".into(),
            "--mapping=rgb".into(),
            "scene.bsq:/scene/data".into(),
        ])
        .unwrap();
        generic.apply_startup_view(&requested.unwrap()).unwrap();
        assert_eq!(
            generic
                .pane
                .presentation
                .color
                .recipe
                .as_ref()
                .unwrap()
                .operation_id(),
            "rgb"
        );
    }

    #[test]
    fn cube_mapping_ignores_unconfigured_rgb_recipes_and_keeps_dip_presets() {
        let (_workspace, mut app) = cube_app(
            "viewer.rgb.default_color = \"rgb\"\n\
             viewer.rgb.default_preset = \"Custom B\"\n\
             viewer.rgb.presets[true_color].label = \"Configured Color\"\n",
        );
        let source = app.session.selection.clone().unwrap();
        let recipes = [
            DerivedRecipe::rgb_named(&source.path, "Custom A", [0, 1, 2]).unwrap(),
            DerivedRecipe::rgb_named(&source.path, "Custom B", [4, 3, 2]).unwrap(),
            DerivedRecipe::rgb(&source.path, [4, 2, 1]),
        ];
        for recipe in &recipes {
            app.session.files[0]
                .add_derived_view(recipe.clone())
                .unwrap();
        }
        app.session.selection = None;
        app.refresh_selected_view();
        app.session.selection = Some(source.clone());
        app.refresh_selected_view();
        assert!(app.pane.presentation.choices.iter().any(|recipe| {
            recipe
                .arguments()
                .first()
                .is_some_and(|label| label == "Configured Color")
        }));
        for recipe in recipes {
            assert!(!app.pane.presentation.choices.contains(&recipe));
            assert!(app.session.files[0]
                .derived_recipe(&recipe.path())
                .is_some());
        }
        let display = app.display_selection().unwrap();
        let selected = DerivedRecipe::from_path(&display.path).unwrap();
        assert!(app.pane.presentation.choices.contains(&selected));
        assert_eq!(app.session.selection, Some(source));
    }

    #[test]
    fn cube_rgb_preserves_source_metadata_table_profile_and_scalar_volume() {
        let (_workspace, mut app) = cube_app("");
        let source = app.session.selection.clone().unwrap();
        assert_eq!(app.display_selection(), Some(source.clone()));
        app.set_rgb_color(true);
        let display = app.display_selection().unwrap();
        assert_ne!(display.path, source.path);
        let channels = DerivedRecipe::from_path(&display.path)
            .unwrap()
            .rgb_channels()
            .unwrap();
        assert_eq!(channels.map(|(_, band)| band), [2, 1, 0]);
        let samples = load_rgb_samples(
            &app.session.files[0],
            &display.path,
            [0, 2, 0, 2],
            [2, 2],
            4,
            &|| false,
        )
        .unwrap();
        assert_eq!(samples.values[0], [8.0, 4.0, 0.0]);
        assert_eq!(app.session.selection, Some(source.clone()));
        assert_eq!(app.pane.selection_key, Some(source.clone()));
        for mode in [
            ViewMode::Metadata,
            ViewMode::Data,
            ViewMode::Profiles1d,
            ViewMode::Spatial3d,
        ] {
            app.switch_view(mode);
            app.refresh_selected_view();
            assert_eq!(app.pane.view, mode);
            assert!(!app.selected_rgb_composite());
            assert_eq!(app.display_selection(), Some(source.clone()));
            assert_eq!(
                app.session.files[0]
                    .dataset_info(&source.path)
                    .unwrap()
                    .shape,
                [5, 2, 2]
            );
        }
        app.switch_view(ViewMode::Slice2d);
        assert_eq!(app.display_selection(), Some(display));
        assert_eq!(app.session.selection, Some(source));
    }

    #[test]
    fn cube_rgb_map_globe_and_spectrum_keep_native_sources() {
        let (_workspace, mut app) = cube_app("viewer.rgb.default_color = \"rgb\"\n");
        let source = app.session.selection.clone().unwrap();
        for mode in [ViewMode::Slice2d, ViewMode::WorldMap, ViewMode::Globe] {
            app.switch_view(mode);
            let display = app.display_selection().unwrap();
            let geo = app.selected_geo_source().unwrap();
            assert!(geo.rgb);
            assert_eq!(geo.shape, [2, 2]);
            assert_eq!(geo.selection, display);
            assert_eq!(
                app.session.files[0]
                    .spectrum_sources(&display.path)
                    .unwrap(),
                [source.path.clone()]
            );
            let spectrum = load_spectrum(
                &app.session.files[0],
                &SpectrumRequest {
                    path: display.path,
                    pick: SpectrumPick::Image([0, 1, 0, 1]),
                    encoding: h5jive_data::ValueEncoding::Physical,
                    max_bands: 10,
                    max_cells: 10,
                },
                &|| false,
            )
            .unwrap();
            assert_eq!(
                spectrum.curves[0].values,
                [Some(0.0), Some(4.0), Some(8.0), Some(12.0), Some(16.0)]
            );
            assert_eq!(app.session.selection, Some(source.clone()));
        }
    }

    #[test]
    fn cube_rgb_choices_are_pane_local_and_restore_sources() {
        let (_workspace, mut app) = cube_app("");
        let source = app.session.selection.clone();
        app.set_rgb_color(true);
        app.set_rgb_preset(1);
        let display = app.display_selection();
        let mut other = PaneState::new(&app.settings, ViewMode::Slice2d);
        std::mem::swap(&mut app.pane, &mut other);
        app.refresh_selected_view();
        assert!(!app.selected_rgb_composite());
        std::mem::swap(&mut app.pane, &mut other);
        assert_eq!(app.display_selection(), display);
        app.session.selection = Some(Selection {
            file: 0,
            path: "/scene/derived/wavelength".into(),
        });
        app.refresh_selected_view();
        app.session.selection = source.clone();
        app.refresh_selected_view();
        assert_eq!(app.display_selection(), display);
        let geo = app.selected_geo_source().unwrap();
        assert!(geo.rgb);
        app.set_rgb_color(false);
        assert!(!app.pane.rgb.job.is_busy());
        assert!(app.pane.geo.map_cache.is_none());
        assert_eq!(app.display_selection(), source);
        assert!(!app.selected_geo_source().unwrap().rgb);
    }

    #[test]
    fn cube_rgb_figure_recipe_roundtrip_retains_preset_and_source_selection() {
        let (workspace, mut app) = cube_app("");
        app.set_rgb_color(true);
        app.set_rgb_preset(1);
        let source = app.session.selection.clone();
        let display = app.display_selection().unwrap();
        let request = RgbRequest {
            selection: display.clone(),
            version: app.dataset_version(0),
            bounds: [0, 2, 0, 2],
            grid: [2, 2],
            max_cells: 4,
            display: app.settings.rgb.rgb_display(),
            stretch_sample_budget: app.settings.rgb.stretch_sample_values,
        };
        let prepared = request
            .prepare(&app.session.files[0], |_, _, _, _| {}, &|| false)
            .unwrap();
        let rgba = crate::rendering::rgb::render_rgb_with_limits(
            &prepared.samples,
            prepared.display,
            prepared.limits,
            [0.0; 4],
            &|| false,
        )
        .unwrap();
        app.pane
            .rgb
            .set_prepared_figure_for_test(&request, prepared.samples, rgba, [0.0; 4]);
        let recipe = FigureRecipe::from_app(&app, workspace.path(), "rgb").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::Rgb);
        assert_eq!(recipe.inputs["main"].dataset, display.path);
        let parsed = FigureRecipe::parse_str(&recipe.to_dipl().unwrap()).unwrap();
        let plan = parsed.build_plan(workspace.path(), &|| false).unwrap();
        assert!(plan.files[0].derived_recipe(&display.path).is_some());
        assert_eq!(app.session.selection, source);
        app.switch_view(ViewMode::WorldMap);
        let map = FigureRecipe::from_app(&app, workspace.path(), "map").unwrap();
        assert_eq!(map.kind, FigureRecipeKind::WorldMap);
        assert_eq!(map.inputs["main"].dataset, display.path);
        map.build_plan(workspace.path(), &|| false).unwrap();
    }

    #[test]
    fn inspection_groups_and_legacy_rgb_paths_remain_available() {
        let (_workspace, mut app) = cube_app("");
        let labels: Vec<_> = ViewMode::NAVIGATION
            .iter()
            .flat_map(|(_, modes)| modes.iter().map(|(_, label)| *label))
            .collect();
        assert_eq!(
            labels,
            ["Table", "Metadata", "Plot", "Plane", "Map", "Space", "Globe"]
        );
        assert_eq!(ViewMode::from_key("world_map"), Some(ViewMode::WorldMap));
        assert_eq!(ViewMode::from_key("globe"), Some(ViewMode::Globe));
        let legacy = app.pane.presentation.choices[0].path();
        app.session.selection.as_mut().unwrap().path = legacy;
        app.refresh_selected_view();
        assert!(app.source_is_rgb_only());
        app.switch_view(ViewMode::Profiles1d);
        app.refresh_selected_view();
        assert_eq!(app.pane.view, ViewMode::Slice2d);
        assert!(app.selected_rgb_composite());
    }

    #[test]
    fn cube_rgb_entries_are_hidden_without_removing_recipe_or_native_metadata() {
        let (_workspace, app) = cube_app("");
        let file = &app.session.files[0];
        let source = app.session.selection.as_ref().unwrap();
        assert!(!app.settings.rgb.show_derived_entries);
        assert!(tree_entry_visible(
            find_entry(&file.tree, &source.path).unwrap(),
            file,
            false
        ));
        for recipe in file.rgb_presentations(&source.path, &app.settings.rgb.presets) {
            let entry = find_entry(&file.tree, &recipe.path()).unwrap();
            assert!(!tree_entry_visible(entry, file, false));
            assert!(tree_entry_visible(entry, file, true));
            assert!(file.dataset_info(&recipe.path()).is_ok());
        }
        let metadata = find_entry(&file.tree, "/scene/derived/wavelength").unwrap();
        assert!(tree_entry_visible(metadata, file, false));
    }

    #[test]
    fn cube_metadata_is_read_only_and_cached_per_source_and_pane() {
        let (_workspace, mut app) = cube_app("");
        let source = app.session.selection.clone().unwrap();
        app.switch_view(ViewMode::Metadata);
        assert!(app.metadata_attributes_only());
        app.load_readonly_metadata(&source);
        let original = app
            .pane
            .readonly_metadata
            .as_ref()
            .unwrap()
            .2
            .as_ref()
            .unwrap()
            .iter()
            .map(|attribute| (attribute.name.clone(), attribute.value.clone()))
            .collect::<Vec<_>>();
        let expected = app.session.files[0]
            .attributes(&source.path)
            .unwrap()
            .iter()
            .map(|attribute| (attribute.name.clone(), attribute.value.clone()))
            .collect::<Vec<_>>();
        assert_eq!(original, expected);
        let mut other = PaneState::new(&app.settings, ViewMode::Metadata);
        std::mem::swap(&mut app.pane, &mut other);
        let wavelength = Selection {
            file: 0,
            path: "/scene/derived/wavelength".into(),
        };
        app.load_readonly_metadata(&wavelength);
        assert_eq!(app.pane.readonly_metadata.as_ref().unwrap().0, wavelength);
        std::mem::swap(&mut app.pane, &mut other);
        assert_eq!(app.pane.readonly_metadata.as_ref().unwrap().0, source);
        assert!(!app.metadata.load_job.is_busy());
        app.clear_selected_dataset_views();
        assert!(app.pane.readonly_metadata.is_none());
        app.load_readonly_metadata(&wavelength);
        assert_eq!(app.pane.readonly_metadata.as_ref().unwrap().0, wavelength);
    }

    #[test]
    fn inspection_destinations_remain_visible_and_disabled_until_supported() {
        let (_workspace, mut app) = cube_app("");
        let source = app.session.selection.clone();
        app.switch_view(ViewMode::Metadata);
        app.session.selection = None;
        app.refresh_selected_view();
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 700.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let draw = |context: &mut dear_app::imgui::Context, app: &mut App| {
            let ui = context.frame();
            ui.window("Visible navigation")
                .position([0.0, 0.0], Condition::Always)
                .size([500.0, 600.0], Condition::Always)
                .build(|| app.draw_view_selector(ui));
            context.end_frame();
        };
        draw(&mut context, &mut app);
        for mode in ViewMode::ALL {
            let rect = screenshots::region_for_test(&format!("inspection_{}", mode.key())).unwrap();
            assert!(
                rect[2] > rect[0] && rect[3] > rect[1],
                "{mode:?} must remain visible"
            );
        }
        let map = screenshots::region_for_test("inspection_world_map").unwrap();
        let click = |context: &mut dear_app::imgui::Context, app: &mut App, rect: [f32; 4]| {
            context
                .io_mut()
                .add_mouse_pos_event([(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5]);
            draw(context, app);
            context
                .io_mut()
                .add_mouse_button_event(dear_app::imgui::MouseButton::Left, true);
            draw(context, app);
            context
                .io_mut()
                .add_mouse_button_event(dear_app::imgui::MouseButton::Left, false);
            draw(context, app);
        };
        click(&mut context, &mut app, map);
        assert_eq!(
            app.pane.view,
            ViewMode::Metadata,
            "a disabled Map must not navigate"
        );
        app.session.selection = source;
        app.refresh_selected_view();
        draw(&mut context, &mut app);
        click(&mut context, &mut app, map);
        assert_eq!(
            app.pane.view,
            ViewMode::WorldMap,
            "Map must be directly discoverable from Metadata"
        );
        let cube = app.session.selection.clone();
        let rgb = screenshots::region_for_test("color_preset_0").unwrap();
        click(&mut context, &mut app, rgb);
        assert!(
            app.selected_rgb_composite(),
            "the True Color button must activate cube color"
        );
        assert_eq!(app.session.selection, cube);
        let scalar = screenshots::region_for_test("color_scalar").unwrap();
        click(&mut context, &mut app, scalar);
        assert!(!app.selected_rgb_composite());
        app.switch_view(ViewMode::Metadata);
        app.session.selection.as_mut().unwrap().path = "/scene/derived/wavelength".into();
        app.refresh_selected_view();
        draw(&mut context, &mut app);
        let globe = screenshots::region_for_test("inspection_globe").unwrap();
        click(&mut context, &mut app, globe);
        assert_eq!(
            app.pane.view,
            ViewMode::Metadata,
            "a source without geography must keep Globe disabled"
        );
    }

    #[test]
    fn color_row_direct_presets_and_disabled_choices_keep_fixed_geometry() {
        let (_workspace, mut app) = cube_app("viewer.layout.show_unavailable_mappings = true\n");
        let source = app.session.selection.clone();
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let draw = |context: &mut dear_app::imgui::Context, app: &mut App| {
            let ui = context.frame();
            ui.window("Static color choices")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 400.0], Condition::Always)
                .build(|| app.draw_view_selector(ui));
            context.end_frame();
            let mut ids = vec!["inspection_data".to_owned(), "color_scalar".to_owned()];
            ids.extend(
                (0..app.settings.rgb.presets.len()).map(|index| format!("color_preset_{index}")),
            );
            ids.extend(["color_rgb".to_owned(), "inspection_controls".to_owned()]);
            ids.into_iter()
                .map(|id| screenshots::region_for_test(&id).unwrap())
                .collect::<Vec<_>>()
        };
        let click = |context: &mut dear_app::imgui::Context, app: &mut App, rect: [f32; 4]| {
            context
                .io_mut()
                .add_mouse_pos_event([(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5]);
            draw(context, app);
            for pressed in [true, false] {
                context
                    .io_mut()
                    .add_mouse_button_event(dear_app::imgui::MouseButton::Left, pressed);
                draw(context, app);
            }
        };
        draw(&mut context, &mut app);
        let baseline = draw(&mut context, &mut app);
        assert!(
            baseline[0][3] < baseline[1][1],
            "mapping needs its own bottom row"
        );
        let true_color = app
            .settings
            .rgb
            .presets
            .iter()
            .position(|preset| preset.label() == "True Color")
            .unwrap();
        let vegetation = app
            .settings
            .rgb
            .presets
            .iter()
            .position(|preset| preset.label() == "False Color Vegetation")
            .unwrap();
        let swir = app
            .settings
            .rgb
            .presets
            .iter()
            .position(|preset| preset.label() == "SWIR Geology")
            .unwrap();
        for index in [true_color, vegetation] {
            click(&mut context, &mut app, baseline[2 + index]);
            assert!(app.selected_rgb_composite());
            let recipe = DerivedRecipe::from_path(&app.display_selection().unwrap().path).unwrap();
            assert_eq!(
                recipe.arguments()[0],
                app.settings.rgb.presets[index].label()
            );
            assert_eq!(app.session.selection, source);
            assert_eq!(draw(&mut context, &mut app), baseline);
        }
        let selected = app.display_selection();
        click(&mut context, &mut app, baseline[2 + swir]);
        assert_eq!(
            app.display_selection(),
            selected,
            "missing SWIR bands must disable the preset"
        );
        click(&mut context, &mut app, baseline[baseline.len() - 2]);
        assert_eq!(
            app.display_selection(),
            selected,
            "a named composite must not enable generic RGB"
        );
        for mode in [
            ViewMode::Metadata,
            ViewMode::Data,
            ViewMode::Profiles1d,
            ViewMode::Spatial3d,
        ] {
            app.switch_view(mode);
            assert_eq!(draw(&mut context, &mut app), baseline);
            click(&mut context, &mut app, baseline[2 + true_color]);
            assert_eq!(
                app.display_selection(),
                source,
                "RGB must stay disabled in {mode:?}"
            );
        }
        app.switch_view(ViewMode::Slice2d);
        assert_eq!(app.display_selection(), selected);
        for layout in [DualViewMode::Mirror, DualViewMode::Split] {
            app.set_view_layout(Some(layout));
            app.set_rgb_color(true);
            let own = app.display_selection();
            assert_eq!(draw(&mut context, &mut app), baseline);
            app.with_inactive_view_state(|app| {
                app.switch_view(ViewMode::Metadata);
                app.set_rgb_color(false);
                assert_eq!(draw(&mut context, app), baseline);
            })
            .unwrap();
            assert_eq!(draw(&mut context, &mut app), baseline);
            assert_eq!(
                app.display_selection(),
                own,
                "{layout:?} panes must retain independent colors"
            );
            app.set_view_layout(None);
        }
        app.session.selection = None;
        app.refresh_selected_view();
        assert_eq!(draw(&mut context, &mut app), baseline);
        click(&mut context, &mut app, baseline[2 + true_color]);
        assert_eq!(app.display_selection(), None);

        let recipe = DerivedRecipe::rgb(source.as_ref().unwrap().path.clone(), [4, 2, 1]);
        let generic_path = app.session.files[0].add_derived_view(recipe).unwrap();
        app.session.selection = source.clone();
        app.refresh_selected_view();
        assert_eq!(draw(&mut context, &mut app), baseline);
        let selected = app.display_selection();
        click(&mut context, &mut app, baseline[baseline.len() - 2]);
        assert_eq!(
            app.display_selection(),
            selected,
            "unconfigured explicit recipes must not become generic RGB choices"
        );
        assert_eq!(app.session.selection, source);
        app.session.selection.as_mut().unwrap().path = generic_path.clone();
        app.refresh_selected_view();
        assert_eq!(draw(&mut context, &mut app), baseline);
        click(&mut context, &mut app, baseline[1]);
        click(&mut context, &mut app, baseline[2 + true_color]);
        assert_eq!(
            app.display_selection().unwrap().path,
            generic_path,
            "a fixed RGB-only source must keep Scalar and unrelated presets disabled"
        );

        let (_workspace, mut fallback) =
            raster_app("viewer.layout.show_unavailable_mappings = true\n", 3, "");
        draw(&mut context, &mut fallback);
        let fallback_buttons = draw(&mut context, &mut fallback);
        let source = fallback.session.selection.clone().unwrap();
        click(
            &mut context,
            &mut fallback,
            fallback_buttons[fallback_buttons.len() - 2],
        );
        assert_eq!(
            fallback.display_selection().unwrap().path,
            DerivedRecipe::rgb(&source.path, [0, 1, 2]).path(),
            "automatic three-band image RGB must remain selectable"
        );
        assert_eq!(fallback.session.selection, Some(source));
    }

    #[test]
    fn layout_view_mapping_order_and_contextual_choices_preserve_footer_height() {
        let (_workspace, mut app) = cube_app("");
        let rgb_path = app.pane.presentation.choices[0].path();
        assert!(!app.settings.show_unavailable_mappings);
        assert_eq!(ViewMode::Profiles1d.title(), "Plot");
        assert_eq!(
            ViewMode::from_key("profiles_1d"),
            Some(ViewMode::Profiles1d)
        );
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let draw = |context: &mut dear_app::imgui::Context, app: &mut App| {
            let ui = context.frame();
            ui.window("Contextual mapping")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 400.0], Condition::Always)
                .build(|| app.draw_view_selector(ui));
            context.end_frame();
            let layout = screenshots::region_for_test("inspection_layout").unwrap();
            let view = screenshots::region_for_test("inspection_views").unwrap();
            let mapping = screenshots::region_for_test("inspection_mapping").unwrap();
            assert!(layout[3] < view[1] && view[3] < mapping[1]);
            (layout, view, mapping)
        };
        draw(&mut context, &mut app);
        let baseline = draw(&mut context, &mut app);
        let scalar_image = screenshots::region_for_test("color_scalar").unwrap();
        assert!(scalar_image[2] - scalar_image[0] < baseline.2[2] - baseline.2[0]);
        app.switch_view(ViewMode::Profiles1d);
        assert_eq!(draw(&mut context, &mut app), baseline);
        let line = screenshots::region_for_test("plot_mapping_line").unwrap();
        let scatter = screenshots::region_for_test("plot_mapping_scatter").unwrap();
        assert_eq!(line[0], baseline.2[0]);
        assert_eq!(scatter[2], baseline.2[2]);
        assert!(line[2] < scatter[0]);
        for mapping in ["line", "histogram", "scatter"] {
            let rect = screenshots::region_for_test(&format!("plot_mapping_{mapping}")).unwrap();
            assert_eq!(rect[1], baseline.2[1]);
            assert_eq!(rect[3], baseline.2[3]);
        }
        app.switch_view(ViewMode::Spatial3d);
        assert_eq!(draw(&mut context, &mut app), baseline);
        assert_eq!(
            screenshots::region_for_test("color_scalar").unwrap(),
            baseline.2
        );
        for mode in [ViewMode::Metadata, ViewMode::Data] {
            app.switch_view(mode);
            assert_eq!(draw(&mut context, &mut app), baseline);
        }
        app.session.selection.as_mut().unwrap().path = "/scene/derived/wavelength".into();
        app.refresh_selected_view();
        app.switch_view(ViewMode::Profiles1d);
        assert_eq!(draw(&mut context, &mut app), baseline);
        assert_eq!(
            screenshots::region_for_test("plot_mapping_line").unwrap()[0],
            baseline.2[0]
        );
        assert_eq!(
            screenshots::region_for_test("plot_mapping_scatter").unwrap()[2],
            baseline.2[2]
        );
        app.session.selection = None;
        app.refresh_selected_view();
        assert_eq!(draw(&mut context, &mut app), baseline);
        app.session.selection = Some(Selection {
            file: 0,
            path: rgb_path.clone(),
        });
        app.refresh_selected_view();
        assert_eq!(draw(&mut context, &mut app), baseline);
        assert_eq!(
            screenshots::region_for_test("color_preset_0").unwrap(),
            baseline.2,
            "an RGB-only source has one full-width composite mapping"
        );
        assert_eq!(app.display_selection().unwrap().path, rgb_path);
    }

    #[test]
    fn plane_canvas_wrappers_do_not_add_vertical_scrollbars() {
        let (_workspace, mut app) = cube_app("");
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1400.0, 950.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plots = PlotContext::create(&context);
        app.switch_view(ViewMode::Slice2d);
        for rgb in [false, true] {
            app.set_rgb_color(rgb);
            for _ in 0..24 {
                let ui = context.frame();
                let plot_ui = plots.get_plot_ui(ui);
                app.draw(ui, &plot_ui, &plots);
                context.end_frame();
            }
            // Inspect the actual ImGui windows, including the parent viewport;
            // a direct RGB/heatmap child test misses an outer scrollbar.
            let windows = unsafe {
                let ctx = dear_app::imgui::sys::igGetCurrentContext();
                let viewport =
                    dear_app::imgui::sys::igFindWindowByName(c"###viewing_window".as_ptr());
                let windows = &(*ctx).Windows;
                std::slice::from_raw_parts(windows.Data, windows.Size as usize)
                    .iter()
                    .filter_map(|window| {
                        let window = &**window;
                        let name = std::ffi::CStr::from_ptr(window.Name).to_string_lossy();
                        (window as *const _ == viewport || window.ParentWindow == viewport)
                            .then(|| (name.into_owned(), window.ScrollbarY, window.ScrollMax.y))
                    })
                    .collect::<Vec<_>>()
            };
            assert!(!windows.is_empty());
            assert!(
                windows
                    .iter()
                    .all(|(_, scrollbar, max)| !scrollbar && *max <= 1.0),
                "RGB={rgb}, plane viewport overflow: {windows:?}"
            );
        }
    }

    #[test]
    fn inspection_footer_stays_visible_without_overlapping_details() {
        let (_workspace, mut app) = cube_app("");
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plots = PlotContext::create(&context);
        for mode in [ViewMode::Metadata, ViewMode::Data, ViewMode::Slice2d] {
            app.switch_view(mode);
            app.set_rgb_color(true);
            for _ in 0..8 {
                let ui = context.frame();
                let plot_ui = plots.get_plot_ui(ui);
                app.draw(ui, &plot_ui, &plots);
                context.end_frame();
            }
            let controls = screenshots::region_for_test("inspection_controls").unwrap();
            let details = screenshots::region_for_test("details").unwrap();
            assert!(
                controls[3] - controls[1]
                    <= app.settings.view_button_height
                        + 2.0 * PLOT_BUTTON_HEIGHT
                        + 2.0 * app.settings.view_button_gap
                        + 1.0,
                "the default toolbar must remain compact: {controls:?}"
            );
            assert!(
                controls[3] <= 900.0,
                "{mode:?} footer extends beyond the window: {controls:?}"
            );
            assert!(
                details[3] <= controls[1],
                "{mode:?} details overlap the footer: {details:?}, {controls:?}"
            );
        }
    }

    #[test]
    fn cube_rgb_controls_route_the_renderer_and_cancel_when_color_changes() {
        let (_workspace, mut app) = cube_app("");
        let source = app.session.selection.clone();
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plots = PlotContext::create(&context);
        let mut height = |view, app: &mut App| {
            app.switch_view(view);
            let ui = context.frame();
            let mut height = 0.0;
            ui.window("Inspection controls")
                .size([500.0, 500.0], Condition::Always)
                .build(|| {
                    let start = ui.cursor_pos_y();
                    app.draw_view_selector(ui);
                    height = ui.cursor_pos_y() - start;
                });
            context.end_frame();
            height
        };
        let metadata_height = height(ViewMode::Metadata, &mut app);
        let table_height = height(ViewMode::Data, &mut app);
        assert_eq!(metadata_height, table_height);
        assert_eq!(height(ViewMode::Slice2d, &mut app), table_height);
        app.set_rgb_color(true);
        assert_eq!(height(ViewMode::Slice2d, &mut app), table_height);
        drop(height);
        app.set_rgb_color(true);
        for _ in 0..3 {
            let ui = context.frame();
            let plot_ui = plots.get_plot_ui(ui);
            ui.window("Cube image")
                .size([1100.0, 800.0], Condition::Always)
                .build(|| {
                    app.draw_data_view(ui, &plot_ui, &plots);
                });
            context.end_frame();
        }
        assert!(
            app.pane.rgb.job.key().is_some(),
            "the cube must route into the RGB renderer"
        );
        assert_eq!(app.session.selection, source);
        app.set_rgb_color(false);
        assert!(!app.pane.rgb.job.is_busy());
        assert!(app.pane.rgb.job.key().is_none());
        assert_eq!(app.display_selection(), source);
    }
}
