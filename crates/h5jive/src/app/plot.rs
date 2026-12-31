//! Windowless `h5jive plot` command for versioned DIPL figure recipes.
use super::*;
use crate::app::figure_consumer::{prepare_figure, render_figure_with_deadline, FigureCanvas};
use crate::app::recipe::{
    compose_rendered_figure, projection_key, resolution_mode_key, resolve_recipe_input_path,
    scan_filter_key, FigureRecipe, FigureRecipeKind,
};
use crate::rendering::figure::ExportFormat;
use scinumtools3::puq::Quantity;
use std::path::Path;
use std::time::{Duration, Instant};

const USAGE: &str = "Usage: h5jive plot RECIPE [--output PATH] [--timeout DURATION]

Render a versioned H5Jive DIPL figure recipe without opening a window.

Arguments:
  RECIPE               Path to a .dip figure recipe

Options:
  --output PATH        Output file with a .png, .jpg, .jpeg, or .pdf extension.
                       Defaults to the recipe output, resolved from the recipe directory.
  --timeout DURATION   Maximum time for data preparation, offscreen rendering, and
                       output encoding, as a PUQ time quantity from 1 s to 3600 s.
  -h, --help           Show this help.";

#[derive(Debug)]
pub(crate) struct PlotError {
    pub(crate) code: i32,
    pub(crate) message: String,
}

impl PlotError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: message.into(),
        }
    }

    fn failure(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct PlotArgs {
    recipe: PathBuf,
    output: Option<String>,
    timeout: Option<String>,
}

#[derive(Debug)]
enum ParsedPlot {
    Help,
    Run(PlotArgs),
}

pub(crate) fn run(args: &[String]) -> Result<(), PlotError> {
    let started = Instant::now();
    let parsed = parse_args(args)?;
    let args = match parsed {
        ParsedPlot::Help => {
            println!("{USAGE}");
            return Ok(());
        }
        ParsedPlot::Run(args) => args,
    };
    let recipe_path = canonical_path(&args.recipe);
    let recipe = FigureRecipe::parse_file(&recipe_path).map_err(PlotError::failure)?;
    let settings = Settings::for_recipe().map_err(|error| {
        PlotError::failure(format!("Could not load runtime plot settings: {error}"))
    })?;
    let timeout = match args.timeout.as_deref() {
        Some(value) => parse_timeout(value)?,
        None => settings.figure_plot_timeout,
    };
    let output_text = match args.output.as_deref() {
        Some(output) => output.to_owned(),
        None if recipe.output.trim().is_empty() => {
            return Err(PlotError::usage(
                "The recipe does not define an output path; pass --output PATH.",
            ));
        }
        None => recipe.output.clone(),
    };
    let output_base = if args.output.is_some() || Path::new(&output_text).is_absolute() {
        PathBuf::from(&output_text)
    } else {
        let recipe_dir = recipe_path.parent().unwrap_or_else(|| Path::new("."));
        recipe_dir.join(&output_text)
    };
    let (output_path, format) = resolve_output_path(
        &output_base,
        &settings.figure_export_format,
        args.output.is_some(),
    )?;
    validate_output_destination(&output_path)?;

    let deadline = Instant::now() + timeout;
    let cancelled = || Instant::now() >= deadline;
    let recipe_dir = recipe_path.parent().unwrap_or_else(|| Path::new("."));
    let plan = recipe
        .build_plan_with_settings(recipe_dir, settings, &cancelled)
        .map_err(|error| finish_error(error, &cancelled, timeout))?;
    for line in summary_lines(
        &recipe,
        &recipe_path,
        recipe_dir,
        &output_path,
        format,
        plan.canvas,
        timeout,
    ) {
        println!("{line}");
    }
    let prepared = prepare_figure(&plan.request, &plan.files, &cancelled)
        .map_err(|error| finish_error(error, &cancelled, timeout))?;
    let rendered = render_figure_with_deadline(
        &prepared,
        &plan.settings,
        plan.canvas,
        &cancelled,
        Some(deadline),
    )
    .map_err(|error| render_error(error, &cancelled, timeout))?;
    let image = compose_rendered_figure(&rendered, plan.canvas, &plan.composition)
        .map_err(|error| finish_error(error, &cancelled, timeout))?;
    if cancelled() {
        return Err(timeout_error(timeout));
    }
    let width = image.width();
    let height = image.height();
    publish_export_image(&output_path, format, image)
        .map_err(|error| PlotError::failure(format!("Could not save figure: {error}")))?;
    println!(
        "{}",
        saved_message(
            &output_path,
            recipe.kind.key(),
            format,
            width,
            height,
            started.elapsed()
        )
    );
    Ok(())
}

fn saved_message(
    path: &Path,
    kind: &str,
    format: ExportFormat,
    width: u32,
    height: u32,
    elapsed: Duration,
) -> String {
    format!(
        "Saved {} ({}, {}, {}x{} px, {:.2} s)",
        display_path(path),
        kind,
        ExportFormat::LABELS[format.index()],
        width,
        height,
        elapsed.as_secs_f64()
    )
}

fn summary_lines(
    recipe: &FigureRecipe,
    recipe_path: &Path,
    recipe_dir: &Path,
    output_path: &Path,
    format: ExportFormat,
    canvas: FigureCanvas,
    timeout: Duration,
) -> Vec<String> {
    let mut lines = Vec::with_capacity(16);
    lines.push(format!("H5Jive plot: {}", recipe.kind.key()));
    lines.push(format!("  Recipe: {}", display_path(recipe_path)));
    lines.push("  Inputs:".to_owned());
    for (label, input) in &recipe.inputs {
        let path = resolve_recipe_input_path(recipe_dir, &input.path)
            .map(|path| display_path(&path))
            .unwrap_or_else(|_| input.path.clone());
        lines.push(format!("    {label}: {path}  dataset {}", input.dataset));
    }
    lines.push(format!(
        "  Output: {} ({}, {}x{} px, pixel ratio {})",
        display_path(output_path),
        format.label(),
        canvas.width,
        canvas.height,
        canvas.pixel_ratio
    ));
    lines.push("  Settings:".to_owned());
    lines.push(format!(
        "    appearance: gui {}, colormap {}",
        recipe.appearance.gui.base, recipe.appearance.data.colormap
    ));
    if let Some(encoding) = recipe_encoding_text(recipe) {
        lines.push(format!("    encoding: {encoding}"));
    }
    if let Some(resolution) = recipe_resolution_text(recipe) {
        lines.push(format!("    resolution: {resolution}"));
    }
    if let Some(range) = recipe_range_text(recipe) {
        lines.push(format!("    range: {range}"));
    }
    if let Some(view) = recipe_view_text(recipe) {
        lines.push(format!("    view: {view}"));
    }
    let labels = &recipe.appearance.labels;
    lines.push(format!(
        "    labels: decimals {}, value units {}, axis units {}, long name {}",
        labels.display_decimals,
        on_off(labels.show_value_units),
        on_off(labels.show_axis_units),
        on_off(labels.show_long_name)
    ));
    let mut composition_parts = vec![
        format!("title {}", on_off(recipe.composition.include_title)),
        format!(
            "white background {}",
            on_off(recipe.composition.white_background)
        ),
    ];
    if !recipe.composition.caption.is_empty() {
        composition_parts.push(format!("captions {}", recipe.composition.caption.len()));
    }
    lines.push(format!("    composition: {}", composition_parts.join(", ")));
    lines.push(format!("    timeout: {}", duration_text(timeout)));
    lines
}

fn recipe_encoding_text(recipe: &FigureRecipe) -> Option<&'static str> {
    match recipe.kind {
        FigureRecipeKind::Scalar2d => Some(recipe.scalar_2d.encoding.key()),
        FigureRecipeKind::Rgb => None,
        FigureRecipeKind::ValueComparison => Some(recipe.value_comparison.encoding.key()),
        FigureRecipeKind::Profile1d => Some(recipe.profile_1d.encoding.key()),
        FigureRecipeKind::Plot1d => Some(
            if recipe.plot_1d.encoding == h5jive_data::ValueEncoding::Physical {
                "physical"
            } else {
                "stored"
            },
        ),
        FigureRecipeKind::Spatial3d => Some(recipe.spatial_3d.encoding.key()),
        FigureRecipeKind::WorldMap => Some(recipe.world_map.encoding.key()),
        FigureRecipeKind::Globe => Some(recipe.globe.encoding.key()),
    }
}

fn recipe_resolution_text(recipe: &FigureRecipe) -> Option<String> {
    let (mode, fixed) = match recipe.kind {
        FigureRecipeKind::Profile1d => (
            recipe.profile_1d.resolution_mode,
            recipe.profile_1d.fixed_resolution,
        ),
        FigureRecipeKind::Spatial3d => (
            recipe.spatial_3d.resolution_mode,
            recipe.spatial_3d.fixed_resolution,
        ),
        FigureRecipeKind::WorldMap => (
            recipe.world_map.resolution_mode,
            recipe.world_map.fixed_resolution,
        ),
        FigureRecipeKind::Globe => (recipe.globe.resolution_mode, recipe.globe.fixed_resolution),
        _ => return None,
    };
    let mode = resolution_mode_key(mode);
    Some(if mode == "fixed" {
        format!("{mode} ({fixed} %)")
    } else {
        mode.to_owned()
    })
}

fn recipe_range_text(recipe: &FigureRecipe) -> Option<String> {
    let range = match recipe.kind {
        FigureRecipeKind::Scalar2d => &recipe.scalar_2d.range,
        FigureRecipeKind::ValueComparison => &recipe.value_comparison.range,
        FigureRecipeKind::Spatial3d => &recipe.spatial_3d.range,
        FigureRecipeKind::WorldMap => &recipe.world_map.range,
        FigureRecipeKind::Globe => &recipe.globe.range,
        FigureRecipeKind::Rgb | FigureRecipeKind::Profile1d | FigureRecipeKind::Plot1d => {
            return None
        }
    };
    let mode = range.range_mode.key();
    let mut detail = vec![range.range_source.key().to_owned()];
    if mode == "quartile" {
        detail.push(range.quartile_range.key().to_owned());
    } else if mode == "custom" {
        detail.push(format!("{} to {}", range.range_min, range.range_max));
    }
    let scale = if range.logarithmic {
        "logarithmic"
    } else {
        "linear"
    };
    Some(format!("{mode} ({}), {scale}", detail.join(", ")))
}

fn recipe_view_text(recipe: &FigureRecipe) -> Option<String> {
    Some(match recipe.kind {
        FigureRecipeKind::Plot1d => format!(
            "{}; X {}; dimension {}; exact histogram or {} retained source positions",
            recipe.plot_1d.mapping.key(),
            recipe.plot_1d.x_mode.key(),
            recipe.plot_1d.axis,
            recipe.plot_1d.point_budget
        ),
        FigureRecipeKind::Scalar2d => {
            let spec = &recipe.scalar_2d;
            format!(
                "axes row={} column={}, pinned {:?}, grid {:?}, range scan {}",
                spec.row_axis,
                spec.column_axis,
                spec.pinned,
                spec.grid,
                spec.range_scan.key()
            )
        }
        FigureRecipeKind::Rgb => {
            let spec = &recipe.rgb;
            format!(
                "stretch {}, transfer {}, gamma {:.2}, bounds {:?}, grid {:?}",
                spec.display.stretch.key(),
                spec.display.transfer.key(),
                spec.display.gamma,
                spec.bounds,
                spec.grid
            )
        }
        FigureRecipeKind::ValueComparison => {
            let spec = &recipe.value_comparison;
            format!(
                "operation {}, axes row={} column={}, pinned {:?}, grid {:?}",
                spec.operation.label(),
                spec.row_axis,
                spec.column_axis,
                spec.pinned,
                spec.grid
            )
        }
        FigureRecipeKind::Profile1d => {
            let spec = &recipe.profile_1d;
            let y_axis = spec
                .y_axis
                .map_or_else(|| "-1".to_owned(), |axis| axis.to_string());
            format!(
                "x axis {}, y axis {y_axis}, y indexes {}, logarithmic {}",
                spec.x_axis,
                spec.y_indexes,
                on_off(spec.logarithmic)
            )
        }
        FigureRecipeKind::Spatial3d => {
            let spec = &recipe.spatial_3d;
            format!(
                "projection {}, yaw {:.1} deg, pitch {:.1} deg, roll {:.1} deg, zoom {:.2}, opacity {:.2}",
                projection_key(spec.projection),
                spec.yaw,
                spec.pitch,
                spec.roll,
                spec.zoom,
                spec.opacity
            )
        }
        FigureRecipeKind::WorldMap => {
            let spec = &recipe.world_map;
            format!(
                "time {}, pinned {}, pixel style {}, scan filter {}, opacity {:.2}, auto fit {}, center [{:.1} deg, {:.1} deg], zoom {:.2}",
                spec.time,
                spec.pinned,
                spec.pixel_style.key(),
                scan_filter_key(spec.scan_filter),
                spec.opacity,
                on_off(spec.auto_fit),
                spec.center_longitude,
                spec.center_latitude,
                spec.zoom
            )
        }
        FigureRecipeKind::Globe => {
            let spec = &recipe.globe;
            format!(
                "time {}, pinned {}, pixel style {}, scan filter {}, opacity {:.2}, auto fit {}, yaw {:.1} deg, pitch {:.1} deg, zoom {:.2}",
                spec.time,
                spec.pinned,
                spec.pixel_style.key(),
                scan_filter_key(spec.scan_filter),
                spec.opacity,
                on_off(spec.auto_fit),
                spec.yaw,
                spec.pitch,
                spec.zoom
            )
        }
    })
}

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

fn duration_text(duration: Duration) -> String {
    let seconds = duration.as_secs_f64();
    if seconds.fract() == 0.0 {
        format!("{} s", duration.as_secs())
    } else {
        format!("{seconds:.3} s")
    }
}

fn parse_args(args: &[String]) -> Result<ParsedPlot, PlotError> {
    if args.is_empty() {
        return Err(PlotError::usage(format!(
            "missing RECIPE argument\n\n{USAGE}"
        )));
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(ParsedPlot::Help);
    }
    let mut recipe = None;
    let mut output = None;
    let mut timeout = None;
    let mut literal = false;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if !literal && arg == "--" {
            literal = true;
            index += 1;
            continue;
        }
        if !literal {
            if let Some(value) = arg.strip_prefix("--output=") {
                set_output(&mut output, value)?;
                index += 1;
                continue;
            }
            if arg == "--output" {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| PlotError::usage("--output requires a path"))?;
                set_output(&mut output, value)?;
                index += 2;
                continue;
            }
            if let Some(value) = arg.strip_prefix("--timeout=") {
                set_timeout(&mut timeout, value)?;
                index += 1;
                continue;
            }
            if arg == "--timeout" {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| PlotError::usage("--timeout requires a duration"))?;
                set_timeout(&mut timeout, value)?;
                index += 2;
                continue;
            }
            if arg.starts_with('-') {
                return Err(PlotError::usage(format!(
                    "unknown option: {arg}\n\n{USAGE}"
                )));
            }
        }
        if recipe.is_some() {
            return Err(PlotError::usage(format!(
                "unexpected extra argument: {arg}\n\n{USAGE}"
            )));
        }
        if arg.trim().is_empty() {
            return Err(PlotError::usage("RECIPE path must not be empty"));
        }
        recipe = Some(PathBuf::from(arg));
        index += 1;
    }
    let recipe =
        recipe.ok_or_else(|| PlotError::usage(format!("missing RECIPE argument\n\n{USAGE}")))?;
    Ok(ParsedPlot::Run(PlotArgs {
        recipe,
        output,
        timeout,
    }))
}

fn set_output(slot: &mut Option<String>, value: &str) -> Result<(), PlotError> {
    if value.trim().is_empty() {
        return Err(PlotError::usage("--output path must not be empty"));
    }
    if slot.replace(value.to_owned()).is_some() {
        return Err(PlotError::usage("specify --output only once"));
    }
    Ok(())
}

fn set_timeout(slot: &mut Option<String>, value: &str) -> Result<(), PlotError> {
    if value.trim().is_empty() {
        return Err(PlotError::usage("--timeout duration must not be empty"));
    }
    if slot.replace(value.to_owned()).is_some() {
        return Err(PlotError::usage("specify --timeout only once"));
    }
    Ok(())
}

fn parse_timeout(value: &str) -> Result<Duration, PlotError> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<f64>() {
        return validate_timeout_seconds(seconds);
    }
    let quantity = Quantity::new(value)
        .or_else(|_| Quantity::new(&normalize_puq_quantity(value)))
        .map_err(|error| PlotError::usage(format!("invalid --timeout value {value:?}: {error}")))?;
    let seconds = quantity
        .convert("s")
        .and_then(|quantity| quantity.get_value())
        .map_err(|error| PlotError::usage(format!("--timeout must be a time quantity: {error}")))?;
    validate_timeout_seconds(seconds)
}

fn validate_timeout_seconds(seconds: f64) -> Result<Duration, PlotError> {
    if !seconds.is_finite() || !(1.0..=3600.0).contains(&seconds) {
        return Err(PlotError::usage(
            "--timeout must be between 1 s and 3600 s.",
        ));
    }
    Ok(Duration::from_secs_f64(seconds))
}

fn normalize_puq_quantity(value: &str) -> String {
    let trimmed = value.trim();
    let bytes = trimmed.as_bytes();
    let mut index = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        index += 1;
    }
    let digits_start = index;
    while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'.') {
        index += 1;
    }
    if index == digits_start {
        return trimmed.to_owned();
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        let mut exponent = index + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        let exponent_start = exponent;
        while exponent < bytes.len() && bytes[exponent].is_ascii_digit() {
            exponent += 1;
        }
        if exponent > exponent_start {
            index = exponent;
        }
    }
    if index >= bytes.len() || matches!(bytes[index], b'*' | b'/' | b'^') {
        return trimmed.to_owned();
    }
    let unit = trimmed[index..].trim_start();
    if unit.is_empty() {
        trimmed.to_owned()
    } else {
        format!("{}*{}", &trimmed[..index], unit)
    }
}

fn resolve_output_path(
    base: &Path,
    default_format: &str,
    from_cli: bool,
) -> Result<(PathBuf, ExportFormat), PlotError> {
    let path = canonical_path(base);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .trim();
    let (path, format) = if extension.is_empty() {
        let format = ExportFormat::from_key(default_format).unwrap_or(ExportFormat::Png);
        (
            canonical_path(&path.with_extension(format.extension())),
            format,
        )
    } else {
        let format = ExportFormat::from_key(&extension.to_ascii_lowercase()).ok_or_else(|| {
            let message = format!(
                "Output path must use .png, .jpg, .jpeg, or .pdf: {}",
                display_path(&path)
            );
            if from_cli {
                PlotError::usage(message)
            } else {
                PlotError::failure(message)
            }
        })?;
        (path, format)
    };
    Ok((path, format))
}

fn validate_output_destination(path: &Path) -> Result<(), PlotError> {
    if path.exists() {
        return Err(PlotError::failure(format!(
            "Output already exists: {}",
            display_path(path)
        )));
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.is_dir()) {
        return Err(PlotError::failure(format!(
            "Output folder does not exist: {}",
            display_path(parent)
        )));
    }
    Ok(())
}

fn timeout_error(timeout: Duration) -> PlotError {
    PlotError::failure(format!(
        "Figure plot timed out after {:.3} s.",
        timeout.as_secs_f64()
    ))
}

fn finish_error(error: String, cancelled: &dyn Fn() -> bool, timeout: Duration) -> PlotError {
    if cancelled() {
        timeout_error(timeout)
    } else {
        PlotError::failure(error)
    }
}

fn render_error(error: String, cancelled: &dyn Fn() -> bool, timeout: Duration) -> PlotError {
    if cancelled() {
        return timeout_error(timeout);
    }
    if error.starts_with("No offscreen graphics adapter")
        || error.starts_with("Could not create an offscreen graphics device")
    {
        PlotError::failure(format!(
            "Windowless plotting requires a working offscreen GPU renderer: {error}"
        ))
    } else {
        PlotError::failure(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn plot_cli_parses_recipe_output_and_timeout() {
        let parsed = parse_args(&args(&[
            "figure.dip",
            "--output",
            "out/figure.png",
            "--timeout=2 min",
        ]))
        .unwrap();
        match parsed {
            ParsedPlot::Run(args) => {
                assert_eq!(args.recipe, PathBuf::from("figure.dip"));
                assert_eq!(args.output.as_deref(), Some("out/figure.png"));
                assert_eq!(args.timeout.as_deref(), Some("2 min"));
            }
            ParsedPlot::Help => panic!("expected run arguments"),
        }
    }

    #[test]
    fn plot_cli_accepts_help_and_rejects_usage_errors() {
        assert!(matches!(
            parse_args(&args(&["--help"])).unwrap(),
            ParsedPlot::Help
        ));
        assert!(matches!(
            parse_args(&args(&["figure.dip", "-h"])).unwrap(),
            ParsedPlot::Help
        ));
        assert_eq!(parse_args(&args(&[])).unwrap_err().code, 2);
        assert_eq!(parse_args(&args(&["--unknown"])).unwrap_err().code, 2);
        assert_eq!(
            parse_args(&args(&["figure.dip", "--output"]))
                .unwrap_err()
                .code,
            2
        );
        assert_eq!(
            parse_args(&args(&["figure.dip", "other.dip"]))
                .unwrap_err()
                .code,
            2
        );
    }

    #[test]
    fn plot_cli_rejects_duplicate_and_empty_option_values() {
        for values in [
            &["figure.dip", "--output", "a.png", "--output", "b.png"][..],
            &["figure.dip", "--output="][..],
            &["figure.dip", "--output", "   "][..],
            &["figure.dip", "--timeout", "30 s", "--timeout=60 s"][..],
            &["figure.dip", "--timeout="][..],
            &["figure.dip", "--timeout", ""][..],
        ] {
            let error = parse_args(&args(values)).unwrap_err();
            assert_eq!(error.code, 2, "{values:?}");
        }
    }

    #[test]
    fn plot_timeout_uses_puq_units_and_enforces_bounds() {
        assert_eq!(parse_timeout("90 s").unwrap(), Duration::from_secs(90));
        assert_eq!(parse_timeout("2 min").unwrap(), Duration::from_secs(120));
        assert_eq!(parse_timeout("30").unwrap(), Duration::from_secs(30));
        assert_eq!(parse_timeout("45*s").unwrap(), Duration::from_secs(45));
        assert_eq!(
            parse_timeout("1.5 s").unwrap(),
            Duration::from_secs_f64(1.5)
        );
        for invalid in ["", "0 s", "3601 s", "5 m", "nonsense"] {
            assert_eq!(parse_timeout(invalid).unwrap_err().code, 2);
        }
    }

    #[test]
    fn plot_output_paths_resolve_extensions_and_relative_roots() {
        let root = h5jive_data::TempWorkspace::new("plot-output-resolve").unwrap();
        let (path, format) =
            resolve_output_path(&root.path().join("figure"), "jpeg", false).unwrap();
        assert_eq!(
            path.extension().and_then(|value| value.to_str()),
            Some("jpg")
        );
        assert_eq!(format, ExportFormat::Jpeg);
        let (path, format) =
            resolve_output_path(&root.path().join("figure.pdf"), "png", false).unwrap();
        assert_eq!(
            path.extension().and_then(|value| value.to_str()),
            Some("pdf")
        );
        assert_eq!(format, ExportFormat::Pdf);
        let error = resolve_output_path(&root.path().join("figure.bmp"), "png", false).unwrap_err();
        assert_eq!(error.code, 1);
        let error = resolve_output_path(&root.path().join("figure.bmp"), "png", true).unwrap_err();
        assert_eq!(error.code, 2);
    }

    #[test]
    fn plot_output_destination_rejects_existing_file_and_missing_folder() {
        let workspace = h5jive_data::TempWorkspace::new("plot-output-destination").unwrap();
        let existing = workspace.path().join("exists.png");
        std::fs::write(&existing, b"occupied").unwrap();
        let error = validate_output_destination(&existing).unwrap_err();
        assert_eq!(error.code, 1);
        assert!(
            error.message.contains("already exists"),
            "{}",
            error.message
        );

        let missing = workspace.path().join("missing").join("figure.png");
        let error = validate_output_destination(&missing).unwrap_err();
        assert_eq!(error.code, 1);
        assert!(
            error.message.contains("folder does not exist"),
            "{}",
            error.message
        );

        validate_output_destination(&workspace.path().join("fresh.png")).unwrap();
    }

    #[test]
    fn plot_success_message_reports_path_kind_format_dimensions_and_elapsed() {
        let workspace = h5jive_data::TempWorkspace::new("plot-message").unwrap();
        let path = workspace.path().join("figure.png");
        let message = saved_message(
            &path,
            "spatial_3d",
            ExportFormat::Png,
            1200,
            800,
            Duration::from_millis(1250),
        );
        assert_eq!(
            message,
            format!(
                "Saved {} (spatial_3d, PNG, 1200x800 px, 1.25 s)",
                display_path(&path)
            )
        );
    }

    fn minimal_recipe(output: &str) -> String {
        format!(
            "format = \"h5jive.figure\"\nversion = 1\nkind = \"scalar_2d\"\napplication_version = \"test\"\noutput = {output:?}\n\ninputs[main]\n  path = \"unused.h5\"\n  dataset = \"/temperature\"\n\ncanvas\n  width = 360 px\n  height = 260 px\n  pixel_ratio = 1\n\nappearance\n  gui\n    base = \"dark\"\n  data\n    colormap = \"viridis\"\n  labels\n\ncomposition\n  title = \"Plot test\"\n  caption = []\n  include_title = false\n  white_background = false\n\nscalar_2d\n  row_axis = 1\n  column_axis = 2\n  pinned = [0, 0, 0]\n  encoding = \"physical\"\n  grid = [80, 100]\n  range_scan = \"overview\"\n"
        )
    }

    #[test]
    fn plot_summary_reports_recipe_inputs_output_and_settings() {
        let workspace = h5jive_data::TempWorkspace::new("plot-summary").unwrap();
        let recipe_path = workspace.path().join("figure.dip");
        let recipe = FigureRecipe::parse_str(&minimal_recipe("figure.png")).unwrap();
        let output_path = workspace.path().join("figure.png");
        let canvas = FigureCanvas::from_logical(360, 260, 1).unwrap();
        let lines = summary_lines(
            &recipe,
            &recipe_path,
            workspace.path(),
            &output_path,
            ExportFormat::Png,
            canvas,
            Duration::from_secs(120),
        );
        assert_eq!(lines[0], "H5Jive plot: scalar_2d");
        assert!(lines.contains(&format!("  Recipe: {}", display_path(&recipe_path))));
        assert!(lines.contains(&format!(
            "    main: {}  dataset /temperature",
            display_path(&workspace.path().join("unused.h5"))
        )));
        assert!(lines.contains(&format!(
            "  Output: {} (PNG, 360x260 px, pixel ratio 1)",
            display_path(&output_path)
        )));
        assert!(lines.contains(&"    appearance: gui dark, colormap viridis".to_owned()));
        assert!(lines.contains(&"    encoding: physical".to_owned()));
        assert!(
            lines.contains(&"    range: auto (recomputed), linear".to_owned()),
            "{lines:#?}"
        );
        assert!(lines.contains(
            &"    view: axes row=1 column=2, pinned [0, 0, 0], grid [80, 100], range scan overview"
                .to_owned()
        ));
        assert!(lines.contains(&"    timeout: 120 s".to_owned()));
    }

    #[test]
    fn plot_recipe_without_output_requires_cli_output_before_loading_data() {
        let workspace = h5jive_data::TempWorkspace::new("plot-missing-output").unwrap();
        let recipe_path = workspace.path().join("figure.dip");
        std::fs::write(&recipe_path, minimal_recipe("")).unwrap();
        let error = run(&args(&[recipe_path.to_string_lossy().as_ref()])).unwrap_err();
        assert_eq!(error.code, 2);
        assert!(error.message.contains("--output"), "{}", error.message);
    }

    #[test]
    fn plot_existing_output_and_missing_folder_fail_before_loading_data() {
        let workspace = h5jive_data::TempWorkspace::new("plot-existing-output").unwrap();
        let recipe_path = workspace.path().join("figure.dip");
        std::fs::write(&recipe_path, minimal_recipe("")).unwrap();
        let existing = workspace.path().join("figure.png");
        std::fs::write(&existing, b"occupied").unwrap();
        let error = run(&args(&[
            recipe_path.to_string_lossy().as_ref(),
            "--output",
            existing.to_string_lossy().as_ref(),
        ]))
        .unwrap_err();
        assert_eq!(error.code, 1);
        assert!(
            error.message.contains("already exists"),
            "{}",
            error.message
        );

        let missing = workspace.path().join("missing").join("figure.png");
        let error = run(&args(&[
            recipe_path.to_string_lossy().as_ref(),
            "--output",
            missing.to_string_lossy().as_ref(),
        ]))
        .unwrap_err();
        assert_eq!(error.code, 1);
        assert!(
            error.message.contains("folder does not exist"),
            "{}",
            error.message
        );
    }

    #[test]
    fn plot_missing_recipe_fails_with_exit_code_one() {
        let workspace = h5jive_data::TempWorkspace::new("plot-missing-recipe").unwrap();
        let recipe_path = workspace.path().join("missing.dip");
        let error = run(&args(&[recipe_path.to_string_lossy().as_ref()])).unwrap_err();
        assert_eq!(error.code, 1);
    }

    #[test]
    fn plot_windowless_render_publishes_and_refuses_overwrite() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/climate/tmmn_2025.nc");
        if !fixture.is_file() {
            return;
        }
        let workspace = h5jive_data::TempWorkspace::new("plot-windowless").unwrap();
        let recipe = format!(
            "format = \"h5jive.figure\"\nversion = 1\nkind = \"scalar_2d\"\napplication_version = \"test\"\noutput = \"plot.png\"\n\ninputs[main]\n  path = {:?}\n  dataset = \"/air_temperature\"\n\ncanvas\n  width = 360 px\n  height = 260 px\n  pixel_ratio = 1\n\nappearance\n  gui\n    base = \"dark\"\n  data\n    colormap = \"viridis\"\n  labels\n\ncomposition\n  title = \"Plot test\"\n  caption = []\n  include_title = false\n  white_background = false\n\nscalar_2d\n  row_axis = 1\n  column_axis = 2\n  pinned = [0, 0, 0]\n  encoding = \"physical\"\n  grid = [80, 100]\n  range_scan = \"overview\"\n",
            display_path(&fixture)
        );
        let recipe_path = workspace.path().join("figure.dip");
        std::fs::write(&recipe_path, recipe).unwrap();
        let output = workspace.path().join("plot.png");
        let result = run(&args(&[
            recipe_path.to_string_lossy().as_ref(),
            "--output",
            output.to_string_lossy().as_ref(),
        ]));
        match result {
            Ok(()) => {
                assert!(output.is_file());
                let second = run(&args(&[
                    recipe_path.to_string_lossy().as_ref(),
                    "--output",
                    output.to_string_lossy().as_ref(),
                ]))
                .unwrap_err();
                assert_eq!(second.code, 1);
            }
            Err(error) => {
                let required = std::env::var_os("H5JIVE_REQUIRE_FIGURE_GPU").is_some();
                if required
                    || !(error.message.contains("offscreen GPU")
                        || error.message.contains("graphics")
                        || error.message.contains("adapter")
                        || error.message.contains("DIPL"))
                {
                    panic!("windowless plot failed unexpectedly: {}", error.message);
                }
            }
        }
    }
}
