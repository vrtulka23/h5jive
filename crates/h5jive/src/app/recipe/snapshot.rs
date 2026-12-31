//! GUI state snapshots and defaults for exported figure recipes.
use super::*;

impl FigureRecipe {
    pub(crate) fn from_app(app: &App, recipe_dir: &Path, stem: &str) -> Result<Self, String> {
        Self::export_readiness(app)?;
        let recipe_settings = Settings::for_recipe()
            .map_err(|error| format!("Could not load runtime recipe settings: {error}"))?;
        let canvas = FigureCanvasSpec {
            width: app.settings.recipe_canvas_width,
            height: app.settings.recipe_canvas_height,
            pixel_ratio: app.settings.recipe_pixel_ratio,
        };
        validate_canvas(&canvas)?;
        let figure_canvas =
            FigureCanvas::from_logical(canvas.width, canvas.height, canvas.pixel_ratio)?;
        let output = format!(
            "{stem}.{}",
            ExportFormat::from_key(&app.settings.figure_export_format)
                .unwrap_or(ExportFormat::Png)
                .extension()
        );
        let appearance = figure_appearance_from_settings(&app.settings)?;
        let composition = FigureCompositionSpec {
            title: String::new(),
            caption: Vec::new(),
            include_title: app.settings.figure_export_include_title,
            white_background: app.settings.figure_export_white_background,
        };
        let recipe = Self {
            format: RECIPE_FORMAT.to_owned(),
            version: RECIPE_VERSION,
            kind: FigureRecipeKind::Scalar2d,
            application_version: env!("CARGO_PKG_VERSION").to_owned(),
            output,
            inputs: BTreeMap::new(),
            canvas,
            appearance,
            composition,
            scalar_2d: default_scalar_2d_spec(),
            rgb: default_rgb_spec(),
            value_comparison: default_value_comparison_spec(),
            profile_1d: default_profile_1d_spec(),
            plot_1d: PlotSpec::default(),
            spatial_3d: default_spatial_3d_spec(),
            world_map: default_world_map_spec(),
            globe: default_globe_spec(),
        };

        if app.workspace.workspace_mode == WorkspaceMode::PluginLab
            && app.workspace.plugins.help_plugin_key(&app.settings) == Some("value_comparison")
        {
            return value_comparison_recipe_from_app(app, recipe_dir, recipe, &recipe_settings);
        }
        if app.workspace.workspace_mode != WorkspaceMode::DataInspector {
            return Err(
                "Figure recipes can be exported from Data Inspector views or the Value Comparison plugin."
                    .into(),
            );
        }
        if app.workspace.dual_view.is_some() {
            return Err("Exit dual view before exporting a figure recipe.".into());
        }
        if app.pane.view == ViewMode::Profiles1d && app.pane.plot.active() {
            return plot_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view == ViewMode::Profiles1d {
            return profile_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view == ViewMode::Spatial3d {
            return spatial3d_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view == ViewMode::WorldMap {
            return world_map_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view == ViewMode::Globe {
            return globe_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view != ViewMode::Slice2d {
            return Err(
                "Switch to the 2D slice, 1D profile, 3D projection, world map, or globe view before exporting a figure recipe."
                    .into(),
            );
        }
        if app.selected_rgb_composite() {
            return rgb_recipe_from_app(app, recipe_dir, recipe, figure_canvas, &recipe_settings);
        }
        scalar_recipe_from_app(app, recipe_dir, recipe, figure_canvas, &recipe_settings)
    }

    pub(crate) fn export_readiness(app: &App) -> Result<(), String> {
        if app.session.pending_export.is_some() || app.session.screenshot.is_some() {
            return Err(
                "Wait for the current export to finish before exporting a figure recipe.".into(),
            );
        }
        if app.workspace.workspace_mode == WorkspaceMode::PluginLab
            && app.workspace.plugins.help_plugin_key(&app.settings) == Some("value_comparison")
        {
            app.workspace
                .plugins
                .value_comparison_export_snapshot(&app.settings)?;
            return Ok(());
        }
        if app.workspace.workspace_mode != WorkspaceMode::DataInspector {
            return Err(
                "Figure recipes can be exported from Data Inspector views or the Value Comparison plugin."
                    .into(),
            );
        }
        if app.workspace.dual_view.is_some() {
            return Err("Exit dual view before exporting a figure recipe.".into());
        }
        if app.pane.view == ViewMode::Profiles1d && app.pane.plot.active() {
            return plot_export_readiness(app);
        }
        if app.pane.view == ViewMode::Profiles1d {
            return profile_export_readiness(app);
        }
        if app.pane.view == ViewMode::Spatial3d {
            return spatial3d_export_readiness(app);
        }
        if app.pane.view == ViewMode::WorldMap {
            return geo_export_readiness(app, ViewMode::WorldMap);
        }
        if app.pane.view == ViewMode::Globe {
            return geo_export_readiness(app, ViewMode::Globe);
        }
        if app.pane.view != ViewMode::Slice2d {
            return Err(
                "Switch to the 2D slice, 1D profile, 3D projection, world map, or globe view before exporting a figure recipe."
                    .into(),
            );
        }
        let Some(selection) = app.session.selection.as_ref() else {
            return Err(
                "Select a numeric dataset in the 2D slice view before exporting a recipe.".into(),
            );
        };
        if app.pane.selection_key.as_ref() != Some(selection) {
            return Err(
                "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                    .into(),
            );
        }
        if app.selected_rgb_composite() {
            app.pane.rgb.export_snapshot()?;
        } else if app.pane.heatmap.applied_slice.is_none() {
            return Err(
                "Choose the two displayed axes in the 2D slice view before exporting a recipe."
                    .into(),
            );
        }
        Ok(())
    }
}

pub(super) fn profile_export_readiness(app: &App) -> Result<(), String> {
    let Some(selection) = app.session.selection.as_ref() else {
        return Err(
            "Select a numeric dataset in the 1D profile view before exporting a recipe.".into(),
        );
    };
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 1D profile view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    if app.pane.profile.applied_slice.is_none() {
        return Err("Choose the profile dimensions and indexes before exporting a recipe.".into());
    }
    if app.pane.profile.job.is_busy() || app.pane.profile.full_cache.is_none() {
        return Err(
            "The profile is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    match &app.pane.profile.cache {
        Some((_, Ok(_))) => Ok(()),
        Some((_, Err(error))) => Err(format!("The profile could not be loaded: {error}")),
        None => Err(
            "The profile is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        ),
    }
}

pub(super) fn spatial3d_export_readiness(app: &App) -> Result<(), String> {
    let Some(selection) = app.session.selection.as_ref() else {
        return Err(
            "Select a numeric dataset in the 3D projection view before exporting a recipe.".into(),
        );
    };
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 3D projection view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    if app.pane.volume.applied_slice.is_none() {
        return Err("Choose the volume axes, pin, and crop before exporting a recipe.".into());
    }
    if app.pane.volume.job.is_busy() || app.pane.volume.cache.is_none() {
        return Err(
            "The 3D volume is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    match &app.pane.volume.cache {
        Some((_, Ok(_))) => Ok(()),
        Some((_, Err(error))) => Err(format!("The 3D volume could not be loaded: {error}")),
        None => Err(
            "The 3D volume is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        ),
    }
}

pub(super) fn geo_export_readiness(app: &App, view: ViewMode) -> Result<(), String> {
    let label = match view {
        ViewMode::WorldMap => "world map",
        ViewMode::Globe => "globe",
        _ => "geographic",
    };
    let Some(selection) = app.session.selection.as_ref() else {
        return Err(format!(
            "Select a numeric geolocated dataset in the {label} view before exporting a recipe."
        ));
    };
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    let file = &app.session.files[selection.file];
    let info = file
        .dataset_info(&selection.path)
        .map_err(|error| format!("The selected dataset is unavailable: {error}"))?;
    if !info.numeric || !(2..=4).contains(&info.shape.len()) {
        return Err(format!(
            "The {label} view requires a numeric dataset with two to four dimensions."
        ));
    }
    let geolocation = file
        .geolocation_with_rules(&selection.path, &app.settings.dataset_rules)
        .map_err(|error| format!("Could not read dataset geolocation: {error}"))?;
    if geolocation.is_none() {
        return Err(format!(
            "The selected dataset does not declare geographic coordinates. Open a geolocated dataset in the {label} view before exporting a recipe."
        ));
    }
    match view {
        ViewMode::WorldMap => {
            if app.pane.geo.map_job.is_busy() || app.pane.geo.map_auto_fit_pending {
                return Err(
                    "The map is still loading or fitting. Wait for loading to finish, then export the recipe again."
                        .into(),
                );
            }
        }
        ViewMode::Globe => {
            if app.pane.geo.map_job.is_busy()
                || app.pane.geo.globe_auto_center_pending
                || app.pane.geo.globe_rotation.is_some()
            {
                return Err(
                    "The globe is still loading or centering. Wait for loading to finish, then export the recipe again."
                        .into(),
                );
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn default_heatmap_spec() -> HeatmapRecipeSpec {
    HeatmapRecipeSpec {
        row_axis: 0,
        column_axis: 1,
        pinned: Vec::new(),
        encoding: FigureEncoding::Physical,
        grid: Vec::new(),
        viewport: FigureViewportSpec::default(),
        range: FigureRangeSpec::default(),
        visibility: FigureVisibilitySpec::default(),
    }
}

pub(super) fn default_scalar_2d_spec() -> Scalar2dRecipeSpec {
    Scalar2dRecipeSpec {
        heatmap: default_heatmap_spec(),
        range_scan: FigureRangeScan::Auto,
    }
}

pub(super) fn default_rgb_spec() -> RgbRecipeSpec {
    RgbRecipeSpec {
        bounds: Vec::new(),
        grid: Vec::new(),
        display: RgbDisplayPreference::default(),
        stretch_sample_budget: 65_536,
        show_missing: false,
        viewport: FigureViewportSpec::default(),
    }
}

pub(super) fn default_value_comparison_spec() -> ValueComparisonRecipeSpec {
    ValueComparisonRecipeSpec {
        mode: h5jive_data::ComparisonMode::Index,
        heatmap: default_heatmap_spec(),
        operation: ValueComparisonOperation::Difference,
    }
}

pub(super) fn default_profile_1d_spec() -> Profile1dRecipeSpec {
    Profile1dRecipeSpec {
        x_axis: 0,
        y_axis: None,
        pinned: Vec::new(),
        y_indexes: String::new(),
        encoding: FigureEncoding::Physical,
        resolution_mode: ResolutionMode::Adaptive,
        fixed_resolution: 100,
        logarithmic: false,
        viewport: ProfileViewportSpec {
            x: [0.0, 1.0],
            y: [0.0, 1.0],
            x_inverted: false,
            invert_value_axis: false,
        },
    }
}

pub(super) fn default_spatial_3d_spec() -> Spatial3dRecipeSpec {
    Spatial3dRecipeSpec {
        x_axis: 0,
        y_axis: None,
        z_axis: None,
        hidden_axis: None,
        pinned: -1,
        crop_start: Vec::new(),
        crop_end: Vec::new(),
        encoding: FigureEncoding::Physical,
        resolution_mode: ResolutionMode::Adaptive,
        fixed_resolution: 100,
        opacity: 1.0,
        projection: Some(VolumeProjection::Isometric),
        yaw: 37.242_366,
        pitch: 25.783_101,
        roll: 0.0,
        zoom: 1.0,
        pan: [0.0, 0.0],
        range: FigureRangeSpec::default(),
        visibility: FigureVisibilitySpec::default(),
    }
}

pub(super) fn default_geo_spec() -> GeoRecipeSpec {
    GeoRecipeSpec {
        time: -1,
        pinned: -1,
        encoding: FigureEncoding::Physical,
        resolution_mode: ResolutionMode::Adaptive,
        fixed_resolution: 100,
        pixel_style: FigurePixelStyle::Filled,
        scan_filter: ScanFilter::Both,
        opacity: 0.8,
        show_pics: true,
        grid_labels: true,
        auto_fit: true,
        zoom: 1.0,
        range: FigureRangeSpec::default(),
        visibility: FigureVisibilitySpec::default(),
    }
}

pub(super) fn default_world_map_spec() -> WorldMapRecipeSpec {
    WorldMapRecipeSpec {
        geo: default_geo_spec(),
        center_longitude: 0.0,
        center_latitude: 0.0,
    }
}

pub(super) fn default_globe_spec() -> GlobeRecipeSpec {
    GlobeRecipeSpec {
        geo: default_geo_spec(),
        yaw: 0.0,
        pitch: 0.0,
    }
}

pub(super) fn figure_appearance_from_settings(
    settings: &Settings,
) -> Result<FigureAppearanceSpec, String> {
    let profile = settings
        .profiles
        .get(settings.active_profile)
        .ok_or("The active GUI appearance profile is unavailable.")?;
    let base = match profile.base {
        Theme::Dark => "dark",
        Theme::Light => "light",
        Theme::Classic => "classic",
    };
    let palette = &profile.palette;
    let gui = FigureGuiColorsSpec {
        base: base.to_owned(),
        rounding: profile.rounding,
        background: color_to_hex(palette.background),
        panel: color_to_hex(palette.panel),
        border: color_to_hex(palette.border),
        table_row_alt: color_to_hex(palette.table_row_alt),
        muted: color_to_hex(palette.muted),
        text: color_to_hex(palette.text),
        accent: color_to_hex(palette.accent),
        view_hover: color_to_hex(palette.view_hover),
        view_selected: color_to_hex(palette.view_selected),
    };
    let colors = settings.data_colors();
    if colors.colormap == ColormapPreset::Theme {
        return Err("Select a concrete data colormap before exporting a figure recipe.".into());
    }
    let data = FigureDataColorsSpec {
        colormap: colors.colormap.key().to_owned(),
        min_special_chroma: colors.min_special_chroma,
        nan: color_to_hex(colors.nan),
        positive_inf: color_to_hex(colors.positive_inf),
        negative_inf: color_to_hex(colors.negative_inf),
        fill: color_to_hex(colors.fill),
        series: colors.series.map(color_to_hex),
    };
    let labels = FigureLabelsSpec {
        show_value_units: settings.show_value_units,
        show_axis_units: settings.show_axis_units,
        show_long_name: settings.show_long_name,
        display_decimals: settings.display_decimals,
    };
    Ok(FigureAppearanceSpec { gui, data, labels })
}

pub(super) fn figure_encoding(encoding: ValueEncoding) -> FigureEncoding {
    match encoding {
        ValueEncoding::Stored => FigureEncoding::Stored,
        ValueEncoding::Physical => FigureEncoding::Physical,
    }
}

pub(super) fn figure_visibility_spec(visibility: ValueVisibility) -> FigureVisibilitySpec {
    FigureVisibilitySpec {
        positive: visibility.positive,
        zero: visibility.zero,
        negative: visibility.negative,
        nan: visibility.nan,
        positive_inf: visibility.positive_inf,
        negative_inf: visibility.negative_inf,
        fill: visibility.fill,
    }
}

pub(super) fn figure_viewport_spec(
    limits: [f64; 4],
    full: [f64; 4],
    x_inverted: bool,
    y_inverted: bool,
) -> FigureViewportSpec {
    let at_full = limits
        .iter()
        .zip(full)
        .all(|(limit, full)| (limit - full).abs() <= 1e-6);
    FigureViewportSpec {
        limits: if at_full { Vec::new() } else { limits.to_vec() },
        x_inverted,
        y_inverted,
    }
}

pub(super) fn figure_range_from_color_mode(
    mode: ColorRangeMode,
    logarithmic: bool,
    preference: QuartileRangePreference,
) -> Result<FigureRangeSpec, String> {
    let quartile_range = match preference {
        QuartileRangePreference::Quartiles => FigureQuartileRange::Q1Q3,
        QuartileRangePreference::Percentiles2To98 => FigureQuartileRange::P2P98,
    };
    match mode {
        ColorRangeMode::Auto => Ok(FigureRangeSpec {
            range_mode: FigureRangeMode::Auto,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range,
            logarithmic,
        }),
        ColorRangeMode::Quartile => Ok(FigureRangeSpec {
            range_mode: FigureRangeMode::Quartile,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range,
            logarithmic,
        }),
        ColorRangeMode::Custom { min, max } => {
            let (min, max) = sanitize_color_range(Some((min, max)), logarithmic)
                .ok_or("Fixed color limits are not valid for a logarithmic scale.".to_owned())?;
            if min >= max {
                return Err(
                    "Fixed color limits need distinct lower and upper values before exporting a recipe."
                        .into(),
                );
            }
            Ok(FigureRangeSpec {
                range_mode: FigureRangeMode::Custom,
                range_source: FigureRangeSource::Frozen,
                range_min: min,
                range_max: max,
                quartile_range,
                logarithmic,
            })
        }
    }
}

pub(super) fn app_recipe_input(
    app: &App,
    recipe_dir: &Path,
    file: usize,
    dataset: &str,
) -> Result<FigureInput, String> {
    let path = app
        .session
        .file_paths
        .get(file)
        .ok_or_else(|| format!("Input file slot {} is not loaded.", file + 1))?;
    Ok(FigureInput {
        path: portable_recipe_path(path, recipe_dir)?,
        dataset: dataset.to_owned(),
    })
}

pub(super) fn set_recipe_main_input(
    app: &App,
    recipe_dir: &Path,
    recipe: &mut FigureRecipe,
    selection: &Selection,
) -> Result<(), String> {
    let input = app_recipe_input(app, recipe_dir, selection.file, &selection.path)?;
    recipe.inputs = BTreeMap::from([("main".to_owned(), input)]);
    Ok(())
}

pub(super) fn current_recipe_selection<'a>(
    app: &'a App,
    missing: &str,
    loading: &str,
) -> Result<&'a Selection, String> {
    let selection = app.session.selection.as_ref().ok_or(missing)?;
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(loading.to_owned());
    }
    Ok(selection)
}

pub(super) fn scalar_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
    _figure_canvas: FigureCanvas,
    recipe_settings: &Settings,
) -> Result<FigureRecipe, String> {
    let selection = current_recipe_selection(
        app,
        "Select a numeric dataset in the 2D slice view before exporting a recipe.",
        "The selected dataset is still loading. Try exporting again when it is ready.",
    )?;
    let slice =
        app.pane.heatmap.applied_slice.as_ref().ok_or(
            "Choose the two displayed axes in the 2D slice view before exporting a recipe.",
        )?;
    let row_axis = slice
        .row_axis
        .ok_or("Select a row axis for the 2D slice before exporting a recipe.")?;
    let column_axis = slice.column_axis;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if row_axis == column_axis || row_axis >= shape.len() || column_axis >= shape.len() {
        return Err("The current 2D slice axes are not valid for this dataset.".into());
    }
    if slice.pinned.len() != shape.len() {
        return Err("The current 2D slice pins do not match the dataset dimensions.".into());
    }
    let rows = slice.rows(&shape);
    let columns = slice.columns(&shape);
    let native_cells = rows.saturating_mul(columns);
    let slice_ceiling = app.settings.slice_max_cells_limit;
    let adaptive_budget = app.settings.heatmap_max_cells.min(slice_ceiling);
    let resolution_mode = app.pane.heatmap.resolution.mode;
    let preferred_percent = app.pane.heatmap.resolution.percent;
    let (_, full_budget) = heatmap_view_resolution(
        resolution_mode,
        native_cells,
        adaptive_budget,
        preferred_percent,
        slice_ceiling,
    );
    let large_plane = native_cells > full_budget;
    let range_scan = if large_plane {
        FigureRangeScan::Overview
    } else {
        FigureRangeScan::FullPlane
    };
    let version = app.dataset_version(selection.file);
    let full_bounds =
        Slice2dRequest::new(selection.clone(), &shape, slice, version.encoding).full_bounds();
    let matching_overview_grid =
        app.pane
            .heatmap
            .overview_cache
            .as_ref()
            .and_then(|(key, result)| {
                (result.is_ok()
                    && key.version == version
                    && key.file == selection.file
                    && key.path == selection.path
                    && key.slice == *slice
                    && key.bounds == full_bounds)
                    .then_some(key.grid)
            });
    if large_plane && matching_overview_grid.is_none() {
        return Err(
            "The 2D overview is still preparing. Try exporting the recipe again when it is ready."
                .into(),
        );
    }
    let grid = if let Some(grid) = matching_overview_grid {
        if grid[0] > 0
            && grid[1] > 0
            && grid[0] <= rows
            && grid[1] <= columns
            && grid[0].saturating_mul(grid[1]) <= recipe_settings.slice_max_cells_limit
        {
            vec![grid[0], grid[1]]
        } else {
            Vec::new()
        }
    } else if resolution_mode == ResolutionMode::Fixed {
        let grid = heatmap_sample_grid(
            ResolutionMode::Fixed,
            rows,
            columns,
            [1.0, 1.0],
            recipe_settings.heatmap_cell_size,
            full_budget,
        );
        if grid[0] > 0
            && grid[1] > 0
            && grid[0] <= rows
            && grid[1] <= columns
            && grid[0].saturating_mul(grid[1]) <= recipe_settings.slice_max_cells_limit
        {
            vec![grid[0], grid[1]]
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let range_key = HeatmapRangeKey {
        version,
        file: selection.file,
        path: selection.path.clone(),
        slice: slice.clone(),
    };
    let full_limits = [0.0, columns as f64, 0.0, rows as f64];
    let limits = app
        .pane
        .heatmap
        .tick_view
        .as_ref()
        .filter(|(key, _)| key == &range_key)
        .map(|(_, limits)| *limits)
        .or_else(|| {
            app.pane
                .heatmap
                .nav_override
                .as_ref()
                .filter(|(key, _)| key == &range_key)
                .map(|(_, limits)| *limits)
        })
        .unwrap_or(full_limits);
    let x_inverted = app.session.files[selection.file]
        .coordinate_axes(&selection.path)
        .ok()
        .is_some_and(|axes| coordinate_is_descending(axes.get(column_axis)));
    let y_inverted = app.settings.heatmap_invert_row_axis;
    let range = figure_range_from_color_mode(
        app.pane.heatmap.colorbar.selected_mode(&app.settings),
        app.pane.heatmap.log_scale,
        app.settings.heatmap_quartile_preference,
    )?;

    recipe.kind = FigureRecipeKind::Scalar2d;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    set_recipe_main_input(app, recipe_dir, &mut recipe, selection)?;
    recipe.scalar_2d = Scalar2dRecipeSpec {
        heatmap: HeatmapRecipeSpec {
            row_axis,
            column_axis,
            pinned: slice.pinned.clone(),
            encoding: figure_encoding(app.pane.value_visibility.encoding),
            grid,
            viewport: figure_viewport_spec(limits, full_limits, x_inverted, y_inverted),
            range,
            visibility: figure_visibility_spec(app.pane.value_visibility),
        },
        range_scan,
    };
    recipe.validate()?;
    Ok(recipe)
}

pub(super) fn rgb_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
    _figure_canvas: FigureCanvas,
    recipe_settings: &Settings,
) -> Result<FigureRecipe, String> {
    current_recipe_selection(
        app,
        "Select an RGB composite before exporting a recipe.",
        "The selected RGB composite is still loading. Try exporting again when it is ready.",
    )?;
    let selection = app
        .display_selection()
        .ok_or("Select an RGB presentation before exporting a recipe.")?;
    let snapshot = app.pane.rgb.export_snapshot()?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if shape.len() != 3 || shape[0] != 3 {
        return Err("RGB recipes require a [3, rows, columns] dataset.".into());
    }
    let rows = shape[1];
    let columns = shape[2];
    let full_bounds = [0, rows, 0, columns];
    let bounds = if snapshot.bounds == full_bounds {
        Vec::new()
    } else {
        snapshot.bounds.to_vec()
    };
    let grid = if snapshot.grid[0] > 0
        && snapshot.grid[1] > 0
        && snapshot.grid[0] <= rows
        && snapshot.grid[1] <= columns
        && snapshot.grid[0] <= MAX_RGB_TEXTURE_DIMENSION
        && snapshot.grid[1] <= MAX_RGB_TEXTURE_DIMENSION
        && snapshot.grid[0].saturating_mul(snapshot.grid[1])
            <= recipe_settings.slice_max_cells_limit
    {
        vec![snapshot.grid[0], snapshot.grid[1]]
    } else {
        Vec::new()
    };
    let display = snapshot.display;
    let full_limits = [0.0, columns as f64, 0.0, rows as f64];
    let limits = snapshot.view_limits.unwrap_or(full_limits);
    let x_inverted = app.session.files[selection.file]
        .coordinate_axes(&selection.path)
        .ok()
        .is_some_and(|axes| coordinate_is_descending(axes.get(2)));
    let y_inverted = app.settings.heatmap_invert_row_axis;

    recipe.kind = FigureRecipeKind::Rgb;
    recipe.composition.title = "RGB composite | H5Jive".into();
    set_recipe_main_input(app, recipe_dir, &mut recipe, &selection)?;
    recipe.rgb = RgbRecipeSpec {
        bounds,
        grid,
        display,
        stretch_sample_budget: app.settings.rgb.stretch_sample_values,
        show_missing: app.settings.rgb.show_missing,
        viewport: figure_viewport_spec(limits, full_limits, x_inverted, y_inverted),
    };
    recipe.validate()?;
    Ok(recipe)
}

pub(super) fn value_comparison_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
    recipe_settings: &Settings,
) -> Result<FigureRecipe, String> {
    let snapshot = app
        .workspace
        .plugins
        .value_comparison_export_snapshot(&app.settings)?;
    if snapshot.left.shape != snapshot.right.shape {
        return Err("Value comparison inputs must have matching shapes.".into());
    }
    let shape = &snapshot.left.shape;
    let row_axis = snapshot
        .slice
        .row_axis
        .ok_or("Select a row axis for the value comparison before exporting a recipe.")?;
    let column_axis = snapshot.slice.column_axis;
    if row_axis == column_axis || row_axis >= shape.len() || column_axis >= shape.len() {
        return Err("The current value comparison axes are not valid for these datasets.".into());
    }
    let rows = snapshot.slice.rows(shape);
    let columns = snapshot.slice.columns(shape);
    let grid = if snapshot.grid[0] > 0
        && snapshot.grid[1] > 0
        && snapshot.grid[0] <= rows
        && snapshot.grid[1] <= columns
        && snapshot.grid[0].saturating_mul(snapshot.grid[1])
            <= recipe_settings.value_comparison_max_cells
    {
        vec![snapshot.grid[0], snapshot.grid[1]]
    } else {
        Vec::new()
    };
    let full_limits = [0.0, columns as f64, 0.0, rows as f64];
    let range = figure_range_from_color_mode(
        snapshot.color_mode,
        snapshot.logarithmic,
        app.settings.heatmap_quartile_preference,
    )?;

    recipe.kind = FigureRecipeKind::ValueComparison;
    recipe.composition.title = "Dataset value comparison | H5Jive".into();
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "left".to_owned(),
        app_recipe_input(app, recipe_dir, snapshot.left.file, &snapshot.left.path)?,
    );
    inputs.insert(
        "right".to_owned(),
        app_recipe_input(app, recipe_dir, snapshot.right.file, &snapshot.right.path)?,
    );
    recipe.inputs = inputs;
    recipe.value_comparison = ValueComparisonRecipeSpec {
        mode: snapshot.mode,
        operation: snapshot.operation,
        heatmap: HeatmapRecipeSpec {
            row_axis,
            column_axis,
            pinned: snapshot.slice.pinned.clone(),
            encoding: figure_encoding(snapshot.encoding),
            grid,
            viewport: figure_viewport_spec(
                snapshot.viewport.limits,
                full_limits,
                snapshot.viewport.x_inverted,
                snapshot.viewport.y_inverted,
            ),
            range,
            visibility: figure_visibility_spec(snapshot.visibility),
        },
    };
    recipe.validate()?;
    Ok(recipe)
}

pub(super) fn profile_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let selection = current_recipe_selection(
        app,
        "Select a numeric dataset in the 1D profile view before exporting a recipe.",
        "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again.",
    )?;
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 1D profile view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    let slice = app
        .pane
        .profile
        .applied_slice
        .as_ref()
        .ok_or("Choose the profile dimensions and indexes before exporting a recipe.")?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if shape.len() > 4 {
        return Err("The 1D profile view supports datasets with at most four dimensions.".into());
    }
    if slice.x_axis >= shape.len() {
        return Err("The current profile X axis is not valid for this dataset.".into());
    }
    if let Some(axis) = slice.y_axis {
        if axis >= shape.len() || axis == slice.x_axis {
            return Err(
                "The current profile comparison axis is not valid for this dataset.".into(),
            );
        }
        parse_profile_indexes(&slice.y_indexes, shape[axis])?;
    }
    if slice.pinned.len() != shape.len() {
        return Err("The current profile pins do not match the dataset dimensions.".into());
    }
    let x_inverted = app.session.files[selection.file]
        .coordinate_axes(&selection.path)
        .ok()
        .is_some_and(|axes| coordinate_is_descending(axes.get(slice.x_axis)));
    let viewport = app.pane.profile.navigation.viewport;

    recipe.kind = FigureRecipeKind::Profile1d;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    set_recipe_main_input(app, recipe_dir, &mut recipe, selection)?;
    recipe.profile_1d = Profile1dRecipeSpec {
        x_axis: slice.x_axis,
        y_axis: slice.y_axis,
        pinned: slice.pinned.clone(),
        y_indexes: slice.y_indexes.clone(),
        encoding: figure_encoding(app.pane.value_visibility.encoding),
        resolution_mode: app.pane.profile.resolution.mode,
        fixed_resolution: app.pane.profile.resolution.percent.clamp(1, 100),
        logarithmic: app.pane.profile.log_scale,
        viewport: ProfileViewportSpec {
            x: viewport.x,
            y: viewport.y,
            x_inverted,
            invert_value_axis: app.settings.profile_invert_value_axis,
        },
    };
    recipe.validate()?;
    Ok(recipe)
}

pub(super) fn spatial3d_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let selection = current_recipe_selection(
        app,
        "Select a numeric dataset in the 3D projection view before exporting a recipe.",
        "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again.",
    )?;
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 3D projection view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    let slice = app
        .pane
        .volume
        .applied_slice
        .as_ref()
        .ok_or("Choose the volume axes, pin, and crop before exporting a recipe.")?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if shape.is_empty() || shape.len() > 4 {
        return Err("The 3D projection view supports datasets with one to four dimensions.".into());
    }
    if slice.ranges.len() != shape.len() {
        return Err("The current volume crop does not match the dataset dimensions.".into());
    }
    let x_axis = slice
        .axes
        .first()
        .copied()
        .flatten()
        .ok_or("Choose a visible X axis for the 3D projection before exporting a recipe.")?;
    if let Some(hidden) = slice.hidden {
        if hidden >= shape.len() || slice.pinned >= shape[hidden] {
            return Err("The current volume pin is not valid for this dataset.".into());
        }
    }
    let (yaw, pitch, roll) = app.pane.volume.rotation.euler_angles();
    let canvas_side = {
        let width = app.pane.figure_rect[2];
        let height = app.pane.figure_rect[3];
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            width.min(height)
        } else {
            1.0
        }
    };
    let pan = [
        f64::from(app.pane.volume.pan[0]) / f64::from(canvas_side),
        f64::from(app.pane.volume.pan[1]) / f64::from(canvas_side),
    ];

    recipe.kind = FigureRecipeKind::Spatial3d;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    set_recipe_main_input(app, recipe_dir, &mut recipe, selection)?;
    recipe.spatial_3d = Spatial3dRecipeSpec {
        x_axis,
        y_axis: slice.axes[1],
        z_axis: slice.axes[2],
        hidden_axis: slice.hidden,
        pinned: if slice.hidden.is_some() {
            slice.pinned as i64
        } else {
            -1
        },
        crop_start: slice.ranges.iter().map(|range| range[0]).collect(),
        crop_end: slice.ranges.iter().map(|range| range[1]).collect(),
        encoding: figure_encoding(app.pane.value_visibility.encoding),
        resolution_mode: app.pane.volume.resolution.mode,
        fixed_resolution: app.pane.volume.resolution.percent.clamp(1, 100),
        opacity: f64::from(app.pane.volume.opacity),
        projection: app.pane.volume.projection,
        yaw: f64::from(yaw).to_degrees(),
        pitch: f64::from(pitch).to_degrees(),
        roll: f64::from(roll).to_degrees(),
        zoom: f64::from(app.pane.volume.zoom),
        pan,
        range: figure_range_from_color_mode(
            app.pane.volume.colorbar.selected_mode(&app.settings),
            app.pane.volume.log_scale,
            app.settings.heatmap_quartile_preference,
        )?,
        visibility: figure_visibility_spec(app.pane.volume.visibility),
    };
    recipe.validate()?;
    Ok(recipe)
}

pub(super) struct GeoSnapshotCommon {
    time: i64,
    pinned: i64,
    encoding: FigureEncoding,
    resolution_mode: ResolutionMode,
    fixed_resolution: usize,
    pixel_style: FigurePixelStyle,
    scan_filter: ScanFilter,
    opacity: f64,
    show_pics: bool,
    grid_labels: bool,
    range: FigureRangeSpec,
    visibility: FigureVisibilitySpec,
}

pub(super) fn geo_spec_from_snapshot(common: GeoSnapshotCommon, zoom: f64) -> GeoRecipeSpec {
    GeoRecipeSpec {
        time: common.time,
        pinned: common.pinned,
        encoding: common.encoding,
        resolution_mode: common.resolution_mode,
        fixed_resolution: common.fixed_resolution,
        pixel_style: common.pixel_style,
        scan_filter: common.scan_filter,
        opacity: common.opacity,
        show_pics: common.show_pics,
        grid_labels: common.grid_labels,
        auto_fit: false,
        zoom,
        range: common.range,
        visibility: common.visibility,
    }
}

pub(super) fn geo_snapshot_common(
    app: &App,
    recipe_dir: &Path,
    recipe: &mut FigureRecipe,
    kind: FigureRecipeKind,
    options: GeoViewOptions,
    color_mode: ColorRangeMode,
    logarithmic: bool,
) -> Result<GeoSnapshotCommon, String> {
    let selection = app
        .display_selection()
        .ok_or("Select a numeric geolocated dataset before exporting a recipe.")?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if !(2..=4).contains(&shape.len()) {
        return Err(format!(
            "{} recipes require a dataset with two to four dimensions.",
            kind.key()
        ));
    }
    let rgb = app.selected_rgb_composite();
    if rgb && (shape.len() != 3 || shape[0] != 3) {
        return Err("RGB composites require a [3, rows, columns] dataset.".into());
    }
    if rgb && options.time.is_some() {
        return Err("RGB composites do not have a leading time slice.".into());
    }
    let pixel_style = FigurePixelStyle::from_live_index(options.pixel_style)
        .ok_or("The current pixel style is not supported by figure recipes.")?;
    let time = if rgb {
        -1
    } else {
        options.time.map_or(-1, |index| index as i64)
    };
    let pinned = if !rgb && shape.len() == 4 {
        options.pinned as i64
    } else {
        -1
    };
    let range = figure_range_from_color_mode(
        color_mode,
        logarithmic,
        app.settings.heatmap_quartile_preference,
    )?;
    recipe.kind = kind;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    set_recipe_main_input(app, recipe_dir, recipe, &selection)?;
    Ok(GeoSnapshotCommon {
        time,
        pinned,
        encoding: figure_encoding(app.pane.value_visibility.encoding),
        resolution_mode: app.pane.geo.resolution.mode,
        fixed_resolution: app.pane.geo.resolution.percent.clamp(1, 100),
        pixel_style,
        scan_filter: options.scan_filter,
        opacity: f64::from(options.opacity),
        show_pics: options.show_pics,
        grid_labels: app.settings.map_grid_labels,
        range,
        visibility: figure_visibility_spec(app.pane.geo.visibility),
    })
}

pub(super) fn world_map_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let options = app.pane.geo.map_controls.applied;
    let common = geo_snapshot_common(
        app,
        recipe_dir,
        &mut recipe,
        FigureRecipeKind::WorldMap,
        options,
        app.pane.geo.map_colorbar.selected_mode(&app.settings),
        app.pane.geo.map_log_scale,
    )?;
    recipe.world_map = WorldMapRecipeSpec {
        geo: geo_spec_from_snapshot(common, f64::from(app.pane.geo.map_viewport.zoom)),
        center_longitude: f64::from(app.pane.geo.map_viewport.center[0]),
        center_latitude: f64::from(app.pane.geo.map_viewport.center[1]),
    };
    recipe.validate()?;
    Ok(recipe)
}

pub(super) fn globe_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let options = app.pane.geo.globe_controls.applied;
    let common = geo_snapshot_common(
        app,
        recipe_dir,
        &mut recipe,
        FigureRecipeKind::Globe,
        options,
        app.pane.geo.globe_colorbar.selected_mode(&app.settings),
        app.pane.geo.globe_log_scale,
    )?;
    recipe.globe = GlobeRecipeSpec {
        geo: geo_spec_from_snapshot(common, f64::from(app.pane.geo.globe_zoom)),
        yaw: f64::from(app.pane.geo.globe_yaw).to_degrees(),
        pitch: f64::from(app.pane.geo.globe_pitch).to_degrees(),
    };
    recipe.validate()?;
    Ok(recipe)
}

fn plot_export_readiness(app: &App) -> Result<(), String> {
    if app.pane.plot.job.is_busy() {
        return Err("Wait for the plot to finish loading".into());
    }
    let Some((key, result)) = &app.pane.plot.cache else {
        return Err("Apply a valid plot selection before exporting its recipe".into());
    };
    let data = result.as_ref().map_err(Clone::clone)?;
    if data.valid == 0 {
        return Err("There are no finite plotted values to export".into());
    }
    let versions: Vec<_> = (0..app.session.files.len())
        .map(|slot| app.dataset_version(slot))
        .collect();
    if key.1 != versions || Some(&key.0) != app.pane.plot.applied.as_ref() {
        return Err("Reload the plot after its source data changed".into());
    }
    if app.plot_request().as_ref().ok() != app.pane.plot.applied.as_ref() {
        return Err("Apply the pending plot controls before exporting".into());
    }
    Ok(())
}
fn plot_recipe_from_app(
    app: &App,
    dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    plot_export_readiness(app)?;
    let request = app
        .pane
        .plot
        .applied
        .as_ref()
        .ok_or("No applied plot selection")?;
    recipe.kind = FigureRecipeKind::Plot1d;
    recipe.plot_1d = request.spec.clone();
    recipe.plot_1d.limits = app.pane.plot.limits;
    recipe.composition.title = format!("{} | H5Jive", request.spec.mapping.key());
    recipe.inputs.insert(
        "main".into(),
        app_recipe_input(app, dir, request.y.file, &request.y.path)?,
    );
    if request.spec.x_mode == PlotXMode::Dataset && request.spec.mapping != PlotMapping::Histogram {
        let x = request.x.as_ref().ok_or("Select X before exporting")?;
        recipe
            .inputs
            .insert("x".into(), app_recipe_input(app, dir, x.file, &x.path)?);
    }
    Ok(recipe)
}
