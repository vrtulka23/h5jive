use super::*;
use crate::platform::directories::user_home_directory;
use h5jive_data::{
    canonical_path, display_path, DataPatternAttribute, DataPatternDimension, DataPatternFlags,
    DataPatternGroup, DataPatternOptions, DataPatternType, DataPatternValue, DiplDataPattern,
    PublishPolicy, StagedOutput,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewKey {
    path: PathBuf,
    options: DataPatternOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PatternRowKind {
    Group,
    Dataset,
    Attribute,
    Dimension,
    Link,
    Flag,
    Difference,
}

impl PatternRowKind {
    fn expandable(self) -> bool {
        matches!(self, Self::Group | Self::Dataset)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PatternDetail {
    path: String,
    comparison_path: String,
    kind: PatternRowKind,
    detail: String,
    difference: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PatternEntry {
    object_path: String,
    comparison_path: String,
    kind: PatternRowKind,
    detail: String,
    difference: Option<String>,
    details: Vec<PatternDetail>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PatternPreview {
    entries: Vec<PatternEntry>,
}

impl PatternPreview {
    fn from_pattern(pattern: &DiplDataPattern) -> Self {
        let mut entries = Vec::new();
        append_group_entry("/", "/", &pattern.root, &mut entries);
        sort_pattern_entries(&mut entries);
        Self { entries }
    }

    fn comparison_entries(&self, report: Option<&DataPatternComparison>) -> Vec<PatternEntry> {
        let mut entries = self.entries.clone();
        let Some(report) = report else {
            return entries;
        };
        let mut differences = BTreeMap::<String, Vec<String>>::new();
        for difference in &report.differences {
            differences
                .entry(difference.path.clone())
                .or_default()
                .push(difference.message.clone());
        }
        for entry in &mut entries {
            entry.difference = differences
                .remove(&entry.comparison_path)
                .map(|messages| messages.join(" - "));
            for detail in &mut entry.details {
                detail.difference = differences
                    .remove(&detail.comparison_path)
                    .map(|messages| messages.join(" - "));
            }
            detail_sort(&mut entry.details);
        }
        for (comparison_path, messages) in differences {
            let object_path = comparison_path_to_hdf5(&comparison_path);
            if let Some(detail_path) = comparison_special_suffix(&comparison_path) {
                if let Some(entry) = entries
                    .iter_mut()
                    .find(|entry| entry.object_path == object_path)
                {
                    entry.details.push(PatternDetail {
                        kind: comparison_detail_kind(&detail_path),
                        path: detail_path,
                        comparison_path,
                        detail: "Comparison-only path".into(),
                        difference: Some(messages.join(" - ")),
                    });
                    detail_sort(&mut entry.details);
                    continue;
                }
            }
            entries.push(PatternEntry {
                object_path,
                comparison_path,
                kind: PatternRowKind::Difference,
                detail: "Comparison-only path".into(),
                difference: Some(messages.join(" - ")),
                details: Vec::new(),
            });
        }
        sort_pattern_entries(&mut entries);
        entries
    }
}

fn sort_pattern_entries(entries: &mut [PatternEntry]) {
    entries.sort_by(|left, right| left.object_path.cmp(&right.object_path));
}

fn detail_sort(details: &mut [PatternDetail]) {
    details.sort_by(|left, right| left.path.cmp(&right.path));
}

fn append_group_entry(
    object_path: &str,
    comparison_path: &str,
    group: &DataPatternGroup,
    entries: &mut Vec<PatternEntry>,
) {
    let mut details = Vec::new();
    append_group_flags(comparison_path, group.flags, &mut details);
    append_attributes(comparison_path, &group.attributes, &mut details);
    append_dimensions(comparison_path, &group.dimensions, &mut details);
    entries.push(PatternEntry {
        object_path: object_path.into(),
        comparison_path: comparison_path.into(),
        kind: PatternRowKind::Group,
        detail: "Group".into(),
        difference: None,
        details,
    });
    for child in &group.groups {
        append_group_entry(
            &hdf5_path(object_path, &child.name),
            &join_path(comparison_path, &child.name),
            &child.group,
            entries,
        );
    }
    for dataset in &group.datasets {
        let dataset_path = hdf5_path(object_path, &dataset.name);
        let dataset_comparison_path = join_path(comparison_path, &dataset.name);
        let mut details = Vec::new();
        append_attributes(&dataset_comparison_path, &dataset.attributes, &mut details);
        append_dataset_dimensions(&dataset_comparison_path, &dataset.dimensions, &mut details);
        entries.push(PatternEntry {
            object_path: dataset_path,
            comparison_path: dataset_comparison_path,
            kind: PatternRowKind::Dataset,
            detail: value_detail(
                "Dataset",
                dataset.dtype,
                &dataset.shape,
                dataset.value.as_deref(),
                dataset.flags,
            ),
            difference: None,
            details,
        });
    }
}

fn append_attributes(
    comparison_path: &str,
    attributes: &[DataPatternAttribute],
    details: &mut Vec<PatternDetail>,
) {
    if attributes.is_empty() {
        return;
    }
    let attributes_path = join_path(comparison_path, "__attrs");
    for attribute in attributes {
        let attribute_path = join_path(&attributes_path, &attribute.name);
        details.push(PatternDetail {
            path: format!("__attrs.{}", attribute.name),
            comparison_path: attribute_path,
            kind: PatternRowKind::Attribute,
            detail: value_detail(
                "Attribute",
                attribute.dtype,
                &attribute.shape,
                attribute.value.as_deref(),
                attribute.flags,
            ),
            difference: None,
        });
    }
}

fn append_dimensions(
    comparison_path: &str,
    dimensions: &[DataPatternDimension],
    details: &mut Vec<PatternDetail>,
) {
    if dimensions.is_empty() {
        return;
    }
    let dimensions_path = join_path(comparison_path, "__dims");
    for dimension in dimensions {
        let suffix = if dimension.unlimited {
            ", unlimited"
        } else {
            ""
        };
        details.push(PatternDetail {
            path: format!("__dims.{}", dimension.name),
            comparison_path: join_path(&dimensions_path, &dimension.name),
            kind: PatternRowKind::Dimension,
            detail: format!("Dimension - uint64, length {}{suffix}", dimension.size),
            difference: None,
        });
    }
}

fn append_dataset_dimensions(
    comparison_path: &str,
    dimensions: &[Vec<String>],
    details: &mut Vec<PatternDetail>,
) {
    if dimensions.is_empty() {
        return;
    }
    let dimensions_path = join_path(comparison_path, "__dims");
    for (index, target) in dimensions.iter().enumerate() {
        details.push(PatternDetail {
            path: format!("__dims.{index}"),
            comparison_path: join_path(&dimensions_path, &index.to_string()),
            kind: PatternRowKind::Link,
            detail: format!("Link - ?{}", target.join(".")),
            difference: None,
        });
    }
}

fn append_group_flags(
    comparison_path: &str,
    flags: DataPatternFlags,
    details: &mut Vec<PatternDetail>,
) {
    let flags_path = join_path(comparison_path, "__flags");
    for (name, enabled) in [
        ("optional", flags.optional),
        ("required", flags.required),
        ("allow-extra", flags.allow_extra),
        ("ignore-value", flags.ignore_value),
        ("ignore-attributes", flags.ignore_attributes),
        ("ignore-dimensions", flags.ignore_dimensions),
    ] {
        if enabled {
            details.push(PatternDetail {
                path: format!("__flags.{name}"),
                comparison_path: join_path(&flags_path, name),
                kind: PatternRowKind::Flag,
                detail: "Flag - bool, true".into(),
                difference: None,
            });
        }
    }
}

fn value_detail(
    kind: &str,
    dtype: DataPatternType,
    shape: &[u64],
    value: Option<&[DataPatternValue]>,
    flags: DataPatternFlags,
) -> String {
    let shape = if shape.is_empty() {
        dtype.dipl_name().to_owned()
    } else {
        format!(
            "{}[{}]",
            dtype.dipl_name(),
            shape
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let payload = match value {
        Some(values) => format!("{} value(s)", values.len()),
        None => "none".into(),
    };
    let tags = flag_names(&flags);
    if tags.is_empty() {
        format!("{kind} - {shape} - {payload}")
    } else {
        format!("{kind} - {shape} - {payload} - tags: {}", tags.join(", "))
    }
}

fn comparison_path_to_hdf5(path: &str) -> String {
    let rest = path.strip_prefix('/').unwrap_or(path);
    if rest.is_empty() {
        return "/".into();
    }
    let parts = rest
        .split('.')
        .take_while(|part| !matches!(*part, "__attrs" | "__dims" | "__flags" | "__data_pattern"))
        .map(|part| decode_name(part).unwrap_or_else(|_| part.to_owned()))
        .collect::<Vec<_>>();
    if parts.is_empty() {
        "/".into()
    } else {
        format!("/{}", parts.join("/"))
    }
}

fn comparison_special_suffix(path: &str) -> Option<String> {
    let parts = path
        .strip_prefix('/')
        .unwrap_or(path)
        .split('.')
        .collect::<Vec<_>>();
    let index = parts
        .iter()
        .position(|part| matches!(*part, "__attrs" | "__dims" | "__flags" | "__data_pattern"))?;
    Some(parts[index..].join("."))
}

fn comparison_detail_kind(path: &str) -> PatternRowKind {
    if path.starts_with("__attrs.") {
        PatternRowKind::Attribute
    } else if path.starts_with("__dims.") {
        if path
            .strip_prefix("__dims.")
            .is_some_and(|index| index.parse::<usize>().is_ok())
        {
            PatternRowKind::Link
        } else {
            PatternRowKind::Dimension
        }
    } else if path.starts_with("__flags.") {
        PatternRowKind::Flag
    } else {
        PatternRowKind::Difference
    }
}

pub(super) struct State {
    configured: bool,
    source: usize,
    include_dataset_values: bool,
    include_attributes: bool,
    include_attribute_values: bool,
    include_dimensions: bool,
    include_unlimited_dimensions: bool,
    max_dataset_values: String,
    max_attribute_values: String,
    pub(super) output: String,
    pub(super) pattern: String,
    export_job: BackgroundJob<(), String>,
    compare_job: BackgroundJob<(), DataPatternComparison>,
    preview_job: BackgroundJob<PreviewKey, PatternPreview>,
    preview: Option<(PreviewKey, Result<PatternPreview, String>)>,
    result: Option<DataPatternComparison>,
    expanded: BTreeSet<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            configured: false,
            source: 0,
            include_dataset_values: false,
            include_attributes: true,
            include_attribute_values: true,
            include_dimensions: true,
            include_unlimited_dimensions: false,
            max_dataset_values: "100000".into(),
            max_attribute_values: "100000".into(),
            output: default_output_path(user_home_directory()),
            pattern: String::new(),
            export_job: BackgroundJob::default(),
            compare_job: BackgroundJob::default(),
            preview_job: BackgroundJob::default(),
            preview: None,
            result: None,
            expanded: BTreeSet::new(),
        }
    }
}

fn default_output_path(home: Option<std::path::PathBuf>) -> String {
    super::common::default_output_path(home, None, "data-pattern.dip")
}

impl State {
    pub(super) fn configure(&mut self, settings: &Settings) {
        if self.configured {
            return;
        }
        self.include_dataset_values = settings.dipl_data_pattern_include_dataset_values;
        self.include_attributes = settings.dipl_data_pattern_include_attributes;
        self.include_attribute_values = settings.dipl_data_pattern_include_attribute_values;
        self.include_dimensions = settings.dipl_data_pattern_include_dimensions;
        self.include_unlimited_dimensions = settings.dipl_data_pattern_include_unlimited_dimensions;
        self.max_dataset_values = settings.dipl_data_pattern_max_dataset_values.to_string();
        self.max_attribute_values = settings.dipl_data_pattern_max_attribute_values.to_string();
        self.configured = true;
    }

    pub(super) fn expand_snapshot(
        &mut self,
        options: &super::SnapshotOptions,
    ) -> Result<(), String> {
        let Some((_, Ok(preview))) = &self.preview else {
            return Ok(());
        };
        for path in &options.expanded_paths {
            if !preview
                .entries
                .iter()
                .any(|entry| entry.object_path == *path)
            {
                return Err(format!(
                    "Screenshot data pattern path was not found: {path}"
                ));
            }
        }
        self.expanded.extend(options.expanded_paths.iter().cloned());
        Ok(())
    }

    pub(super) fn snapshot_ready(&self, options: &super::SnapshotOptions) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|(_, result)| result.is_ok())
            && !self.preview_job.is_busy()
            && options
                .expanded_paths
                .iter()
                .all(|path| self.expanded.contains(path))
    }

    pub fn invalidate(&mut self) {
        self.compare_job.reset();
        self.preview_job.reset();
        self.preview = None;
        self.result = None;
        self.expanded.clear();
    }

    pub fn poll(&mut self, notices: &mut NoticeCenter) -> bool {
        let mut changed = false;
        if let Some(((), result)) = self.export_job.poll("Data pattern export worker stopped") {
            match result {
                Ok(message) => notices.success(message),
                Err(error) => notices.error(format!("Could not export DIPL data pattern: {error}")),
            }
            changed = true;
        }
        if let Some(((), result)) = self
            .compare_job
            .poll("Data pattern comparison worker stopped")
        {
            match result {
                Ok(report) if report.matches() => {
                    notices.success("Data pattern matches the selected file");
                    self.result = Some(report);
                }
                Ok(report) => {
                    notices.warning(format!(
                        "Data pattern comparison found {}{} difference(s)",
                        report.differences.len(),
                        if report.truncated { "+" } else { "" }
                    ));
                    self.result = Some(report);
                }
                Err(error) => {
                    notices.error(format!("Could not compare DIPL data pattern: {error}"));
                }
            }
            changed = true;
        }
        if let Some((key, result)) = self.preview_job.poll("Data pattern preview worker stopped") {
            if let Err(error) = &result {
                notices.error(format!("Could not preview DIPL data pattern: {error}"));
            }
            self.preview = Some((key, result));
            changed = true;
        }
        changed
            || self.export_job.is_busy()
            || self.compare_job.is_busy()
            || self.preview_job.is_busy()
    }

    pub fn active_tasks(&self) -> Vec<PluginLoadingTask> {
        let mut tasks = Vec::new();
        if self.export_job.is_busy() {
            tasks.push(PluginLoadingTask::DataPatternExport);
        }
        if self.compare_job.is_busy() {
            tasks.push(PluginLoadingTask::DataPatternComparison);
        }
        if self.preview_job.is_busy() {
            tasks.push(PluginLoadingTask::DataPatternPreview);
        }
        tasks
    }

    pub fn cancel_task(&mut self, task: PluginLoadingTask) {
        match task {
            PluginLoadingTask::DataPatternComparison => {
                self.compare_job.cancel();
            }
            PluginLoadingTask::DataPatternPreview => {
                self.preview_job.cancel();
            }
            _ => {}
        }
    }

    fn sync_preview(&mut self, path: Option<&Path>) -> bool {
        let key = match (path, self.options()) {
            (Some(path), Ok(options)) => Some(PreviewKey {
                path: canonical_path(path),
                options,
            }),
            _ => None,
        };
        let current_key = self
            .preview
            .as_ref()
            .map(|(key, _)| key.clone())
            .or_else(|| self.preview_job.key().cloned());
        if key == current_key {
            return false;
        }
        if key
            .as_ref()
            .is_some_and(|key| self.preview_job.is_cancelled_for(key))
        {
            return false;
        }

        let had_preview = self.preview.take().is_some();
        let had_result = self.result.take().is_some();
        let cancelled_compare = self.compare_job.cancel();
        let cancelled_preview = self.preview_job.cancel();
        self.expanded.clear();
        if let Some(key) = key {
            let request = key.clone();
            self.preview_job.start(key, move |cancelled| {
                if cancelled() {
                    return Err("Data pattern preview was cancelled".into());
                }
                let document = extract_data_pattern_document(&request.path, request.options)?;
                if cancelled() {
                    return Err("Data pattern preview was cancelled".into());
                }
                let parsed = parse_data_pattern(&document).map_err(|error| {
                    if error.starts_with("Unsupported DIPL data pattern version") {
                        "SNT3 extended data pattern profiles (compound, fixed-array, or variable-length metadata) can be exported and checked, but the interactive preview currently supports profile 1 only.".to_owned()
                    } else {
                        error
                    }
                })?;
                Ok(PatternPreview::from_pattern(&parsed.pattern))
            });
        }
        had_preview || had_result || cancelled_compare || cancelled_preview
    }

    fn options(&self) -> Result<DataPatternOptions, String> {
        let max_dataset_values = self
            .max_dataset_values
            .trim()
            .parse::<usize>()
            .map_err(|_| "Maximum dataset values must be a positive integer".to_owned())?;
        let max_attribute_values = self
            .max_attribute_values
            .trim()
            .parse::<usize>()
            .map_err(|_| "Maximum attribute values must be a positive integer".to_owned())?;
        if max_dataset_values == 0 || max_attribute_values == 0 {
            return Err("Value limits must be at least 1".into());
        }
        Ok(DataPatternOptions {
            include_dataset_values: self.include_dataset_values,
            include_attributes: self.include_attributes,
            include_attribute_values: self.include_attribute_values,
            include_dimensions: self.include_dimensions,
            include_unlimited_dimensions: self.include_unlimited_dimensions,
            max_dataset_values,
            max_attribute_values,
        })
    }
}

pub(super) fn draw_icon(draw: &DrawListMut<'_>, min: [f32; 2], max: [f32; 2], color: [f32; 4]) {
    let width = max[0] - min[0];
    let height = max[1] - min[1];
    let side = width.min(height).min(38.0);
    let origin = [
        min[0] + (width - side) * 0.5,
        min[1] + (height - side) * 0.5,
    ];
    let p = |x: f32, y: f32| [origin[0] + side * x, origin[1] + side * y];
    draw.add_rect(p(0.16, 0.12), p(0.76, 0.86), color)
        .rounding(2.0)
        .thickness(1.5)
        .build();
    draw.add_line(p(0.28, 0.32), p(0.64, 0.32), color)
        .thickness(1.4)
        .build();
    draw.add_line(p(0.28, 0.48), p(0.58, 0.48), color)
        .thickness(1.4)
        .build();
    draw.add_line(p(0.28, 0.64), p(0.52, 0.64), color)
        .thickness(1.4)
        .build();
    draw.add_circle(p(0.78, 0.72), side * 0.14, color)
        .thickness(1.5)
        .build();
    draw.add_line(p(0.88, 0.82), p(0.98, 0.94), color)
        .thickness(1.8)
        .build();
}

pub(super) fn draw_help_details(ui: &Ui, palette: &Palette) {
    help_heading(ui, palette, "DIPL data pattern");
    help_paragraph(
        ui,
        palette,
        "The exporter writes a human-readable DIPL document with groups, datasets, primitive datatypes, exact shapes including zero-length extents, optional values, __attrs metadata, and NetCDF __dims dimension declarations. HDF5 and NetCDF-4 extraction and comparison use the bundled SNT3 data-pattern engine; classic NetCDF uses H5Jive's native fallback reader. SNT3 profile 2 descriptors for compound records, fixed-array types, and variable-length element types are exported and checked, while the interactive preview currently parses profile 1 only. Groups and datasets use full dotted paths at the top level, while their __attrs, __dims, and __flags blocks remain nested. Arrays whose payload is omitted keep their exact extents and use `= none`. Native DIPL source metadata records the title, authors, H5Jive version, creation time, source modification time, and canonical source path through ?url. A typed __data_pattern header group stores the data pattern schema version, format, and export switches. Provenance is descriptive and is ignored during strict matching.",
    );
    help_heading(ui, palette, "Layout");
    help_paragraph(
        ui,
        palette,
        "The left panel is a path-style content table for the selected file. Groups and datasets use normal HDF5 object paths such as `/group/dataset`. Click an object row to expand or collapse its DIPL metadata details: attributes, NetCDF dimensions, dataset dimension links, and group flags. The right panel selects the source file and controls export, preview, and comparison. After a comparison, object and detail rows are marked Same or Different; comparison paths absent from the preview are appended as Difference rows rather than placed in a separate bottom panel.",
    );
    help_heading(ui, palette, "Tuning switches");
    help_paragraph(
        ui,
        palette,
        "Dataset values read payloads into the data pattern. Attributes include metadata as such; attribute values can be disabled while retaining attribute names, types, and shapes. Dimensions include NetCDF named dimensions, their current lengths, and variable dimension links. Unlimited flags are opt-in and default off; when enabled, only growable dimensions receive `unlimited bool = true`. Value limits stop export explicitly instead of truncating a dataset or attribute.",
    );
    help_heading(ui, palette, "Comparison");
    help_paragraph(
        ui,
        palette,
        "Comparison is strict for every category enabled in the data pattern header, using SNT3 for HDF5 and NetCDF-4 and the H5Jive fallback for classic NetCDF. Missing and extra paths, groups, datasets, attributes, and NetCDF dimensions are reported. General enums, references used as payloads, null dataspaces, soft or external links, and hard-link aliases fail explicitly rather than producing an incomplete data pattern.",
    );
    help_heading(ui, palette, "Matching flags");
    help_paragraph(
        ui,
        palette,
        "Edit the .dip data pattern to relax selected checks. Dataset and attribute values use the native !tags property; groups use a __flags group because native DIPL properties are only valid on value nodes. The reserved flags are optional, required, allow-extra, ignore-value, ignore-attributes, and ignore-dimensions. optional permits one node to be absent; allow-extra permits extra groups and datasets directly below that group; ignore-attributes skips that node's __attrs; ignore-dimensions skips NetCDF dimension checks at that node; ignore-value skips only the payload. The parser rejects flags on the wrong node type or when their category is disabled in the header.",
    );
    help_code_block(
        ui,
        palette,
        "dipl_data_pattern_flags",
        "entry\n  __flags\n    allow-extra bool = true\n  optional_data uint8 = none\n    !tags [\"optional\"]\n",
    );
}

fn source_selector(ui: &Ui, state: &mut State, context: &PluginContext<'_>) {
    for (slot, label) in [(0, "File A"), (1, "File B")] {
        if slot > 0 {
            ui.same_line();
        }
        if ui
            .selectable_config(label)
            .selected(state.source == slot)
            .build()
        {
            state.source = slot;
            state.result = None;
            state.compare_job.cancel();
            state.preview = None;
            state.preview_job.cancel();
            state.expanded.clear();
        }
        item_tip(
            ui,
            context.settings.tutorial_tips,
            "",
            &format!("Use the loaded file in slot {label} as the data pattern source or comparison target."),
        );
    }
    if let Some(path) = context.file_paths.get(state.source) {
        muted_text(ui, &context.settings.palette, display_path(path));
    } else {
        muted_text(
            ui,
            &context.settings.palette,
            format!(
                "{} is not loaded",
                if state.source == 0 {
                    "File A"
                } else {
                    "File B"
                }
            ),
        );
    }
}

fn draw_content_panel(ui: &Ui, state: &mut State, context: &PluginContext<'_>) {
    let palette = &context.settings.palette;
    let Some(path) = context.file_paths.get(state.source) else {
        ui.text("File content");
        empty_state(
            ui,
            &context.settings.palette,
            "Load a file in A or B to inspect its DIPL data pattern content.",
        );
        return;
    };

    let label = if state.source == 0 {
        "File A"
    } else {
        "File B"
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("selected file");
    ui.text(format!("{label} - {name}"));
    muted_text(ui, palette, display_path(path));

    let preview = state.preview.as_ref().map(|(_, result)| result);
    let entries = match preview {
        Some(Ok(preview)) => preview.comparison_entries(state.result.as_ref()),
        _ => PatternPreview::default().comparison_entries(state.result.as_ref()),
    };
    match state.result.as_ref() {
        Some(report) if report.matches() => ui.text_colored(
            palette.status_same,
            format!("Data pattern matches - {} object(s)", entries.len()),
        ),
        Some(report) => ui.text_colored(
            palette.status_different,
            format!(
                "{} difference(s){}",
                report.differences.len(),
                if report.truncated {
                    " - list truncated"
                } else {
                    ""
                }
            ),
        ),
        None => ui.text_colored(
            palette.muted,
            format!("{} data pattern object(s)", entries.len()),
        ),
    }

    match preview {
        Some(Err(error)) => {
            ui.text_colored(palette.notice_error, "Data pattern preview failed");
            inline_error(ui, palette, error);
        }
        None if !state.preview_job.is_busy() && state.options().is_err() => {
            empty_state(
                ui,
                palette,
                "Fix the value limits to preview the data pattern.",
            );
        }
        None if !state.preview_job.is_busy() => {
            empty_state(ui, palette, "Data pattern content is not available.");
        }
        _ => {}
    }

    let flags = TableFlags::SCROLL_Y
        | TableFlags::BORDERS_INNER_V
        | TableFlags::BORDERS_OUTER
        | TableFlags::ROW_BG;
    let height = ui.content_region_avail()[1].max(1.0);
    let has_result = state.result.is_some();
    let mut toggled_paths = Vec::new();
    if let Some(_table) = ui.begin_table_with_sizing(
        "dipl_data_pattern_content_table",
        3,
        flags,
        [0.0, height],
        0.0,
    ) {
        ui.table_setup_column_fixed_width("Status", TableColumnFlags::NONE, 68.0);
        ui.table_setup_column_stretch_weight("HDF5 path", TableColumnFlags::NONE, 1.15);
        ui.table_setup_column_stretch_weight("Content", TableColumnFlags::NONE, 1.35);
        ui.table_setup_scroll_freeze(0, 1);
        ui.table_next_row();
        ui.table_set_cell_bg_color(mix_color(palette.panel, palette.accent, 0.35), 0);
        ui.table_set_cell_bg_color(mix_color(palette.panel, palette.accent, 0.22), 1);
        ui.table_set_cell_bg_color(mix_color(palette.panel, palette.accent, 0.22), 2);
        ui.table_next_column();
        ui.text("Status");
        ui.table_next_column();
        ui.text("HDF5 path");
        ui.table_next_column();
        ui.text("Content");

        let mut row_index = 0usize;
        for entry in &entries {
            let different = entry.difference.is_some()
                || entry
                    .details
                    .iter()
                    .any(|detail| detail.difference.is_some());
            let background = if different {
                mix_color(palette.panel, palette.status_different, 0.12)
            } else if row_index % 2 == 0 {
                mix_color(palette.panel, palette.accent, 0.08)
            } else {
                mix_color(palette.panel, palette.accent, 0.12)
            };
            ui.table_next_row();
            ui.table_set_cell_bg_color(background, 0);
            ui.table_set_cell_bg_color(background, 1);
            ui.table_set_cell_bg_color(background, 2);

            ui.table_next_column();
            draw_status_cell(ui, palette, different, has_result);

            ui.table_next_column();
            let expanded = state.expanded.contains(&entry.object_path);
            let path_color = pattern_row_color(entry.kind, palette);
            if entry.kind.expandable() {
                let marker = if expanded { "v" } else { ">" };
                let display = format!("{marker} {}", entry.object_path);
                let label = format!("{display}##pattern_entry_{row_index}");
                let _text = ui.push_style_color(StyleColor::Text, path_color);
                if ui.selectable_config(label).selected(false).build() {
                    toggled_paths.push(entry.object_path.clone());
                }
            } else {
                ui.text_colored(path_color, &entry.object_path);
            }
            if ui.is_item_hovered() {
                item_plain_tip(ui, &entry.object_path);
            }

            ui.table_next_column();
            draw_content_cell(ui, &entry.detail, entry.difference.as_deref());
            if ui.is_item_hovered() {
                item_plain_tip(
                    ui,
                    &comparison_detail_text(&entry.detail, entry.difference.as_deref()),
                );
            }
            row_index += 1;

            if !expanded {
                continue;
            }
            if entry.details.is_empty() {
                ui.table_next_row();
                ui.table_next_column();
                ui.table_next_column();
                muted_text(ui, palette, "  No attributes, dimensions, or flags");
                ui.table_next_column();
                row_index += 1;
                continue;
            }
            for detail in &entry.details {
                let background = if detail.difference.is_some() {
                    mix_color(palette.panel, palette.status_different, 0.10)
                } else {
                    mix_color(palette.panel, palette.muted, 0.06)
                };
                ui.table_next_row();
                ui.table_set_cell_bg_color(background, 0);
                ui.table_set_cell_bg_color(background, 1);
                ui.table_set_cell_bg_color(background, 2);

                ui.table_next_column();
                draw_status_cell(ui, palette, detail.difference.is_some(), has_result);

                ui.table_next_column();
                ui.text_colored(
                    pattern_row_color(detail.kind, palette),
                    format!("  {}", detail.path),
                );
                if ui.is_item_hovered() {
                    item_plain_tip(ui, &format!("{} - {}", entry.object_path, detail.path));
                }

                ui.table_next_column();
                draw_content_cell(ui, &detail.detail, detail.difference.as_deref());
                if ui.is_item_hovered() {
                    item_plain_tip(
                        ui,
                        &comparison_detail_text(&detail.detail, detail.difference.as_deref()),
                    );
                }
                row_index += 1;
            }
        }
    }
    for path in toggled_paths {
        if !state.expanded.insert(path.clone()) {
            state.expanded.remove(&path);
        }
    }
}

fn draw_status_cell(ui: &Ui, palette: &Palette, different: bool, has_result: bool) {
    if !has_result {
        return;
    }
    if different {
        ui.text_colored(palette.status_different, "Different");
    } else {
        ui.text_colored(palette.status_same, "Same");
    }
}

fn draw_content_cell(ui: &Ui, detail: &str, difference: Option<&str>) {
    ui.text_wrapped(&comparison_detail_text(detail, difference));
}

fn comparison_detail_text(detail: &str, difference: Option<&str>) -> String {
    match difference {
        Some(difference) => format!("{detail} - {difference}"),
        None => detail.to_owned(),
    }
}

fn pattern_row_color(kind: PatternRowKind, palette: &Palette) -> [f32; 4] {
    match kind {
        PatternRowKind::Group | PatternRowKind::Link | PatternRowKind::Dimension => palette.accent,
        PatternRowKind::Dataset => palette.text,
        PatternRowKind::Attribute | PatternRowKind::Flag => palette.muted,
        PatternRowKind::Difference => palette.status_different,
    }
}

fn draw_controls_panel(ui: &Ui, state: &mut State, context: &mut PluginContext<'_>) {
    ui.text("Selected file");
    source_selector(ui, state, context);
    let has_file = context.file_paths.get(state.source).is_some();
    ui.separator();
    ui.text("Export settings");
    ui.checkbox("Dataset values", &mut state.include_dataset_values);
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Read dataset payloads into the data pattern. Large datasets are stopped by the value limit.",
    );
    ui.checkbox(
        "Attributes (metadata as such)",
        &mut state.include_attributes,
    );
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Include native file, group, and dataset attributes under __attrs.",
    );
    let _attribute_values = ui.begin_disabled_with_cond(!state.include_attributes);
    ui.checkbox("Attribute values", &mut state.include_attribute_values);
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Include attribute payloads. Turning this off keeps attribute names, types, and shapes.",
    );
    drop(_attribute_values);
    ui.checkbox("NetCDF dimensions", &mut state.include_dimensions);
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Include named dimensions, current lengths, and variable axis links.",
    );
    let _unlimited_dimensions = ui.begin_disabled_with_cond(!state.include_dimensions);
    ui.checkbox(
        "Unlimited dimension flags",
        &mut state.include_unlimited_dimensions,
    );
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Record and compare `unlimited bool = true` for growable NetCDF dimensions. Off by default; fixed-length dimensions are never marked.",
    );
    drop(_unlimited_dimensions);
    let input_width = ui.content_region_avail()[0].max(80.0);
    ui.set_next_item_width(input_width);
    ui.input_text(
        "Max dataset values##dipl_dataset_limit",
        &mut state.max_dataset_values,
    )
    .build();
    ui.set_next_item_width(input_width);
    ui.input_text(
        "Max attribute values##dipl_attribute_limit",
        &mut state.max_attribute_values,
    )
    .build();

    ui.separator();
    ui.text("Export data pattern");
    let output_changed = file_path_field(
        ui,
        "dipl_data_pattern_output",
        &mut state.output,
        ui.content_region_avail()[0],
    );
    if output_changed {
        *context.picker_request = Some((FilePickerTarget::DataPatternOutput, state.output.clone()));
    }
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Choose the .dip file to create. The default is data-pattern.dip in your home folder. Existing files are replaced only after a successful extraction.",
    );
    let exporting = state.export_job.is_busy();
    let _export_disabled = ui.begin_disabled_with_cond(!has_file || exporting);
    if ui.button("Extract data pattern") && !exporting {
        match state.options() {
            Ok(options) => {
                let output = state.output.trim().to_owned();
                if output.is_empty() {
                    context
                        .notices
                        .error("Enter or browse to an output .dip path");
                } else if !output.to_ascii_lowercase().ends_with(".dip") {
                    context
                        .notices
                        .error("The data pattern output path must end in .dip");
                } else if let Some(path) = context.file_paths.get(state.source).cloned() {
                    state.export_job.start((), move |cancelled| {
                        if cancelled() {
                            return Err("Data pattern export was cancelled".into());
                        }
                        let source = extract_data_pattern_document(&path, options)?;
                        if cancelled() {
                            return Err("Data pattern export was cancelled".into());
                        }
                        let output =
                            super::common::resolve_output_path(&output, user_home_directory());
                        let staged =
                            StagedOutput::new(&output, "data-pattern", "dip").map_err(|error| {
                                format!("Could not stage {}: {error}", display_path(&output))
                            })?;
                        staged.write_bytes(source.as_bytes()).map_err(|error| {
                            format!("Could not write {}: {error}", display_path(&output))
                        })?;
                        staged
                            .publish(&output, PublishPolicy::Replace)
                            .map_err(|error| {
                                format!("Could not publish {}: {error}", display_path(&output))
                            })?;
                        Ok(format!(
                            "Saved DIPL data pattern to {}",
                            display_path(&output)
                        ))
                    });
                }
            }
            Err(error) => context.notices.error(error),
        }
    }
    drop(_export_disabled);

    ui.separator();
    ui.text("Compare with data pattern");
    let pattern_changed = file_path_field(
        ui,
        "dipl_data_pattern_input",
        &mut state.pattern,
        ui.content_region_avail()[0],
    );
    if pattern_changed {
        state.result = None;
        state.compare_job.cancel();
        *context.picker_request = Some((FilePickerTarget::DataPatternInput, state.pattern.clone()));
    }
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Choose an existing H5Jive .dip data pattern to compare with the selected loaded file.",
    );
    let comparing = state.compare_job.is_busy();
    let _compare_disabled = ui.begin_disabled_with_cond(!has_file || comparing);
    if ui.button("Compare selected file") && !comparing {
        let pattern_path = state.pattern.trim().to_owned();
        if pattern_path.is_empty() {
            context
                .notices
                .error("Enter or browse to an existing .dip data pattern");
        } else if !pattern_path.to_ascii_lowercase().ends_with(".dip") {
            context
                .notices
                .error("The comparison input path must end in .dip");
        } else if let Some(path) = context.file_paths.get(state.source).cloned() {
            state.result = None;
            state.compare_job.start((), move |cancelled| {
                if cancelled() {
                    return Err("Data pattern comparison was cancelled".into());
                }
                compare_data_pattern_file(&path, Path::new(&pattern_path))
            });
        }
    }
    drop(_compare_disabled);
}

pub(super) fn draw(lab: &mut PluginLab, ui: &Ui, context: PluginContext<'_>) -> Option<Selection> {
    let mut context = context;
    let state = &mut lab.dipl_data_pattern;
    state.configure(context.settings);
    state.sync_preview(context.file_paths.get(state.source).map(PathBuf::as_path));
    let available = ui.content_region_avail();
    let available_width = available[0];
    let separator_padding = PANEL_GAP;
    let panel_gap = separator_padding * 2.0;
    let usable_width = (available_width - panel_gap).max(2.0);
    let content_panel_width = (usable_width * 0.62).max(1.0);
    let controls_panel_width = (usable_width - content_panel_width).max(1.0);
    let panel_height = available[1].max(1.0);
    let panel_origin = ui.cursor_screen_pos();
    let separator_color = context.settings.palette.border;
    let _compact_spacing = compact_controls(ui);
    ui.child_window("dipl_data_pattern_content_panel")
        .size([content_panel_width, panel_height])
        .build(ui, || draw_content_panel(ui, state, &context));
    ui.same_line_with_spacing(0.0, panel_gap);
    ui.child_window("dipl_data_pattern_controls_panel")
        .size([controls_panel_width, panel_height])
        .build(ui, || draw_controls_panel(ui, state, &mut context));
    let separator_x = panel_origin[0] + content_panel_width + separator_padding;
    let separator_top = panel_origin[1] + separator_padding;
    let separator_bottom = panel_origin[1] + panel_height - separator_padding;
    ui.get_window_draw_list()
        .add_line(
            [separator_x, separator_top],
            [separator_x, separator_bottom],
            separator_color,
        )
        .thickness(1.0)
        .build();
    state.sync_preview(context.file_paths.get(state.source).map(PathBuf::as_path));
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context};
    use h5jive_data::{DataPatternDataset, DataPatternFormat};

    #[test]
    fn default_output_path_prefers_the_user_home_directory() {
        let home = std::env::temp_dir();
        assert_eq!(
            default_output_path(Some(home.clone())),
            display_path(&home.join("data-pattern.dip"))
        );
        assert_eq!(default_output_path(None), "data-pattern.dip");
    }

    #[test]
    fn preview_entries_use_hdf5_paths_and_expandable_details() {
        let pattern = DiplDataPattern {
            format: DataPatternFormat::Hdf5,
            options: DataPatternOptions::default(),
            root: DataPatternGroup {
                attributes: vec![DataPatternAttribute {
                    name: "title".into(),
                    dtype: DataPatternType::Str,
                    shape: Vec::new(),
                    value: None,
                    flags: DataPatternFlags::default(),
                }],
                dimensions: vec![DataPatternDimension {
                    name: "time".into(),
                    size: 4,
                    unlimited: true,
                }],
                datasets: vec![DataPatternDataset {
                    name: "temperature".into(),
                    dtype: DataPatternType::F32,
                    shape: vec![4],
                    value: None,
                    dimensions: vec![vec!["time".into()]],
                    attributes: vec![DataPatternAttribute {
                        name: "units".into(),
                        dtype: DataPatternType::Str,
                        shape: Vec::new(),
                        value: None,
                        flags: DataPatternFlags {
                            optional: true,
                            ..DataPatternFlags::default()
                        },
                    }],
                    flags: DataPatternFlags::default(),
                }],
                ..DataPatternGroup::default()
            },
        };
        let preview = PatternPreview::from_pattern(&pattern);
        let paths = preview
            .entries
            .iter()
            .map(|entry| entry.object_path.as_str())
            .collect::<BTreeSet<_>>();
        assert!(paths.contains("/"));
        assert!(paths.contains("/temperature"));
        let root = preview
            .entries
            .iter()
            .find(|entry| entry.object_path == "/")
            .unwrap();
        assert!(root
            .details
            .iter()
            .any(|detail| detail.path == "__attrs.title"));
        assert!(root
            .details
            .iter()
            .any(|detail| detail.path == "__dims.time"));
        let temperature = preview
            .entries
            .iter()
            .find(|entry| entry.object_path == "/temperature")
            .unwrap();
        assert!(preview
            .entries
            .iter()
            .find(|entry| entry.object_path == "/temperature")
            .is_some());
        assert!(temperature
            .details
            .iter()
            .find(|detail| detail.path == "__attrs.units")
            .is_some_and(|detail| detail.detail.contains("tags: optional")));
        assert!(temperature
            .details
            .iter()
            .any(|detail| detail.path == "__dims.0"));

        let report = DataPatternComparison {
            differences: vec![
                DataPatternDifference {
                    path: "/temperature".into(),
                    message: "shape differs".into(),
                },
                DataPatternDifference {
                    path: "/missing".into(),
                    message: "dataset is missing".into(),
                },
                DataPatternDifference {
                    path: "/temperature.__attrs.units".into(),
                    message: "attribute value differs".into(),
                },
                DataPatternDifference {
                    path: "/temperature.__attrs.extra".into(),
                    message: "attribute is missing from the file".into(),
                },
            ],
            truncated: false,
        };
        let entries = preview.comparison_entries(Some(&report));
        let temperature = entries
            .iter()
            .find(|entry| entry.object_path == "/temperature")
            .unwrap();
        assert_eq!(temperature.difference.as_deref(), Some("shape differs"));
        assert_eq!(
            temperature
                .details
                .iter()
                .find(|detail| detail.path == "__attrs.units")
                .and_then(|detail| detail.difference.as_deref()),
            Some("attribute value differs")
        );
        assert!(temperature
            .details
            .iter()
            .any(|detail| detail.path == "__attrs.extra" && detail.difference.is_some()));
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.object_path == "/temperature")
                .count(),
            1
        );
        let extra = entries
            .iter()
            .find(|entry| entry.object_path == "/missing")
            .expect("missing comparison paths must be appended");
        assert_eq!(extra.kind, PatternRowKind::Difference);
    }

    #[test]
    fn two_panel_content_and_controls_render_at_narrow_width() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/path_comparison/plugin_demo_a.hdf5");
        let paths = [path];
        let mut files = [File::open(&paths[0]).unwrap()];
        let settings = Settings::load().unwrap();
        let browser = DatasetBrowser::new(&[]);
        let mut picker_request = None;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([520.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut lab = PluginLab::default();
        lab.dipl_data_pattern.expanded.insert("/".into());
        lab.dipl_data_pattern.result = Some(DataPatternComparison {
            differences: vec![DataPatternDifference {
                path: "/measurements/changed_shape".into(),
                message: "shape differs: data pattern has [2, 2], file has [3, 2]".into(),
            }],
            truncated: false,
        });
        let ui = context.frame();
        ui.window("DIPL data pattern")
            .size([430.0, 520.0], Condition::Always)
            .build(|| {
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
            });
        context.end_frame();
    }
}
