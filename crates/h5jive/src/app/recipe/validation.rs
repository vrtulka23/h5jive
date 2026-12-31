//! Figure recipe contract validation.
use super::*;

pub(super) fn validate_canvas(canvas: &FigureCanvasSpec) -> Result<(), String> {
    if canvas.width < 180 || canvas.height < 150 {
        return Err("Figure canvas is below the minimum supported size (180 x 150 px)".into());
    }
    if canvas.width > 8192 || canvas.height > 8192 {
        return Err("Figure canvas exceeds the supported 8192 px dimension limit".into());
    }
    if !(1..=4).contains(&canvas.pixel_ratio) {
        return Err("Figure canvas pixel_ratio must be between 1 and 4".into());
    }
    let pixels =
        u64::from(canvas.width) * u64::from(canvas.height) * u64::from(canvas.pixel_ratio).pow(2);
    if pixels > MAX_RECIPE_FRAMEBUFFER_PIXELS {
        return Err("Figure canvas exceeds the 64-megapixel framebuffer safety limit".into());
    }
    Ok(())
}

pub(super) fn validate_output(output: &str) -> Result<(), String> {
    if output.trim().is_empty() {
        return Ok(());
    }
    let extension = Path::new(output)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "pdf") {
        Ok(())
    } else {
        Err(format!(
            "figure.output must use a .png, .jpg, .jpeg, or .pdf extension; found {output:?}"
        ))
    }
}

pub(super) fn validate_hex_color(value: &str, label: &str) -> Result<[f32; 4], String> {
    parse_hex_color(value).map_err(|error| format!("{label}: {error}"))
}

pub(super) fn canonical_recipe_colormap(value: &str) -> Result<ColormapPreset, String> {
    let preset = ColormapPreset::from_key(value)
        .ok_or_else(|| format!("Unsupported recipe data colormap: {value}"))?;
    if preset == ColormapPreset::Theme || preset.key() != value {
        return Err(format!(
            "appearance.data.colormap must be a concrete colormap (viridis, plasma, cividis, rdbu, spectral, or greys); found {value:?}"
        ));
    }
    Ok(preset)
}

pub(super) fn validate_appearance(appearance: &FigureAppearanceSpec) -> Result<(), String> {
    let gui = &appearance.gui;
    if !matches!(gui.base.as_str(), "dark" | "light" | "classic") {
        return Err(format!(
            "appearance.gui.base must be dark, light, or classic; found {:?}",
            gui.base
        ));
    }
    if !gui.rounding.is_finite() || !(0.0..=16.0).contains(&gui.rounding) {
        return Err("appearance.gui.rounding must be between 0 and 16 px".into());
    }
    validate_hex_color(&gui.background, "appearance.gui.background")?;
    validate_hex_color(&gui.panel, "appearance.gui.panel")?;
    validate_hex_color(&gui.border, "appearance.gui.border")?;
    validate_hex_color(&gui.table_row_alt, "appearance.gui.table_row_alt")?;
    validate_hex_color(&gui.muted, "appearance.gui.muted")?;
    validate_hex_color(&gui.text, "appearance.gui.text")?;
    validate_hex_color(&gui.accent, "appearance.gui.accent")?;
    validate_hex_color(&gui.view_hover, "appearance.gui.view_hover")?;
    validate_hex_color(&gui.view_selected, "appearance.gui.view_selected")?;

    let data = &appearance.data;
    let colormap = canonical_recipe_colormap(&data.colormap)?;
    if !data.min_special_chroma.is_finite() || !(20.0..=100.0).contains(&data.min_special_chroma) {
        return Err("appearance.data.min_special_chroma must be between 20 and 100".into());
    }
    let nan = validate_hex_color(&data.nan, "appearance.data.nan")?;
    let positive_inf = validate_hex_color(&data.positive_inf, "appearance.data.positive_inf")?;
    let negative_inf = validate_hex_color(&data.negative_inf, "appearance.data.negative_inf")?;
    let fill = validate_hex_color(&data.fill, "appearance.data.fill")?;
    let series = data
        .series
        .iter()
        .enumerate()
        .map(|(index, color)| {
            validate_hex_color(color, &format!("appearance.data.series_{}", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let profile = DataColorProfile {
        min_special_chroma: data.min_special_chroma,
        name: "figure recipe".into(),
        colormap,
        series: series.try_into().expect("six series colors were validated"),
        nan,
        positive_inf,
        negative_inf,
        fill,
    };
    validate_data_color_profile(&profile).map_err(|error| format!("appearance.data: {error}"))?;

    if appearance.labels.display_decimals > 10 {
        return Err("appearance.labels.display_decimals must be between 0 and 10".into());
    }
    Ok(())
}

pub(super) fn validate_inputs(
    kind: FigureRecipeKind,
    inputs: &BTreeMap<String, FigureInput>,
) -> Result<(), String> {
    let required: &[&str] = match kind {
        FigureRecipeKind::Scalar2d
        | FigureRecipeKind::Rgb
        | FigureRecipeKind::Profile1d
        | FigureRecipeKind::Plot1d
        | FigureRecipeKind::Spatial3d
        | FigureRecipeKind::WorldMap
        | FigureRecipeKind::Globe => &["main"],
        FigureRecipeKind::ValueComparison => &["left", "right"],
    };
    for id in inputs.keys() {
        if !required.contains(&id.as_str()) && !(kind == FigureRecipeKind::Plot1d && id == "x") {
            return Err(format!(
                "figure.inputs contains unsupported input id {id:?} for kind {}",
                kind.key()
            ));
        }
    }
    for id in required {
        if !inputs.contains_key(*id) {
            return Err(format!(
                "figure.inputs requires {id:?} for kind {}",
                kind.key()
            ));
        }
    }
    for (id, input) in inputs {
        if input.path.trim().is_empty() {
            return Err(format!("figure.inputs[{id}].path must not be empty"));
        }
        if !input.dataset.starts_with('/') || input.dataset.len() < 2 {
            return Err(format!(
                "figure.inputs[{id}].dataset must be an object path beginning with /"
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_grid_values(
    grid: &[usize],
    label: &str,
    max_cells: usize,
) -> Result<(), String> {
    if grid.is_empty() {
        return Ok(());
    }
    if grid.len() != 2 {
        return Err(format!("{label} must be empty or contain [rows, columns]"));
    }
    if grid[0] == 0 || grid[1] == 0 {
        return Err(format!("{label} entries must be positive"));
    }
    let cells = grid[0]
        .checked_mul(grid[1])
        .ok_or_else(|| format!("{label} overflows the sampling budget"))?;
    if cells > max_cells {
        return Err(format!(
            "{label} requests {cells} samples, above the supported budget of {max_cells}"
        ));
    }
    Ok(())
}

pub(super) fn validate_range_spec(range: &FigureRangeSpec, label: &str) -> Result<(), String> {
    if !range.range_min.is_finite() || !range.range_max.is_finite() {
        return Err(format!("{label} range limits must be finite"));
    }
    if range.range_min >= range.range_max {
        return Err(format!("{label}.range_min must be smaller than range_max"));
    }
    match (range.range_mode, range.range_source) {
        (FigureRangeMode::Custom, FigureRangeSource::Frozen)
        | (FigureRangeMode::Auto | FigureRangeMode::Quartile, FigureRangeSource::Recomputed) => {}
        (FigureRangeMode::Custom, FigureRangeSource::Recomputed) => {
            return Err(format!(
                "{label}.range_mode = custom requires range_source = frozen"
            ))
        }
        (_, FigureRangeSource::Frozen) => {
            return Err(format!(
                "{label}.range_source = frozen requires range_mode = custom"
            ))
        }
    }
    if range.range_mode == FigureRangeMode::Custom && range.logarithmic && range.range_min <= 0.0 {
        return Err(format!(
            "{label} custom limits must be positive for a logarithmic scale"
        ));
    }
    Ok(())
}

pub(super) fn validate_viewport_spec(
    viewport: &FigureViewportSpec,
    label: &str,
) -> Result<(), String> {
    if viewport.limits.is_empty() {
        return Ok(());
    }
    if viewport.limits.len() != 4 {
        return Err(format!(
            "{label}.limits must be empty or [xmin, xmax, ymin, ymax]"
        ));
    }
    if !viewport.limits.iter().all(|value| value.is_finite()) {
        return Err(format!("{label}.limits must be finite"));
    }
    if viewport.limits[0] >= viewport.limits[1] || viewport.limits[2] >= viewport.limits[3] {
        return Err(format!(
            "{label}.limits require xmin < xmax and ymin < ymax"
        ));
    }
    Ok(())
}

pub(super) fn validate_rgb_spec(spec: &RgbRecipeSpec) -> Result<(), String> {
    if spec.bounds.len() != 4 && !spec.bounds.is_empty() {
        return Err("rgb.bounds must be empty or [r0, r1, c0, c1]".into());
    }
    if !spec.bounds.is_empty()
        && (spec.bounds[0] >= spec.bounds[1] || spec.bounds[2] >= spec.bounds[3])
    {
        return Err("rgb.bounds require r0 < r1 and c0 < c1".into());
    }
    validate_grid_values(&spec.grid, "rgb.grid", super::compiled_slice_max_cells())?;
    spec.display.validate().map_err(|error| match error {
        RgbDisplayValidationError::Percentiles => {
            "rgb percentiles must satisfy 0 % <= lower < upper <= 100 %"
        }
        RgbDisplayValidationError::FixedRange => {
            "rgb.fixed_lower must be finite and smaller than fixed_upper"
        }
        RgbDisplayValidationError::Gamma => "rgb.gamma must be between 0.1 and 5.0",
    })?;
    if spec.stretch_sample_budget < 256 {
        return Err("rgb.stretch_sample_budget must be at least 256".into());
    }
    validate_viewport_spec(&spec.viewport, "rgb.viewport")
}

pub(super) fn validate_heatmap_spec(spec: &HeatmapRecipeSpec, label: &str) -> Result<(), String> {
    if spec.row_axis == spec.column_axis {
        return Err(format!("{label}.row_axis and column_axis must differ"));
    }
    validate_grid_values(
        &spec.grid,
        &format!("{label}.grid"),
        super::compiled_slice_max_cells(),
    )?;
    validate_range_spec(&spec.range, label)?;
    validate_viewport_spec(&spec.viewport, &format!("{label}.viewport"))
}

pub(super) fn validate_profile_viewport_spec(
    viewport: &ProfileViewportSpec,
    label: &str,
) -> Result<(), String> {
    for (axis, range) in [("x", viewport.x), ("y", viewport.y)] {
        if !range.iter().all(|value| value.is_finite()) {
            return Err(format!("{label} {axis}_min and {axis}_max must be finite"));
        }
        if range[0] < 0.0 || range[1] > 1.0 || range[0] >= range[1] {
            return Err(format!(
                "{label} requires 0 <= {axis}_min < {axis}_max <= 1"
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_profile_spec(spec: &Profile1dRecipeSpec) -> Result<(), String> {
    if spec.y_axis == Some(spec.x_axis) {
        return Err("profile_1d.x_axis and y_axis must differ".into());
    }
    if spec.y_axis.is_some() {
        if spec.y_indexes.trim().is_empty() {
            return Err(
                "profile_1d.y_indexes must list one or more indexes when y_axis is set".into(),
            );
        }
        let mut indexes = Vec::new();
        for part in spec.y_indexes.split(',') {
            let text = part.trim();
            let index: usize = text
                .parse()
                .map_err(|_| format!("profile_1d.y_indexes contains an invalid index: {text}"))?;
            if !indexes.contains(&index) {
                indexes.push(index);
            }
        }
        if indexes.len() > 16 {
            return Err("profile_1d.y_indexes accepts at most 16 indexes".into());
        }
    }
    if !(1..=100).contains(&spec.fixed_resolution) {
        return Err("profile_1d.fixed_resolution must be between 1 % and 100 %".into());
    }
    validate_profile_viewport_spec(&spec.viewport, "profile_1d.viewport")
}

pub(super) fn validate_spatial_spec(spec: &Spatial3dRecipeSpec) -> Result<(), String> {
    let mut axes = vec![Some(spec.x_axis), spec.y_axis, spec.z_axis];
    axes.push(spec.hidden_axis);
    let present = axes.into_iter().flatten().collect::<Vec<_>>();
    for (index, axis) in present.iter().enumerate() {
        if present[index + 1..].contains(axis) {
            return Err(format!(
                "spatial_3d axes must be distinct; dimension {axis} is listed more than once"
            ));
        }
    }
    if spec.crop_start.len() != spec.crop_end.len()
        && !(spec.crop_start.is_empty() || spec.crop_end.is_empty())
    {
        return Err("spatial_3d.crop_start and crop_end must have the same length".into());
    }
    if !(1..=100).contains(&spec.fixed_resolution) {
        return Err("spatial_3d.fixed_resolution must be between 1 % and 100 %".into());
    }
    if !spec.opacity.is_finite() || !(0.0..=1.0).contains(&spec.opacity) {
        return Err("spatial_3d.opacity must be between 0 and 1".into());
    }
    if ![
        spec.yaw,
        spec.pitch,
        spec.roll,
        spec.zoom,
        spec.pan[0],
        spec.pan[1],
    ]
    .into_iter()
    .all(f64::is_finite)
    {
        return Err("spatial_3d camera values must be finite".into());
    }
    if !(0.35..=128.0).contains(&spec.zoom) {
        return Err("spatial_3d.zoom must be between 0.35 and 128".into());
    }
    if spec.pinned < -1 {
        return Err("spatial_3d.pinned must be -1 or a nonnegative index".into());
    }
    validate_range_spec(&spec.range, "spatial_3d")
}

pub(super) fn validate_geo_common(spec: &GeoRecipeSpec, label: &str) -> Result<(), String> {
    if spec.time < -1 {
        return Err(format!("{label}.time must be -1 or a nonnegative index"));
    }
    if spec.pinned < -1 {
        return Err(format!("{label}.pinned must be -1 or a nonnegative index"));
    }
    if !(1..=100).contains(&spec.fixed_resolution) {
        return Err(format!(
            "{label}.fixed_resolution must be between 1 % and 100 %"
        ));
    }
    if !spec.opacity.is_finite() || !(0.0..=1.0).contains(&spec.opacity) {
        return Err(format!("{label}.opacity must be between 0 and 1"));
    }
    Ok(())
}

pub(super) fn validate_world_map_spec(spec: &WorldMapRecipeSpec) -> Result<(), String> {
    validate_geo_common(&spec.geo, "world_map")?;
    if ![spec.center_longitude, spec.center_latitude, spec.zoom]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err("world_map view values must be finite".into());
    }
    if !(-180.0..=180.0).contains(&spec.center_longitude) {
        return Err("world_map.center_longitude must be between -180 and 180 degrees".into());
    }
    if !(-90.0..=90.0).contains(&spec.center_latitude) {
        return Err("world_map.center_latitude must be between -90 and 90 degrees".into());
    }
    if spec.zoom < 1.0 {
        return Err("world_map.zoom must be at least 1.0".into());
    }
    validate_range_spec(&spec.range, "world_map")
}

pub(super) fn validate_globe_spec(spec: &GlobeRecipeSpec) -> Result<(), String> {
    validate_geo_common(&spec.geo, "globe")?;
    if ![spec.yaw, spec.pitch, spec.zoom]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err("globe camera values must be finite".into());
    }
    if spec.zoom <= 0.0 {
        return Err("globe.zoom must be positive".into());
    }
    validate_range_spec(&spec.range, "globe")
}

impl FigureRecipe {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.format != RECIPE_FORMAT {
            return Err(format!(
                "Unsupported figure recipe format {:?}; expected {RECIPE_FORMAT:?}",
                self.format
            ));
        }
        if self.version != RECIPE_VERSION {
            return Err(format!(
                    "Unsupported figure recipe version {}; this H5Jive build supports version {RECIPE_VERSION}",
                    self.version
                ));
        }
        validate_output(&self.output)?;
        validate_canvas(&self.canvas)?;
        validate_appearance(&self.appearance)?;
        validate_inputs(self.kind, &self.inputs)?;
        match self.kind {
            FigureRecipeKind::Scalar2d => {
                validate_heatmap_spec(&self.scalar_2d.heatmap, "scalar_2d")
            }
            FigureRecipeKind::Rgb => validate_rgb_spec(&self.rgb),
            FigureRecipeKind::ValueComparison => {
                validate_heatmap_spec(&self.value_comparison.heatmap, "value_comparison")
            }
            FigureRecipeKind::Plot1d => {
                self.plot_1d.validate()?;
                if self.plot_1d.x_mode == PlotXMode::Dataset
                    && self.plot_1d.mapping != PlotMapping::Histogram
                {
                    let x = self
                        .inputs
                        .get("x")
                        .ok_or("plot_1d dataset X mode requires inputs[x]")?;
                    if x.path.trim().is_empty()
                        || !x.dataset.starts_with('/')
                        || x.dataset.len() < 2
                    {
                        return Err("Invalid plot X input".into());
                    }
                }
                Ok(())
            }
            FigureRecipeKind::Profile1d => validate_profile_spec(&self.profile_1d),
            FigureRecipeKind::Spatial3d => validate_spatial_spec(&self.spatial_3d),
            FigureRecipeKind::WorldMap => validate_world_map_spec(&self.world_map),
            FigureRecipeKind::Globe => validate_globe_spec(&self.globe),
        }
    }
}
