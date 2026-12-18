use super::common::resolve_output_path;
use super::*;
use crate::app::coastlines;
use crate::platform::directories::user_home_directory;
use h5jive_data::{
    export_subset_with_options, inspect_subset_product_with_rules,
    preview_subset_coverage_with_filter, CoveragePreview, MosaicChannelRange, MosaicLimits,
    MosaicMethod, MosaicSampling, ScanFilter, SubsetBounds, SubsetMode, SubsetRequest,
    SubsetVariable,
};
use std::{path::PathBuf, sync::Arc};

pub(super) struct State {
    source: usize,
    product_selection: Option<(usize, u64, ProductRange, Arc<Vec<PathBuf>>)>,
    available: Option<(usize, u64, ProductAvailability)>,
    from_date: String,
    through_date: String,
    from_orbit: String,
    through_orbit: String,
    west: String,
    south: String,
    east: String,
    north: String,
    variables: Vec<SubsetVariable>,
    enabled: Vec<bool>,
    variable_search: String,
    inspected: Option<PathBuf>,
    inspection: BackgroundJob<PathBuf, Vec<SubsetVariable>>,
    coverage: Option<CoveragePreview>,
    coverage_job: BackgroundJob<(), CoveragePreview>,
    coverage_error: Option<String>,
    mode: SubsetMode,
    series_group: String,
    series_dimension: String,
    mosaic_method: MosaicMethod,
    mosaic_sampling: MosaicSampling,
    scan_filter: ScanFilter,
    resolution: String,
    channel_range: String,
    pub(super) output: String,
    export_job: BackgroundJob<(), String>,
    snapshot_preview: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            source: 0,
            product_selection: None,
            available: None,
            from_date: String::new(),
            through_date: String::new(),
            from_orbit: String::new(),
            through_orbit: String::new(),
            west: "-180".into(),
            south: "-90".into(),
            east: "180".into(),
            north: "90".into(),
            variables: Vec::new(),
            enabled: Vec::new(),
            variable_search: String::new(),
            inspected: None,
            inspection: BackgroundJob::default(),
            coverage: None,
            coverage_job: BackgroundJob::default(),
            coverage_error: None,
            mode: SubsetMode::Mosaic,
            series_group: String::new(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::FootprintOverlap,
            scan_filter: ScanFilter::Forward,
            resolution: "1".into(),
            channel_range: String::new(),
            output: default_output_path(user_home_directory()),
            export_job: BackgroundJob::default(),
            snapshot_preview: false,
        }
    }
}
impl State {
    pub(super) fn configure_snapshot(&mut self, options: &super::SnapshotOptions) {
        self.source = options.source;
        self.from_date = options.from_date.clone();
        self.through_date = options.through_date.clone();
        [self.west, self.south, self.east, self.north] =
            options.bounds.map(|value| value.to_string());
        self.snapshot_preview = options.preview;
    }

    pub(super) fn select_snapshot_variables(
        &mut self,
        options: &super::SnapshotOptions,
    ) -> Result<(), String> {
        if self.variables.is_empty() || self.inspection.is_busy() {
            return Ok(());
        }
        for requested in &options.variables {
            let index = self
                .variables
                .iter()
                .position(|variable| {
                    variable.path.trim_start_matches('/') == requested.trim_start_matches('/')
                })
                .ok_or_else(|| format!("Screenshot subset variable was not found: {requested}"))?;
            self.enabled[index] = true;
        }
        Ok(())
    }

    pub(super) fn snapshot_ready(&self, options: &super::SnapshotOptions) -> bool {
        if self.variables.is_empty() || self.inspection.is_busy() {
            return false;
        }
        if options.preview && self.coverage.is_none() {
            return false;
        }
        if options.variables.is_empty() {
            return self.enabled.iter().any(|enabled| *enabled);
        }
        options.variables.iter().all(|requested| {
            let requested = requested.trim_start_matches('/');
            self.variables
                .iter()
                .zip(&self.enabled)
                .any(|(variable, enabled)| {
                    *enabled && variable.path.trim_start_matches('/') == requested
                })
        })
    }

    pub fn invalidate(&mut self) {
        self.product_selection = None;
        self.available = None;
        self.inspected = None;
        self.inspection.cancel();
        self.variables.clear();
        self.enabled.clear();
        self.variable_search.clear();
        self.coverage = None;
        self.coverage_job.cancel();
        self.coverage_error = None;
        self.scan_filter = ScanFilter::Forward;
    }
    pub fn poll(&mut self, notices: &mut NoticeCenter) -> bool {
        let mut changed = false;
        if let Some((_, result)) = self.inspection.poll("Product inspection stopped") {
            match result {
                Ok(vars) => {
                    self.enabled = vec![false; vars.len()];
                    if !vars.is_empty() {
                        if vars[0].shape.len() == 4 {
                            self.mode = SubsetMode::Native;
                        }
                        self.scan_filter = vars
                            .iter()
                            .find_map(|variable| variable.scan.as_ref())
                            .map_or(ScanFilter::Forward, |scan| scan.default_filter);
                    }
                    self.variables = vars;
                    changed = true;
                }
                Err(e) => {
                    notices.error(e);
                    changed = true;
                }
            }
        }
        if let Some((_, result)) = self.coverage_job.poll("Coverage preview stopped") {
            match result {
                Ok(preview) => {
                    self.coverage = Some(preview);
                    self.coverage_error = None;
                    changed = true;
                }
                Err(e) => {
                    notices.error(format!("Coverage preview stopped: {e}"));
                    self.coverage_error = Some(e);
                    changed = true;
                }
            }
        }
        if let Some((_, result)) = self.export_job.poll("Export worker stopped") {
            match result {
                Ok(message) => notices.success(message),
                Err(error) => notices.error(format!("Could not export: {error}")),
            }
            changed = true;
        }
        changed
            || self.inspection.is_busy()
            || self.coverage_job.is_busy()
            || self.export_job.is_busy()
    }

    pub fn active_tasks(&self) -> Vec<PluginLoadingTask> {
        let mut tasks = Vec::new();
        if self.inspection.is_busy() {
            tasks.push(PluginLoadingTask::ProductInspection);
        }
        if self.coverage_job.is_busy() {
            tasks.push(PluginLoadingTask::CoveragePreview);
        }
        if self.export_job.is_busy() {
            tasks.push(PluginLoadingTask::SubsetExport);
        }
        tasks
    }

    pub fn cancel_task(&mut self, task: PluginLoadingTask) {
        match task {
            PluginLoadingTask::ProductInspection => {
                self.inspection.cancel();
            }
            PluginLoadingTask::CoveragePreview => {
                self.coverage_job.cancel();
            }
            _ => {}
        }
    }
    fn bounds(&self) -> Result<SubsetBounds, String> {
        let parse = |s: &str| {
            s.trim()
                .parse::<f64>()
                .map_err(|_| format!("Invalid geographic bound: {s}"))
        };
        let bounds = SubsetBounds {
            west: parse(&self.west)?,
            south: parse(&self.south)?,
            east: parse(&self.east)?,
            north: parse(&self.north)?,
        };
        if bounds.valid() {
            Ok(bounds)
        } else {
            Err("Use latitudes from -90 to 90 and longitudes from -180 to 180; south must be below north".into())
        }
    }
}
fn selected_products(context: &PluginContext<'_>, state: &mut State) -> Arc<Vec<PathBuf>> {
    let Some(source) = context.settings.dataset_sources.get(state.source) else {
        return Arc::new(Vec::new());
    };
    let range = ProductRange {
        from_date: state.from_date.clone(),
        through_date: state.through_date.clone(),
        from_orbit: state.from_orbit.clone(),
        through_orbit: state.through_orbit.clone(),
    };
    let revision = context.browser.products_revision();
    if let Some((source, old_revision, old_range, paths)) = &state.product_selection {
        if *source == state.source && *old_revision == revision && *old_range == range {
            return Arc::clone(paths);
        }
    }
    state.coverage = None;
    state.coverage_job.cancel();
    state.coverage_error = None;
    let paths: Arc<Vec<PathBuf>> = Arc::new(
        range
            .select(context.browser.products(state.source))
            .into_iter()
            .map(|product| source.root.join(&product.relative_path))
            .collect(),
    );
    if state.inspected.as_ref() != paths.first() {
        state.inspected = None;
        state.inspection.cancel();
        state.variables.clear();
        state.enabled.clear();
        state.variable_search.clear();
    }
    state.product_selection = Some((state.source, revision, range, Arc::clone(&paths)));
    paths
}
fn selected_variables(state: &State) -> Vec<SubsetVariable> {
    state
        .variables
        .iter()
        .zip(&state.enabled)
        .filter_map(|(v, &enabled)| enabled.then_some(v.clone()))
        .collect()
}
fn default_output_path(home: Option<PathBuf>) -> String {
    super::common::default_output_path(home, Some("Pictures"), "subset.nc")
}
#[derive(Debug, PartialEq, Eq)]
struct MosaicVariableBudget {
    label: String,
    channeled: bool,
    channels: usize,
    values: usize,
}
#[derive(Debug, PartialEq, Eq)]
struct MosaicBudget {
    width: usize,
    height: usize,
    cells: usize,
    variables: Vec<MosaicVariableBudget>,
    limits: MosaicLimits,
}
impl MosaicBudget {
    fn cells_limit_reached(&self) -> bool {
        self.cells >= self.limits.max_cells
    }
    fn variable_limit_reached(&self, variable: &MosaicVariableBudget) -> bool {
        variable.values >= self.limits.max_values
    }
    fn limit_reached(&self) -> bool {
        self.cells_limit_reached()
            || self
                .variables
                .iter()
                .any(|variable| self.variable_limit_reached(variable))
    }
}
fn selected_channel_limit(variables: &[SubsetVariable]) -> Option<usize> {
    variables
        .iter()
        .filter(|variable| variable.shape.len() == 4)
        .map(|variable| variable.shape[3])
        .min()
}
fn parse_channel_range(
    text: &str,
    variables: &[SubsetVariable],
) -> Result<Option<MosaicChannelRange>, String> {
    if selected_channel_limit(variables).is_none() {
        return Ok(None);
    }
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("all") {
        return Ok(None);
    }
    let parse = |value: &str| {
        value
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|value| *value > 0)
    };
    let (start, end) = if let Some((start, end)) = text.split_once('-') {
        (
            parse(start).ok_or("Use 1-based channels such as 1 or 3-8.")?,
            parse(end).ok_or("Use 1-based channels such as 1 or 3-8.")?,
        )
    } else {
        let channel = parse(text).ok_or("Use 1-based channels such as 1 or 3-8.")?;
        (channel, channel)
    };
    if end < start {
        return Err("The last channel must be greater than or equal to the first.".into());
    }
    for variable in variables
        .iter()
        .filter(|variable| variable.shape.len() == 4)
    {
        let channels = variable.shape[3];
        if end > channels {
            let name = variable.path.rsplit('/').next().unwrap_or(&variable.path);
            return Err(format!(
                "{name} has {channels} channels; channel {end} is outside the range."
            ));
        }
    }
    Ok(Some(MosaicChannelRange {
        start: start - 1,
        count: end - start + 1,
    }))
}
fn mosaic_budget(
    bounds: SubsetBounds,
    resolution: f64,
    variables: &[SubsetVariable],
    channel_range: Option<MosaicChannelRange>,
    limits: MosaicLimits,
) -> Result<MosaicBudget, String> {
    if !bounds.valid() {
        return Err("Enter valid geographic bounds.".into());
    }
    if !resolution.is_finite() || !(0.05..=10.0).contains(&resolution) {
        return Err("Grid resolution must be between 0.05 and 10 degrees.".into());
    }
    let longitude_span = if bounds.west == -180.0 && bounds.east == 180.0 {
        360.0
    } else {
        (bounds.east - bounds.west).rem_euclid(360.0)
    };
    let width = (longitude_span / resolution).ceil() as usize;
    let height = ((bounds.north - bounds.south) / resolution).ceil() as usize;
    let cells = width.checked_mul(height).ok_or("Grid size overflow")?;
    if cells == 0 {
        return Err("The grid has no cells; check the bounds and resolution.".into());
    }
    let variables = variables
        .iter()
        .map(|variable| {
            let channels = if variable.shape.len() == 4 {
                channel_range.map_or(variable.shape[3], |range| range.count)
            } else {
                1
            };
            let values = cells
                .checked_mul(channels)
                .ok_or("Grid value count overflow")?;
            Ok(MosaicVariableBudget {
                label: variable
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&variable.path)
                    .to_owned(),
                channeled: variable.shape.len() == 4,
                channels,
                values,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(MosaicBudget {
        width,
        height,
        cells,
        variables,
        limits,
    })
}
fn current_mosaic_budget(state: &State, settings: &Settings) -> Result<MosaicBudget, String> {
    let bounds = state.bounds()?;
    let resolution = state
        .resolution
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter a numeric grid resolution.".to_owned())?;
    let variables = selected_variables(state);
    let channel_range = parse_channel_range(&state.channel_range, &variables)?;
    mosaic_budget(
        bounds,
        resolution,
        &variables,
        channel_range,
        MosaicLimits {
            max_cells: settings.spatiotemporal_subset_mosaic_max_cells,
            max_values: settings.spatiotemporal_subset_mosaic_max_values,
        },
    )
}
fn draw_mosaic_budget(ui: &Ui, state: &State, settings: &Settings) {
    let palette = &settings.palette;
    let limit_help = "Raise plugins.spatiotemporal_subset.mosaic_max_cells or mosaic_max_values in Settings, or use a coarser resolution, narrower bounds, or fewer channels.";
    let budget = match current_mosaic_budget(state, settings) {
        Ok(budget) => budget,
        Err(error) => {
            ui.text_colored(palette.notice_warning, format!("Mosaic budget: {error}"));
            return;
        }
    };
    let mut hint_drawn = false;
    if budget.variables.is_empty() {
        muted_text(ui, palette, "Values: select at least one variable.");
        return;
    }
    for variable in &budget.variables {
        let reached = budget.variable_limit_reached(variable);
        let color = if reached {
            palette.notice_error
        } else {
            palette.muted
        };
        let final_shape = if variable.channeled {
            format!(
                "[1, {}, {}, {}]",
                budget.height, budget.width, variable.channels
            )
        } else {
            format!("[{}, {}]", budget.height, budget.width)
        };
        let label = if budget.variables.len() > 1 {
            format!("{}: ", variable.label)
        } else {
            String::new()
        };
        ui.text_colored(
            color,
            format!(
                "{label}Gridded mosaic shape [{}, {}]",
                budget.height, budget.width
            ),
        );
        ui.text_colored(
            color,
            format!(
                "Final array shape {final_shape} = {} / {}",
                variable.values, budget.limits.max_values
            ),
        );
        if budget.limit_reached() && settings.tutorial_tips && !hint_drawn {
            ui.same_line_with_spacing(0.0, COMPACT_ITEM_SPACING[0]);
            tutorial_hint(ui, palette, true, limit_help);
            hint_drawn = true;
        }
    }
}
fn editable_bounds(ui: &Ui, state: &mut State, tutorial_tips: bool) {
    ui.text("Spatial bounds (degrees)");
    if let Some(_table) = ui.begin_table("subset_bounds", 4) {
        for label in ["W", "S", "E", "N"] {
            ui.table_setup_column_stretch_weight(label, TableColumnFlags::NONE, 1.0);
        }
        ui.table_next_row();
        for (short, label, field) in [
            ("W", "West longitude", &mut state.west),
            ("S", "South latitude", &mut state.south),
            ("E", "East longitude", &mut state.east),
            ("N", "North latitude", &mut state.north),
        ] {
            ui.table_next_column();
            ui.text(short);
            ui.same_line();
            ui.set_next_item_width(ui.content_region_avail()[0].max(1.0));
            ui.input_text(format!("##subset_{short}"), field).build();
            item_tip(
                ui,
                tutorial_tips,
                &format!("{label} in degrees."),
                &format!("Set the {label} of the geographic area to export."),
            );
        }
    }
}
fn range_inputs(
    ui: &Ui,
    table_id: &str,
    from_id: &str,
    through_id: &str,
    from: &mut String,
    through: &mut String,
) {
    if let Some(_table) = ui.begin_table(table_id, 2) {
        ui.table_setup_column_stretch_weight("From", TableColumnFlags::NONE, 1.0);
        ui.table_setup_column_stretch_weight("Through", TableColumnFlags::NONE, 1.0);
        ui.table_next_row();
        ui.table_next_column();
        ui.text("From");
        ui.same_line();
        ui.set_next_item_width(ui.content_region_avail()[0].max(1.0));
        ui.input_text(from_id, from).build();
        ui.table_next_column();
        ui.text("Through");
        ui.same_line();
        ui.set_next_item_width(ui.content_region_avail()[0].max(1.0));
        ui.input_text(through_id, through).build();
    }
}
fn draw_world_coverage(ui: &Ui, coverage: &CoveragePreview, settings: &Settings, width: f32) {
    ui.text("World coverage");
    ui.set_cursor_pos_x(ui.cursor_pos()[0] + (ui.content_region_avail()[0] - width).max(0.0) * 0.5);
    let height = width * 0.5;
    let min = ui.cursor_screen_pos();
    let max = [min[0] + width, min[1] + height];
    ui.dummy([width, height]);
    let draw = ui.get_window_draw_list();
    draw.add_rect(min, max, settings.palette.panel)
        .filled(true)
        .build();
    let grid = muted_geo_color(settings.palette.border, 0.42);
    let shore = muted_geo_color(settings.palette.muted, 0.7);
    let projection = MapViewport::default();
    for lon in (-180..=180).step_by(30) {
        let x = projection.project(min, [width, height], lon as f32, 0.0)[0];
        draw.add_line([x, min[1]], [x, max[1]], grid).build();
    }
    for lat in (-90..=90).step_by(30) {
        let y = projection.project(min, [width, height], 0.0, lat as f32)[1];
        draw.add_line([min[0], y], [max[0], y], grid).build();
    }
    for path in coastlines() {
        for segment in path.windows(2) {
            if (segment[0][0] - segment[1][0]).abs() <= 180.0 {
                draw.add_line(
                    projection.project(min, [width, height], segment[0][0], segment[0][1]),
                    projection.project(min, [width, height], segment[1][0], segment[1][1]),
                    shore,
                )
                .build();
            }
        }
    }
    draw.add_rect(min, max, settings.palette.border).build();
    for lon in [-180, -90, 0, 90] {
        let x = projection.project(min, [width, height], lon as f32, 0.0)[0];
        draw.add_text(
            [x + 3.0, max[1] - ui.text_line_height() - 2.0],
            settings.palette.muted,
            format!("{lon}"),
        );
    }
    for lat in [-60, 0, 60] {
        let y = projection.project(min, [width, height], 0.0, lat as f32)[1];
        draw.add_text(
            [min[0] + 4.0, y - ui.text_line_height() - 2.0],
            settings.palette.muted,
            format!("{lat}"),
        );
    }
    let max_count = coverage.counts.iter().copied().max().unwrap_or(1).max(1) as f32;
    for cell in coverage_cells(coverage.width, coverage.height, &coverage.counts) {
        let point = projection.project(min, [width, height], cell.longitude, cell.latitude);
        let alpha = 0.35 + 0.65 * (cell.count as f32 / max_count).sqrt();
        let c = settings.palette.accent;
        draw.add_circle(
            point,
            1.4 + (cell.count as f32).sqrt().min(2.0),
            [c[0], c[1], c[2], alpha],
        )
        .filled(true)
        .build();
    }
}

fn muted_geo_color(color: [f32; 4], opacity: f32) -> [f32; 4] {
    [color[0], color[1], color[2], color[3] * opacity]
}

fn draw_globe_coverage(
    ui: &Ui,
    coverage: &CoveragePreview,
    settings: &Settings,
    label: &str,
    yaw: f32,
    diameter: f32,
) {
    ui.text(label);
    let min = ui.cursor_screen_pos();
    ui.dummy([diameter, diameter]);
    let center = [min[0] + diameter * 0.5, min[1] + diameter * 0.5];
    let radius = diameter * 0.44;
    let draw = ui.get_window_draw_list();
    draw.add_circle(center, radius, settings.palette.panel)
        .filled(true)
        .build();
    draw.add_circle(center, radius, settings.palette.border)
        .build();
    let projection = GlobeProjection {
        center,
        radius,
        yaw,
        pitch: 0.0,
    };
    let grid = muted_geo_color(settings.palette.border, 0.42);
    let shore = muted_geo_color(settings.palette.muted, 0.7);
    for lon in (-150..=180).step_by(30) {
        let mut last = None;
        for lat in (-90..=90).step_by(3) {
            let point = projection.project(lon as f32, lat as f32);
            if point.depth >= 0.0 {
                if let Some(previous) = last {
                    draw.add_line(previous, point.point, grid).build();
                }
                last = Some(point.point);
            } else {
                last = None;
            }
        }
    }
    for lat in (-60..=60).step_by(30) {
        let mut last = None;
        for lon in (-180..=180).step_by(3) {
            let point = projection.project(lon as f32, lat as f32);
            if point.depth >= 0.0 {
                if let Some(previous) = last {
                    draw.add_line(previous, point.point, grid).build();
                }
                last = Some(point.point);
            } else {
                last = None;
            }
        }
    }
    for path in coastlines() {
        for segment in path.windows(2) {
            let a = projection.project(segment[0][0], segment[0][1]);
            let b = projection.project(segment[1][0], segment[1][1]);
            if a.depth >= 0.0 && b.depth >= 0.0 {
                draw.add_line(a.point, b.point, shore).build();
            }
        }
    }
    draw.add_text(
        [center[0] - 5.0, center[1] - radius + 3.0],
        settings.palette.muted,
        "N",
    );
    draw.add_text(
        [
            center[0] - 4.0,
            center[1] + radius - ui.text_line_height() - 2.0,
        ],
        settings.palette.muted,
        "S",
    );
    let max_count = coverage.counts.iter().copied().max().unwrap_or(1).max(1) as f32;
    for cell in coverage_cells(coverage.width, coverage.height, &coverage.counts) {
        let point = projection.project(cell.longitude, cell.latitude);
        if point.depth <= 0.0 {
            continue;
        }
        let alpha = 0.35 + 0.65 * (cell.count as f32 / max_count).sqrt();
        let c = settings.palette.accent;
        draw.add_circle(
            point.point,
            1.2 + (cell.count as f32).sqrt().min(2.0),
            [c[0], c[1], c[2], alpha],
        )
        .filled(true)
        .build();
    }
}

struct CoveragePopupLayout {
    size: [f32; 2],
    map_width: f32,
    globe_diameter: f32,
}

fn coverage_popup_layout(display: [f32; 2], padding: [f32; 2]) -> CoveragePopupLayout {
    let max_height = (display[1] - 40.0).max(200.0);
    let max_width = (display[0] - 40.0).max(200.0);
    let scale = ((max_height - 120.0) / 400.0)
        .min((max_width - 2.0 * padding[0] - 12.0) / 420.0)
        .clamp(0.25, 1.0);
    let map_width = 420.0 * scale;
    let globe_diameter = 190.0 * scale;
    CoveragePopupLayout {
        size: [
            map_width + 2.0 * padding[0] + 12.0,
            map_width * 0.5 + globe_diameter + 120.0,
        ],
        map_width,
        globe_diameter,
    }
}

fn draw_coverage_popup(ui: &Ui, state: &State, settings: &Settings, layout: &CoveragePopupLayout) {
    if let Some(coverage) = &state.coverage {
        ui.text(format!(
            "{} products, {} sampled points",
            coverage.products, coverage.sampled_points
        ));
        draw_world_coverage(ui, coverage, settings, layout.map_width);
        let table_width = layout.globe_diameter * 2.0 + 24.0;
        ui.set_cursor_pos_x(
            ui.cursor_pos()[0] + (ui.content_region_avail()[0] - table_width).max(0.0) * 0.5,
        );
        if let Some(_table) = ui.begin_table_with_sizing(
            "subset_coverage_hemispheres",
            2,
            TableFlags::NONE,
            [table_width, 0.0],
            0.0,
        ) {
            for label in ["0 deg center", "180 deg center"] {
                ui.table_setup_column_fixed_width(
                    label,
                    TableColumnFlags::NONE,
                    layout.globe_diameter + 8.0,
                );
            }
            ui.table_next_row();
            ui.table_next_column();
            draw_globe_coverage(
                ui,
                coverage,
                settings,
                "0 deg center",
                0.0,
                layout.globe_diameter,
            );
            ui.table_next_column();
            draw_globe_coverage(
                ui,
                coverage,
                settings,
                "180 deg center",
                std::f32::consts::PI,
                layout.globe_diameter,
            );
        }
    } else if let Some(error) = &state.coverage_error {
        inline_error(ui, &settings.palette, error);
    } else {
        empty_state(
            ui,
            &settings.palette,
            "No coverage preview is available yet.",
        );
    }
}
pub(super) fn draw_icon(draw: &DrawListMut<'_>, min: [f32; 2], max: [f32; 2], color: [f32; 4]) {
    let x = (min[0] + max[0]) * 0.5;
    let y = (min[1] + max[1]) * 0.5;
    draw.add_circle([x, y], 11.0, color).thickness(1.5).build();
    draw.add_line([x - 10.0, y], [x + 10.0, y], color).build();
    draw.add_line([x, y - 10.0], [x, y + 10.0], color).build();
    draw.add_rect([x + 2.0, y - 7.0], [x + 9.0, y], color)
        .filled(true)
        .build();
}

pub(super) fn draw_help_details(ui: &Ui, palette: &Palette) {
    help_heading(ui, palette, "Selecting and previewing");
    help_paragraph(
        ui,
        palette,
        "Choose a Dataset Browser source, a date or orbit range, and fields from a representative NetCDF product. Enter spatial bounds and open Preview selected coverage for a static world map and two globe hemispheres.",
    );
    help_heading(ui, palette, "Output modes");
    help_paragraph(
        ui,
        palette,
        "Native products keeps each product in its own NetCDF group with cropped dimensions, coordinates, attributes, and an optional time subset. Combined time series joins grids or swaths along one leading dimension; swaths keep coordinates, bounds, and scan direction, and unequal lengths are padded with missing values. Gridded mosaic combines valid samples per cell using Mean, Newest, Oldest, Minimum, or Maximum, with a companion valid-sample count. Pixel mapping defaults to Footprint overlap, which uses explicit pixel corner bounds or deduced half-cell edges for regular grids and weights overlapping cells by area; Pixel centers assigns each sample to one cell. If no footprint is usable, the exporter falls back to centers. The Channels field can restrict a 4D variable to one channel or an inclusive 1-based range before mosaicking. Where the format provides a scan flag, the Scan direction selector filters forward and backward pixels in the coverage preview and in all three export modes. The initial value follows the format default, usually Forward; mixing forward and backward pixels can bias statistics and aggregated quantities.",
    );
    help_heading(ui, palette, "Validation and export");
    help_paragraph(
        ui,
        palette,
        "Incompatible regular grids, variable units, calendars, and overlapping timestamps are rejected. The methods do not apply quality flags or uncertainty weights, so combine scientifically comparable observations. Exports create a new .nc file and never replace an existing file.",
    );
}

pub(super) fn draw(lab: &mut PluginLab, ui: &Ui, context: PluginContext<'_>) -> Option<Selection> {
    const COVERAGE_POPUP: &str = "Coverage preview###subset_coverage_preview";
    let state = &mut lab.spatiotemporal_subset;
    if context.settings.dataset_sources.is_empty() {
        empty_state(
            ui,
            &context.settings.palette,
            "Register a dataset source in Dataset Browser settings to use this plugin.",
        );
        return None;
    }
    let labels = context
        .settings
        .dataset_sources
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>();
    state.source = state.source.min(labels.len() - 1);
    let mut show_preview = false;
    let products = if let Some(_table) = ui.begin_table("subset_inputs", 2) {
        ui.table_setup_column_stretch_weight("Source and ranges", TableColumnFlags::NONE, 1.0);
        ui.table_setup_column_stretch_weight("Variables", TableColumnFlags::NONE, 1.0);
        ui.table_next_row();
        ui.table_next_column();
        let left_top = ui.cursor_screen_pos()[1];
        ui.text("Dataset source");
        if fit_combo(ui, "##subset_source", &mut state.source, &labels) {
            state.invalidate();
        }
        item_tip(ui,context.settings.tutorial_tips,"Choose an indexed Dataset Browser source.","Product registration, discovery, and coordinates come from Dataset Browser; this plugin reuses that index.");
        let revision = context.browser.products_revision();
        if state
            .available
            .as_ref()
            .is_none_or(|(source, old_revision, _)| {
                *source != state.source || *old_revision != revision
            })
        {
            state.available = Some((
                state.source,
                revision,
                ProductAvailability::from_products(context.browser.products(state.source)),
            ));
        }
        let available = &state.available.as_ref().unwrap().2;
        ui.text("Dates (YYYY-MM-DD)");
        ui.same_line();
        if let Some((first, last)) = &available.dates {
            ui.text_disabled(format!("{first} to {last}"));
        } else {
            ui.text_disabled("No indexed dates");
        }
        range_inputs(
            ui,
            "subset_date_inputs",
            "##subset_date_from",
            "##subset_date_through",
            &mut state.from_date,
            &mut state.through_date,
        );
        ui.text("Orbits");
        ui.same_line();
        if let Some((first, last)) = &available.orbits {
            ui.text_disabled(format!("{first} to {last}"));
        } else {
            ui.text_disabled("No indexed orbits");
        }
        range_inputs(
            ui,
            "subset_orbit_inputs",
            "##subset_orbit_from",
            "##subset_orbit_through",
            &mut state.from_orbit,
            &mut state.through_orbit,
        );
        let products = selected_products(&context, state);
        ui.text(format!("{} indexed products selected", products.len()));
        if let Some(first) = products.first() {
            if state.inspected.as_ref() != Some(first) && !state.inspection.is_busy() {
                state.inspected = Some(first.clone());
                state.variables.clear();
                state.enabled.clear();
                state.variable_search.clear();
                state.coverage = None;
                state.coverage_error = None;
                let path = first.clone();
                let rules = context.settings.dataset_rules.clone();
                state.inspection.start(path.clone(), move |_| {
                    inspect_subset_product_with_rules(&path, &rules)
                });
            }
        }
        editable_bounds(ui, state, context.settings.tutorial_tips);
        if selected_variables(state)
            .iter()
            .any(|variable| variable.scan.is_some())
        {
            let filters = [ScanFilter::Both, ScanFilter::Forward, ScanFilter::Backward];
            let mut selected = filters
                .iter()
                .position(|&filter| filter == state.scan_filter)
                .unwrap_or(0);
            ui.text("Scan direction");
            ui.set_next_item_width(ui.content_region_avail()[0].max(1.0));
            if ui.combo_simple_string(
                "##subset_scan_filter",
                &mut selected,
                &["Both", "Forward", "Backward"],
            ) {
                state.scan_filter = filters[selected];
                state.coverage = None;
                state.coverage_job.cancel();
                state.coverage_error = None;
            }
            item_tip(
                ui,
                context.settings.tutorial_tips,
                "Choose which scan-direction pixels enter the export and coverage preview.",
                "Both includes forward and backward pixels. Forward or Backward keeps only matching pixels. Products without a scan flag are unchanged. Prefer one direction for statistics; mixing directions can bias means and counts.",
            );
        }
        show_preview = ui.button("Preview selected coverage")
            || (state.snapshot_preview
                && !selected_products(&context, state).is_empty()
                && !selected_variables(state).is_empty());
        item_tip(
            ui,
            context.settings.tutorial_tips,
            "Open the coverage preview.",
            "Open a world map and two globe hemispheres for the selected products.",
        );
        let left_height = ui.cursor_screen_pos()[1] - left_top;
        ui.table_next_column();
        let right_top = ui.cursor_screen_pos()[1];
        ui.text("Variables");
        ui.set_next_item_width(ui.content_region_avail()[0].max(1.0));
        ui.input_text("##subset_variable_search", &mut state.variable_search)
            .hint("Search variable paths...")
            .build();
        let header_height = ui.cursor_screen_pos()[1] - right_top;
        ui.child_window("subset_variable_panel")
            .size([0.0, (left_height - header_height).max(230.0)])
            .border(true)
            .flags(WindowFlags::HORIZONTAL_SCROLLBAR)
            .build(ui, || {
                if state.inspection.is_busy() {
                    ui.text("Inspecting representative product...");
                } else if state.variables.is_empty() {
                    empty_state(ui, &context.settings.palette, "No supported geographic numeric fields found. The source needs numeric fields with identifiable latitude and longitude coordinates.");
                } else {
                    let query = state.variable_search.trim().to_lowercase();
                    let visible = state
                        .variables
                        .iter()
                        .enumerate()
                        .filter(|(_, variable)| {
                            query.is_empty() || variable.path.to_lowercase().contains(&query)
                        })
                        .collect::<Vec<_>>();
                    if visible.is_empty() {
                        ui.text_disabled("No variables match this search.");
                    }
                    let mut clipper = ListClipper::new(visible.len()).begin(ui);
                    while clipper.step() {
                        for index in clipper.display_start()..clipper.display_end() {
                            let (i, variable) = visible[index];
                            let label = format!(
                                "{}  {:?}##subset_variable_{i}",
                                variable.path, variable.shape
                            );
                            if ui.checkbox(label, &mut state.enabled[i]) {
                                state.coverage = None;
                                state.coverage_job.cancel();
                                state.coverage_error = None;
                            }
                            item_tip(ui,context.settings.tutorial_tips,"Include this variable in the export.","Selected fields must share spatial coordinates and shape; the exporter checks compatibility for every selected product.");
                        }
                    }
                }
            });
        products
    } else {
        selected_products(&context, state)
    };
    if show_preview {
        ui.open_popup(COVERAGE_POPUP);
        state.coverage_error = None;
        if state.coverage.is_none() && !state.coverage_job.is_busy() {
            if products.is_empty() {
                state.coverage_error = Some("Select at least one indexed product".into());
            } else if let Some(choice) = selected_variables(state).first().cloned() {
                let paths = products.as_ref().clone();
                let max_points = context.settings.spatiotemporal_subset_preview_max_points;
                let scan_filter = state.scan_filter;
                state.coverage_job.start((), move |_| {
                    preview_subset_coverage_with_filter(&paths, &choice, max_points, scan_filter)
                });
            } else {
                state.coverage_error = Some("Select at least one variable".into());
            }
        }
    }
    let mut popup_open = true;
    if let Some(_popup) = ui
        .begin_modal_popup_config(COVERAGE_POPUP)
        .opened(&mut popup_open)
        .flags(
            WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE | WindowFlags::NO_RESIZE,
        )
        .begin()
    {
        let display = ui.io().display_size();
        let layout = coverage_popup_layout(display, ui.clone_style().window_padding());
        ui.set_window_size(layout.size);
        ui.set_window_pos([
            (display[0] - layout.size[0]) * 0.5,
            (display[1] - layout.size[1]) * 0.5,
        ]);
        let popup_pos = [
            (display[0] - layout.size[0]) * 0.5,
            (display[1] - layout.size[1]) * 0.5,
        ];
        screenshots::record_region(
            "coverage_popup",
            [
                popup_pos[0],
                popup_pos[1],
                popup_pos[0] + layout.size[0],
                popup_pos[1] + layout.size[1],
            ],
        );
        draw_coverage_popup(ui, state, context.settings, &layout);
    }
    ui.separator();
    if let Some(_table) = ui.begin_table("subset_export_panels", 2) {
        ui.table_setup_column_fixed_width("Export view", TableColumnFlags::NONE, 180.0);
        ui.table_setup_column_stretch_weight("Output", TableColumnFlags::NONE, 1.0);
        ui.table_next_row();
        ui.table_next_column();
        ui.text("Export view");
        dataset_manipulation::segmented_control(
            ui,
            "subset_export_mode",
            &mut state.mode,
            &[
                (
                    SubsetMode::Native,
                    "Native products",
                    dataset_manipulation::SegmentIcon::Native,
                    "Keep cropped products separate with their coordinates, footprints, scan direction, time samples, and all channels.",
                ),
                (
                    SubsetMode::TimeSeries,
                    "Combined time series",
                    dataset_manipulation::SegmentIcon::TimeSeries,
                    "Combine grids or swaths along one time axis. Swaths keep per-sample coordinates; products with no time coordinate use a named index dimension.",
                ),
                (
                    SubsetMode::Mosaic,
                    "Gridded mosaic",
                    dataset_manipulation::SegmentIcon::Mosaic,
                    "Average overlapping samples separately for every channel and write sample counts.",
                ),
            ],
            dataset_manipulation::SegmentLayout::Vertical,
            Some(180.0),
            context.settings.tutorial_tips,
            context.settings.palette.accent,
            context.settings.palette.border,
        );
        ui.table_next_column();
        ui.text("New NetCDF file");
        if state.mode == SubsetMode::Mosaic {
            ui.input_text("Grid resolution (degrees)", &mut state.resolution)
                .build();
            if let Some(channels) = selected_channel_limit(&selected_variables(state)) {
                ui.input_text(
                    "Channels (1-based; empty = all)##subset_channels",
                    &mut state.channel_range,
                )
                .build();
                ui.same_line();
                ui.text_disabled(format!("available 1-{channels}"));
                item_tip(
                    ui,
                    context.settings.tutorial_tips,
                    "Limit spectral channels in 4D variables.",
                    "Enter one channel such as 12, or a range such as 480-543. Leave the field empty or enter all to export every channel. The selected range must fit every selected 4D variable.",
                );
            }
            let methods = [
                MosaicMethod::Mean,
                MosaicMethod::Newest,
                MosaicMethod::Oldest,
                MosaicMethod::Minimum,
                MosaicMethod::Maximum,
            ];
            let mut selected = methods
                .iter()
                .position(|&method| method == state.mosaic_method)
                .unwrap_or(0);
            if ui.combo_simple_string(
                "Mosaic method",
                &mut selected,
                &["Mean", "Newest", "Oldest", "Minimum", "Maximum"],
            ) {
                state.mosaic_method = methods[selected];
            }
            item_tip(ui, context.settings.tutorial_tips,
                "Choose how overlapping valid samples become one cell value.",
                "Mean averages all valid samples. Newest and Oldest use indexed product order and CF time within a product. Minimum and Maximum choose value extremes. Counts always show all valid samples.");
            let samplings = [MosaicSampling::FootprintOverlap, MosaicSampling::Center];
            let mut selected = samplings
                .iter()
                .position(|&sampling| sampling == state.mosaic_sampling)
                .unwrap_or(0);
            if ui.combo_simple_string(
                "Pixel mapping",
                &mut selected,
                &["Footprint overlap", "Pixel centers"],
            ) {
                state.mosaic_sampling = samplings[selected];
            }
            item_tip(
                ui,
                context.settings.tutorial_tips,
                "Assign source pixels to target cells by overlap or by center.",
                "Footprint overlap is the default. It uses per-pixel corner bounds when the format provides them, otherwise half-cell edges deduced for regular grids, and weights each overlap by area. This fills coarse-swath cells that a center-only assignment would leave empty. Pixel centers maps each sample to exactly one cell and is faster, but can leave NaNs in fine target grids. If no usable footprint exists, the exporter falls back to pixel centers.",
            );
        }
        if state.mode == SubsetMode::TimeSeries {
            ui.input_text("Group name (optional)", &mut state.series_group)
                .build();
            item_tip(
                ui,
                context.settings.tutorial_tips,
                "Place the combined data in a named group.",
                "Leave this empty to write at the NetCDF root.",
            );
            if !selected_variables(state)
                .first()
                .is_some_and(|variable| variable.time.is_some())
            {
                ui.input_text("First dimension name", &mut state.series_dimension)
                    .build();
                item_tip(ui,context.settings.tutorial_tips,"Name the leading index dimension.","The source has no CF time coordinate, so this dimension contains sample indexes, not timestamps.");
            } else {
                let selected = selected_variables(state);
                let name = selected
                    .first()
                    .and_then(|variable| variable.time.as_deref())
                    .unwrap_or("time");
                ui.text_disabled(format!(
                    "Leading dimension: {} (from source)",
                    name.rsplit('/').next().unwrap_or(name)
                ));
            }
        }
        if file_path_field(
            ui,
            "subset_new_file",
            &mut state.output,
            ui.content_region_avail()[0],
        ) {
            *context.picker_request = Some((FilePickerTarget::SubsetOutput, state.output.clone()));
        }
        item_tip(ui,context.settings.tutorial_tips,"Existing output files are protected.","Enter a .nc filename or absolute path. Relative names are saved in your home folder; the exporter never overwrites an existing file.");
        if state.mode == SubsetMode::Mosaic {
            draw_mosaic_budget(ui, state, context.settings);
        }
        ui.spacing();
        let exporting = state.export_job.is_busy();
        let export_clicked = {
            let _disabled = ui.begin_disabled_with_cond(exporting);
            let palette = &context.settings.palette;
            let _button = ui.push_style_color(StyleColor::Button, palette.accent);
            let _hover = ui.push_style_color(
                StyleColor::ButtonHovered,
                mix_color(palette.accent, palette.text, 0.18),
            );
            let _active = ui.push_style_color(
                StyleColor::ButtonActive,
                mix_color(palette.accent, palette.panel, 0.2),
            );
            ui.button(if exporting {
                "Exporting NetCDF-4..."
            } else {
                "Export NetCDF-4"
            })
        };
        item_tip(
            ui,
            context.settings.tutorial_tips,
            "Export the selected products and variables to a new NetCDF-4 file.",
            "The output file is created at the path above. Existing files are protected.",
        );
        if export_clicked {
            let result: Result<(SubsetRequest, Option<MosaicChannelRange>), String> = (|| {
                let parse_date = |text: &str| -> Result<Option<String>, String> {
                    if text.trim().is_empty() {
                        return Ok(None);
                    }
                    let digits = date_query(text).ok_or("Use dates in YYYY-MM-DD form")?;
                    if digits.len() != 8 {
                        return Err("Use dates in YYYY-MM-DD form".into());
                    }
                    Ok(Some(digits))
                };
                let from = parse_date(&state.from_date)?;
                let through = parse_date(&state.through_date)?;
                if from
                    .as_ref()
                    .zip(through.as_ref())
                    .is_some_and(|(a, b)| a > b)
                {
                    return Err("Start date must be before end date".into());
                }
                let bounds = state.bounds()?;
                let variables = selected_variables(state);
                if products.is_empty() {
                    return Err("Select at least one indexed product".into());
                }
                if variables.is_empty() {
                    return Err("Select at least one variable from the Variables list".into());
                }
                let output = resolve_output_path(&state.output, user_home_directory());
                if output.as_os_str().is_empty()
                    || output.extension().and_then(|s| s.to_str()) != Some("nc")
                {
                    return Err("Choose a new .nc output file".into());
                }
                let resolution = state
                    .resolution
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| "Invalid grid resolution")?;
                let channel_range = if state.mode == SubsetMode::Mosaic {
                    parse_channel_range(&state.channel_range, &variables)?
                } else {
                    None
                };
                Ok((
                    SubsetRequest {
                        products: (*products).clone(),
                        variables,
                        bounds,
                        from_date: state.from_date.clone(),
                        through_date: state.through_date.clone(),
                        mode: state.mode,
                        series_group: state.series_group.trim().to_owned(),
                        series_dimension: state.series_dimension.trim().to_owned(),
                        mosaic_method: state.mosaic_method,
                        mosaic_sampling: state.mosaic_sampling,
                        scan_filter: state.scan_filter,
                        resolution,
                        output,
                        geolocation_rules: context.settings.dataset_rules.clone(),
                    },
                    channel_range,
                ))
            })(
            );
            match result {
                Ok((request, channel_range)) => {
                    let limits = MosaicLimits {
                        max_cells: context.settings.spatiotemporal_subset_mosaic_max_cells,
                        max_values: context.settings.spatiotemporal_subset_mosaic_max_values,
                    };
                    state.export_job.start((), move |_| {
                        export_subset_with_options(&request, limits, channel_range)
                    });
                }
                Err(e) => context.notices.error(format!("Could not export: {e}")),
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context};

    #[test]
    fn default_output_path_prefers_pictures_then_home() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-subset-output-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let home = root.join("home");
        let pictures = home.join("Pictures");
        std::fs::create_dir_all(&pictures).unwrap();
        assert_eq!(
            default_output_path(Some(home.clone())),
            display_path(&pictures.join("subset.nc"))
        );
        std::fs::remove_dir_all(&pictures).unwrap();
        assert_eq!(
            default_output_path(Some(home.clone())),
            display_path(&home.join("subset.nc"))
        );
        assert_eq!(default_output_path(None), "subset.nc");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn relative_output_path_resolves_against_the_user_home_directory() {
        let home = std::env::temp_dir();
        assert_eq!(
            resolve_output_path("mosaic.nc", Some(home.clone())),
            canonical_path(&home.join("mosaic.nc"))
        );
        let absolute = home.join("absolute.nc");
        assert_eq!(
            resolve_output_path(&absolute.to_string_lossy(), Some(home)),
            canonical_path(&absolute)
        );
    }

    #[test]
    fn mosaic_budget_tracks_cells_values_and_channels() {
        let bounds = SubsetBounds {
            west: -180.0,
            south: -90.0,
            east: 180.0,
            north: 90.0,
        };
        let variable = SubsetVariable {
            path: "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance".into(),
            shape: vec![1, 625, 32, 64],
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: None,
            longitude_bounds: None,
            regular_grid: false,
            deduce_bounds: false,
            time: None,
            scan: None,
        };
        let budget = mosaic_budget(
            bounds,
            1.0,
            std::slice::from_ref(&variable),
            None,
            MosaicLimits::default(),
        )
        .unwrap();
        assert_eq!((budget.width, budget.height), (360, 180));
        assert_eq!(budget.cells, 64_800);
        assert_eq!(budget.variables[0].channels, 64);
        assert_eq!(budget.variables[0].values, 4_147_200);
        assert!(!budget.limit_reached());

        let finer = mosaic_budget(
            bounds,
            0.25,
            std::slice::from_ref(&variable),
            None,
            MosaicLimits::default(),
        )
        .unwrap();
        assert_eq!((finer.width, finer.height), (1_440, 720));
        assert_eq!(finer.variables[0].values, 66_355_200);
        assert!(finer.limit_reached());

        let selected = mosaic_budget(
            bounds,
            0.25,
            std::slice::from_ref(&variable),
            Some(MosaicChannelRange { start: 7, count: 8 }),
            MosaicLimits::default(),
        )
        .unwrap();
        assert_eq!(selected.variables[0].channels, 8);
        assert_eq!(selected.variables[0].values, 8_294_400);
        assert!(!selected.limit_reached());
    }

    #[test]
    fn mosaic_budget_marks_exhausted_limits_as_reached() {
        let bounds = SubsetBounds {
            west: 0.0,
            south: 0.0,
            east: 10.0,
            north: 10.0,
        };
        let variable = SubsetVariable {
            path: "/BAND_3/OBSERVATIONS/radiance".into(),
            shape: vec![1, 2, 2, 1],
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: None,
            longitude_bounds: None,
            regular_grid: false,
            deduce_bounds: false,
            time: None,
            scan: None,
        };
        let budget = mosaic_budget(
            bounds,
            1.0,
            std::slice::from_ref(&variable),
            None,
            MosaicLimits {
                max_cells: 100,
                max_values: 100,
            },
        )
        .unwrap();
        assert_eq!(budget.cells, 100);
        assert_eq!(budget.variables[0].values, 100);
        assert!(budget.limit_reached());
    }

    #[test]
    fn mosaic_budget_rejects_invalid_resolution() {
        let bounds = SubsetBounds {
            west: -10.0,
            south: -10.0,
            east: 10.0,
            north: 10.0,
        };
        assert!(mosaic_budget(bounds, 0.0, &[], None, MosaicLimits::default()).is_err());
        assert!(mosaic_budget(bounds, f64::NAN, &[], None, MosaicLimits::default()).is_err());
    }

    #[test]
    fn channel_range_parsing_is_validated_against_selected_variables() {
        let variable = SubsetVariable {
            path: "/BAND_3/OBSERVATIONS/radiance".into(),
            shape: vec![1, 2, 2, 64],
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: None,
            longitude_bounds: None,
            regular_grid: false,
            deduce_bounds: false,
            time: None,
            scan: None,
        };
        let variables = std::slice::from_ref(&variable);
        assert_eq!(parse_channel_range("", variables).unwrap(), None);
        assert_eq!(
            parse_channel_range("3", variables).unwrap(),
            Some(MosaicChannelRange { start: 2, count: 1 })
        );
        assert_eq!(
            parse_channel_range("3-8", variables).unwrap(),
            Some(MosaicChannelRange { start: 2, count: 6 })
        );
        assert!(parse_channel_range("0", variables).is_err());
        assert!(parse_channel_range("8-3", variables).is_err());
        assert!(parse_channel_range("65", variables).is_err());
    }

    #[test]
    fn coverage_popup_content_fits_without_scrolling() {
        let settings = Settings::load().unwrap();
        for display in [[1100.0, 800.0], [800.0, 600.0], [500.0, 450.0]] {
            let mut context = Context::create();
            context.set_ini_filename(None::<String>).unwrap();
            context.io_mut().set_display_size(display);
            context.io_mut().set_delta_time(1.0 / 60.0);
            context
                .font_atlas()
                .try_claim_legacy_renderer()
                .unwrap()
                .build();
            let mut state = State::default();
            let mut counts = vec![0_u16; 360 * 180];
            counts[90 * 360 + 180] = 2;
            state.coverage = Some(CoveragePreview {
                width: 360,
                height: 180,
                counts,
                products: 2,
                sampled_points: 50,
            });
            for frame in 0..3 {
                let ui = context.frame();
                ui.window("Subset")
                    .size(display, Condition::Always)
                    .build(|| {
                        if frame == 0 {
                            ui.open_popup("Coverage preview###subset_coverage_preview");
                        }
                        if let Some(_popup) = ui
                            .begin_modal_popup_config("Coverage preview###subset_coverage_preview")
                            .flags(WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE)
                            .begin()
                        {
                            let layout =
                                coverage_popup_layout(display, ui.clone_style().window_padding());
                            ui.set_window_size(layout.size);
                            ui.set_window_pos([
                                (display[0] - layout.size[0]) * 0.5,
                                (display[1] - layout.size[1]) * 0.5,
                            ]);
                            draw_coverage_popup(ui, &state, &settings, &layout);
                            if frame > 0 {
                                assert!(
                                    ui.content_region_avail()[1] >= 0.0,
                                    "content exceeds popup at {display:?}"
                                );
                                assert_eq!(
                                    ui.scroll_max_x(),
                                    0.0,
                                    "horizontal scroll at {display:?}"
                                );
                                assert_eq!(
                                    ui.scroll_max_y(),
                                    0.0,
                                    "vertical scroll at {display:?}"
                                );
                            }
                        }
                    });
                context.end_frame();
            }
        }
    }

    #[test]
    fn controls_and_coverage_render_without_loaded_inspector_files() {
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
        let mut lab = PluginLab::default();
        lab.spatiotemporal_subset.mode = SubsetMode::TimeSeries;
        let mut counts = vec![0_u16; 360 * 180];
        counts[90 * 360 + 180] = 2;
        lab.spatiotemporal_subset.coverage = Some(CoveragePreview {
            width: 360,
            height: 180,
            counts,
            products: 2,
            sampled_points: 50,
        });
        let mut files = [];
        let paths = [];
        let ui = context.frame();
        ui.window("Subset")
            .size([1000.0, 750.0], Condition::Always)
            .build(|| {
                ui.open_popup("Coverage preview###subset_coverage_preview");
                assert!(draw(
                    &mut lab,
                    ui,
                    PluginContext {
                        files: &mut files,
                        file_paths: &paths,
                        settings: &settings,
                        selection: None,
                        write_allowed: [true, true],
                        browser: &browser,
                        picker_request: &mut picker_request,
                        notices: &mut NoticeCenter::default(),
                    }
                )
                .is_none());
                assert!(ui.is_popup_open("Coverage preview###subset_coverage_preview"));
            });
        context.end_frame();
    }
}
