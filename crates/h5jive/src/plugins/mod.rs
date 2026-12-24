//! Built-in plugins live here, away from the inspector's view and loading state.
//! Add a plugin to `PLUGINS`, give it a DIPL schema and settings file, and
//! render it through `PluginContext`. A plugin can return a core Selection to
//! open any of the existing inspector views for that dataset.
mod common;
mod dataset_manipulation;
mod dipl_data_pattern;
mod path_comparison;
mod spatiotemporal_subset;
pub(in crate::app) mod value_comparison;

use super::*;

mod compiled_settings {
    include!(concat!(env!("OUT_DIR"), "/compiled_settings.rs"));
}

pub(crate) struct PluginLayout {
    pub(crate) rail_width: f32,
    pub(crate) button_height: f32,
}

pub(super) struct PluginContext<'a> {
    pub files: &'a [File],
    pub file_paths: &'a [PathBuf],
    pub settings: &'a Settings,
    pub selection: Option<&'a Selection>,
    pub write_allowed: [bool; 2],
    pub browser: &'a DatasetBrowser,
    pub picker_request: &'a mut Option<(FilePickerTarget, String)>,
    pub notices: &'a mut NoticeCenter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum PluginLoadingTask {
    PathComparison,
    PathSynchronization,
    DatasetContentComparison,
    ValueComparison,
    DatasetWrite,
    ProductInspection,
    CoveragePreview,
    SubsetExport,
    DataPatternExport,
    DataPatternComparison,
    DataPatternPreview,
}

impl PluginLoadingTask {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::PathComparison => "path-comparison",
            Self::PathSynchronization => "path-synchronization",
            Self::DatasetContentComparison => "dataset-content-comparison",
            Self::ValueComparison => "value-comparison",
            Self::DatasetWrite => "dataset-write",
            Self::ProductInspection => "product-inspection",
            Self::CoveragePreview => "coverage-preview",
            Self::SubsetExport => "subset-export",
            Self::DataPatternExport => "data-pattern-export",
            Self::DataPatternComparison => "data-pattern-comparison",
            Self::DataPatternPreview => "data-pattern-preview",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::PathComparison => "Loading path comparison",
            Self::PathSynchronization => "Saving path synchronization",
            Self::DatasetContentComparison => "Loading dataset content comparison",
            Self::ValueComparison => "Loading value comparison",
            Self::DatasetWrite => "Saving dataset",
            Self::ProductInspection => "Loading product inspection",
            Self::CoveragePreview => "Loading coverage preview",
            Self::SubsetExport => "Saving subset export",
            Self::DataPatternExport => "Saving DIPL data pattern",
            Self::DataPatternComparison => "Loading DIPL data pattern comparison",
            Self::DataPatternPreview => "Loading DIPL data pattern preview",
        }
    }

    pub(super) fn cancellable(self) -> bool {
        !matches!(
            self,
            Self::PathSynchronization
                | Self::DatasetWrite
                | Self::SubsetExport
                | Self::DataPatternExport
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PluginKind {
    PathComparison,
    ValueComparison,
    DatasetManipulation,
    SpatiotemporalSubset,
    DiplDataPattern,
}

impl PluginKind {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::PathComparison => "path_comparison",
            Self::ValueComparison => "value_comparison",
            Self::DatasetManipulation => "dataset_manipulation",
            Self::SpatiotemporalSubset => "spatiotemporal_subset",
            Self::DiplDataPattern => "dipl_data_pattern",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        match value {
            "path_comparison" => Some(Self::PathComparison),
            "value_comparison" => Some(Self::ValueComparison),
            "dataset_manipulation" => Some(Self::DatasetManipulation),
            "spatiotemporal_subset" => Some(Self::SpatiotemporalSubset),
            "dipl_data_pattern" => Some(Self::DiplDataPattern),
            _ => None,
        }
    }
}

struct PluginDefinition {
    kind: PluginKind,
    title: &'static str,
    description: &'static str,
    help: &'static str,
    help_details: Option<fn(&Ui, &Palette)>,
    enabled: fn(&Settings) -> bool,
    icon: fn(&DrawListMut<'_>, [f32; 2], [f32; 2], [f32; 4]),
    draw:
        fn(&mut PluginLab, &Ui, &PlotUi<'_>, &PlotContext, PluginContext<'_>) -> Option<Selection>,
}

pub(super) fn draw_help_details(key: &str, ui: &Ui, palette: &Palette) {
    let Some(kind) = PluginKind::from_key(key) else {
        return;
    };
    if let Some(details) = PLUGINS
        .iter()
        .find(|plugin| plugin.kind == kind)
        .and_then(|plugin| plugin.help_details)
    {
        details(ui, palette);
    }
}

fn draw_path_comparison(
    lab: &mut PluginLab,
    ui: &Ui,
    _plot_ui: &PlotUi<'_>,
    _plot_context: &PlotContext,
    context: PluginContext<'_>,
) -> Option<Selection> {
    path_comparison::draw(lab, ui, context)
}

fn draw_dataset_manipulation(
    lab: &mut PluginLab,
    ui: &Ui,
    _plot_ui: &PlotUi<'_>,
    _plot_context: &PlotContext,
    context: PluginContext<'_>,
) -> Option<Selection> {
    dataset_manipulation::draw(lab, ui, context)
}

fn draw_spatiotemporal_subset(
    lab: &mut PluginLab,
    ui: &Ui,
    _plot_ui: &PlotUi<'_>,
    _plot_context: &PlotContext,
    context: PluginContext<'_>,
) -> Option<Selection> {
    spatiotemporal_subset::draw(lab, ui, context)
}

fn draw_dipl_data_pattern(
    lab: &mut PluginLab,
    ui: &Ui,
    _plot_ui: &PlotUi<'_>,
    _plot_context: &PlotContext,
    context: PluginContext<'_>,
) -> Option<Selection> {
    dipl_data_pattern::draw(lab, ui, context)
}

const PLUGINS: &[PluginDefinition] = &[
    PluginDefinition {
        kind: PluginKind::PathComparison,
        title: "A/B path comparison",
        description: "Compare metadata paths in A and B, with optional on-demand dataset value checks.",
        help: "Compare matching paths and metadata in files A and B, then check or resolve selected differences on demand.",
        help_details: Some(path_comparison::draw_help_details),
        enabled: |settings| settings.path_comparison_enabled,
        icon: path_comparison::draw_icon,
        draw: draw_path_comparison,
    },
    PluginDefinition {
        kind: PluginKind::ValueComparison,
        title: "Dataset value comparison",
        description: "Compare matching numeric arrays from A or B as a 2D difference or ratio.",
        help: "Compare two same-shaped numeric datasets as a 2D difference or ratio.",
        help_details: Some(value_comparison::draw_help_details),
        enabled: |settings| settings.value_comparison_enabled,
        icon: value_comparison::draw_icon,
        draw: value_comparison::draw,
    },
    PluginDefinition {
        kind: PluginKind::DatasetManipulation,
        title: "Dataset manipulation",
        description: "Create a new dataset from a slice or arithmetic on two datasets.",
        help: "Create a dataset from a slice or arithmetic and write it to a new path or file.",
        help_details: Some(dataset_manipulation::draw_help_details),
        enabled: |settings| settings.dataset_manipulation_enabled,
        icon: dataset_manipulation::draw_icon,
        draw: draw_dataset_manipulation,
    },
    PluginDefinition {
        kind: PluginKind::SpatiotemporalSubset,
        title: "Spatiotemporal subset",
        description: "Preview product coverage and export geographic and time subsets to NetCDF-4.",
        help: "Select indexed products and export a geographic and time subset as NetCDF-4.",
        help_details: Some(spatiotemporal_subset::draw_help_details),
        enabled: |settings| settings.spatiotemporal_subset_enabled,
        icon: spatiotemporal_subset::draw_icon,
        draw: draw_spatiotemporal_subset,
    },
    PluginDefinition {
        kind: PluginKind::DiplDataPattern,
        title: "DIPL data pattern",
        description: "Export a strict DIPL data pattern or compare a selected file with one.",
        help: "Export HDF5 or NetCDF structure and selected metadata as a DIPL data pattern, then strictly compare another file with it.",
        help_details: Some(dipl_data_pattern::draw_help_details),
        enabled: |settings| settings.dipl_data_pattern_enabled,
        icon: dipl_data_pattern::draw_icon,
        draw: draw_dipl_data_pattern,
    },
];

#[derive(Default)]
pub(super) struct PluginLab {
    selected: usize,
    pending_file_pair: Option<(PathBuf, PathBuf)>,
    pending_color_range_preference: Option<PreferredColorRange>,
    comparison: path_comparison::State,
    value_comparison: value_comparison::State,
    dataset_manipulation: dataset_manipulation::State,
    spatiotemporal_subset: spatiotemporal_subset::State,
    dipl_data_pattern: dipl_data_pattern::State,
}

/// Read-only scene setup. Each plugin owns its ordinary preview state and jobs.
#[derive(Clone, Debug)]
pub(super) struct SnapshotOptions {
    pub key: String,
    pub dataset_a: String,
    pub dataset_b: String,
    pub operation: String,
    pub source: usize,
    pub from_date: String,
    pub through_date: String,
    pub variables: Vec<String>,
    pub bounds: [f64; 4],
    pub expanded_paths: Vec<String>,
    pub preview: bool,
}

impl PluginLab {
    pub(super) fn configure_snapshot(
        &mut self,
        options: &SnapshotOptions,
        files: &[File],
        settings: &Settings,
    ) -> Result<(), String> {
        let kind = PluginKind::from_key(&options.key)
            .ok_or_else(|| format!("Screenshot plugin is unavailable: {}", options.key))?;
        self.selected = PLUGINS
            .iter()
            .filter(|plugin| (plugin.enabled)(settings))
            .position(|plugin| plugin.kind == kind)
            .ok_or_else(|| format!("Screenshot plugin is unavailable: {}", options.key))?;
        match kind {
            PluginKind::PathComparison if files.len() < 2 => {
                return Err("Path comparison screenshot needs files A and B".into())
            }
            PluginKind::ValueComparison => self
                .value_comparison
                .configure_snapshot(options, files, settings)?,
            PluginKind::DatasetManipulation => self
                .dataset_manipulation
                .configure_snapshot(options, files)?,
            PluginKind::SpatiotemporalSubset => {
                self.spatiotemporal_subset.configure_snapshot(options)
            }
            PluginKind::DiplDataPattern => self.dipl_data_pattern.configure(settings),
            PluginKind::PathComparison => {}
        }
        Ok(())
    }

    pub(super) fn advance_snapshot(&mut self, options: &SnapshotOptions) -> Result<(), String> {
        match PluginKind::from_key(&options.key) {
            Some(PluginKind::PathComparison) => self.comparison.expand_snapshot(options),
            Some(PluginKind::DiplDataPattern) => self.dipl_data_pattern.expand_snapshot(options),
            Some(PluginKind::SpatiotemporalSubset) => self
                .spatiotemporal_subset
                .select_snapshot_variables(options),
            _ => Ok(()),
        }
    }

    pub(super) fn snapshot_ready(&self, options: &SnapshotOptions) -> bool {
        if !self.active_tasks().is_empty() {
            return false;
        }
        match PluginKind::from_key(&options.key) {
            Some(PluginKind::PathComparison) => self.comparison.snapshot_ready(options),
            Some(PluginKind::ValueComparison) => self.value_comparison.snapshot_ready(),
            Some(PluginKind::DatasetManipulation) => true,
            Some(PluginKind::DiplDataPattern) => self.dipl_data_pattern.snapshot_ready(options),
            Some(PluginKind::SpatiotemporalSubset) => {
                self.spatiotemporal_subset.snapshot_ready(options)
            }
            None => false,
        }
    }

    fn request_file_pair(&mut self, a: PathBuf, b: PathBuf) {
        self.pending_file_pair = Some((a, b));
    }

    pub(super) fn take_file_pair(&mut self) -> Option<(PathBuf, PathBuf)> {
        self.pending_file_pair.take()
    }

    pub(super) fn take_color_range_preference(&mut self) -> Option<PreferredColorRange> {
        self.pending_color_range_preference.take()
    }

    pub fn set_picker_path(&mut self, target: FilePickerTarget, path: String) {
        match target {
            FilePickerTarget::ManipulationOutput => self.dataset_manipulation.new_file = path,
            FilePickerTarget::SubsetOutput => self.spatiotemporal_subset.output = path,
            FilePickerTarget::DataPatternOutput => self.dipl_data_pattern.output = path,
            FilePickerTarget::DataPatternInput => self.dipl_data_pattern.pattern = path,
            _ => {}
        }
    }
    pub fn help_topic(&self, settings: &Settings) -> (&'static str, &'static str) {
        self.help_plugin(settings)
            .map_or(
                (
                    "Plugin Lab",
                    "Enable a plugin with viewer.plugins.<plugin>_enabled in settings/user/overrides.dip.",
                ),
                |plugin| (plugin.title, plugin.help),
            )
    }
    pub fn help_plugin_key(&self, settings: &Settings) -> Option<&'static str> {
        self.help_plugin(settings).map(|plugin| plugin.kind.key())
    }
    pub(super) fn value_comparison_export_snapshot(
        &self,
        settings: &Settings,
    ) -> Result<value_comparison::ValueComparisonExportSnapshot, String> {
        self.value_comparison.export_snapshot(settings)
    }
    pub(super) fn value_comparison_preview_ready(&self) -> bool {
        self.value_comparison.snapshot_ready()
    }
    #[cfg(test)]
    pub(in crate::app) fn select_plugin_for_test(&mut self, key: &str) {
        if let Some(index) = PluginKind::from_key(key)
            .and_then(|kind| PLUGINS.iter().position(|plugin| plugin.kind == kind))
        {
            self.selected = index;
        }
    }
    #[cfg(test)]
    pub(in crate::app) fn set_value_comparison_preview_for_test(
        &mut self,
        paths: &[PathBuf],
        settings: &Settings,
        left: DatasetChoice,
        right: DatasetChoice,
        grid: [usize; 2],
    ) -> Result<(), String> {
        self.select_plugin_for_test("value_comparison");
        self.value_comparison
            .set_ready_preview_for_test(paths, settings, left, right, grid)
    }
    fn help_plugin(&self, settings: &Settings) -> Option<&PluginDefinition> {
        let available: Vec<_> = PLUGINS
            .iter()
            .filter(|plugin| (plugin.enabled)(settings))
            .collect();
        available
            .get(self.selected.min(available.len().saturating_sub(1)))
            .copied()
    }
    pub(super) fn take_mutation_request(
        &mut self,
        paths: &[PathBuf],
    ) -> Option<PluginMutationRequest> {
        self.comparison
            .take_mutation_request(paths)
            .or_else(|| self.dataset_manipulation.take_mutation_request())
    }
    pub fn invalidate(&mut self) {
        self.comparison.invalidate();
        self.value_comparison.invalidate();
        self.dataset_manipulation.invalidate();
        self.spatiotemporal_subset.invalidate();
        self.dipl_data_pattern.invalidate();
    }

    pub fn poll(&mut self, notices: &mut NoticeCenter) -> bool {
        self.comparison.poll(notices);
        self.value_comparison.poll(notices);
        let subset_busy = self.spatiotemporal_subset.poll(notices);
        let pattern_busy = self.dipl_data_pattern.poll(notices);
        self.comparison.is_busy()
            || self.value_comparison.is_busy()
            || subset_busy
            || pattern_busy
            || self.comparison.take_redraw()
            || self.value_comparison.take_redraw()
    }

    pub(super) fn hover_tip_deadline(&self, delay: Duration) -> Option<Instant> {
        self.value_comparison.hover_tip_deadline(delay)
    }

    pub fn active_tasks(&self) -> Vec<PluginLoadingTask> {
        let mut tasks = Vec::new();
        tasks.extend(self.comparison.active_tasks());
        tasks.extend(self.value_comparison.active_tasks());
        tasks.extend(self.spatiotemporal_subset.active_tasks());
        tasks.extend(self.dipl_data_pattern.active_tasks());
        tasks
    }

    pub fn cancel_task(&mut self, task: PluginLoadingTask) {
        match task {
            PluginLoadingTask::PathComparison
            | PluginLoadingTask::PathSynchronization
            | PluginLoadingTask::DatasetContentComparison => self.comparison.cancel_task(task),
            PluginLoadingTask::ValueComparison => self.value_comparison.cancel_task(task),
            PluginLoadingTask::DatasetWrite => {}
            PluginLoadingTask::ProductInspection
            | PluginLoadingTask::CoveragePreview
            | PluginLoadingTask::SubsetExport => self.spatiotemporal_subset.cancel_task(task),
            PluginLoadingTask::DataPatternExport
            | PluginLoadingTask::DataPatternComparison
            | PluginLoadingTask::DataPatternPreview => self.dipl_data_pattern.cancel_task(task),
        }
    }

    pub fn draw(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        plot_context: &PlotContext,
        files: &[File],
        file_paths: &[PathBuf],
        settings: &Settings,
        selection: Option<&Selection>,
        write_allowed: [bool; 2],
        browser: &DatasetBrowser,
        picker_request: &mut Option<(FilePickerTarget, String)>,
        notices: &mut NoticeCenter,
    ) -> Option<Selection> {
        let available: Vec<_> = PLUGINS
            .iter()
            .enumerate()
            .filter(|(_, plugin)| (plugin.enabled)(settings))
            .collect();
        if available.is_empty() {
            empty_state(ui, &settings.palette, "No plugins are enabled. Set viewer.plugins.<plugin>_enabled in settings/user/overrides.dip.");
            return None;
        }
        self.selected = self.selected.min(available.len() - 1);
        let palette = &settings.palette;
        ui.child_window("plugin_icon_tabs")
            .size([compiled_settings::PLUGIN_LAYOUT.rail_width, 0.0])
            .build(ui, || {
                for (position, (_, plugin)) in available.iter().enumerate() {
                    let clicked = ui.invisible_button(
                        format!("##plugin_{}", plugin.kind.key()),
                        [
                            ui.content_region_avail()[0],
                            compiled_settings::PLUGIN_LAYOUT.button_height,
                        ],
                    );
                    let hovered = ui.is_item_hovered();
                    if clicked {
                        self.selected = position;
                    }
                    let min = ui.item_rect_min();
                    let max = ui.item_rect_max();
                    let active = self.selected == position;
                    let background = if active {
                        palette.view_selected
                    } else if hovered {
                        palette.view_hover
                    } else {
                        palette.view_idle
                    };
                    let border = if active {
                        palette.view_border_selected
                    } else {
                        palette.view_border_idle
                    };
                    let draw = ui.get_window_draw_list();
                    draw_control_surface(
                        &draw,
                        min,
                        max,
                        background,
                        border,
                        ui.clone_style().frame_rounding(),
                    );
                    (plugin.icon)(&draw, min, max, palette.view_stroke);
                    item_tip(
                        ui,
                        settings.tutorial_tips,
                        &format!("{} - {}", plugin.title, plugin.description),
                        "Click to open this tool.",
                    );
                }
            });
        let rail_max = ui.item_rect_max();
        let separator_padding = PANEL_GAP;
        ui.same_line_with_spacing(0.0, separator_padding * 2.0);
        let plugin = available[self.selected].1;
        let mut result = None;
        ui.child_window("plugin_tab_content")
            .size([0.0, 0.0])
            .build(ui, || {
                ui.text(plugin.title);
                ui.separator();
                result = (plugin.draw)(
                    self,
                    ui,
                    plot_ui,
                    plot_context,
                    PluginContext {
                        files,
                        file_paths,
                        settings,
                        selection,
                        write_allowed,
                        browser,
                        picker_request,
                        notices,
                    },
                );
            });
        let separator_x = rail_max[0] + separator_padding;
        let window_top = ui.window_pos()[1];
        let window_bottom = window_top + ui.window_size()[1];
        draw_vertical_divider(
            &ui.get_window_draw_list(),
            separator_x,
            window_top,
            window_bottom,
            palette.splitter_idle,
        );
        result
    }
}

fn example_pair(settings: &Settings, label: &str) -> Option<(PathBuf, PathBuf)> {
    settings
        .example_pairs
        .iter()
        .find(|pair| pair.label == label)
        .map(|pair| (pair.paths[0].clone(), pair.paths[1].clone()))
}

fn needs_example_pair_button(file_paths: &[PathBuf]) -> bool {
    file_paths.first().is_none() || file_paths.get(1).is_none()
}

pub(super) fn draw_example_pair_button(
    ui: &Ui,
    lab: &mut PluginLab,
    settings: &Settings,
    file_paths: &[PathBuf],
    label: &str,
) -> bool {
    if !needs_example_pair_button(file_paths) {
        return false;
    }
    let Some((a, b)) = example_pair(settings, label) else {
        return false;
    };
    let clicked = ui.button(format!("Load example files A and B##example_pair_{label}"));
    item_tip(
        ui,
        settings.tutorial_tips,
        &format!("A: {}\nB: {}", display_path(&a), display_path(&b)),
        "Load both bundled example files into file slots A and B.",
    );
    if clicked {
        lab.request_file_pair(a, b);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_topic_follows_the_selected_plugin() {
        let settings = Settings::load().unwrap();
        let mut lab = PluginLab::default();
        assert_eq!(lab.help_topic(&settings).0, "A/B path comparison");
        assert_eq!(lab.help_plugin_key(&settings), Some("path_comparison"));

        lab.selected = 1;
        assert_eq!(lab.help_topic(&settings).0, "Dataset value comparison");
        assert_eq!(lab.help_plugin_key(&settings), Some("value_comparison"));
    }

    #[test]
    fn comparison_example_pairs_resolve_and_queue() {
        let settings = Settings::load().unwrap();
        for label in ["Path comparison A + B", "Value comparison A + B"] {
            let pair = example_pair(&settings, label).unwrap();
            assert!(pair.0.is_file());
            assert!(pair.1.is_file());
        }

        let pair = example_pair(&settings, "Path comparison A + B").unwrap();
        let mut lab = PluginLab::default();
        lab.request_file_pair(pair.0.clone(), pair.1.clone());
        assert_eq!(lab.take_file_pair(), Some(pair));
        assert!(lab.take_file_pair().is_none());
    }

    #[test]
    fn example_pair_button_only_appears_until_both_slots_are_selected() {
        assert!(needs_example_pair_button(&[]));
        assert!(needs_example_pair_button(&[PathBuf::from("a.h5")]));
        assert!(!needs_example_pair_button(&[
            PathBuf::from("a.h5"),
            PathBuf::from("b.h5"),
        ]));
    }
}
