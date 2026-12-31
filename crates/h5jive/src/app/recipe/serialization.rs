//! DIPL serialization for figure recipes.
use super::*;

pub(super) fn escape_dipl_string(value: &str) -> Result<String, String> {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if character.is_control() => {
                return Err("Recipe text contains an unsupported control character".into())
            }
            character => out.push(character),
        }
    }
    out.push('"');
    Ok(out)
}

pub(super) fn format_float(value: f64) -> Result<String, String> {
    if !value.is_finite() {
        return Err("Recipe values must be finite".into());
    }
    Ok(format!("{value:?}"))
}

pub(super) fn format_usize_array(values: &[usize]) -> String {
    let values = values
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{values}]")
}

pub(super) fn format_f64_array(values: &[f64]) -> Result<String, String> {
    let values = values
        .iter()
        .map(|value| format_float(*value))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    Ok(format!("[{values}]"))
}

pub(super) fn format_string_array(values: &[String]) -> Result<String, String> {
    let values = values
        .iter()
        .map(|value| escape_dipl_string(value))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    Ok(format!("[{values}]"))
}

pub(super) fn write_range(
    out: &mut String,
    indent: &str,
    name: &str,
    range: &FigureRangeSpec,
) -> Result<(), String> {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!(
        "{indent}  range_mode = {:?}\n",
        range.range_mode.key()
    ));
    out.push_str(&format!(
        "{indent}  range_source = {:?}\n",
        range.range_source.key()
    ));
    out.push_str(&format!(
        "{indent}  range_min = {}\n",
        format_float(range.range_min)?
    ));
    out.push_str(&format!(
        "{indent}  range_max = {}\n",
        format_float(range.range_max)?
    ));
    out.push_str(&format!(
        "{indent}  quartile_range = {:?}\n",
        range.quartile_range.key()
    ));
    out.push_str(&format!("{indent}  logarithmic = {}\n", range.logarithmic));
    Ok(())
}

pub(super) fn write_visibility(
    out: &mut String,
    indent: &str,
    name: &str,
    visibility: &FigureVisibilitySpec,
) {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!("{indent}  positive = {}\n", visibility.positive));
    out.push_str(&format!("{indent}  zero = {}\n", visibility.zero));
    out.push_str(&format!("{indent}  negative = {}\n", visibility.negative));
    out.push_str(&format!("{indent}  nan = {}\n", visibility.nan));
    out.push_str(&format!(
        "{indent}  positive_inf = {}\n",
        visibility.positive_inf
    ));
    out.push_str(&format!(
        "{indent}  negative_inf = {}\n",
        visibility.negative_inf
    ));
    out.push_str(&format!("{indent}  fill = {}\n", visibility.fill));
}

pub(super) fn write_viewport(
    out: &mut String,
    indent: &str,
    name: &str,
    viewport: &FigureViewportSpec,
) -> Result<(), String> {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!(
        "{indent}  limits = {}\n",
        format_f64_array(&viewport.limits)?
    ));
    out.push_str(&format!("{indent}  x_inverted = {}\n", viewport.x_inverted));
    out.push_str(&format!("{indent}  y_inverted = {}\n", viewport.y_inverted));
    Ok(())
}

pub(super) fn write_profile_viewport(
    out: &mut String,
    indent: &str,
    name: &str,
    viewport: &ProfileViewportSpec,
) -> Result<(), String> {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!(
        "{indent}  x_min = {}\n",
        format_float(viewport.x[0])?
    ));
    out.push_str(&format!(
        "{indent}  x_max = {}\n",
        format_float(viewport.x[1])?
    ));
    out.push_str(&format!(
        "{indent}  y_min = {}\n",
        format_float(viewport.y[0])?
    ));
    out.push_str(&format!(
        "{indent}  y_max = {}\n",
        format_float(viewport.y[1])?
    ));
    out.push_str(&format!("{indent}  x_inverted = {}\n", viewport.x_inverted));
    out.push_str(&format!(
        "{indent}  invert_value_axis = {}\n",
        viewport.invert_value_axis
    ));
    Ok(())
}

pub(super) fn write_heatmap_fields(out: &mut String, spec: &HeatmapRecipeSpec) {
    out.push_str(&format!("  row_axis = {}\n", spec.row_axis));
    out.push_str(&format!("  column_axis = {}\n", spec.column_axis));
    out.push_str(&format!(
        "  pinned = {}\n",
        format_usize_array(&spec.pinned)
    ));
    out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
    out.push_str(&format!("  grid = {}\n", format_usize_array(&spec.grid)));
}

pub(super) fn write_canvas(out: &mut String, canvas: &FigureCanvasSpec) {
    out.push_str("canvas\n");
    out.push_str(&format!("  width = {} px\n", canvas.width));
    out.push_str(&format!("  height = {} px\n", canvas.height));
    out.push_str(&format!("  pixel_ratio = {}\n", canvas.pixel_ratio));
}

pub(super) fn write_appearance(
    out: &mut String,
    appearance: &FigureAppearanceSpec,
) -> Result<(), String> {
    out.push_str("appearance\n");
    out.push_str("  gui\n");
    out.push_str(&format!("    base = {:?}\n", appearance.gui.base));
    out.push_str(&format!(
        "    rounding = {} px\n",
        format_float(f64::from(appearance.gui.rounding))?
    ));
    for (name, color) in [
        ("background", &appearance.gui.background),
        ("panel", &appearance.gui.panel),
        ("border", &appearance.gui.border),
        ("table_row_alt", &appearance.gui.table_row_alt),
        ("muted", &appearance.gui.muted),
        ("text", &appearance.gui.text),
        ("accent", &appearance.gui.accent),
        ("view_hover", &appearance.gui.view_hover),
        ("view_selected", &appearance.gui.view_selected),
    ] {
        out.push_str(&format!("    {name} = {}\n", escape_dipl_string(color)?));
    }
    out.push_str("  data\n");
    out.push_str(&format!("    colormap = {:?}\n", appearance.data.colormap));
    out.push_str(&format!(
        "    min_special_chroma = {}\n",
        format_float(f64::from(appearance.data.min_special_chroma))?
    ));
    for (name, color) in [
        ("nan", &appearance.data.nan),
        ("positive_inf", &appearance.data.positive_inf),
        ("negative_inf", &appearance.data.negative_inf),
        ("fill", &appearance.data.fill),
    ] {
        out.push_str(&format!("    {name} = {}\n", escape_dipl_string(color)?));
    }
    for (index, color) in appearance.data.series.iter().enumerate() {
        out.push_str(&format!(
            "    series_{} = {}\n",
            index + 1,
            escape_dipl_string(color)?
        ));
    }
    out.push_str("  labels\n");
    out.push_str(&format!(
        "    show_value_units = {}\n",
        appearance.labels.show_value_units
    ));
    out.push_str(&format!(
        "    show_axis_units = {}\n",
        appearance.labels.show_axis_units
    ));
    out.push_str(&format!(
        "    show_long_name = {}\n",
        appearance.labels.show_long_name
    ));
    out.push_str(&format!(
        "    display_decimals = {}\n",
        appearance.labels.display_decimals
    ));
    Ok(())
}

pub(super) fn write_composition(
    out: &mut String,
    composition: &FigureCompositionSpec,
) -> Result<(), String> {
    out.push_str("composition\n");
    out.push_str(&format!(
        "  title = {}\n",
        escape_dipl_string(&composition.title)?
    ));
    out.push_str(&format!(
        "  caption = {}\n",
        format_string_array(&composition.caption)?
    ));
    out.push_str(&format!(
        "  include_title = {}\n",
        composition.include_title
    ));
    out.push_str(&format!(
        "  white_background = {}\n",
        composition.white_background
    ));
    Ok(())
}

pub(super) fn write_heatmap_presentation_fields(
    out: &mut String,
    spec: &HeatmapRecipeSpec,
) -> Result<(), String> {
    write_viewport(out, "  ", "viewport", &spec.viewport)?;
    write_range(out, "  ", "range", &spec.range)?;
    write_visibility(out, "  ", "visibility", &spec.visibility);
    Ok(())
}

pub(super) fn write_geo_common_fields(
    out: &mut String,
    spec: &GeoRecipeSpec,
) -> Result<(), String> {
    out.push_str(&format!("  time = {}\n", spec.time));
    out.push_str(&format!("  pinned = {}\n", spec.pinned));
    out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
    out.push_str(&format!(
        "  resolution_mode = {:?}\n",
        resolution_mode_key(spec.resolution_mode)
    ));
    out.push_str(&format!(
        "  fixed_resolution = {} %\n",
        spec.fixed_resolution
    ));
    out.push_str(&format!("  pixel_style = {:?}\n", spec.pixel_style.key()));
    out.push_str(&format!(
        "  scan_filter = {:?}\n",
        scan_filter_key(spec.scan_filter)
    ));
    out.push_str(&format!("  opacity = {}\n", format_float(spec.opacity)?));
    out.push_str(&format!("  show_pics = {}\n", spec.show_pics));
    out.push_str(&format!("  grid_labels = {}\n", spec.grid_labels));
    out.push_str(&format!("  auto_fit = {}\n", spec.auto_fit));
    Ok(())
}

pub(super) fn write_geo_presentation_fields(
    out: &mut String,
    spec: &GeoRecipeSpec,
) -> Result<(), String> {
    out.push_str(&format!("  zoom = {}\n", format_float(spec.zoom)?));
    write_range(out, "  ", "range", &spec.range)?;
    write_visibility(out, "  ", "visibility", &spec.visibility);
    Ok(())
}

impl FigureRecipe {
    pub(crate) fn to_dipl(&self) -> Result<String, String> {
        self.validate()?;
        let mut out = String::new();
        out.push_str(&format!("format = {:?}\n", self.format));
        out.push_str(&format!("version = {}\n", self.version));
        out.push_str(&format!("kind = {:?}\n", self.kind.key()));
        out.push_str(&format!(
            "application_version = {}\n",
            escape_dipl_string(&self.application_version)?
        ));
        out.push_str(&format!("output = {}\n", escape_dipl_string(&self.output)?));
        for (id, input) in &self.inputs {
            out.push_str(&format!("inputs[{id}]\n"));
            out.push_str(&format!("  path = {}\n", escape_dipl_string(&input.path)?));
            out.push_str(&format!(
                "  dataset = {}\n",
                escape_dipl_string(&input.dataset)?
            ));
        }
        write_canvas(&mut out, &self.canvas);
        write_appearance(&mut out, &self.appearance)?;
        write_composition(&mut out, &self.composition)?;

        match self.kind {
            FigureRecipeKind::Scalar2d => {
                let spec = &self.scalar_2d;
                out.push_str("scalar_2d\n");
                write_heatmap_fields(&mut out, &spec.heatmap);
                out.push_str(&format!("  range_scan = {:?}\n", spec.range_scan.key()));
                write_heatmap_presentation_fields(&mut out, &spec.heatmap)?;
            }
            FigureRecipeKind::Rgb => {
                let spec = &self.rgb;
                out.push_str("rgb\n");
                out.push_str(&format!(
                    "  bounds = {}\n",
                    format_usize_array(&spec.bounds)
                ));
                out.push_str(&format!("  grid = {}\n", format_usize_array(&spec.grid)));
                out.push_str(&format!(
                    "  stretch = {:?}\n",
                    RgbStretchPreference::key(spec.display.stretch)
                ));
                out.push_str(&format!(
                    "  lower_percentile = {} %\n",
                    format_float(spec.display.lower_percentile)?
                ));
                out.push_str(&format!(
                    "  upper_percentile = {} %\n",
                    format_float(spec.display.upper_percentile)?
                ));
                out.push_str(&format!(
                    "  fixed_lower = {}\n",
                    format_float(spec.display.fixed_lower)?
                ));
                out.push_str(&format!(
                    "  fixed_upper = {}\n",
                    format_float(spec.display.fixed_upper)?
                ));
                out.push_str(&format!(
                    "  transfer = {:?}\n",
                    RgbTransfer::key(spec.display.transfer)
                ));
                out.push_str(&format!(
                    "  gamma = {}\n",
                    format_float(spec.display.gamma)?
                ));
                out.push_str(&format!(
                    "  stretch_sample_budget = {}\n",
                    spec.stretch_sample_budget
                ));
                out.push_str(&format!("  show_missing = {}\n", spec.show_missing));
                write_viewport(&mut out, "  ", "viewport", &spec.viewport)?;
            }
            FigureRecipeKind::ValueComparison => {
                let spec = &self.value_comparison;
                out.push_str("value_comparison\n");
                out.push_str(&format!("  mode = {:?}\n", spec.mode.key()));
                out.push_str(&format!(
                    "  operation = {:?}\n",
                    match spec.operation {
                        ValueComparisonOperation::Difference => "difference",
                        ValueComparisonOperation::Ratio => "ratio",
                    }
                ));
                write_heatmap_fields(&mut out, &spec.heatmap);
                write_heatmap_presentation_fields(&mut out, &spec.heatmap)?;
            }
            FigureRecipeKind::Plot1d => write_plot_spec(&mut out, &self.plot_1d),
            FigureRecipeKind::Profile1d => {
                let spec = &self.profile_1d;
                out.push_str("profile_1d\n");
                out.push_str(&format!("  x_axis = {}\n", spec.x_axis));
                out.push_str(&format!(
                    "  y_axis = {}\n",
                    spec.y_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!(
                    "  pinned = {}\n",
                    format_usize_array(&spec.pinned)
                ));
                out.push_str(&format!(
                    "  y_indexes = {}\n",
                    escape_dipl_string(&spec.y_indexes)?
                ));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!(
                    "  resolution_mode = {:?}\n",
                    resolution_mode_key(spec.resolution_mode)
                ));
                out.push_str(&format!(
                    "  fixed_resolution = {} %\n",
                    spec.fixed_resolution
                ));
                out.push_str(&format!("  logarithmic = {}\n", spec.logarithmic));
                write_profile_viewport(&mut out, "  ", "viewport", &spec.viewport)?;
            }
            FigureRecipeKind::Spatial3d => {
                let spec = &self.spatial_3d;
                out.push_str("spatial_3d\n");
                out.push_str(&format!("  x_axis = {}\n", spec.x_axis));
                out.push_str(&format!(
                    "  y_axis = {}\n",
                    spec.y_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!(
                    "  z_axis = {}\n",
                    spec.z_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!(
                    "  hidden_axis = {}\n",
                    spec.hidden_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!("  pinned = {}\n", spec.pinned));
                out.push_str(&format!(
                    "  crop_start = {}\n",
                    format_usize_array(&spec.crop_start)
                ));
                out.push_str(&format!(
                    "  crop_end = {}\n",
                    format_usize_array(&spec.crop_end)
                ));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!(
                    "  resolution_mode = {:?}\n",
                    resolution_mode_key(spec.resolution_mode)
                ));
                out.push_str(&format!(
                    "  fixed_resolution = {} %\n",
                    spec.fixed_resolution
                ));
                out.push_str(&format!("  opacity = {}\n", format_float(spec.opacity)?));
                out.push_str(&format!(
                    "  projection = {:?}\n",
                    projection_key(spec.projection)
                ));
                out.push_str(&format!("  yaw = {} deg\n", format_float(spec.yaw)?));
                out.push_str(&format!("  pitch = {} deg\n", format_float(spec.pitch)?));
                out.push_str(&format!("  roll = {} deg\n", format_float(spec.roll)?));
                out.push_str(&format!("  zoom = {}\n", format_float(spec.zoom)?));
                out.push_str(&format!("  pan_x = {}\n", format_float(spec.pan[0])?));
                out.push_str(&format!("  pan_y = {}\n", format_float(spec.pan[1])?));
                write_range(&mut out, "  ", "range", &spec.range)?;
                write_visibility(&mut out, "  ", "visibility", &spec.visibility);
            }
            FigureRecipeKind::WorldMap => {
                let spec = &self.world_map;
                out.push_str("world_map\n");
                write_geo_common_fields(&mut out, &spec.geo)?;
                out.push_str(&format!(
                    "  center_longitude = {} deg\n",
                    format_float(spec.center_longitude)?
                ));
                out.push_str(&format!(
                    "  center_latitude = {} deg\n",
                    format_float(spec.center_latitude)?
                ));
                write_geo_presentation_fields(&mut out, &spec.geo)?;
            }
            FigureRecipeKind::Globe => {
                let spec = &self.globe;
                out.push_str("globe\n");
                write_geo_common_fields(&mut out, &spec.geo)?;
                out.push_str(&format!("  yaw = {} deg\n", format_float(spec.yaw)?));
                out.push_str(&format!("  pitch = {} deg\n", format_float(spec.pitch)?));
                write_geo_presentation_fields(&mut out, &spec.geo)?;
            }
        }
        Ok(out)
    }
}

fn write_plot_spec(out: &mut String, s: &PlotSpec) {
    out.push_str("plot_1d\n");
    out.push_str(&format!(
        "  mapping = {:?}\n  x_mode = {:?}\n",
        s.mapping.key(),
        s.x_mode.key()
    ));
    out.push_str(&format!(
        "  whole_dataset = {}\n  axis = {}\n  pinned = {}\n",
        s.whole_dataset,
        s.axis,
        format_usize_array(&s.pinned)
    ));
    out.push_str(&format!(
        "  coordinate_pairing = {}\n  encoding = {:?}\n",
        s.coordinate_pairing,
        if s.encoding == ValueEncoding::Physical {
            "physical"
        } else {
            "stored"
        }
    ));
    out.push_str(&format!(
        "  point_budget = {}\n  bins = {}\n",
        s.point_budget, s.bins
    ));
    out.push_str(&format!(
        "  histogram_range = {:?}\n",
        s.histogram_range.map(Vec::from).unwrap_or_default()
    ));
    out.push_str(&format!(
        "  normalization = {:?}\n  logarithmic_x = {}\n  logarithmic_y = {}\n",
        s.normalization.key(),
        s.logarithmic_x,
        s.logarithmic_y
    ));
    out.push_str(&format!(
        "  horizontal = {}\n  bar_width = {:?}\n",
        s.horizontal, s.bar_width
    ));
    out.push_str(&format!(
        "  marker_radius = {:?} px\n  line_width = {:?} px\n",
        s.marker_radius, s.line_width
    ));
    out.push_str(&format!(
        "  limits = {:?}\n",
        s.limits.map(Vec::from).unwrap_or_default()
    ));
}
