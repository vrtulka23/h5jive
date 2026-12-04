use super::*;
use h5jive_data::{canonical_path, display_path, extract_dipl_data_pattern, DataPatternOptions};
use std::path::Path;

pub(super) struct State {
    configured: bool,
    source: usize,
    include_dataset_values: bool,
    include_attributes: bool,
    include_attribute_values: bool,
    include_dimensions: bool,
    max_dataset_values: String,
    max_attribute_values: String,
    pub(super) output: String,
    pub(super) pattern: String,
    export_job: BackgroundJob<(), String>,
    compare_job: BackgroundJob<(), DataPatternComparison>,
    result: Option<DataPatternComparison>,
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
            max_dataset_values: "100000".into(),
            max_attribute_values: "100000".into(),
            output: default_output_path(user_home_directory()),
            pattern: String::new(),
            export_job: BackgroundJob::default(),
            compare_job: BackgroundJob::default(),
            result: None,
        }
    }
}

fn default_output_path(home: Option<std::path::PathBuf>) -> String {
    home.map(|home| display_path(&home.join("data-pattern.dip")))
        .unwrap_or_else(|| "data-pattern.dip".into())
}

impl State {
    fn configure(&mut self, settings: &Settings) {
        if self.configured {
            return;
        }
        self.include_dataset_values = settings.dipl_data_pattern_include_dataset_values;
        self.include_attributes = settings.dipl_data_pattern_include_attributes;
        self.include_attribute_values = settings.dipl_data_pattern_include_attribute_values;
        self.include_dimensions = settings.dipl_data_pattern_include_dimensions;
        self.max_dataset_values = settings.dipl_data_pattern_max_dataset_values.to_string();
        self.max_attribute_values = settings.dipl_data_pattern_max_attribute_values.to_string();
        self.configured = true;
    }

    pub fn invalidate(&mut self) {
        self.compare_job.cancel();
        self.result = None;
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
        changed || self.export_job.is_busy() || self.compare_job.is_busy()
    }

    pub fn is_busy(&self) -> bool {
        self.export_job.is_busy() || self.compare_job.is_busy()
    }

    pub fn active_task_labels(&self) -> Vec<&'static str> {
        let mut labels = Vec::new();
        if self.export_job.is_busy() {
            labels.push("DIPL data pattern export");
        }
        if self.compare_job.is_busy() {
            labels.push("DIPL data pattern comparison");
        }
        labels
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
        "The exporter writes a human-readable DIPL document with groups, datasets, primitive datatypes, exact shapes, optional values, __attrs metadata, and NetCDF __dims dimension declarations. Native DIPL source metadata records the title, authors, H5Jive version, creation time, source modification time, and canonical source path through ?url. A typed __data_pattern header group stores the data pattern schema version, format, and export switches. Provenance is descriptive and is ignored during strict matching.",
    );
    help_heading(ui, palette, "Tuning switches");
    help_paragraph(
        ui,
        palette,
        "Dataset values read payloads into the data pattern. Attributes include metadata as such; attribute values can be disabled while retaining attribute names, types, and shapes. Dimensions include NetCDF named dimensions, their current lengths, unlimited flags, and variable dimension links. Value limits stop export explicitly instead of truncating a dataset or attribute.",
    );
    help_heading(ui, palette, "Comparison");
    help_paragraph(
        ui,
        palette,
        "Comparison is strict for every category enabled in the data pattern header. Missing and extra paths, groups, datasets, attributes, and NetCDF dimensions are reported. Unsupported complex types, null dataspaces, zero-length extents, soft or external links, and hard-link aliases fail explicitly rather than producing an incomplete data pattern.",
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
        }
        item_tip(
            ui,
            context.settings.tutorial_tips,
            "",
            &format!("Use the loaded file in slot {label} as the data pattern source or comparison target."),
        );
    }
    if let Some(path) = context.file_paths.get(state.source) {
        ui.text_colored(context.settings.palette.muted, display_path(path));
    } else {
        ui.text_colored(
            context.settings.palette.muted,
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

pub(super) fn draw(lab: &mut PluginLab, ui: &Ui, context: PluginContext<'_>) -> Option<Selection> {
    let state = &mut lab.dipl_data_pattern;
    state.configure(context.settings);
    ui.text("Source file");
    source_selector(ui, state, &context);
    if context.file_paths.get(state.source).is_none() {
        ui.text_wrapped("Load a file in A or B to export or compare a data pattern.");
        return None;
    }
    ui.separator();
    ui.text("Export tuning");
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
        "Include named dimensions, current lengths, unlimited flags, and variable axis links.",
    );
    ui.set_next_item_width(180.0);
    ui.input_text(
        "Max dataset values##dipl_dataset_limit",
        &mut state.max_dataset_values,
    )
    .build();
    ui.set_next_item_width(180.0);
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
                        let pattern = extract_dipl_data_pattern(&path, options)?;
                        if cancelled() {
                            return Err("Data pattern export was cancelled".into());
                        }
                        let output = canonical_path(Path::new(&output));
                        let source = render_data_pattern(&pattern, &path);
                        std::fs::write(&output, source).map_err(|error| {
                            format!("Could not write {}: {error}", display_path(&output))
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

    ui.separator();
    ui.text("Compare with data pattern");
    let pattern_changed = file_path_field(
        ui,
        "dipl_data_pattern_input",
        &mut state.pattern,
        ui.content_region_avail()[0],
    );
    if pattern_changed {
        *context.picker_request = Some((FilePickerTarget::DataPatternInput, state.pattern.clone()));
    }
    item_tip(
        ui,
        context.settings.tutorial_tips,
        "",
        "Choose an existing H5Jive .dip data pattern to compare with the selected loaded file.",
    );
    let comparing = state.compare_job.is_busy();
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
                let source = std::fs::read_to_string(&pattern_path).map_err(|error| {
                    format!(
                        "Could not read {}: {error}",
                        display_path(Path::new(&pattern_path))
                    )
                })?;
                let parsed = parse_data_pattern(&source)?;
                if cancelled() {
                    return Err("Data pattern comparison was cancelled".into());
                }
                let actual = extract_dipl_data_pattern(&path, parsed.pattern.options)?;
                Ok(compare_data_pattern(&parsed.pattern, &actual))
            });
        }
    }

    if let Some(report) = &state.result {
        ui.separator();
        if report.matches() {
            ui.text_colored(context.settings.palette.heatmap_mid, "Data pattern matches");
        } else {
            ui.text_colored(
                context.settings.palette.positive_inf,
                format!(
                    "{} difference(s){}",
                    report.differences.len(),
                    if report.truncated {
                        " (list truncated)"
                    } else {
                        ""
                    }
                ),
            );
        }
        if !report.differences.is_empty() {
            ui.child_window("dipl_data_pattern_differences")
                .size([0.0, 210.0])
                .build(ui, || {
                    for difference in &report.differences {
                        ui.text_colored(context.settings.palette.accent, &difference.path);
                        ui.text_wrapped(&difference.message);
                    }
                });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_path_prefers_the_user_home_directory() {
        let home = std::env::temp_dir();
        assert_eq!(
            default_output_path(Some(home.clone())),
            display_path(&home.join("data-pattern.dip"))
        );
        assert_eq!(default_output_path(None), "data-pattern.dip");
    }
}
