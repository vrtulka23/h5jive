use super::*;
use h5jive_data::ValueEncoding;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Operation {
    #[default]
    Difference,
    Ratio,
}

impl Operation {
    fn label(self) -> &'static str {
        match self {
            Self::Difference => "Left - Right",
            Self::Ratio => "Left ÷ Right",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewKey {
    left: DatasetChoice,
    right: DatasetChoice,
    slice: TableSlice,
    operation: Operation,
    grid: [usize; 2],
    encoding: ValueEncoding,
}

struct Preview {
    values: Vec<f64>,
    left_values: Vec<f64>,
    right_values: Vec<f64>,
    plotted: Vec<f64>,
    specials: Vec<Option<SpecialValue>>,
    finite_counts: [usize; 3],
    special_counts: [usize; 4],
    ranges: ColorRanges,
    quantiles: QuantileRanges,
    invalid: usize,
    left_label: DatasetLabelMetadata,
    right_label: DatasetLabelMetadata,
    row_coordinates: Vec<Option<f64>>,
    column_coordinates: Vec<Option<f64>>,
    encoding_supported: bool,
}

fn count_specials(specials: &[Option<SpecialValue>]) -> [usize; 4] {
    let mut counts = [0; 4];
    for special in specials.iter().flatten() {
        let index = match special {
            SpecialValue::Nan => 0,
            SpecialValue::Fill => 1,
            SpecialValue::PositiveInf => 2,
            SpecialValue::NegativeInf => 3,
        };
        counts[index] += 1;
    }
    counts
}

fn count_finite(values: &[f64], specials: &[Option<SpecialValue>]) -> [usize; 3] {
    let mut counts = [0; 3];
    for (&value, special) in values.iter().zip(specials) {
        if special.is_none() {
            counts[if value > 0.0 {
                0
            } else if value == 0.0 {
                1
            } else {
                2
            }] += 1;
        }
    }
    counts
}

#[derive(Default)]
pub(super) struct State {
    choices: Option<Arc<Vec<DatasetChoice>>>,
    left: Option<DatasetChoice>,
    right: Option<DatasetChoice>,
    left_search: String,
    right_search: String,
    slice: Option<TableSlice>,
    axis_names: Vec<String>,
    coordinate_axes: Vec<CoordinateAxis>,
    axis_names_key: Option<(usize, String)>,
    operation: Operation,
    visibility: ValueVisibility,
    colorbar: ColorbarState,
    colorbar_key: Option<PreviewKey>,
    log_scale: bool,
    log_scale_initialized: bool,
    encoding_initialized: bool,
    tick_view: Option<(PreviewKey, [f64; 4])>,
    nav_override: Option<(PreviewKey, [f64; 4])>,
    preview: Option<(PreviewKey, Result<Preview, String>)>,
    job: BackgroundJob<PreviewKey, Preview>,
    hover_tip: HoverTooltipState,
    needs_redraw: bool,
}

impl State {
    pub(super) fn configure_snapshot(
        &mut self,
        options: &super::SnapshotOptions,
        files: &[File],
        settings: &Settings,
    ) -> Result<(), String> {
        let choices = numeric_datasets(files, 2);
        let left = choices
            .iter()
            .find(|choice| choice.file == 0 && choice.path == options.dataset_a)
            .cloned()
            .ok_or("Screenshot comparison left dataset was not found")?;
        let right = choices
            .iter()
            .find(|choice| {
                choice.file == 1 && choice.path == options.dataset_b && choice.shape == left.shape
            })
            .cloned()
            .ok_or("Screenshot comparison right dataset was not found or has a different shape")?;
        self.slice = Some(TableSlice::new(&left.shape, settings.pinned_default));
        self.left = Some(left);
        self.right = Some(right);
        self.choices = Some(Arc::new(choices));
        self.operation = match options.operation.as_str() {
            "default" | "difference" => Operation::Difference,
            "ratio" => Operation::Ratio,
            _ => return Err("Value comparison screenshots support difference or ratio".into()),
        };
        Ok(())
    }

    pub(super) fn snapshot_ready(&self) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|(_, result)| result.is_ok())
            && !self.job.is_busy()
    }

    pub fn invalidate(&mut self) {
        self.choices = None;
        self.left = None;
        self.right = None;
        self.slice = None;
        self.axis_names.clear();
        self.coordinate_axes.clear();
        self.axis_names_key = None;
        self.left_search.clear();
        self.right_search.clear();
        self.colorbar.reset_to_auto();
        self.colorbar_key = None;
        self.tick_view = None;
        self.nav_override = None;
        self.invalidate_preview();
    }

    fn invalidate_preview(&mut self) {
        self.job.reset();
        self.preview = None;
        self.hover_tip.reset();
        self.needs_redraw = true;
    }

    fn swap_datasets(&mut self) -> bool {
        if self.left.is_none() || self.right.is_none() {
            return false;
        }
        let left = self.left.take().expect("left dataset checked above");
        let right = self.right.take().expect("right dataset checked above");
        self.left = Some(right);
        self.right = Some(left);
        std::mem::swap(&mut self.left_search, &mut self.right_search);
        self.axis_names_key = None;
        self.colorbar.reset_to_auto();
        self.colorbar_key = None;
        self.tick_view = None;
        self.nav_override = None;
        self.invalidate_preview();
        true
    }

    pub(super) fn hover_tip_deadline(&self, delay: Duration) -> Option<Instant> {
        self.hover_tip.deadline(delay)
    }

    pub fn is_busy(&self) -> bool {
        self.job.is_busy()
    }

    pub fn active_tasks(&self) -> Vec<PluginLoadingTask> {
        if self.job.is_busy() {
            vec![PluginLoadingTask::ValueComparison]
        } else {
            Vec::new()
        }
    }

    pub fn cancel_task(&mut self, task: PluginLoadingTask) {
        if task == PluginLoadingTask::ValueComparison {
            self.job.cancel();
        }
    }

    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.needs_redraw)
    }

    pub fn poll(&mut self, notices: &mut NoticeCenter) {
        let Some((key, result)) = self
            .job
            .poll("Value comparison worker stopped unexpectedly")
        else {
            return;
        };
        if let Err(error) = &result {
            notices.error(format!("Could not compare datasets: {error}"));
        }
        self.preview = Some((key, result));
        self.needs_redraw = true;
    }

    fn start(&mut self, paths: &[PathBuf], key: PreviewKey, axes: Vec<CoordinateAxis>) {
        let (Some(left_path), Some(right_path)) =
            (paths.get(key.left.file), paths.get(key.right.file))
        else {
            self.preview = Some((key, Err("Selected file is no longer loaded".into())));
            return;
        };
        let (left_path, right_path) = (left_path.clone(), right_path.clone());
        let worker_key = key.clone();
        self.job.start(key, move |cancelled| {
            load_preview(&left_path, &right_path, &axes, &worker_key, cancelled)
        });
    }
}

fn refresh_left_metadata(state: &mut State, files: &[File], left: &DatasetChoice) {
    let key = (left.file, left.path.clone());
    if state.axis_names_key.as_ref() == Some(&key) {
        return;
    }
    let file = files.get(left.file);
    state.axis_names = file
        .and_then(|file| file.axis_names(&left.path).ok())
        .filter(|names| names.len() == left.shape.len())
        .unwrap_or_default();
    state.coordinate_axes = file
        .and_then(|file| file.coordinate_axes(&left.path).ok())
        .filter(|axes| axes.len() == left.shape.len())
        .unwrap_or_default();
    state.axis_names_key = Some(key);
}

fn initialize_encoding(state: &mut State, settings: &Settings) {
    if !state.encoding_initialized {
        state.visibility.encoding = settings.value_encoding;
        state.encoding_initialized = true;
    }
}

fn default_pair(
    state: &mut State,
    choices: &[DatasetChoice],
    core: Option<&Selection>,
    default: PinnedDefault,
) {
    if state
        .left
        .as_ref()
        .is_none_or(|left| !choices.contains(left))
    {
        state.left = core
            .and_then(|selection| {
                choices
                    .iter()
                    .find(|choice| choice.file == selection.file && choice.path == selection.path)
            })
            .or_else(|| choices.first())
            .cloned();
        state.right = None;
        state.slice = None;
        state.invalidate_preview();
    }
    let Some(left) = state.left.clone() else {
        return;
    };
    let candidates = compatible_datasets(choices, &left);
    if state
        .right
        .as_ref()
        .is_none_or(|right| !candidates.contains(&right))
    {
        state.right = candidates.first().map(|choice| (*choice).clone());
        state.invalidate_preview();
    }
    if state
        .slice
        .as_ref()
        .is_none_or(|slice| slice.pinned.len() != left.shape.len())
    {
        state.slice = Some(TableSlice::new(&left.shape, default));
        state.invalidate_preview();
    }
}

fn compare_cell(
    left: f64,
    right: f64,
    left_fill: Option<f64>,
    right_fill: Option<f64>,
    operation: Operation,
) -> f64 {
    if finite_value(left, left_fill).is_none() || finite_value(right, right_fill).is_none() {
        return f64::NAN;
    }
    let result = match operation {
        Operation::Difference => left - right,
        Operation::Ratio if right != 0.0 => left / right,
        Operation::Ratio => return f64::NAN,
    };
    if result.is_finite() {
        result
    } else {
        f64::NAN
    }
}

fn comparison_special(
    left: f64,
    right: f64,
    left_fill: Option<f64>,
    right_fill: Option<f64>,
    operation: Operation,
) -> Option<SpecialValue> {
    let left_special = SpecialValue::from_value(left, left_fill);
    let right_special = SpecialValue::from_value(right, right_fill);
    if left_special == Some(SpecialValue::Fill) || right_special == Some(SpecialValue::Fill) {
        return Some(SpecialValue::Fill);
    }
    if left.is_nan() || right.is_nan() {
        return Some(SpecialValue::Nan);
    }
    if left.is_infinite() && right.is_infinite() {
        return Some(SpecialValue::Nan);
    }
    if let Some(special) = left_special.or(right_special) {
        return Some(special);
    }
    let result = match operation {
        Operation::Difference => left - right,
        Operation::Ratio if right != 0.0 => left / right,
        Operation::Ratio => return Some(SpecialValue::Nan),
    };
    SpecialValue::from_value(result, None)
}

fn comparison_grid(shape: &[usize], slice: &TableSlice, max_cells: usize) -> [usize; 2] {
    let mut grid = [slice.rows(shape).min(512), slice.columns(shape).min(512)];
    if grid[0].saturating_mul(grid[1]) > max_cells {
        let scale = (max_cells as f64 / grid[0] as f64 / grid[1] as f64).sqrt();
        grid[0] = ((grid[0] as f64 * scale).floor() as usize).max(1);
        grid[1] = ((grid[1] as f64 * scale).floor() as usize).max(1);
    }
    grid
}

fn coordinate_percentile(sorted: &[f64], fraction: f64) -> f64 {
    let position = fraction * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    if lower == upper {
        sorted[lower]
    } else {
        sorted[lower] + (sorted[upper] - sorted[lower]) * (position - lower as f64)
    }
}

fn comparison_quantile_ranges(values: &[f64], specials: &[Option<SpecialValue>]) -> QuantileRanges {
    let mut finite = values
        .iter()
        .zip(specials)
        .filter_map(|(&value, &special)| (special.is_none() && value.is_finite()).then_some(value))
        .collect::<Vec<_>>();
    if finite.is_empty() {
        return QuantileRanges::default();
    }
    finite.sort_by(f64::total_cmp);
    QuantileRanges {
        quartiles: Some((
            coordinate_percentile(&finite, 0.25),
            coordinate_percentile(&finite, 0.75),
        )),
        percentiles: Some((
            coordinate_percentile(&finite, 0.02),
            coordinate_percentile(&finite, 0.98),
        )),
    }
}

fn comparison_auto_range(
    preview: &Preview,
    operation: Operation,
    logarithmic: bool,
) -> Option<(f64, f64)> {
    if logarithmic {
        preview.ranges.select(true)
    } else if operation == Operation::Difference {
        let (min, max) = preview.ranges.select(false)?;
        let magnitude = min.abs().max(max.abs());
        let magnitude = if magnitude == 0.0 { 1.0 } else { magnitude };
        Some((-magnitude, magnitude))
    } else {
        preview.ranges.select(false)
    }
}

fn comparison_result_unit<'a>(
    preview: &'a Preview,
    operation: Operation,
    settings: &Settings,
) -> Option<&'a str> {
    match operation {
        Operation::Difference => {
            let left = preview.left_label.display_units(settings);
            let right = preview.right_label.display_units(settings);
            (left == right).then_some(left).flatten()
        }
        Operation::Ratio => None,
    }
}

fn coordinate_axis_unit<'a>(
    axes: &'a [CoordinateAxis],
    axis: usize,
    settings: &Settings,
) -> Option<&'a str> {
    settings
        .show_axis_units
        .then(|| {
            axes.get(axis)
                .and_then(|axis| physical_units(axis.units.as_deref()))
        })
        .flatten()
}

fn figure_axis_label(
    axis_names: &[String],
    axes: &[CoordinateAxis],
    axis: usize,
    settings: &Settings,
) -> String {
    let name = axis_name(axis_names, axis);
    if settings.show_axis_units {
        label_with_units(&name, axes.get(axis).and_then(|axis| axis.units.as_deref()))
    } else {
        name
    }
}

fn coordinate_tick_label(index: usize, value: Option<f64>, decimals: usize) -> String {
    match value.filter(|value| value.is_finite()) {
        Some(value) => index_with_coordinate(index, Some(&format_value(value, decimals))),
        None => index.to_string(),
    }
}

fn load_coordinate_values(file: &File, axis: Option<&CoordinateAxis>) -> Vec<Option<f64>> {
    let Some(axis) = axis else {
        return Vec::new();
    };
    let Some(variable) = axis.variable.as_deref() else {
        return Vec::new();
    };
    if axis.length == 0 {
        return Vec::new();
    }
    let Ok(info) = file.dataset_info(variable) else {
        return Vec::new();
    };
    let (start, count) = if info.shape.len() == 2 {
        (vec![0, 0], vec![1, axis.length])
    } else {
        (vec![0], vec![axis.length])
    };
    let Ok(region) = file.masked_region(variable, &start, &count) else {
        return Vec::new();
    };
    (0..axis.length)
        .map(|index| {
            (!region.is_missing(index))
                .then(|| region.data.get(index).copied())
                .flatten()
        })
        .collect()
}

fn load_preview(
    left_path: &std::path::Path,
    right_path: &std::path::Path,
    left_axes: &[CoordinateAxis],
    key: &PreviewKey,
    cancelled: &dyn Fn() -> bool,
) -> Result<Preview, String> {
    if cancelled() {
        return Err("Comparison cancelled".into());
    }
    let left = open_dataset_reader(left_path)?;
    let right = open_dataset_reader(right_path)?;
    let left_info = left
        .dataset_info(&key.left.path)
        .map_err(|e| e.to_string())?;
    let right_info = right
        .dataset_info(&key.right.path)
        .map_err(|e| e.to_string())?;
    if !left_info.numeric
        || !right_info.numeric
        || left_info.shape != right_info.shape
        || left_info.shape != key.left.shape
    {
        return Err("The selected datasets must be numeric and have identical shapes".into());
    }
    let left_label = DatasetLabelMetadata::read(&left, &key.left.path).unwrap_or_default();
    let right_label = DatasetLabelMetadata::read(&right, &key.right.path).unwrap_or_default();
    let encoding_supported = left
        .numeric_packing(&key.left.path)
        .ok()
        .flatten()
        .is_some()
        || right
            .numeric_packing(&key.right.path)
            .ok()
            .flatten()
            .is_some();
    let bounds = [
        0,
        key.slice.rows(&left_info.shape),
        0,
        key.slice.columns(&left_info.shape),
    ];
    let a = load_heatmap_overview_with_cancel(
        &left,
        &key.left.path,
        &left_info.shape,
        &key.slice,
        bounds,
        key.grid,
        key.encoding,
        cancelled,
    )?;
    let b = load_heatmap_overview_with_cancel(
        &right,
        &key.right.path,
        &right_info.shape,
        &key.slice,
        bounds,
        key.grid,
        key.encoding,
        cancelled,
    )?;
    let values = a
        .values
        .iter()
        .zip(&b.values)
        .map(|(&left, &right)| compare_cell(left, right, a.fill_value, b.fill_value, key.operation))
        .collect::<Vec<_>>();
    let specials = a
        .values
        .iter()
        .zip(&b.values)
        .map(|(&left, &right)| {
            comparison_special(left, right, a.fill_value, b.fill_value, key.operation)
        })
        .collect::<Vec<_>>();
    let mut ranges = ColorRanges::default();
    for (&value, special) in values.iter().zip(&specials) {
        if special.is_none() {
            ranges.add_finite(value);
        }
    }
    let quantiles = comparison_quantile_ranges(&values, &specials);
    let replacement = ranges.select(false).map_or(0.0, |(min, _)| min);
    let mut plotted = Vec::with_capacity(values.len());
    for row in (0..key.grid[0]).rev() {
        for column in 0..key.grid[1] {
            let value = values[row * key.grid[1] + column];
            plotted.push(if value.is_finite() {
                value
            } else {
                replacement
            });
        }
    }
    let special_counts = count_specials(&specials);
    let finite_counts = count_finite(&values, &specials);
    let invalid = special_counts.iter().sum();
    if cancelled() {
        return Err("Comparison cancelled".into());
    }
    let row_axis = key.slice.row_axis.unwrap_or(0);
    let row_coordinates = load_coordinate_values(&left, left_axes.get(row_axis));
    let column_coordinates = load_coordinate_values(&left, left_axes.get(key.slice.column_axis));
    Ok(Preview {
        values,
        left_values: a.values,
        right_values: b.values,
        plotted,
        specials,
        finite_counts,
        special_counts,
        ranges,
        quantiles,
        invalid,
        left_label,
        right_label,
        row_coordinates,
        column_coordinates,
        encoding_supported,
    })
}

pub(super) fn draw_icon(draw: &DrawListMut<'_>, min: [f32; 2], max: [f32; 2], color: [f32; 4]) {
    let x = (min[0] + max[0]) * 0.5;
    let y = (min[1] + max[1]) * 0.5;
    for dx in [-12.0, 4.0] {
        draw.add_rect([x + dx, y - 11.0], [x + dx + 8.0, y + 11.0], color)
            .thickness(1.6)
            .build();
    }
    draw.add_line([x - 1.0, y - 2.0], [x + 1.0, y - 2.0], color)
        .thickness(1.7)
        .build();
    draw.add_circle([x, y + 5.0], 1.2, color)
        .filled(true)
        .build();
}

pub(super) fn draw_help_details(ui: &Ui, palette: &Palette) {
    help_heading(ui, palette, "Inputs and calculation");
    help_paragraph(
        ui,
        palette,
        "Choose a numeric dataset on the left, then a same-shaped dataset on the right from file A or B. Choose a difference or ratio; invalid values, fill values, nonfinite values, and ratios with a zero denominator are excluded from the calculated result.",
    );
    help_heading(ui, palette, "View and visibility");
    help_paragraph(
        ui,
        palette,
        "Select two dimensions for the 2D view and pin an index for every remaining dimension. The plot uses the primary dataset's coordinate axes, coordinate values, long name, and units. The buttons beside the heatmap show or hide positive, zero, and negative results and special classes; their counts describe cells in the sampled preview. Zoom controls adjust the visible region. Linear or Log sets the value spacing. The first color-range button shows the preferred Full, 2%-98%, or Q1-Q3 range and applies it when clicked; hover over it to choose another preferred range from a popup, which applies it immediately and saves the shared preference. Full uses the finite comparison result, 2%-98% and Q1-Q3 use the preview percentiles, and Custom opens the Vmin/Vmax editor. Physical or Stored appears when either selected dataset uses CF packing.",
    );
}

fn comparison_hover_tooltip(
    key: &PreviewKey,
    preview: &Preview,
    index: usize,
    native_row: usize,
    native_col: usize,
    axis_names: &[String],
    coordinate_axes: &[CoordinateAxis],
    settings: &Settings,
    decimals: usize,
) -> String {
    let native_grid = [
        key.slice.rows(&key.left.shape),
        key.slice.columns(&key.left.shape),
    ];
    let sampled = key.grid != native_grid;
    let special = preview.specials[index];
    let heading = match (sampled, special.is_some()) {
        (true, true) => "Sampled excluded comparison cell",
        (true, false) => "Sampled comparison cell",
        (false, true) => "Excluded comparison cell",
        (false, false) => "Comparison cell",
    };
    let left_unit = preview.left_label.display_units(settings);
    let right_unit = preview.right_label.display_units(settings);
    let result_unit = comparison_result_unit(preview, key.operation, settings);
    let value = format_value(preview.values[index], decimals);
    let left = value_with_units(
        &format_value(preview.left_values[index], decimals),
        left_unit,
    );
    let right = value_with_units(
        &format_value(preview.right_values[index], decimals),
        right_unit,
    );
    let row_axis = key.slice.row_axis.unwrap_or(0);
    let column_axis = key.slice.column_axis;
    let column_value = preview
        .column_coordinates
        .get(native_col)
        .copied()
        .flatten()
        .map(|value| format_value(value, decimals));
    let row_value = preview
        .row_coordinates
        .get(native_row)
        .copied()
        .flatten()
        .map(|value| format_value(value, decimals));
    HoverValueTooltip::new(heading, &value, special, result_unit)
        .coordinate(
            "X",
            &axis_name(axis_names, column_axis),
            native_col,
            column_value.as_deref(),
            coordinate_axis_unit(coordinate_axes, column_axis, settings),
        )
        .coordinate(
            "Y",
            &axis_name(axis_names, row_axis),
            native_row,
            row_value.as_deref(),
            coordinate_axis_unit(coordinate_axes, row_axis, settings),
        )
        .detail("Left", &left)
        .detail("Right", &right)
        .detail("Operation", key.operation.label())
        .render()
}

fn draw_switch_datasets_button(
    ui: &Ui,
    size: [f32; 2],
    enabled: bool,
    tutorial_tips: bool,
    palette: &Palette,
) -> bool {
    let clicked = {
        let _disabled = ui.begin_disabled_with_cond(!enabled);
        ui.button_with_size("##switch_value_datasets", size)
    };
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let color = if enabled { palette.text } else { palette.muted };
    let draw = ui.get_window_draw_list();
    let half = 6.0;
    let row = 4.0;
    let head = 2.8;
    draw.add_line(
        [center[0] - half, center[1] - row],
        [center[0] + half, center[1] - row],
        color,
    )
    .thickness(1.6)
    .build();
    draw.add_triangle(
        [center[0] + half + 0.6, center[1] - row],
        [center[0] + half - 3.0, center[1] - row - head],
        [center[0] + half - 3.0, center[1] - row + head],
        color,
    )
    .filled(true)
    .build();
    draw.add_line(
        [center[0] - half, center[1] + row],
        [center[0] + half, center[1] + row],
        color,
    )
    .thickness(1.6)
    .build();
    draw.add_triangle(
        [center[0] - half - 0.6, center[1] + row],
        [center[0] - half + 3.0, center[1] + row - head],
        [center[0] - half + 3.0, center[1] + row + head],
        color,
    )
    .filled(true)
    .build();
    item_tip(
        ui,
        tutorial_tips,
        "Switch datasets",
        "Swap Left and Right so the comparison uses Right - Left or Right ÷ Left.",
    );
    clicked && enabled
}

fn draw_preview(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    key: &PreviewKey,
    preview: &Preview,
    axis_names: &[String],
    coordinate_axes: &[CoordinateAxis],
    settings: &Settings,
    decimals: usize,
    hover_tip: &mut HoverTooltipState,
    visibility: &mut ValueVisibility,
    colorbar: &mut ColorbarState,
    log_scale: &mut bool,
    tick_view: &mut Option<(PreviewKey, [f64; 4])>,
    nav_override: &mut Option<(PreviewKey, [f64; 4])>,
    tutorial_tips: bool,
) -> ColorbarInteraction {
    let palette = &settings.palette;
    let rows = key.slice.rows(&key.left.shape);
    let columns = key.slice.columns(&key.left.shape);
    let available = ui.content_region_avail();
    let legend_width = plot_value_panel_width(ui);
    let plot_width = (available[0] - legend_width - PANEL_GAP).max(100.0);
    let plot_height = available[1].max(310.0);
    if plot_width < 180.0 || available[1] < 150.0 {
        hover_tip.reset();
        empty_state(
            ui,
            palette,
            "Enlarge the plugin panel to show the comparison heatmap.",
        );
        return ColorbarInteraction::default();
    }
    let panel_origin = ui.cursor_screen_pos();
    let full_limits = [0.0, columns as f64, 0.0, rows as f64];
    let row_axis = key.slice.row_axis.unwrap_or(0);
    let column_axis = key.slice.column_axis;
    let x_name = figure_axis_label(axis_names, coordinate_axes, column_axis, settings);
    let y_name = figure_axis_label(axis_names, coordinate_axes, row_axis, settings);
    let x_flags = if coordinate_is_descending(coordinate_axes.get(column_axis)) {
        AxisFlags::INVERT
    } else {
        AxisFlags::NONE
    };
    let y_flags = if settings.heatmap_invert_row_axis {
        AxisFlags::INVERT
    } else {
        AxisFlags::NONE
    };
    let tick_limits = tick_view
        .as_ref()
        .filter(|(cached, _)| cached == key)
        .map(|(_, limits)| *limits)
        .unwrap_or(full_limits);
    let tick_bounds = heatmap_visible_bounds(rows, columns, tick_limits);
    let x_indices = heatmap_axis_ticks(tick_bounds[2], tick_bounds[3], 6);
    let y_indices = heatmap_axis_ticks(tick_bounds[0], tick_bounds[1], 6);
    let x_positions = x_indices
        .iter()
        .map(|&index| index as f64 + 0.5)
        .collect::<Vec<_>>();
    let y_positions = y_indices
        .iter()
        .map(|&index| index as f64 + 0.5)
        .collect::<Vec<_>>();
    let x_labels = x_indices
        .iter()
        .map(|&index| {
            let label = coordinate_tick_label(
                index,
                preview.column_coordinates.get(index).copied().flatten(),
                decimals,
            );
            AxisTickLabel::new(index, &label).centered(ui)
        })
        .collect::<Vec<_>>();
    let y_labels = y_indices
        .iter()
        .map(|&index| {
            let label = coordinate_tick_label(
                index,
                preview.row_coordinates.get(index).copied().flatten(),
                decimals,
            );
            AxisTickLabel::new(index, &label).centered(ui)
        })
        .collect::<Vec<_>>();
    let x_label_refs = x_labels.iter().map(String::as_str).collect::<Vec<_>>();
    let y_label_refs = y_labels.iter().map(String::as_str).collect::<Vec<_>>();
    let nav_limits = nav_override
        .as_ref()
        .filter(|(cached, _)| cached == key)
        .map(|(_, limits)| *limits);
    let auto_range = comparison_auto_range(preview, key.operation, *log_scale);
    let mut resolved = colorbar.resolve(settings, auto_range, preview.quantiles, *log_scale);
    let plot_range = resolved.range.unwrap_or((0.0, 1.0));
    let plot_log_scale = *log_scale;
    let value_name = preview.left_label.value_name(settings).to_owned();
    let value_units = comparison_result_unit(preview, key.operation, settings).map(str::to_owned);
    let map = registered_data_colormap(settings, plot_context);
    let mut plot_hovered = false;
    let mut hover_text = None;
    let mut plot_limits = None;
    let mut plot_bounds = None;
    plot_ui.with_colormap(map, || {
        let title = format!(
            "##value-comparison-{}-{}-{}-{}-{:?}-{:?}",
            key.left.file, key.left.path, key.right.file, key.right.path, key.slice, key.operation
        );
        plot_limits = plot_ui.with_plot_setup(
            &title,
            [plot_width, plot_height],
            |setup| {
                setup.setup_axes(Some(&x_name), Some(&y_name), x_flags, y_flags);
                setup.setup_axis_limits_constraints(Axis::X1, 0.0, columns as f64);
                setup.setup_axis_limits_constraints(Axis::Y1, 0.0, rows as f64);
                setup.setup_axis_zoom_constraints(Axis::X1, 1.0, columns as f64);
                setup.setup_axis_zoom_constraints(Axis::Y1, 1.0, rows as f64);
                setup.setup_x_axis_ticks_positions(
                    XAxis::X1,
                    &x_positions,
                    Some(&x_label_refs),
                    false,
                );
                setup.setup_y_axis_ticks_positions(
                    YAxis::Y1,
                    &y_positions,
                    Some(&y_label_refs),
                    false,
                );
                if let Some(nav_limits) = nav_limits {
                    setup.setup_axes_limits(
                        nav_limits[0],
                        nav_limits[1],
                        nav_limits[2],
                        nav_limits[3],
                        PlotCond::Always,
                    );
                } else {
                    setup.setup_axes_limits(0.0, columns as f64, 0.0, rows as f64, PlotCond::Once);
                }
            },
            |plot_ui| {
                *nav_override = None;
                let limits = plot_ui.plot_limits_axes(XAxis::X1, YAxis::Y1);
                let current_limits = [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max];
                *tick_view = Some((key.clone(), current_limits));
                if visibility.any_enabled() {
                    plot_heatmap_grid(
                        plot_ui,
                        "comparison",
                        &preview.plotted,
                        key.grid,
                        plot_range,
                        [0.0, 0.0, columns as f64, rows as f64],
                        plot_log_scale,
                    );
                }
                if visibility.any_enabled()
                    && (preview.invalid > 0
                        || !visibility.positive
                        || !visibility.zero
                        || !visibility.negative)
                {
                    let draw = ui.get_window_draw_list();
                    let plot_pos = plot_ui.plot_pos();
                    let plot_size = plot_ui.plot_size();
                    let _clip = draw.push_clip_rect(
                        plot_pos,
                        [plot_pos[0] + plot_size[0], plot_pos[1] + plot_size[1]],
                        true,
                    );
                    for row in 0..key.grid[0] {
                        for column in 0..key.grid[1] {
                            let index = row * key.grid[1] + column;
                            let special = preview.specials[index];
                            let color = match special {
                                Some(special)
                                    if visibility
                                        .allows_class(preview.values[index], Some(special)) =>
                                {
                                    Some(special.color(palette))
                                }
                                Some(_) => Some(palette.background),
                                None if !visibility.allows_class(preview.values[index], None) => {
                                    Some(palette.background)
                                }
                                None => None,
                            };
                            let Some(color) = color else {
                                continue;
                            };
                            let x0 = column as f64 * columns as f64 / key.grid[1] as f64;
                            let x1 = (column + 1) as f64 * columns as f64 / key.grid[1] as f64;
                            let y0 = row as f64 * rows as f64 / key.grid[0] as f64;
                            let y1 = (row + 1) as f64 * rows as f64 / key.grid[0] as f64;
                            let first = plot_ui.plot_to_pixels_axes(
                                ImPlotPoint { x: x0, y: y1 },
                                XAxis::X1,
                                YAxis::Y1,
                            );
                            let last = plot_ui.plot_to_pixels_axes(
                                ImPlotPoint { x: x1, y: y0 },
                                XAxis::X1,
                                YAxis::Y1,
                            );
                            cover_heatmap_cell(&draw, first, last, color);
                        }
                    }
                }
                plot_hovered = plot_ui.is_plot_hovered();
                if plot_hovered {
                    let point = plot_ui.get_plot_mouse_pos_axes(XAxis::X1, YAxis::Y1);
                    if point.x >= 0.0
                        && point.y >= 0.0
                        && point.x < columns as f64
                        && point.y < rows as f64
                    {
                        let row_bin =
                            ((point.y / rows as f64) * key.grid[0] as f64).floor() as usize;
                        let col_bin =
                            ((point.x / columns as f64) * key.grid[1] as f64).floor() as usize;
                        let index = row_bin * key.grid[1] + col_bin;
                        let native_row = overview_sample_index(row_bin, rows, key.grid[0]);
                        let native_col = overview_sample_index(col_bin, columns, key.grid[1]);
                        hover_text = Some(comparison_hover_tooltip(
                            key,
                            preview,
                            index,
                            native_row,
                            native_col,
                            axis_names,
                            coordinate_axes,
                            settings,
                            decimals,
                        ));
                    }
                }
                let plot_pos = plot_ui.plot_pos();
                let plot_size = plot_ui.plot_size();
                plot_bounds = Some((
                    plot_pos,
                    [plot_pos[0] + plot_size[0], plot_pos[1] + plot_size[1]],
                ));
                current_limits
            },
        );
    });
    show_hover_tip(
        hover_tip,
        ui,
        plot_hovered,
        hover_text.as_deref(),
        settings.hover_tooltip_delay,
    );
    if let Some((figure_min, figure_max)) = plot_bounds {
        draw_value_badge(
            ui,
            palette,
            figure_min,
            figure_max,
            &value_name,
            value_units.as_deref(),
        );
    }
    let current_limits = plot_limits.unwrap_or(full_limits);
    let x_span = (current_limits[1] - current_limits[0]).max(1.0);
    let y_span = (current_limits[3] - current_limits[2]).max(1.0);
    let zoom = ((columns as f64 / x_span) * (rows as f64 / y_span)).sqrt() as f32;
    let legend_origin = [
        panel_origin[0] + available[0] - legend_width,
        panel_origin[1],
    ];
    ui.set_cursor_screen_pos(legend_origin);
    visibility.draw_comparison_panel(
        ui,
        palette,
        legend_width,
        tutorial_tips,
        preview.finite_counts,
        preview.special_counts,
    );
    let nav_origin = [legend_origin[0], ui.cursor_screen_pos()[1]];
    let nav = draw_plot_navigation(
        ui,
        "value_comparison",
        nav_origin,
        legend_width,
        zoom,
        tutorial_tips,
        None,
    );
    let mut controls_bottom = nav_origin[1] + 2.0 * PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP;
    if preview.encoding_supported {
        let encoding_origin = [legend_origin[0], controls_bottom + PLOT_CONTROL_GAP];
        ui.set_cursor_screen_pos(encoding_origin);
        if draw_value_encoding_toggle(
            ui,
            &mut visibility.encoding,
            legend_width,
            tutorial_tips,
            "value_encoding_value_comparison",
        ) {
            hover_tip.reset();
        }
        controls_bottom = encoding_origin[1] + PLOT_BUTTON_HEIGHT;
    }
    let bar_origin = [legend_origin[0], controls_bottom + PLOT_CONTROL_GAP];
    let bar_height = (plot_height - (bar_origin[1] - legend_origin[1])).max(1.0);
    let interaction = draw_colorbar(
        ui,
        ColorbarDrawContext {
            id: "value_comparison",
            origin: bar_origin,
            size: [legend_width, bar_height],
            value_units: value_units.as_deref(),
            state: colorbar,
            resolved: &mut resolved,
            logarithmic: log_scale,
            pending: false,
            presentation: ColorbarPresentation::from_settings(settings, true),
        },
    );
    let next = match nav {
        PlotNavAction::Reset => Some(full_limits),
        PlotNavAction::ZoomOut => Some(heatmap_zoom_limits(current_limits, full_limits, 0.8)),
        PlotNavAction::ZoomIn => Some(heatmap_zoom_limits(current_limits, full_limits, 1.25)),
        PlotNavAction::None | PlotNavAction::Center => None,
    };
    if let Some(next) = next {
        *nav_override = Some((key.clone(), next));
    }
    interaction
}

pub(super) fn draw(
    lab: &mut PluginLab,
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    context: PluginContext<'_>,
) -> Option<Selection> {
    let has_example = super::draw_example_pair_button(
        ui,
        lab,
        context.settings,
        context.file_paths,
        "Value comparison A + B",
    );
    if has_example {
        ui.spacing();
    }
    let state = &mut lab.value_comparison;
    initialize_encoding(state, context.settings);
    let choices = Arc::clone(
        state
            .choices
            .get_or_insert_with(|| Arc::new(numeric_datasets(context.files, 2))),
    );
    if choices.is_empty() {
        empty_state(
            ui,
            &context.settings.palette,
            if has_example {
                "Load a file with a numeric dataset of at least two dimensions, or use the example button above."
            } else {
                "Load a file with a numeric dataset of at least two dimensions."
            },
        );
        return None;
    }
    default_pair(
        state,
        &choices,
        context.selection,
        context.settings.pinned_default,
    );
    let _compact_spacing = compact_controls(ui);
    let all = choices.iter().collect::<Vec<_>>();
    let available_width = ui.content_region_avail()[0];
    let panel_gap = COMPACT_ITEM_SPACING[0];
    let panel_width = ((available_width - panel_gap) * 0.5).max(1.0);
    ui.child_window("value_dataset_controls")
        .size([panel_width, 0.0])
        .child_flags(ChildFlags::AUTO_RESIZE_Y | ChildFlags::ALWAYS_AUTO_RESIZE)
        .build(ui, || {
            let selector_available = ui.content_region_avail()[0];
            let switch_width = (PLOT_BUTTON_HEIGHT + 4.0).min((selector_available * 0.25).max(1.0));
            let selector_gap = COMPACT_ITEM_SPACING[0];
            let picker_width = (selector_available - switch_width - selector_gap).max(1.0);
            ui.child_window("value_dataset_select_column")
                .size([picker_width, 0.0])
                .child_flags(ChildFlags::AUTO_RESIZE_Y | ChildFlags::ALWAYS_AUTO_RESIZE)
                .build(ui, || {
                    let new_left = dataset_choice_picker(
                        ui,
                        "left",
                        "Left dataset · A or B",
                        &all,
                        state.left.as_ref(),
                        &mut state.left_search,
                        context.settings.tutorial_tips,
                    );
                    if let Some(left) = new_left {
                        state.left = Some(left);
                        state.right = None;
                        state.slice = None;
                        state.right_search.clear();
                        state.invalidate_preview();
                        default_pair(
                            state,
                            &choices,
                            context.selection,
                            context.settings.pinned_default,
                        );
                    }
                    let left = state.left.as_ref().unwrap();
                    let candidates = compatible_datasets(&choices, left);
                    let new_right = dataset_choice_picker(
                        ui,
                        "right",
                        "Right dataset · matching shape",
                        &candidates,
                        state.right.as_ref(),
                        &mut state.right_search,
                        context.settings.tutorial_tips,
                    );
                    if let Some(right) = new_right {
                        state.right = Some(right);
                        state.invalidate_preview();
                    }
                });
            let picker_height = (ui.item_rect_max()[1] - ui.item_rect_min()[1]).max(1.0);
            ui.same_line_with_spacing(0.0, selector_gap);
            if draw_switch_datasets_button(
                ui,
                [switch_width, picker_height],
                state.right.is_some(),
                context.settings.tutorial_tips,
                &context.settings.palette,
            ) {
                state.swap_datasets();
            }
        });
    ui.same_line_with_spacing(0.0, panel_gap);
    let left = state.left.as_ref().unwrap().clone();
    refresh_left_metadata(state, context.files, &left);
    let axis_names = state.axis_names.clone();
    let coordinate_axes = state.coordinate_axes.clone();
    let labels = axis_option_labels(&axis_names, &left.shape);
    ui.child_window("value_axis_controls")
        .size([panel_width, 0.0])
        .child_flags(ChildFlags::AUTO_RESIZE_Y | ChildFlags::ALWAYS_AUTO_RESIZE)
        .build(ui, || {
            if state.right.is_none() {
                return;
            }
            let control_width = (ui.content_region_avail()[0] - 95.0).max(80.0);
            let slice = state.slice.as_mut().unwrap();
            let mut row = slice.row_axis.unwrap_or(0);
            ui.set_next_item_width(control_width);
            if ui.combo_simple_string("Rows##value_rows", &mut row, &labels) {
                slice.row_axis = Some(row);
                if slice.column_axis == row {
                    slice.column_axis = (0..left.shape.len()).find(|&axis| axis != row).unwrap();
                }
                state.invalidate_preview();
            }
            item_tip(
                ui,
                context.settings.tutorial_tips,
                "",
                "Choose the dimension shown down the comparison preview.",
            );
            let slice = state.slice.as_mut().unwrap();
            ui.set_next_item_width(control_width);
            if ui.combo_simple_string("Columns##value_columns", &mut slice.column_axis, &labels) {
                if slice.row_axis == Some(slice.column_axis) {
                    slice.row_axis = (0..left.shape.len()).find(|&axis| axis != slice.column_axis);
                }
                state.invalidate_preview();
            }
            item_tip(
                ui,
                context.settings.tutorial_tips,
                "",
                "Choose the dimension shown across the comparison preview.",
            );
            let slice = state.slice.as_mut().unwrap();
            let mut pins_changed = false;
            for (axis, &length) in left.shape.iter().enumerate() {
                if slice.row_axis == Some(axis) || slice.column_axis == axis {
                    continue;
                }
                let mut pin = slice.pinned[axis].min(i32::MAX as usize) as i32;
                ui.set_next_item_width(control_width);
                if ui.slider(
                    format!("{}##value_pin_{axis}", axis_name(&axis_names, axis)),
                    0,
                    length.saturating_sub(1).min(i32::MAX as usize) as i32,
                    &mut pin,
                ) {
                    slice.pinned[axis] = pin as usize;
                    pins_changed = true;
                }
                item_tip(
                    ui,
                    context.settings.tutorial_tips,
                    "",
                    "Pick the fixed index for a dimension outside the preview plane.",
                );
            }
            if pins_changed {
                state.invalidate_preview();
            }
            if dataset_manipulation::segmented_control(
                ui,
                "value_operation",
                &mut state.operation,
                &[
                    (
                        Operation::Difference,
                        "Difference",
                        dataset_manipulation::SegmentIcon::Subtract,
                        "Compare Left - Right.",
                    ),
                    (
                        Operation::Ratio,
                        "Ratio",
                        dataset_manipulation::SegmentIcon::Divide,
                        "Compare Left / Right.",
                    ),
                ],
                dataset_manipulation::SegmentLayout::Horizontal,
                None,
                context.settings.tutorial_tips,
                context.settings.palette.accent,
                context.settings.palette.border,
            ) {
                state.invalidate_preview();
            }
        });
    let Some(right) = state.right.as_ref().cloned() else {
        return None;
    };
    let slice = state.slice.as_ref().unwrap().clone();
    let grid = comparison_grid(
        &left.shape,
        &slice,
        context.settings.value_comparison_max_cells,
    );
    if !state.log_scale_initialized {
        state.log_scale = context.settings.view_defaults.heatmap_log_scale;
        state.log_scale_initialized = true;
    }
    let key = PreviewKey {
        left,
        right,
        slice,
        operation: state.operation,
        grid,
        encoding: state.visibility.encoding,
    };
    if state
        .colorbar_key
        .as_ref()
        .is_some_and(|previous| previous != &key)
    {
        state.colorbar.reset_to_auto();
    }
    state.colorbar_key = Some(key.clone());
    if state
        .preview
        .as_ref()
        .is_none_or(|(cached, _)| cached != &key)
        && state.job.key().is_none_or(|running| running != &key)
        && !state.job.is_cancelled_for(&key)
    {
        state.invalidate_preview();
        state.start(context.file_paths, key.clone(), coordinate_axes);
    }
    ui.separator();
    if grid
        != [
            key.slice.rows(&key.left.shape),
            key.slice.columns(&key.left.shape),
        ]
    {
        ui.text_disabled(format!(
            "Sampled 2D preview: {} × {} cells; matching source positions are used on both sides.",
            grid[0], grid[1]
        ));
    }
    match state.preview.as_ref().filter(|(cached, _)| cached == &key) {
        Some((_, Ok(preview))) => {
            ui.text(format!(
                "{} · {} valid · {} excluded",
                key.operation.label(),
                preview.values.len() - preview.invalid,
                preview.invalid
            ));
            let interaction = draw_preview(
                ui,
                plot_ui,
                plot_context,
                &key,
                preview,
                &axis_names,
                &state.coordinate_axes,
                context.settings,
                context.settings.display_decimals,
                &mut state.hover_tip,
                &mut state.visibility,
                &mut state.colorbar,
                &mut state.log_scale,
                &mut state.tick_view,
                &mut state.nav_override,
                context.settings.tutorial_tips,
            );
            if let Some(preference) = interaction.preferred_range {
                lab.pending_color_range_preference = Some(preference);
            }
        }
        Some((_, Err(error))) => inline_error(
            ui,
            &context.settings.palette,
            format!("Could not compare datasets: {error}"),
        ),
        None => {}
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context};
    use hdf5_metno::{types::VarLenUnicode, File as Hdf5File};
    use std::str::FromStr;

    struct MetadataFixture {
        paths: [PathBuf; 2],
    }

    impl MetadataFixture {
        fn new() -> Self {
            let suffix = format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let paths = ["a", "b"].map(|slot| {
                std::env::temp_dir().join(format!(
                    "h5jive-value-comparison-metadata-{slot}-{suffix}.hdf5"
                ))
            });
            for (index, path) in paths.iter().enumerate() {
                let file = Hdf5File::create(path).unwrap();
                for (name, values, units) in [
                    ("scanline", [100.0, 200.0].as_slice(), "m"),
                    ("pixel", [0.0, 1.0, 2.0].as_slice(), "1"),
                ] {
                    let coordinate = file
                        .new_dataset::<f64>()
                        .shape([values.len()])
                        .create(name)
                        .unwrap();
                    coordinate.write_raw(values).unwrap();
                    coordinate
                        .new_attr::<VarLenUnicode>()
                        .create("units")
                        .unwrap()
                        .write_scalar(&VarLenUnicode::from_str(units).unwrap())
                        .unwrap();
                }
                let values = if index == 0 {
                    [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
                } else {
                    [1.0, 2.0, 3.0, 4.0, 5.0, 7.0]
                };
                let dataset = file
                    .new_dataset::<f64>()
                    .shape([2, 3])
                    .create("values")
                    .unwrap();
                dataset.write_raw(&values).unwrap();
                for (name, text) in [
                    ("long_name", "Radiative flux"),
                    ("units", "W"),
                    ("dimensions", "scanline pixel"),
                ] {
                    dataset
                        .new_attr::<VarLenUnicode>()
                        .create(name)
                        .unwrap()
                        .write_scalar(&VarLenUnicode::from_str(text).unwrap())
                        .unwrap();
                }
                dataset
                    .new_attr::<f64>()
                    .create("scale_factor")
                    .unwrap()
                    .write_scalar(&2.0)
                    .unwrap();
                dataset
                    .new_attr::<f64>()
                    .create("add_offset")
                    .unwrap()
                    .write_scalar(&1.0)
                    .unwrap();
            }
            Self { paths }
        }

        fn files(&self) -> [File; 2] {
            self.paths.each_ref().map(|path| File::open(path).unwrap())
        }
    }

    impl Drop for MetadataFixture {
        fn drop(&mut self) {
            for path in &self.paths {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn metadata_key(encoding: ValueEncoding) -> (DatasetChoice, DatasetChoice, PreviewKey) {
        let shape = vec![2, 3];
        let left = DatasetChoice {
            file: 0,
            path: "/values".into(),
            shape: shape.clone(),
        };
        let right = DatasetChoice {
            file: 1,
            path: "/values".into(),
            shape,
        };
        let key = PreviewKey {
            left: left.clone(),
            right: right.clone(),
            slice: TableSlice::new(&left.shape, PinnedDefault::Start),
            operation: Operation::Difference,
            grid: [2, 3],
            encoding,
        };
        (left, right, key)
    }

    fn demos() -> ([PathBuf; 2], [File; 2]) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison");
        let paths = ["value_demo_a.hdf5", "value_demo_b.hdf5"].map(|name| root.join(name));
        let files = paths.each_ref().map(|path| File::open(path).unwrap());
        (paths, files)
    }

    #[test]
    fn matching_picker_offers_cross_file_and_same_file_pairs_only() {
        let (_, files) = demos();
        let choices = numeric_datasets(&files, 2);
        let first = choices
            .iter()
            .find(|choice| choice.file == 0 && choice.path == "/field/plane")
            .unwrap();
        let matching = compatible_datasets(&choices, first);
        assert!(matching
            .iter()
            .any(|choice| choice.file == 1 && choice.path == "/field/plane"));
        assert!(matching
            .iter()
            .any(|choice| choice.file == 0 && choice.path == "/field/reference"));
        assert!(!matching
            .iter()
            .any(|choice| choice.file == 0 && choice.path == "/field/cube"));
        let other = choices
            .iter()
            .find(|choice| choice.file == 0 && choice.path == "/field/other_shape")
            .unwrap();
        assert!(!compatible_datasets(&choices, other)
            .iter()
            .any(|choice| choice.file == 1 && choice.path == "/field/other_shape"));
    }

    #[test]
    fn left_dataset_dimension_names_label_the_axis_selectors() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-value-comparison-axis-names-{}.hdf5",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let file = Hdf5File::create(&path).unwrap();
            let dataset = file
                .new_dataset::<f64>()
                .shape([2, 3])
                .create("values")
                .unwrap();
            dataset.write_raw(&[0.0; 6]).unwrap();
            let names = VarLenUnicode::from_str("time latitude").unwrap();
            dataset
                .new_attr::<VarLenUnicode>()
                .create("dimensions")
                .unwrap()
                .write_scalar(&names)
                .unwrap();
        }
        let file = File::open(&path).unwrap();
        let left = DatasetChoice {
            file: 0,
            path: "/values".into(),
            shape: vec![2, 3],
        };
        let mut state = State::default();
        refresh_left_metadata(&mut state, std::slice::from_ref(&file), &left);
        assert_eq!(state.axis_names, ["time", "latitude"]);
        assert_eq!(
            axis_option_labels(&state.axis_names, &left.shape),
            ["time (2)", "latitude (3)"]
        );
        assert_eq!(axis_name(&state.axis_names, 0), "time");
        assert_eq!(axis_name(&state.axis_names, 1), "latitude");
        drop(file);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn comparison_uses_primary_coordinate_value_and_unit_metadata() {
        let fixture = MetadataFixture::new();
        let files = fixture.files();
        let (left, _, key) = metadata_key(ValueEncoding::Physical);
        let mut state = State::default();
        refresh_left_metadata(&mut state, &files, &left);
        assert_eq!(state.axis_names, ["scanline", "pixel"]);
        assert_eq!(state.coordinate_axes.len(), 2);
        assert_eq!(state.coordinate_axes[0].units.as_deref(), Some("m"));
        assert_eq!(state.coordinate_axes[1].units.as_deref(), Some("1"));

        let preview = load_preview(
            &fixture.paths[0],
            &fixture.paths[1],
            &state.coordinate_axes,
            &key,
            &|| false,
        )
        .unwrap();
        assert!(preview.encoding_supported);
        assert_eq!(
            preview.left_label.long_name.as_deref(),
            Some("Radiative flux")
        );
        assert_eq!(preview.left_label.units.as_deref(), Some("W"));
        assert_eq!(preview.right_label.units.as_deref(), Some("W"));
        assert_eq!(preview.row_coordinates, [Some(100.0), Some(200.0)]);
        assert_eq!(
            preview.column_coordinates,
            [Some(0.0), Some(1.0), Some(2.0)]
        );
        assert_eq!(preview.left_values, [3.0, 5.0, 7.0, 9.0, 11.0, 13.0]);
        assert_eq!(preview.right_values, [3.0, 5.0, 7.0, 9.0, 11.0, 15.0]);
        assert_eq!(preview.values, [0.0, 0.0, 0.0, 0.0, 0.0, -2.0]);

        let mut settings = Settings::load().unwrap();
        assert_eq!(
            figure_axis_label(&state.axis_names, &state.coordinate_axes, 0, &settings),
            "scanline (m)"
        );
        assert_eq!(
            figure_axis_label(&state.axis_names, &state.coordinate_axes, 1, &settings),
            "pixel"
        );
        assert_eq!(
            coordinate_axis_unit(&state.coordinate_axes, 0, &settings),
            Some("m")
        );
        assert_eq!(
            coordinate_axis_unit(&state.coordinate_axes, 1, &settings),
            None
        );
        assert_eq!(coordinate_tick_label(0, Some(100.0), 2), "0 (100)");
        assert_eq!(coordinate_tick_label(1, Some(1.0), 2), "1");
        assert_eq!(
            comparison_result_unit(&preview, Operation::Difference, &settings),
            Some("W")
        );
        assert_eq!(
            comparison_result_unit(&preview, Operation::Ratio, &settings),
            None
        );
        let text = comparison_hover_tooltip(
            &key,
            &preview,
            5,
            1,
            2,
            &state.axis_names,
            &state.coordinate_axes,
            &settings,
            2,
        );
        assert_eq!(
            text,
            "Comparison cell\nValue: -2\nUnit: W\nX: pixel 2\nY: scanline 1 (200 m)\nLeft: 13 W\nRight: 15 W\nOperation: Left - Right"
        );

        settings.show_axis_units = false;
        settings.show_value_units = false;
        assert_eq!(
            figure_axis_label(&state.axis_names, &state.coordinate_axes, 0, &settings),
            "scanline"
        );
        assert_eq!(
            coordinate_axis_unit(&state.coordinate_axes, 0, &settings),
            None
        );
        assert_eq!(
            comparison_result_unit(&preview, Operation::Difference, &settings),
            None
        );
    }

    #[test]
    fn comparison_physical_and_stored_modes_use_packed_values() {
        let fixture = MetadataFixture::new();
        let files = fixture.files();
        let left_axes = files[0].coordinate_axes("/values").unwrap();

        let (_, _, mut key) = metadata_key(ValueEncoding::Physical);
        let physical = load_preview(
            &fixture.paths[0],
            &fixture.paths[1],
            &left_axes,
            &key,
            &|| false,
        )
        .unwrap();
        assert_eq!(physical.left_values[5], 13.0);
        assert_eq!(physical.right_values[5], 15.0);
        assert_eq!(physical.values[5], -2.0);
        assert_eq!(
            comparison_auto_range(&physical, Operation::Difference, false),
            Some((-2.0, 2.0))
        );

        key.encoding = ValueEncoding::Stored;
        let stored = load_preview(
            &fixture.paths[0],
            &fixture.paths[1],
            &left_axes,
            &key,
            &|| false,
        )
        .unwrap();
        assert_eq!(stored.left_values[5], 6.0);
        assert_eq!(stored.right_values[5], 7.0);
        assert_eq!(stored.values[5], -1.0);
        assert_eq!(
            comparison_auto_range(&stored, Operation::Difference, false),
            Some((-1.0, 1.0))
        );
    }

    #[test]
    fn comparison_encoding_initializes_from_settings_once() {
        let mut settings = Settings::load().unwrap();
        settings.value_encoding = ValueEncoding::Stored;
        let mut state = State::default();
        initialize_encoding(&mut state, &settings);
        assert_eq!(state.visibility.encoding, ValueEncoding::Stored);
        state.visibility.encoding = ValueEncoding::Physical;
        initialize_encoding(&mut state, &settings);
        assert_eq!(state.visibility.encoding, ValueEncoding::Physical);
    }

    #[test]
    fn comparison_auto_quantile_ranges_and_result_units() {
        let first = comparison_quantile_ranges(&[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, -10.0], &[None; 7]);
        assert_eq!(first.quartiles, Some((0.5, 3.5)));
        assert!((first.percentiles.unwrap().0 - -8.8).abs() < 1e-10);
        assert!((first.percentiles.unwrap().1 - 4.88).abs() < 1e-10);
        let second = comparison_quantile_ranges(
            &[f64::NAN, 1.0, 2.0, 3.0, 4.0],
            &[Some(SpecialValue::Nan), None, None, None, None],
        );
        assert_eq!(second.quartiles, Some((1.75, 3.25)));
        assert!((second.percentiles.unwrap().0 - 1.06).abs() < 1e-10);
        assert!((second.percentiles.unwrap().1 - 3.94).abs() < 1e-10);
        assert_eq!(
            comparison_quantile_ranges(&[f64::NAN], &[Some(SpecialValue::Nan)]),
            QuantileRanges::default()
        );

        let mut preview = Preview {
            values: Vec::new(),
            left_values: Vec::new(),
            right_values: Vec::new(),
            plotted: Vec::new(),
            specials: Vec::new(),
            finite_counts: [0; 3],
            special_counts: [0; 4],
            ranges: ColorRanges {
                linear: Some((-2.0, 5.0)),
                logarithmic: Some((1.0, 4.0)),
            },
            quantiles: QuantileRanges {
                quartiles: Some((0.0, 2.0)),
                percentiles: Some((1.0, 4.0)),
            },
            invalid: 0,
            left_label: DatasetLabelMetadata {
                long_name: None,
                units: Some("K".into()),
            },
            right_label: DatasetLabelMetadata {
                long_name: None,
                units: Some("K".into()),
            },
            row_coordinates: Vec::new(),
            column_coordinates: Vec::new(),
            encoding_supported: false,
        };
        let settings = Settings::load().unwrap();
        assert_eq!(
            comparison_auto_range(&preview, Operation::Difference, false),
            Some((-5.0, 5.0))
        );
        assert_eq!(
            comparison_auto_range(&preview, Operation::Difference, true),
            Some((1.0, 4.0))
        );
        assert_eq!(
            comparison_auto_range(&preview, Operation::Ratio, false),
            Some((-2.0, 5.0))
        );
        preview.ranges.linear = Some((0.0, 0.0));
        assert_eq!(
            comparison_auto_range(&preview, Operation::Difference, false),
            Some((-1.0, 1.0))
        );
        assert_eq!(
            comparison_result_unit(&preview, Operation::Difference, &settings),
            Some("K")
        );
        assert_eq!(
            comparison_result_unit(&preview, Operation::Ratio, &settings),
            None
        );
        preview.right_label.units = Some("m".into());
        assert_eq!(
            comparison_result_unit(&preview, Operation::Difference, &settings),
            None
        );
        preview.left_label.units = Some("1".into());
        preview.right_label.units = Some("1".into());
        assert_eq!(
            comparison_result_unit(&preview, Operation::Difference, &settings),
            None
        );
    }

    #[test]
    fn demo_preview_compares_same_positions_and_pinned_planes() {
        let (paths, files) = demos();
        let choices = numeric_datasets(&files, 2);
        let pick = |file, path| {
            choices
                .iter()
                .find(|choice| choice.file == file && choice.path == path)
                .unwrap()
                .clone()
        };
        let left = pick(0, "/field/plane");
        let right = pick(1, "/field/plane");
        let slice = TableSlice::new(&left.shape, PinnedDefault::Start);
        let mut key = PreviewKey {
            left,
            right,
            slice,
            operation: Operation::Difference,
            grid: [96, 128],
            encoding: ValueEncoding::Physical,
        };
        let preview = load_preview(&paths[0], &paths[1], &[], &key, &|| false).unwrap();
        assert_eq!(preview.values.len(), 96 * 128);
        assert_eq!(preview.special_counts, [120, 120, 120, 120]);
        assert_eq!(preview.invalid, 480);
        assert!(preview.finite_counts[0] > 0);
        assert!(preview.finite_counts[1] >= 72);
        assert!(preview.finite_counts[2] > 0);
        assert!(preview.values.iter().copied().fold(f64::INFINITY, f64::min) < -0.1);
        assert!(
            preview
                .values
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max)
                > 0.1
        );
        key.operation = Operation::Ratio;
        let preview = load_preview(&paths[0], &paths[1], &[], &key, &|| false).unwrap();
        assert_eq!(preview.special_counts, [240, 120, 120, 120]);
        assert!(preview.values.iter().copied().fold(f64::INFINITY, f64::min) < 0.85);
        assert!(
            preview
                .values
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max)
                > 1.1
        );
        key.left = pick(0, "/field/cube");
        key.right = pick(1, "/field/cube");
        key.slice = TableSlice::new(&key.left.shape, PinnedDefault::Start);
        key.slice.pinned[0] = 1;
        key.slice.row_axis = Some(1);
        key.slice.column_axis = 2;
        key.operation = Operation::Difference;
        key.grid = [48, 64];
        let preview = load_preview(&paths[0], &paths[1], &[], &key, &|| false).unwrap();
        assert_eq!(preview.values.len(), 48 * 64);
        assert!(preview.values.iter().any(|value| *value < -0.1));
        assert!(preview.values.iter().any(|value| *value > 0.1));
    }

    #[test]
    fn arithmetic_excludes_fill_and_zero_denominator() {
        assert_eq!(
            compare_cell(8.0, 2.0, None, None, Operation::Difference),
            6.0
        );
        assert_eq!(compare_cell(8.0, 2.0, None, None, Operation::Ratio), 4.0);
        assert!(compare_cell(8.0, 0.0, None, None, Operation::Ratio).is_nan());
        assert!(compare_cell(-999.0, 2.0, Some(-999.0), None, Operation::Difference).is_nan());
        assert!(compare_cell(f64::NAN, 2.0, None, None, Operation::Difference).is_nan());
    }

    #[test]
    fn preview_specials_match_excluded_input_and_arithmetic_classes() {
        assert_eq!(
            comparison_special(-999.0, 2.0, Some(-999.0), None, Operation::Difference),
            Some(SpecialValue::Fill)
        );
        assert_eq!(
            comparison_special(f64::NAN, 2.0, None, None, Operation::Difference),
            Some(SpecialValue::Nan)
        );
        assert_eq!(
            comparison_special(f64::INFINITY, 2.0, None, None, Operation::Difference),
            Some(SpecialValue::PositiveInf)
        );
        assert_eq!(
            comparison_special(2.0, f64::NEG_INFINITY, None, None, Operation::Ratio),
            Some(SpecialValue::NegativeInf)
        );
        assert_eq!(
            comparison_special(2.0, 0.0, None, None, Operation::Ratio),
            Some(SpecialValue::Nan)
        );
        assert_eq!(
            comparison_special(2.0, 1.0, None, None, Operation::Difference),
            None
        );
        assert_eq!(
            count_specials(&[
                Some(SpecialValue::Nan),
                Some(SpecialValue::Fill),
                Some(SpecialValue::Fill),
                Some(SpecialValue::PositiveInf),
                None,
            ]),
            [1, 2, 1, 0]
        );
    }

    #[test]
    fn comparison_hover_tooltip_uses_the_shared_structured_layout() {
        let shape = vec![4, 5];
        let key = PreviewKey {
            left: DatasetChoice {
                file: 0,
                path: "/field/left".into(),
                shape: shape.clone(),
            },
            right: DatasetChoice {
                file: 1,
                path: "/field/right".into(),
                shape,
            },
            slice: TableSlice {
                row_axis: Some(0),
                column_axis: 1,
                pinned: vec![0, 0],
            },
            operation: Operation::Difference,
            grid: [4, 5],
            encoding: ValueEncoding::Physical,
        };
        let preview = Preview {
            values: vec![6.5],
            left_values: vec![8.5],
            right_values: vec![2.0],
            plotted: vec![6.5],
            specials: vec![None],
            finite_counts: [1, 0, 0],
            special_counts: [0; 4],
            ranges: ColorRanges {
                linear: Some((0.0, 6.5)),
                logarithmic: Some((6.5, 6.5)),
            },
            quantiles: QuantileRanges {
                quartiles: Some((2.0, 5.5)),
                percentiles: Some((2.5, 5.0)),
            },
            invalid: 0,
            left_label: DatasetLabelMetadata {
                long_name: Some("Temperature".into()),
                units: Some("K".into()),
            },
            right_label: DatasetLabelMetadata {
                long_name: Some("Temperature".into()),
                units: Some("K".into()),
            },
            row_coordinates: vec![None; 4],
            column_coordinates: vec![None; 5],
            encoding_supported: false,
        };
        let settings = Settings::load().unwrap();
        let axes = ["latitude".to_owned(), "longitude".to_owned()];
        let coordinate_axes = [];
        let text = comparison_hover_tooltip(
            &key,
            &preview,
            0,
            2,
            3,
            &axes,
            &coordinate_axes,
            &settings,
            2,
        );
        assert_eq!(
            text,
            "Comparison cell\nValue: 6.5\nUnit: K\nX: longitude 3\nY: latitude 2\nLeft: 8.5 K\nRight: 2 K\nOperation: Left - Right"
        );

        let mut sampled_key = key.clone();
        sampled_key.grid = [2, 3];
        let mut excluded = preview;
        excluded.values[0] = f64::NAN;
        excluded.specials[0] = Some(SpecialValue::Fill);
        let text = comparison_hover_tooltip(
            &sampled_key,
            &excluded,
            0,
            2,
            3,
            &axes,
            &coordinate_axes,
            &settings,
            2,
        );
        assert_eq!(
            text,
            "Sampled excluded comparison cell\nValue: Fill\nX: longitude 3\nY: latitude 2\nLeft: 8.5 K\nRight: 2 K\nOperation: Left - Right"
        );

        let unity = Preview {
            values: vec![6.5],
            left_values: vec![8.5],
            right_values: vec![2.0],
            plotted: vec![6.5],
            specials: vec![None],
            finite_counts: [1, 0, 0],
            special_counts: [0; 4],
            ranges: ColorRanges {
                linear: Some((0.0, 6.5)),
                logarithmic: Some((6.5, 6.5)),
            },
            quantiles: QuantileRanges {
                quartiles: Some((2.0, 5.5)),
                percentiles: Some((2.5, 5.0)),
            },
            invalid: 0,
            left_label: DatasetLabelMetadata {
                long_name: None,
                units: Some("1".into()),
            },
            right_label: DatasetLabelMetadata {
                long_name: None,
                units: Some("1".into()),
            },
            row_coordinates: vec![None; 4],
            column_coordinates: vec![None; 5],
            encoding_supported: false,
        };
        let text =
            comparison_hover_tooltip(&key, &unity, 0, 2, 3, &axes, &coordinate_axes, &settings, 2);
        assert_eq!(
            text,
            "Comparison cell\nValue: 6.5\nX: longitude 3\nY: latitude 2\nLeft: 8.5\nRight: 2\nOperation: Left - Right"
        );
    }

    #[test]
    fn plugin_heatmap_renders_with_its_own_state() {
        let (paths, mut files) = demos();
        let choices = numeric_datasets(&files, 2);
        let left = choices
            .iter()
            .find(|choice| choice.file == 0 && choice.path == "/field/plane")
            .unwrap()
            .clone();
        let right = choices
            .iter()
            .find(|choice| choice.file == 1 && choice.path == "/field/plane")
            .unwrap()
            .clone();
        let slice = TableSlice::new(&left.shape, PinnedDefault::Start);
        let key = PreviewKey {
            left: left.clone(),
            right: right.clone(),
            slice,
            operation: Operation::Difference,
            grid: [96, 128],
            encoding: ValueEncoding::Physical,
        };
        let mut preview = load_preview(&paths[0], &paths[1], &[], &key, &|| false).unwrap();
        assert_eq!(preview.special_counts, [120, 120, 120, 120]);
        preview.encoding_supported = true;
        let settings = Settings::load().unwrap();
        let browser = DatasetBrowser::new(&[]);
        let mut picker_request = None;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1100.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_ctx = PlotContext::create(&context);
        let mut lab = PluginLab::default();
        lab.selected = 1;
        lab.value_comparison.left = Some(left);
        lab.value_comparison.right = Some(right);
        lab.value_comparison.slice = Some(key.slice.clone());
        lab.value_comparison.preview = Some((key, Ok(preview)));
        let ui = context.frame();
        let plot_ui = plot_ctx.get_plot_ui(ui);
        ui.window("Plugin Lab")
            .size([1000.0, 720.0], Condition::Always)
            .build(|| {
                assert!(lab
                    .draw(
                        ui,
                        &plot_ui,
                        &plot_ctx,
                        &mut files,
                        &paths,
                        &settings,
                        None,
                        [true, true],
                        &browser,
                        &mut picker_request,
                        &mut NoticeCenter::default(),
                    )
                    .is_none());
            });
        context.end_frame();
    }

    #[test]
    fn plugin_renders_primary_coordinates_and_encoding_controls() {
        let fixture = MetadataFixture::new();
        let paths = fixture.paths.clone();
        let mut files = fixture.files();
        let (left, right, key) = metadata_key(ValueEncoding::Physical);
        let axes = files[0].coordinate_axes("/values").unwrap();
        let preview = load_preview(&paths[0], &paths[1], &axes, &key, &|| false).unwrap();
        assert!(preview.encoding_supported);
        let settings = Settings::load().unwrap();
        let browser = DatasetBrowser::new(&[]);
        let mut picker_request = None;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1100.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_ctx = PlotContext::create(&context);
        let mut lab = PluginLab::default();
        lab.selected = 1;
        lab.value_comparison.left = Some(left);
        lab.value_comparison.right = Some(right);
        lab.value_comparison.slice = Some(key.slice.clone());
        lab.value_comparison.preview = Some((key, Ok(preview)));
        let ui = context.frame();
        let plot_ui = plot_ctx.get_plot_ui(ui);
        ui.window("Plugin Lab")
            .size([1000.0, 720.0], Condition::Always)
            .build(|| {
                assert!(lab
                    .draw(
                        ui,
                        &plot_ui,
                        &plot_ctx,
                        &mut files,
                        &paths,
                        &settings,
                        None,
                        [true, true],
                        &browser,
                        &mut picker_request,
                        &mut NoticeCenter::default(),
                    )
                    .is_none());
            });
        context.end_frame();
    }

    #[test]
    fn comparison_panel_has_no_scroll_overflow() {
        let fixture = MetadataFixture::new();
        let paths = fixture.paths.clone();
        let files = fixture.files();
        let (left, right, key) = metadata_key(ValueEncoding::Physical);
        let axes = files[0].coordinate_axes("/values").unwrap();
        let preview = load_preview(&paths[0], &paths[1], &axes, &key, &|| false).unwrap();
        let settings = Settings::load().unwrap();
        let browser = DatasetBrowser::new(&[]);
        let mut picker_request = None;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1100.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_ctx = PlotContext::create(&context);
        let mut lab = PluginLab::default();
        lab.selected = 1;
        lab.value_comparison.left = Some(left);
        lab.value_comparison.right = Some(right);
        lab.value_comparison.slice = Some(key.slice.clone());
        lab.value_comparison.choices = Some(Arc::new(numeric_datasets(&files, 2)));
        lab.value_comparison.preview = Some((key, Ok(preview)));
        for frame in 0..3 {
            let ui = context.frame();
            let plot_ui = plot_ctx.get_plot_ui(ui);
            let mut scroll = [0.0; 2];
            ui.window("Plugin Lab")
                .size([1000.0, 720.0], Condition::Always)
                .build(|| {
                    ui.child_window("rail").size([76.0, 0.0]).build(ui, || {
                        ui.dummy([76.0, 56.0]);
                    });
                    ui.same_line_with_spacing(0.0, 16.0);
                    ui.child_window("plugin_tab_content")
                        .size([0.0, 0.0])
                        .build(ui, || {
                            ui.text("Dataset value comparison");
                            ui.separator();
                            let _ = draw(
                                &mut lab,
                                ui,
                                &plot_ui,
                                &plot_ctx,
                                PluginContext {
                                    files: &files,
                                    file_paths: &paths,
                                    settings: &settings,
                                    selection: None,
                                    write_allowed: [true, true],
                                    browser: &browser,
                                    picker_request: &mut picker_request,
                                    notices: &mut NoticeCenter::default(),
                                },
                            );
                            scroll = [ui.scroll_max_x(), ui.scroll_max_y()];
                        });
                });
            assert_eq!(
                scroll,
                [0.0, 0.0],
                "frame {frame} overflowed the plugin panel"
            );
            context.end_frame();
        }
    }

    #[test]
    fn comparison_swap_exchanges_datasets_and_clears_cached_results() {
        let (left, right, key) = metadata_key(ValueEncoding::Physical);
        let mut state = State::default();
        state.left = Some(left.clone());
        state.right = Some(right.clone());
        state.left_search = "left".into();
        state.right_search = "right".into();
        state.preview = Some((key.clone(), Err("cached".into())));
        state.colorbar_key = Some(key);
        state.axis_names_key = Some((left.file, left.path.clone()));

        assert!(state.swap_datasets());
        assert_eq!(state.left.as_ref(), Some(&right));
        assert_eq!(state.right.as_ref(), Some(&left));
        assert_eq!(state.left_search, "right");
        assert_eq!(state.right_search, "left");
        assert!(state.preview.is_none());
        assert!(state.colorbar_key.is_none());
        assert!(state.axis_names_key.is_none());

        state.right = None;
        let retained_left = state.left.clone();
        assert!(!state.swap_datasets());
        assert_eq!(state.left, retained_left);
    }
}
