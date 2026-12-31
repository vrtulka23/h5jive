//! Figure recipe validation planning, rendering composition, and publication.
use super::*;

pub(super) fn apply_recipe_appearance(
    settings: &mut Settings,
    appearance: &FigureAppearanceSpec,
) -> Result<(), String> {
    let base = match appearance.gui.base.as_str() {
        "dark" => Theme::Dark,
        "light" => Theme::Light,
        "classic" => Theme::Classic,
        other => return Err(format!("Unsupported recipe GUI base theme: {other}")),
    };
    let gui = &appearance.gui;
    let background = parse_hex_color(&gui.background)?;
    let panel = parse_hex_color(&gui.panel)?;
    let border = parse_hex_color(&gui.border)?;
    let table_row_alt = parse_hex_color(&gui.table_row_alt)?;
    let muted = parse_hex_color(&gui.muted)?;
    let text = parse_hex_color(&gui.text)?;
    let accent = parse_hex_color(&gui.accent)?;
    let view_hover = parse_hex_color(&gui.view_hover)?;
    let view_selected = parse_hex_color(&gui.view_selected)?;
    let profile = &mut settings.profiles[settings.active_profile];
    profile.base = base;
    profile.rounding = gui.rounding;
    profile.palette.background = background;
    profile.palette.panel = panel;
    profile.palette.border = border;
    profile.palette.table_row_alt = table_row_alt;
    profile.palette.muted = muted;
    profile.palette.text = text;
    profile.palette.accent = accent;
    profile.palette.view_hover = view_hover;
    profile.palette.view_selected = view_selected;
    settings.palette.background = background;
    settings.palette.panel = panel;
    settings.palette.border = border;
    settings.palette.table_row_alt = table_row_alt;
    settings.palette.muted = muted;
    settings.palette.text = text;
    settings.palette.accent = accent;
    settings.palette.view_hover = view_hover;
    settings.palette.view_selected = view_selected;

    let data = &appearance.data;
    let colormap = canonical_recipe_colormap(&data.colormap)?;
    let active = settings.active_data_colors;
    settings.data_color_profiles[active].colormap = colormap;
    settings.data_color_profiles[active].min_special_chroma = data.min_special_chroma;
    settings.data_color_profiles[active].nan = parse_hex_color(&data.nan)?;
    settings.data_color_profiles[active].positive_inf = parse_hex_color(&data.positive_inf)?;
    settings.data_color_profiles[active].negative_inf = parse_hex_color(&data.negative_inf)?;
    settings.data_color_profiles[active].fill = parse_hex_color(&data.fill)?;
    for (index, color) in data.series.iter().enumerate() {
        settings.data_color_profiles[active].series[index] = parse_hex_color(color)?;
    }
    let profile = settings.data_color_profiles[active].clone();
    validate_data_color_profile(&profile)?;
    apply_data_colors(&mut settings.palette, &profile);

    settings.display_decimals = appearance.labels.display_decimals;
    settings.show_value_units = appearance.labels.show_value_units;
    settings.show_axis_units = appearance.labels.show_axis_units;
    settings.show_long_name = appearance.labels.show_long_name;
    Ok(())
}

pub(crate) fn resolve_recipe_input_path(recipe_dir: &Path, value: &str) -> Result<PathBuf, String> {
    if value.trim().is_empty() {
        return Err("Recipe input path is empty".into());
    }
    let path = Path::new(value);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        recipe_dir.join(path)
    };
    Ok(canonical_path(&joined))
}

pub(super) fn open_recipe_file(
    path: &Path,
    dataset: &str,
    settings: &Settings,
) -> Result<File, String> {
    if !path.is_file() {
        return Err(format!("Input file does not exist: {}", display_path(path)));
    }
    let mut file = File::open_with_options(
        path,
        OpenOptions {
            products: settings.products.clone(),
            spectral: settings.rgb.options(),
            max_depth: settings.tree_max_depth,
            max_objects: settings.tree_max_objects,
        },
    )
    .map_err(|error| format!("Could not open {}: {error}", display_path(path)))?;
    if let Some(recipe) = h5jive_data::DerivedRecipe::from_path(dataset) {
        file.add_derived_view(recipe).map_err(|error| {
            format!(
                "Could not restore derived dataset {dataset} from {}: {error}",
                display_path(path)
            )
        })?;
    }
    Ok(file)
}

pub(super) fn dataset_shape(file: &File, path: &str) -> Result<Vec<usize>, String> {
    let info = file
        .dataset_info(path)
        .map_err(|error| format!("Dataset {path} is unavailable: {error}"))?;
    if !info.numeric {
        return Err(format!("Dataset {path} is not numeric"));
    }
    if info.shape.is_empty() || info.shape.iter().any(|&length| length == 0) {
        return Err(format!("Dataset {path} does not contain nonempty data"));
    }
    Ok(info.shape)
}

pub(super) fn build_table_slice(
    shape: &[usize],
    row_axis: usize,
    column_axis: usize,
    pinned: &[usize],
    default: PinnedDefault,
    label: &str,
) -> Result<TableSlice, String> {
    if shape.len() < 2 {
        return Err(format!(
            "{label} requires a dataset with at least two dimensions"
        ));
    }
    if row_axis >= shape.len() || column_axis >= shape.len() {
        return Err(format!(
            "{label} axis {row_axis}/{column_axis} is outside the dataset rank {}",
            shape.len()
        ));
    }
    if row_axis == column_axis {
        return Err(format!("{label} row_axis and column_axis must differ"));
    }
    let pinned = if pinned.is_empty() {
        TableSlice::new(shape, default).pinned
    } else {
        if pinned.len() != shape.len() {
            return Err(format!(
                "{label}.pinned requires one index for each of the {} dataset dimensions",
                shape.len()
            ));
        }
        for (axis, (&index, &length)) in pinned.iter().zip(shape).enumerate() {
            if index >= length {
                return Err(format!(
                    "{label}.pinned[{axis}] = {index} is outside dimension length {length}"
                ));
            }
        }
        pinned.to_vec()
    };
    Ok(TableSlice {
        row_axis: Some(row_axis),
        column_axis,
        pinned,
    })
}

pub(super) fn build_profile_slice(
    shape: &[usize],
    spec: &Profile1dRecipeSpec,
    default: PinnedDefault,
    label: &str,
) -> Result<ProfileSlice, String> {
    if shape.len() > 4 {
        return Err(format!(
            "{label} supports datasets with at most four dimensions; found rank {}",
            shape.len()
        ));
    }
    if spec.x_axis >= shape.len() {
        return Err(format!(
            "{label}.x_axis {} is outside the dataset rank {}",
            spec.x_axis,
            shape.len()
        ));
    }
    if let Some(axis) = spec.y_axis {
        if axis >= shape.len() {
            return Err(format!(
                "{label}.y_axis {axis} is outside the dataset rank {}",
                shape.len()
            ));
        }
        if axis == spec.x_axis {
            return Err(format!("{label}.x_axis and y_axis must differ"));
        }
        parse_profile_indexes(&spec.y_indexes, shape[axis])
            .map_err(|error| format!("{label}.y_indexes: {error}"))?;
    }
    let pinned = if spec.pinned.is_empty() {
        pinned_indices(shape, default)
    } else {
        if spec.pinned.len() != shape.len() {
            return Err(format!(
                "{label}.pinned requires one index for each of the {} dataset dimensions",
                shape.len()
            ));
        }
        for (axis, (&index, &length)) in spec.pinned.iter().zip(shape).enumerate() {
            if index >= length {
                return Err(format!(
                    "{label}.pinned[{axis}] = {index} is outside dimension length {length}"
                ));
            }
        }
        spec.pinned.clone()
    };
    Ok(ProfileSlice {
        x_axis: spec.x_axis,
        y_axis: spec.y_axis,
        pinned,
        y_indexes: spec.y_indexes.clone(),
    })
}

pub(super) fn build_spatial_slice(
    shape: &[usize],
    spec: &Spatial3dRecipeSpec,
    default: PinnedDefault,
    label: &str,
) -> Result<VolumeSlice, String> {
    if shape.is_empty() || shape.len() > 4 {
        return Err(format!(
            "{label} supports datasets with one to four dimensions; found rank {}",
            shape.len()
        ));
    }
    if spec.x_axis >= shape.len() {
        return Err(format!(
            "{label}.x_axis {} is outside the dataset rank {}",
            spec.x_axis,
            shape.len()
        ));
    }
    for (name, axis) in [
        ("y_axis", spec.y_axis),
        ("z_axis", spec.z_axis),
        ("hidden_axis", spec.hidden_axis),
    ] {
        if let Some(axis) = axis {
            if axis >= shape.len() {
                return Err(format!(
                    "{label}.{name} {axis} is outside the dataset rank {}",
                    shape.len()
                ));
            }
        }
    }
    let mut axes = [Some(spec.x_axis), spec.y_axis, spec.z_axis];
    let mut used = axes.iter().flatten().copied().collect::<Vec<_>>();
    for slot in 0..3 {
        if axes[slot].is_some() {
            continue;
        }
        let axis =
            (0..shape.len()).find(|axis| Some(*axis) != spec.hidden_axis && !used.contains(axis));
        axes[slot] = axis;
        if let Some(axis) = axis {
            used.push(axis);
        }
    }
    let expected_visible = shape.len() - usize::from(spec.hidden_axis.is_some());
    let visible = axes.iter().flatten().count();
    if visible != expected_visible {
        return Err(format!(
            "{label} needs {expected_visible} visible dimensions but only three volume axes are available; set hidden_axis to pin one dimension"
        ));
    }
    for (name, values) in [
        ("crop_start", &spec.crop_start),
        ("crop_end", &spec.crop_end),
    ] {
        if !values.is_empty() && values.len() != shape.len() {
            return Err(format!(
                "{label}.{name} requires one index for each of the {} dataset dimensions",
                shape.len()
            ));
        }
    }
    let mut ranges = Vec::with_capacity(shape.len());
    for (axis, &length) in shape.iter().enumerate() {
        let first = spec.crop_start.get(axis).copied().unwrap_or(0);
        let last = spec
            .crop_end
            .get(axis)
            .copied()
            .unwrap_or(length.saturating_sub(1));
        if first >= length || last >= length || first > last {
            return Err(format!(
                "{label} crop for dimension {axis} must satisfy 0 <= start <= end < {length}"
            ));
        }
        ranges.push([first, last]);
    }
    let pinned = if let Some(hidden) = spec.hidden_axis {
        let index = if spec.pinned < 0 {
            default.index(shape[hidden])
        } else {
            usize::try_from(spec.pinned)
                .map_err(|_| format!("{label}.pinned must be -1 or a nonnegative index"))?
        };
        if index >= shape[hidden] {
            return Err(format!(
                "{label}.pinned = {index} is outside hidden dimension length {}",
                shape[hidden]
            ));
        }
        index
    } else {
        0
    };
    Ok(VolumeSlice {
        axes,
        hidden: spec.hidden_axis,
        pinned,
        ranges,
    })
}

pub(super) fn build_visibility(
    spec: &FigureVisibilitySpec,
    encoding: ValueEncoding,
) -> ValueVisibility {
    ValueVisibility {
        encoding,
        positive: spec.positive,
        zero: spec.zero,
        negative: spec.negative,
        nan: spec.nan,
        positive_inf: spec.positive_inf,
        negative_inf: spec.negative_inf,
        fill: spec.fill,
    }
}

pub(super) fn build_color_mode(range: &FigureRangeSpec) -> Result<ColorRangeMode, String> {
    match range.range_mode {
        FigureRangeMode::Auto => Ok(ColorRangeMode::Auto),
        FigureRangeMode::Quartile => Ok(ColorRangeMode::Quartile),
        FigureRangeMode::Custom => {
            if !range.range_min.is_finite() || !range.range_max.is_finite() {
                return Err("Custom color limits must be finite".into());
            }
            if range.range_min >= range.range_max {
                return Err("Custom color limits require range_min < range_max".into());
            }
            if range.logarithmic && range.range_min <= 0.0 {
                return Err("Custom color limits must be positive for a logarithmic scale".into());
            }
            Ok(ColorRangeMode::Custom {
                min: range.range_min,
                max: range.range_max,
            })
        }
    }
}

pub(super) fn compute_quantiles(
    file: &File,
    dataset: &str,
    settings: &Settings,
    encoding: ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<QuantileRanges, String> {
    if cancelled() {
        return Err("Figure recipe preparation cancelled".into());
    }
    let analysis = file
        .statistics_and_distribution_with_cancel(
            dataset,
            settings.statistics_sample_values,
            settings.histogram_bins,
            encoding,
            cancelled,
        )
        .map_err(|error| format!("Could not compute quartiles: {error}"))?;
    Ok(QuantileRanges {
        quartiles: analysis
            .statistics
            .first_quartile
            .zip(analysis.statistics.third_quartile),
        percentiles: analysis
            .statistics
            .lower_2_percentile
            .zip(analysis.statistics.upper_98_percentile),
    })
}

pub(super) fn apply_quartile_range_preference(settings: &mut Settings, range: &FigureRangeSpec) {
    settings.heatmap_quartile_preference = match range.quartile_range {
        FigureQuartileRange::Q1Q3 => QuartileRangePreference::Quartiles,
        FigureQuartileRange::P2P98 => QuartileRangePreference::Percentiles2To98,
    };
}

pub(super) fn build_heatmap_presentation(
    spec: &HeatmapRecipeSpec,
    rows: usize,
    columns: usize,
    label: &str,
) -> Result<HeatmapFigurePresentation, String> {
    let encoding = spec.encoding.value_encoding();
    Ok(HeatmapFigurePresentation {
        viewport: build_viewport(&spec.viewport, rows, columns, &format!("{label}.viewport"))?,
        color_mode: build_color_mode(&spec.range)?,
        logarithmic: spec.range.logarithmic,
        visibility: build_visibility(&spec.visibility, encoding),
    })
}

pub(super) fn build_viewport(
    viewport: &FigureViewportSpec,
    rows: usize,
    columns: usize,
    label: &str,
) -> Result<FigureViewport, String> {
    let full = [0.0, columns as f64, 0.0, rows as f64];
    let limits = if viewport.limits.is_empty() {
        full
    } else {
        if viewport.limits.len() != 4 {
            return Err(format!("{label}.limits must contain four numbers"));
        }
        let [x0, x1, y0, y1] = [
            viewport.limits[0],
            viewport.limits[1],
            viewport.limits[2],
            viewport.limits[3],
        ];
        if !x0.is_finite() || !x1.is_finite() || !y0.is_finite() || !y1.is_finite() {
            return Err(format!("{label}.limits must be finite"));
        }
        if x0 < -1e-6 || x1 > columns as f64 + 1e-6 || y0 < -1e-6 || y1 > rows as f64 + 1e-6 {
            return Err(format!(
                "{label}.limits exceed the {columns} x {rows} source plane"
            ));
        }
        let limits = [
            x0.clamp(0.0, columns as f64),
            x1.clamp(0.0, columns as f64),
            y0.clamp(0.0, rows as f64),
            y1.clamp(0.0, rows as f64),
        ];
        if limits[0] >= limits[1] || limits[2] >= limits[3] {
            return Err(format!(
                "{label}.limits require xmin < xmax and ymin < ymax"
            ));
        }
        limits
    };
    Ok(FigureViewport {
        limits,
        x_inverted: viewport.x_inverted,
        y_inverted: viewport.y_inverted,
    })
}

pub(super) fn validate_explicit_grid(
    grid: &[usize],
    rows: usize,
    columns: usize,
    max_cells: usize,
    label: &str,
) -> Result<[usize; 2], String> {
    if grid.len() != 2 || grid[0] == 0 || grid[1] == 0 {
        return Err(format!("{label} must contain two positive entries"));
    }
    if grid[0] > rows || grid[1] > columns {
        return Err(format!(
            "{label} [{}, {}] exceeds the available {rows} x {columns} plane",
            grid[0], grid[1]
        ));
    }
    let cells = grid[0]
        .checked_mul(grid[1])
        .ok_or_else(|| format!("{label} overflows the sampling budget"))?;
    if cells > max_cells {
        return Err(format!(
            "{label} requests {cells} samples, above the supported budget of {max_cells}"
        ));
    }
    Ok([grid[0], grid[1]])
}

pub(super) fn recipe_plot_size(canvas: FigureCanvas) -> [f32; 2] {
    let logical = canvas.logical_size();
    [(logical[0] - 75.0).max(1.0), (logical[1] - 55.0).max(1.0)]
}

pub(super) struct GeoRecipeSource {
    file: File,
    shape: Vec<usize>,
    geolocation: Geolocation,
    rgb: bool,
}

pub(super) fn open_geo_recipe_source(
    recipe_dir: &Path,
    input: &FigureInput,
    settings: &Settings,
    label: &str,
) -> Result<GeoRecipeSource, String> {
    let file = open_recipe_file(
        &resolve_recipe_input_path(recipe_dir, &input.path)?,
        &input.dataset,
        settings,
    )?;
    let shape = dataset_shape(&file, &input.dataset)?;
    if !(2..=4).contains(&shape.len()) {
        return Err(format!(
            "{label} recipes require a dataset with two to four dimensions; {} has rank {}",
            input.dataset,
            shape.len()
        ));
    }
    let rgb = file.derived_semantics(&input.dataset) == Some(h5jive_data::DerivedSemantics::Rgb);
    let mut geolocation = file
        .geolocation_with_rules(&input.dataset, &settings.dataset_rules)
        .map_err(|error| format!("Could not read dataset geolocation: {error}"))?
        .ok_or_else(|| {
            format!("{label} requires a dataset with geographic latitude and longitude coordinates")
        })?;
    let mut shape = shape;
    if rgb {
        if shape.len() != 3 || shape[0] != 3 {
            return Err(format!(
                "{label} RGB composites require a [3, rows, columns] dataset"
            ));
        }
        shape.remove(0);
        if let Some(projected) = geolocation.projected.as_mut() {
            projected.x_axis = projected
                .x_axis
                .checked_sub(1)
                .ok_or_else(|| format!("{label} RGB projected x axis is invalid"))?;
            projected.y_axis = projected
                .y_axis
                .checked_sub(1)
                .ok_or_else(|| format!("{label} RGB projected y axis is invalid"))?;
        }
    }
    Ok(GeoRecipeSource {
        file,
        shape,
        geolocation,
        rgb,
    })
}

pub(super) fn resolve_geo_time_and_pin(
    spec_time: i64,
    spec_pinned: i64,
    shape: &[usize],
    rgb: bool,
    default_pinned: PinnedDefault,
    label: &str,
) -> Result<(Option<usize>, usize), String> {
    if rgb {
        if spec_time != -1 {
            return Err(format!("{label}.time must be -1 for RGB composites"));
        }
        if spec_pinned != -1 {
            return Err(format!("{label}.pinned must be -1 for RGB composites"));
        }
        return Ok((None, 0));
    }
    let time = if spec_time < 0 {
        None
    } else {
        Some(usize::try_from(spec_time).map_err(|_| format!("{label}.time is out of range"))?)
    };
    if let Some(index) = time {
        if shape.len() < 3 {
            return Err(format!(
                "{label}.time requires a dataset with a leading slice dimension"
            ));
        }
        if index >= shape[0] {
            return Err(format!(
                "{label}.time = {index} is outside the leading dimension length {}",
                shape[0]
            ));
        }
    }
    let pinned = if shape.len() < 4 {
        if spec_pinned != -1 {
            return Err(format!(
                "{label}.pinned requires a dataset with a trailing spectral dimension (rank 4)"
            ));
        }
        0
    } else if spec_pinned == -1 {
        default_pinned.index(shape[3])
    } else {
        let index = usize::try_from(spec_pinned)
            .map_err(|_| format!("{label}.pinned must be -1 or a nonnegative index"))?;
        if index >= shape[3] {
            return Err(format!(
                "{label}.pinned = {index} is outside the trailing dimension length {}",
                shape[3]
            ));
        }
        index
    };
    Ok((time, pinned))
}

pub(super) struct GeoPlanInput<'a> {
    label: &'a str,
    spec: &'a GeoRecipeSpec,
    default_pinned: PinnedDefault,
    view: GeoFigureView,
}

pub(super) fn build_geo_plan_common(
    recipe_dir: &Path,
    input: &FigureInput,
    settings: &mut Settings,
    plan: GeoPlanInput<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(File, GeoFigureRequest), String> {
    let GeoPlanInput {
        label,
        spec,
        default_pinned,
        view,
    } = plan;
    let source = open_geo_recipe_source(recipe_dir, input, settings, label)?;
    let (time, pinned) = resolve_geo_time_and_pin(
        spec.time,
        spec.pinned,
        &source.shape,
        source.rgb,
        default_pinned,
        label,
    )?;
    let native_points = if source.rgb {
        source.shape[0].saturating_mul(source.shape[1])
    } else {
        geospatial_source_points(&source.shape, time)
    };
    let limit = ResolutionLimit::fixed(
        native_points as u128,
        settings.map_render_max_points.max(1),
        "points",
        "map render",
    );
    let max_points = match spec.resolution_mode {
        ResolutionMode::Adaptive => geospatial_point_budget(
            settings.map_max_points,
            settings.map_zoom_detail_factor,
            1.0,
            native_points,
            limit.cap(),
        ),
        ResolutionMode::Fixed => {
            geospatial_fixed_point_budget(native_points, spec.fixed_resolution, limit)
        }
    }
    .max(1);
    let encoding = if source.rgb {
        ValueEncoding::Physical
    } else {
        spec.encoding.value_encoding()
    };
    let quantiles = if !source.rgb && spec.range.range_mode == FigureRangeMode::Quartile {
        compute_quantiles(&source.file, &input.dataset, settings, encoding, cancelled)?
    } else {
        QuantileRanges::default()
    };
    apply_quartile_range_preference(settings, &spec.range);
    let color_mode = build_color_mode(&spec.range)?;
    let request = GeoFigureRequest {
        selection: Selection {
            file: 0,
            path: input.dataset.clone(),
        },
        shape: source.shape,
        geolocation: source.geolocation,
        rgb: source.rgb,
        time,
        pinned,
        pixel_style: spec.pixel_style.live_index(),
        scan_filter: spec.scan_filter,
        opacity: spec.opacity as f32,
        show_pics: spec.show_pics,
        grid_labels: spec.grid_labels,
        max_points,
        encoding,
        color_mode,
        quantiles,
        logarithmic: spec.range.logarithmic,
        visibility: build_visibility(&spec.visibility, encoding),
        rgb_display: settings.rgb.rgb_display(),
        rgb_stretch_sample_budget: settings.rgb.stretch_sample_values,
        rgb_show_missing: settings.rgb.show_missing,
        rgb_fill: settings.data_colors().fill,
        view,
    };
    Ok((source.file, request))
}

impl FigureRecipe {
    #[cfg(test)]
    pub(crate) fn build_plan(
        &self,
        recipe_dir: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<FigureRecipePlan, String> {
        self.validate()?;
        let settings = Settings::for_recipe()
            .map_err(|error| format!("Could not load runtime recipe settings: {error}"))?;
        self.build_plan_with_settings(recipe_dir, settings, cancelled)
    }

    pub(crate) fn build_plan_with_settings(
        &self,
        recipe_dir: &Path,
        mut settings: Settings,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<FigureRecipePlan, String> {
        self.validate()?;
        apply_recipe_appearance(&mut settings, &self.appearance)?;
        let canvas = FigureCanvas::from_logical(
            self.canvas.width,
            self.canvas.height,
            self.canvas.pixel_ratio,
        )?;
        let plot_size = recipe_plot_size(canvas);

        let (files, request) = match self.kind {
            FigureRecipeKind::Scalar2d => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("scalar_2d recipes require inputs[main]")?;
                let file_path = resolve_recipe_input_path(recipe_dir, &input.path)?;
                let file = open_recipe_file(&file_path, &input.dataset, &settings)?;
                let shape = dataset_shape(&file, &input.dataset)?;
                let spec = &self.scalar_2d;
                let slice = build_table_slice(
                    &shape,
                    spec.row_axis,
                    spec.column_axis,
                    &spec.pinned,
                    settings.pinned_default,
                    "scalar_2d",
                )?;
                let rows = slice.rows(&shape);
                let columns = slice.columns(&shape);
                let native_cells = rows.saturating_mul(columns);
                let adaptive_budget = settings
                    .heatmap_max_cells
                    .min(settings.slice_max_cells_limit);
                let grid = if spec.grid.is_empty() {
                    heatmap_sample_grid(
                        ResolutionMode::Adaptive,
                        rows,
                        columns,
                        plot_size,
                        settings.heatmap_cell_size,
                        adaptive_budget,
                    )
                } else {
                    validate_explicit_grid(
                        &spec.grid,
                        rows,
                        columns,
                        settings.slice_max_cells_limit,
                        "scalar_2d.grid",
                    )?
                };
                if grid[0] == 0 || grid[1] == 0 {
                    return Err("scalar_2d sampling grid is empty".into());
                }
                let large_plane = native_cells > adaptive_budget;
                let range_source = match spec.range_scan {
                    FigureRangeScan::Auto if large_plane => ScalarRangeSource::Overview,
                    FigureRangeScan::Auto | FigureRangeScan::FullPlane => {
                        ScalarRangeSource::FullPlane
                    }
                    FigureRangeScan::Overview => ScalarRangeSource::Overview,
                };
                let encoding = spec.encoding.value_encoding();
                let quantiles = if spec.range.range_mode == FigureRangeMode::Quartile {
                    compute_quantiles(&file, &input.dataset, &settings, encoding, cancelled)?
                } else {
                    QuantileRanges::default()
                };
                apply_quartile_range_preference(&mut settings, &spec.range);
                let request = FigureConsumerRequest::Scalar2d(Scalar2dFigureRequest {
                    slice: Slice2dRequest::new(
                        Selection {
                            file: 0,
                            path: input.dataset.clone(),
                        },
                        &shape,
                        &slice,
                        encoding,
                    ),
                    grid,
                    presentation: build_heatmap_presentation(
                        &spec.heatmap,
                        rows,
                        columns,
                        "scalar_2d",
                    )?,
                    range_source,
                    quantiles,
                });
                (vec![file], request)
            }
            FigureRecipeKind::Rgb => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("rgb recipes require inputs[main]")?;
                let file_path = resolve_recipe_input_path(recipe_dir, &input.path)?;
                let file = open_recipe_file(&file_path, &input.dataset, &settings)?;
                let shape = dataset_shape(&file, &input.dataset)?;
                if shape.len() != 3 || shape[0] != 3 {
                    return Err(format!(
                        "rgb recipe requires a [3, rows, columns] dataset; {} has shape {:?}",
                        input.dataset, shape
                    ));
                }
                let rows = shape[1];
                let columns = shape[2];
                let spec = &self.rgb;
                let bounds = if spec.bounds.is_empty() {
                    [0, rows, 0, columns]
                } else {
                    let [r0, r1, c0, c1] = [
                        spec.bounds[0],
                        spec.bounds[1],
                        spec.bounds[2],
                        spec.bounds[3],
                    ];
                    if r0 >= r1 || c0 >= c1 || r1 > rows || c1 > columns {
                        return Err(format!(
                            "rgb.bounds [{r0}, {r1}, {c0}, {c1}] exceed the {rows} x {columns} plane"
                        ));
                    }
                    [r0, r1, c0, c1]
                };
                let visible_rows = bounds[1] - bounds[0];
                let visible_columns = bounds[3] - bounds[2];
                let adaptive_budget = settings
                    .heatmap_max_cells
                    .min(settings.slice_max_cells_limit);
                let grid = if spec.grid.is_empty() {
                    heatmap_sample_grid(
                        ResolutionMode::Adaptive,
                        visible_rows,
                        visible_columns,
                        plot_size,
                        settings.heatmap_cell_size,
                        adaptive_budget,
                    )
                    .map(|dimension| dimension.min(MAX_RGB_TEXTURE_DIMENSION))
                } else {
                    validate_explicit_grid(
                        &spec.grid,
                        visible_rows,
                        visible_columns,
                        settings.slice_max_cells_limit,
                        "rgb.grid",
                    )?
                };
                if grid[0] == 0 || grid[1] == 0 {
                    return Err("rgb sampling grid is empty".into());
                }
                if grid[0] > MAX_RGB_TEXTURE_DIMENSION || grid[1] > MAX_RGB_TEXTURE_DIMENSION {
                    return Err(format!(
                        "rgb.grid exceeds the compiled {MAX_RGB_TEXTURE_DIMENSION} px texture limit"
                    ));
                }
                if spec.stretch_sample_budget > settings.slice_max_cells_limit {
                    return Err(format!(
                        "rgb.stretch_sample_budget exceeds the compiled limit of {} samples",
                        settings.slice_max_cells_limit
                    ));
                }
                settings.rgb.show_missing = spec.show_missing;
                let request = FigureConsumerRequest::Rgb(RgbFigureRequest {
                    rgb: RgbRequest {
                        selection: Selection {
                            file: 0,
                            path: input.dataset.clone(),
                        },
                        version: DatasetVersion {
                            revision: 0,
                            encoding: ValueEncoding::Physical,
                        },
                        bounds,
                        grid,
                        max_cells: grid[0]
                            .checked_mul(grid[1])
                            .ok_or("RGB sampling grid overflows the sample budget")?,
                        display: spec.display,
                        stretch_sample_budget: spec.stretch_sample_budget,
                    },
                    viewport: build_viewport(&spec.viewport, rows, columns, "rgb.viewport")?,
                });
                (vec![file], request)
            }
            FigureRecipeKind::ValueComparison => {
                let left_input = self
                    .inputs
                    .get("left")
                    .ok_or("value_comparison recipes require inputs[left]")?;
                let right_input = self
                    .inputs
                    .get("right")
                    .ok_or("value_comparison recipes require inputs[right]")?;
                let left_file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &left_input.path)?,
                    &left_input.dataset,
                    &settings,
                )?;
                let right_file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &right_input.path)?,
                    &right_input.dataset,
                    &settings,
                )?;
                let left_shape = dataset_shape(&left_file, &left_input.dataset)?;
                let right_shape = dataset_shape(&right_file, &right_input.dataset)?;
                if left_shape != right_shape {
                    return Err(format!(
                        "value_comparison inputs must have the same numeric shape; left is {:?}, right is {:?}",
                        left_shape, right_shape
                    ));
                }
                let spec = &self.value_comparison;
                let slice = build_table_slice(
                    &left_shape,
                    spec.row_axis,
                    spec.column_axis,
                    &spec.pinned,
                    settings.pinned_default,
                    "value_comparison",
                )?;
                let rows = slice.rows(&left_shape);
                let columns = slice.columns(&left_shape);
                let grid = if spec.grid.is_empty() {
                    comparison_grid(&left_shape, &slice, settings.value_comparison_max_cells)
                } else {
                    validate_explicit_grid(
                        &spec.grid,
                        rows,
                        columns,
                        settings.value_comparison_max_cells,
                        "value_comparison.grid",
                    )?
                };
                if grid[0] == 0 || grid[1] == 0 {
                    return Err("value_comparison sampling grid is empty".into());
                }
                let encoding = spec.encoding.value_encoding();
                apply_quartile_range_preference(&mut settings, &spec.range);
                let request =
                    FigureConsumerRequest::ValueComparison(ValueComparisonFigureRequest {
                        comparison: ValueComparisonRequest {
                            mode: spec.mode,
                            left: DatasetChoice {
                                file: 0,
                                path: left_input.dataset.clone(),
                                shape: left_shape.clone(),
                            },
                            right: DatasetChoice {
                                file: 1,
                                path: right_input.dataset.clone(),
                                shape: right_shape,
                            },
                            slice,
                            operation: spec.operation,
                            grid,
                            encoding,
                        },
                        presentation: build_heatmap_presentation(
                            &spec.heatmap,
                            rows,
                            columns,
                            "value_comparison",
                        )?,
                    });
                (vec![left_file, right_file], request)
            }
            FigureRecipeKind::Plot1d => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("plot_1d requires inputs[main]")?;
                let mut files = vec![open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &input.path)?,
                    &input.dataset,
                    &settings,
                )?];
                let x = if self.plot_1d.x_mode == PlotXMode::Dataset
                    && self.plot_1d.mapping != PlotMapping::Histogram
                {
                    let x = self
                        .inputs
                        .get("x")
                        .ok_or("Dataset X mode requires inputs[x]")?;
                    files.push(open_recipe_file(
                        &resolve_recipe_input_path(recipe_dir, &x.path)?,
                        &x.dataset,
                        &settings,
                    )?);
                    Some(PlotSource {
                        file: 1,
                        path: x.dataset.clone(),
                    })
                } else {
                    None
                };
                let request = FigureConsumerRequest::Plot1d(PlotRequest {
                    y: PlotSource {
                        file: 0,
                        path: input.dataset.clone(),
                    },
                    x,
                    spec: self.plot_1d.clone(),
                });
                (files, request)
            }
            FigureRecipeKind::Profile1d => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("profile_1d recipes require inputs[main]")?;
                let file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &input.path)?,
                    &input.dataset,
                    &settings,
                )?;
                let shape = dataset_shape(&file, &input.dataset)?;
                let spec = &self.profile_1d;
                let slice =
                    build_profile_slice(&shape, spec, settings.pinned_default, "profile_1d")?;
                let x_len = shape[slice.x_axis];
                let resolution = ProfileResolution::for_view(
                    spec.resolution_mode,
                    x_len,
                    spec.fixed_resolution,
                    settings.profile_max_bins,
                    PROFILE_MAX_BINS_LIMIT,
                );
                let request = FigureConsumerRequest::Profile1d(Profile1dFigureRequest {
                    selection: Selection {
                        file: 0,
                        path: input.dataset.clone(),
                    },
                    shape,
                    slice,
                    encoding: spec.encoding.value_encoding(),
                    resolution,
                    viewport: ProfileViewport {
                        x: spec.viewport.x,
                        y: spec.viewport.y,
                    },
                    x_inverted: spec.viewport.x_inverted,
                    invert_value_axis: spec.viewport.invert_value_axis,
                    logarithmic: spec.logarithmic,
                });
                (vec![file], request)
            }
            FigureRecipeKind::Spatial3d => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("spatial_3d recipes require inputs[main]")?;
                let file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &input.path)?,
                    &input.dataset,
                    &settings,
                )?;
                if file.derived_semantics(&input.dataset)
                    == Some(h5jive_data::DerivedSemantics::Rgb)
                {
                    return Err(
                        "spatial_3d recipes support scalar volumes; RGB composites require an rgb recipe"
                            .into(),
                    );
                }
                let shape = dataset_shape(&file, &input.dataset)?;
                let spec = &self.spatial_3d;
                if spec.zoom > f64::from(settings.volume_max_zoom) {
                    return Err(format!(
                        "spatial_3d.zoom {} exceeds the runtime viewer.views.spatial_3d.max_zoom setting ({})",
                        spec.zoom, settings.volume_max_zoom
                    ));
                }
                let slice =
                    build_spatial_slice(&shape, spec, settings.pinned_default, "spatial_3d")?;
                let native_total = slice
                    .axes
                    .iter()
                    .flatten()
                    .try_fold(1u128, |total, &axis| {
                        let length = slice.ranges[axis][1] - slice.ranges[axis][0] + 1;
                        total.checked_mul(length as u128)
                    })
                    .ok_or("spatial_3d volume dimensions overflow")?;
                let resolution = volume_view_resolution(
                    spec.resolution_mode,
                    native_total,
                    spec.fixed_resolution,
                    settings.volume_preview_max_voxels,
                    settings.volume_preview_max_voxels_limit,
                );
                let encoding = spec.encoding.value_encoding();
                let quantiles = if spec.range.range_mode == FigureRangeMode::Quartile {
                    compute_quantiles(&file, &input.dataset, &settings, encoding, cancelled)?
                } else {
                    QuantileRanges::default()
                };
                apply_quartile_range_preference(&mut settings, &spec.range);
                let rotation = VolumeRotation::from_euler(
                    spec.yaw.to_radians() as f32,
                    spec.pitch.to_radians() as f32,
                    spec.roll.to_radians() as f32,
                );
                let request = FigureConsumerRequest::Spatial3d(Spatial3dFigureRequest {
                    selection: Selection {
                        file: 0,
                        path: input.dataset.clone(),
                    },
                    shape,
                    slice,
                    encoding,
                    resolution,
                    opacity: spec.opacity as f32,
                    rotation,
                    axis_corner: volume_projection_axis_corner(spec.projection),
                    zoom: spec.zoom as f32,
                    pan: [spec.pan[0] as f32, spec.pan[1] as f32],
                    color_mode: build_color_mode(&spec.range)?,
                    quantiles,
                    logarithmic: spec.range.logarithmic,
                    visibility: build_visibility(&spec.visibility, encoding),
                });
                (vec![file], request)
            }
            FigureRecipeKind::WorldMap => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("world_map recipes require inputs[main]")?;
                let spec = &self.world_map;
                if spec.zoom > f64::from(settings.map_max_zoom) {
                    return Err(format!(
                        "world_map.zoom {} exceeds the runtime viewer.views.world_map.max_zoom setting ({})",
                        spec.zoom, settings.map_max_zoom
                    ));
                }
                let view = GeoFigureView::Map {
                    auto_fit: spec.auto_fit,
                    center: [spec.center_longitude as f32, spec.center_latitude as f32],
                    zoom: spec.zoom as f32,
                    max_zoom: settings.map_max_zoom,
                };
                let pinned_default = settings.map_pinned_default;
                let (file, request) = build_geo_plan_common(
                    recipe_dir,
                    input,
                    &mut settings,
                    GeoPlanInput {
                        label: "world_map",
                        spec: &spec.geo,
                        default_pinned: pinned_default,
                        view,
                    },
                    cancelled,
                )?;
                (vec![file], FigureConsumerRequest::WorldMap(request))
            }
            FigureRecipeKind::Globe => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("globe recipes require inputs[main]")?;
                let spec = &self.globe;
                if spec.zoom < f64::from(settings.globe_zoom_min)
                    || spec.zoom > f64::from(settings.globe_zoom_max)
                {
                    return Err(format!(
                        "globe.zoom {} must be within the runtime viewer.views.globe range ({} to {})",
                        spec.zoom, settings.globe_zoom_min, settings.globe_zoom_max
                    ));
                }
                let view = GeoFigureView::Globe {
                    auto_fit: spec.auto_fit,
                    yaw: spec.yaw.to_radians() as f32,
                    pitch: spec.pitch.to_radians() as f32,
                    zoom: spec.zoom as f32,
                    zoom_min: settings.globe_zoom_min,
                    zoom_max: settings.globe_zoom_max,
                };
                let pinned_default = settings.globe_pinned_default;
                let (file, request) = build_geo_plan_common(
                    recipe_dir,
                    input,
                    &mut settings,
                    GeoPlanInput {
                        label: "globe",
                        spec: &spec.geo,
                        default_pinned: pinned_default,
                        view,
                    },
                    cancelled,
                )?;
                (vec![file], FigureConsumerRequest::Globe(request))
            }
        };
        Ok(FigureRecipePlan {
            files,
            request,
            settings,
            canvas,
            composition: self.composition.clone(),
        })
    }
}

pub(crate) fn compose_rendered_figure(
    rendered: &RenderedFigure,
    canvas: FigureCanvas,
    composition: &FigureCompositionSpec,
) -> Result<image::RgbaImage, String> {
    let to_rect = |rect: Option<[f32; 4]>| {
        rect.map(|[x0, y0, x1, y1]| [x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)])
    };
    let figure_rect =
        to_rect(rendered.geometry.plot).ok_or("The rendered figure did not produce a plot area")?;
    if !figure_rect.iter().all(|value| value.is_finite()) {
        return Err("The rendered figure plot geometry is not finite".into());
    }
    let legend_rect = to_rect(rendered.geometry.legend);
    if legend_rect.is_some_and(|rect| !rect.iter().all(|value| value.is_finite())) {
        return Err("The rendered figure legend geometry is not finite".into());
    }
    let request = FigureCompositionRequest {
        title: &composition.title,
        description: &composition.caption,
        white_background: composition.white_background,
        include_title: composition.include_title,
        figure_rect,
        legend_rect,
        display_size: canvas.logical_size(),
        panel_gap: PANEL_GAP,
    };
    compose_image(&request, &rendered.image)
}

pub(super) fn publish_recipe_file(path: &Path, contents: &str) -> Result<(), String> {
    let staged = StagedOutput::new(path, "recipe", "dip")
        .map_err(|error| format!("Could not stage recipe {}: {error}", display_path(path)))?;
    staged
        .write_bytes(contents.as_bytes())
        .map_err(|error| format!("Could not write recipe {}: {error}", display_path(path)))?;
    staged
        .publish_new(path)
        .map_err(|error| format!("Could not publish recipe {}: {error}", display_path(path)))
}

pub(super) fn recipe_dialog_path_from_input(
    input: &str,
    directory: &Path,
) -> Result<PathBuf, String> {
    let path = resolve_input_path(input, directory, "Enter a filename for the figure recipe.")?;
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .trim();
    if extension.is_empty() {
        Ok(path.with_extension("dip"))
    } else if extension.eq_ignore_ascii_case("dip") {
        Ok(path)
    } else {
        Err("Use a .dip filename for figure recipes.".into())
    }
}

pub(super) fn exported_recipe_filename(stem: &str, kind: &str) -> String {
    format!("h5jive-{stem}-{kind}-recipe.dip")
}

pub(super) fn recipe_output_name(path: &Path, format_extension: &str) -> String {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("figure-recipe");
    let extension = Path::new(stem)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "pdf") {
        stem.to_owned()
    } else {
        format!("{stem}.{format_extension}")
    }
}

pub(super) fn path_to_recipe_text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(|text| text.replace('\\', "/"))
        .ok_or_else(|| format!("Recipe path is not valid UTF-8: {}", display_path(path)))
}

pub(super) fn portable_recipe_path(target: &Path, base: &Path) -> Result<String, String> {
    let target = canonical_path(target);
    let base = canonical_path(base);
    if let Some(relative) = relative_path_between(&target, &base) {
        if relative.as_os_str().is_empty() {
            return Ok(".".into());
        }
        return path_to_recipe_text(&relative);
    }
    path_to_recipe_text(&target)
}

pub(super) fn relative_path_between(target: &Path, base: &Path) -> Option<PathBuf> {
    let target_components = target.components().collect::<Vec<_>>();
    let base_components = base.components().collect::<Vec<_>>();
    let mut common = 0;
    while common < target_components.len()
        && common < base_components.len()
        && target_components[common] == base_components[common]
    {
        common += 1;
    }
    if common == 0 {
        return None;
    }
    let mut relative = PathBuf::new();
    for component in &base_components[common..] {
        if matches!(component, Component::Normal(_)) {
            relative.push("..");
        } else {
            return None;
        }
    }
    for component in &target_components[common..] {
        relative.push(component.as_os_str());
    }
    Some(relative)
}
