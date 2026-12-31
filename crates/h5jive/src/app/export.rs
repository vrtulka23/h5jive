use super::*;
use crate::platform::capture::capture_current_window;
use crate::rendering::figure::{
    compose_image, encode_image, ExportFormat, FigureCompositionRequest,
};
use h5jive_data::{PublishPolicy, StagedOutput};

pub(super) struct ExportDialog {
    pub(super) path: String,
    format: ExportFormat,
    white_background: bool,
    include_title: bool,
    message: Option<String>,
}

pub(super) struct PendingExport {
    path: PathBuf,
    format: ExportFormat,
    title: String,
    description: Vec<String>,
    white_background: bool,
    include_title: bool,
    figure_rect: [f32; 4],
    legend_rect: Option<[f32; 4]>,
    display_size: [f32; 2],
    frames_remaining: u8,
}

#[cfg(test)]
impl PendingExport {
    pub(super) fn for_figure_test(path: PathBuf) -> Self {
        Self {
            path,
            format: ExportFormat::Png,
            title: String::new(),
            description: Vec::new(),
            white_background: false,
            include_title: false,
            figure_rect: [0.0; 4],
            legend_rect: None,
            display_size: [0.0; 2],
            frames_remaining: 0,
        }
    }
}

impl App {
    pub(super) fn open_export_dialog(&mut self) {
        let stem = self
            .session
            .selection
            .as_ref()
            .and_then(|selection| selection.path.rsplit('/').find(|part| !part.is_empty()))
            .unwrap_or("view");
        let stem = stem
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' {
                    ch
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let format = ExportFormat::from_key(&self.settings.figure_export_format)
            .unwrap_or(ExportFormat::Png);
        let filename = format!(
            "h5jive-{stem}-{}.{}",
            self.pane.view.key(),
            format.extension()
        );
        self.session.export_dialog = Some(ExportDialog {
            path: display_path(&self.settings.figure_export_directory.join(filename)),
            format,
            white_background: self.settings.figure_export_white_background,
            include_title: self.settings.figure_export_include_title,
            message: None,
        });
    }

    pub(super) fn draw_export_dialog(&mut self, ui: &Ui) {
        let Some(dialog) = self.session.export_dialog.as_mut() else {
            return;
        };
        let mut opened = true;
        let mut save = false;
        let mut close = false;
        let mut browse_path = None;
        ui.window("Save current view")
            .size([660.0, 190.0], Condition::FirstUseEver)
            .opened(&mut opened)
            .build(|| {
                ui.text("Save the current visualization as PNG, JPEG, or PDF.");
                ui.text("Format");
                ui.same_line();
                ui.set_next_item_width(100.0);
                let mut format_index = dialog.format.index();
                if ui.combo_simple_string(
                    "##export_format",
                    &mut format_index,
                    &ExportFormat::LABELS,
                ) {
                    dialog.format = ExportFormat::from_index(format_index);
                    dialog.path = replace_export_extension(&dialog.path, dialog.format.extension());
                }
                ui.same_line();
                ui.text("Background");
                ui.same_line();
                ui.set_next_item_width(100.0);
                let mut background_index = if dialog.white_background { 1 } else { 0 };
                if ui.combo_simple_string(
                    "##export_background",
                    &mut background_index,
                    &["Figure", "White"],
                ) {
                    dialog.white_background = background_index == 1;
                }
                ui.same_line();
                ui.checkbox("Include title", &mut dialog.include_title);
                if file_path_field(
                    ui,
                    "view_export",
                    &mut dialog.path,
                    ui.content_region_avail()[0],
                ) {
                    browse_path = Some(dialog.path.clone());
                }
                if draw_dialog_button(ui, "Save", [0.0, 0.0]) {
                    save = true;
                }
                ui.same_line();
                if draw_dialog_button(ui, "Close", [0.0, 0.0]) {
                    close = true;
                }
                if let Some(message) = &dialog.message {
                    ui.text_wrapped(message);
                }
            });
        if !opened || close {
            self.session.export_dialog = None;
            return;
        }
        if save {
            let path = dialog.path.clone();
            let format = dialog.format;
            let white_background = dialog.white_background;
            let include_title = dialog.include_title;
            match self.prepare_export(
                &path,
                ui.io().display_size(),
                format,
                white_background,
                include_title,
            ) {
                Ok(request) => {
                    self.session.pending_export = Some(request);
                    self.session.export_dialog = None;
                }
                Err(error) => self.session.export_dialog.as_mut().unwrap().message = Some(error),
            }
        }
        if let Some(path) = browse_path {
            let path = export_path_from_input(&path, &self.settings.figure_export_directory)
                .map(|path| display_path(&path))
                .unwrap_or_else(|_| display_path(&self.settings.figure_export_directory));
            self.open_file_picker_for(FilePickerTarget::ViewExport, path);
        }
    }

    fn prepare_export(
        &self,
        path: &str,
        display_size: [f32; 2],
        format: ExportFormat,
        white_background: bool,
        include_title: bool,
    ) -> Result<PendingExport, String> {
        let plot_selection = if self.pane.view == ViewMode::Profiles1d && self.pane.plot.active() {
            recipe::FigureRecipe::export_readiness(self)?;
            self.pane.plot.applied.as_ref().map(|r| Selection {
                file: r.y.file,
                path: r.y.path.clone(),
            })
        } else {
            None
        };
        let selection = plot_selection.as_ref().or(self.session.selection.as_ref());
        let geo_options = match self.pane.view {
            ViewMode::WorldMap => Some(self.pane.geo.map_controls.applied),
            ViewMode::Globe => Some(self.pane.geo.globe_controls.applied),
            _ => None,
        };
        if selection.is_none() && !geo_options.is_some_and(|options| options.show_pics) {
            return Err("Select a dataset before saving a view.".into());
        }
        let path = export_path_from_input(path, &self.settings.figure_export_directory)?;
        let path = export_path_for_format(path, format)?;
        if path.exists() {
            return Err("That file already exists. Choose a new filename.".into());
        }
        if let Some(parent) = path.parent().filter(|parent| !parent.is_dir()) {
            return Err(format!(
                "The export folder does not exist: {}",
                display_path(parent)
            ));
        }
        let figure_rect = self.pane.figure_rect;
        if !figure_rect_ready(figure_rect) {
            return Err("The current figure is not ready to export yet. Try again.".into());
        }
        let legend_rect = self.pane.figure_legend_rect;
        if legend_rect.is_some_and(|rect| !figure_rect_ready(rect)) {
            return Err("The figure legend is not ready to export yet. Try again.".into());
        }
        let title = format!("{} | H5Jive", self.pane.view.title());
        let mut source = None;
        let mut dataset_path = None;
        let mut details = Vec::new();
        if let Some(selection) = selection {
            let file = &self.session.files[selection.file];
            source = Some(
                self.session
                    .file_paths
                    .get(selection.file)
                    .map_or_else(|| file.name.clone(), |path| display_path(path)),
            );
            dataset_path = Some(selection.path.clone());
            if let Some(entry) = find_entry(&file.tree, &selection.path) {
                if let Kind::Dataset { shape, .. } = &entry.kind {
                    details.push(format!("Shape: {shape:?}"));
                }
            }
        }
        if self.selected_rgb_composite() {
            if let Some(display) = self.display_selection() {
                if let Some(recipe) = h5jive_data::DerivedRecipe::from_path(&display.path) {
                    details.push(format!("Color: RGB; {}", recipe.label()));
                    details.push(format!("RGB recipe: {}", recipe.path()));
                }
            }
        }
        if geo_options.is_some_and(|options| options.show_pics) {
            details.push("PICS site source: runtime DIPL catalog".into());
        }
        match self.pane.view {
            ViewMode::Slice2d | ViewMode::Data => {
                let slice = if self.pane.view == ViewMode::Slice2d && self.selected_rgb_composite()
                {
                    None
                } else if self.pane.view == ViewMode::Slice2d {
                    self.pane.heatmap.applied_slice.as_ref()
                } else {
                    self.pane.applied_table.as_ref()
                };
                if let Some(slice) = slice {
                    let rows = slice
                        .row_axis
                        .map(|axis| axis_name(&self.pane.axis_names, axis))
                        .unwrap_or_else(|| "None".into());
                    let mut summary = format!(
                        "Rows: {rows}; columns: {}",
                        axis_name(&self.pane.axis_names, slice.column_axis)
                    );
                    let pins = slice
                        .pinned
                        .iter()
                        .enumerate()
                        .filter(|(axis, _)| {
                            Some(*axis) != slice.row_axis && *axis != slice.column_axis
                        })
                        .map(|(axis, index)| {
                            format!("{}={index}", axis_name(&self.pane.axis_names, axis))
                        })
                        .collect::<Vec<_>>();
                    if !pins.is_empty() {
                        summary.push_str(&format!("; pinned: {}", pins.join(", ")));
                    }
                    details.push(summary);
                }
            }
            ViewMode::Profiles1d if self.pane.plot.active() => {
                if let Some(request) = &self.pane.plot.applied {
                    details.push(format!(
                        "Mapping: {}; encoding: {:?}; X: {}; selection: {}",
                        request.spec.mapping.key(),
                        request.spec.encoding,
                        request.spec.x_mode.key(),
                        if request.spec.whole_dataset {
                            "all values"
                        } else {
                            "one dimension with pins"
                        }
                    ));
                    if let Some(x) = &request.x {
                        if request.spec.x_mode == PlotXMode::Dataset
                            && request.spec.mapping != PlotMapping::Histogram
                        {
                            details.push(format!(
                                "X: {}: {}",
                                self.session
                                    .file_paths
                                    .get(x.file)
                                    .map_or_else(String::new, |p| display_path(p)),
                                x.path
                            ));
                        }
                    }
                    if request.spec.mapping == PlotMapping::Histogram {
                        details.push(format!(
                            "Bins: {}; normalization: {}",
                            request.spec.bins,
                            request.spec.normalization.key()
                        ));
                    }
                }
                if let Some((_, Ok(data))) = &self.pane.plot.cache {
                    details.push(format!(
                        "Valid: {}; excluded: {}; displayed: {}{}",
                        data.valid,
                        data.excluded,
                        data.x.len(),
                        if data.sampled { " (sampled)" } else { "" }
                    ));
                }
            }
            ViewMode::Profiles1d => {
                if let Some(slice) = &self.pane.profile.applied_slice {
                    let mut summary = format!(
                        "Profile: {}",
                        axis_name(&self.pane.axis_names, slice.x_axis)
                    );
                    if let Some(axis) = slice.y_axis {
                        summary.push_str(&format!(
                            "; compare across {}: {}",
                            axis_name(&self.pane.axis_names, axis),
                            slice.y_indexes
                        ));
                    }
                    let pins = slice
                        .pinned
                        .iter()
                        .enumerate()
                        .filter(|(axis, _)| *axis != slice.x_axis && Some(*axis) != slice.y_axis)
                        .map(|(axis, index)| {
                            format!("{}={index}", axis_name(&self.pane.axis_names, axis))
                        })
                        .collect::<Vec<_>>();
                    if !pins.is_empty() {
                        summary.push_str(&format!("; pinned: {}", pins.join(", ")));
                    }
                    details.push(summary);
                }
            }
            ViewMode::WorldMap | ViewMode::Globe => {
                let options = geo_options.unwrap();
                details.push(format!(
                    "Time: {}; pinned axis 3: {}; opacity: {:.0}%",
                    options
                        .time
                        .map_or_else(|| "all".into(), |time| time.to_string()),
                    options.pinned,
                    options.opacity * 100.0
                ));
            }
            ViewMode::Spatial3d => {
                if let Some(slice) = &self.pane.volume.applied_slice {
                    let axes = slice
                        .axes
                        .iter()
                        .flatten()
                        .map(|&axis| axis_name(&self.pane.axis_names, axis))
                        .collect::<Vec<_>>();
                    let mut summary = format!("Axes: {}", axes.join(", "));
                    if let Some(hidden) = slice.hidden {
                        summary.push_str(&format!(
                            "; pinned: {}={}",
                            axis_name(&self.pane.axis_names, hidden),
                            slice.pinned
                        ));
                    }
                    details.push(summary);
                }
            }
            ViewMode::Metadata => {}
        }
        let description = export_caption(
            source.as_deref(),
            dataset_path.as_deref(),
            details,
            std::time::SystemTime::now(),
        );
        Ok(PendingExport {
            path,
            format,
            title,
            description,
            white_background,
            include_title,
            figure_rect,
            legend_rect,
            display_size,
            frames_remaining: 4,
        })
    }

    pub(super) fn advance_export(&mut self) {
        let Some(request) = self.session.pending_export.as_mut() else {
            return;
        };
        if request.frames_remaining > 0 {
            request.frames_remaining -= 1;
            return;
        }
        let request = self.session.pending_export.take().unwrap();
        match save_view_image(&request) {
            Ok(()) => self.show_notice(
                NoticeKind::Success,
                format!("Saved {}", display_path(&request.path)),
            ),
            Err(error) => {
                self.show_notice(NoticeKind::Error, format!("Could not save view: {error}"))
            }
        }
    }
}

fn export_caption(
    source: Option<&str>,
    dataset_path: Option<&str>,
    mut details: Vec<String>,
    exported_at: std::time::SystemTime,
) -> Vec<String> {
    let mut caption = Vec::new();
    if let Some(source) = source {
        caption.push(format!("File: {source}"));
    }
    if let Some(dataset_path) = dataset_path {
        caption.push(format!("Dataset: {dataset_path}"));
    }
    details.push(format_export_time(exported_at));
    caption.push(details.join(" | "));
    caption
}

fn format_export_time(time: std::time::SystemTime) -> String {
    let stamp = format_utc(time);
    match stamp.split_once('T') {
        Some((date, time)) => {
            let minute = time.get(..5).unwrap_or(time);
            format!("Exported: {date} {minute} UTC")
        }
        None => format!("Exported: {stamp}"),
    }
}

fn save_view_image(request: &PendingExport) -> Result<(), String> {
    let screenshot = capture_current_window()?;
    let output = compose_captured_export(request, &screenshot)?;
    publish_export_image(&request.path, request.format, output)
}

fn compose_captured_export(
    request: &PendingExport,
    screenshot: &image::RgbaImage,
) -> Result<image::RgbaImage, String> {
    let composition = FigureCompositionRequest {
        title: &request.title,
        description: &request.description,
        white_background: request.white_background,
        include_title: request.include_title,
        figure_rect: request.figure_rect,
        legend_rect: request.legend_rect,
        display_size: request.display_size,
        panel_gap: PANEL_GAP,
    };
    compose_image(&composition, screenshot)
}

pub(super) fn publish_export_image(
    path: &std::path::Path,
    format: ExportFormat,
    output: image::RgbaImage,
) -> Result<(), String> {
    let bytes = encode_image(format, output)?;
    let staged = StagedOutput::new(path, "figure", format.extension())
        .map_err(|error| format!("Could not stage figure {}: {error}", display_path(path)))?;
    staged
        .write_bytes(&bytes)
        .map_err(|error| format!("Could not write figure {}: {error}", display_path(path)))?;
    staged
        .publish(path, PublishPolicy::CreateNew)
        .map_err(|error| format!("Could not publish figure {}: {error}", display_path(path)))
}

pub(super) fn resolve_input_path(
    input: &str,
    directory: &std::path::Path,
    empty_message: &str,
) -> Result<PathBuf, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err(empty_message.to_owned());
    }
    let path = PathBuf::from(input);
    let path = if path.is_absolute() {
        path
    } else {
        directory.join(path)
    };
    Ok(canonical_path(&path))
}

pub(super) fn export_path_from_input(
    input: &str,
    directory: &std::path::Path,
) -> Result<PathBuf, String> {
    resolve_input_path(input, directory, "Enter a filename for the image.")
}

fn export_path_for_format(path: PathBuf, format: ExportFormat) -> Result<PathBuf, String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .trim();
    if extension.is_empty() {
        return Ok(canonical_path(&path.with_extension(format.extension())));
    }
    if format.accepts_extension(extension) {
        Ok(path)
    } else {
        Err(format!(
            "Use a .{} filename for {} exports.",
            format.extension(),
            format.label()
        ))
    }
}

fn replace_export_extension(path: &str, extension: &str) -> String {
    if path.trim().is_empty() {
        return path.to_owned();
    }
    display_path(&PathBuf::from(path).with_extension(extension))
}

fn figure_rect_ready(rect: [f32; 4]) -> bool {
    rect.iter().all(|value| value.is_finite()) && rect[2] >= 1.0 && rect[3] >= 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending_export(path: PathBuf) -> PendingExport {
        PendingExport {
            path,
            format: ExportFormat::Png,
            title: "2D slice | H5Jive".into(),
            description: vec!["File: sample.nc".into(), "Dataset: /data".into()],
            white_background: false,
            include_title: true,
            figure_rect: [100.0, 20.0, 300.0, 280.0],
            legend_rect: None,
            display_size: [400.0, 300.0],
            frames_remaining: 0,
        }
    }

    #[test]
    fn export_requires_a_rendered_figure_rect() {
        assert!(!figure_rect_ready([0.0; 4]));
        assert!(!figure_rect_ready([10.0, 20.0, f32::NAN, 30.0]));
        assert!(figure_rect_ready([10.0, 20.0, 300.0, 280.0]));
    }

    #[test]
    fn captured_export_composition_consumes_supplied_pixels() {
        let request = pending_export(PathBuf::from("unused.png"));
        let screenshot = image::RgbaImage::from_pixel(400, 300, image::Rgba([180, 20, 30, 255]));
        let output = compose_captured_export(&request, &screenshot).unwrap();
        assert_eq!(output.dimensions(), (340, 403));
        assert_eq!(*output.get_pixel(0, 0), image::Rgba([180, 20, 30, 255]));
    }

    #[test]
    fn published_export_refuses_to_overwrite_an_existing_file() {
        let workspace = h5jive_data::TempWorkspace::new("export-publish-test").unwrap();
        let path = workspace.path().join("figure.png");
        let image = image::RgbaImage::from_pixel(4, 3, image::Rgba([10, 20, 30, 255]));
        publish_export_image(&path, ExportFormat::Png, image.clone()).unwrap();
        let first = std::fs::read(&path).unwrap();
        assert!(publish_export_image(&path, ExportFormat::Png, image).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), first);
        let leftovers = std::fs::read_dir(workspace.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(leftovers, vec![path.file_name().unwrap().to_string_lossy()]);
    }

    #[test]
    fn export_caption_keeps_paths_separate_and_consolidates_details() {
        let caption = export_caption(
            Some("/tmp/sample.nc"),
            Some("/data/temperature"),
            vec![
                "Shape: [2, 3]".into(),
                "Rows: lat; columns: lon; pinned: time=0".into(),
            ],
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_704_067_199),
        );
        assert_eq!(
            caption,
            vec![
                "File: /tmp/sample.nc".to_owned(),
                "Dataset: /data/temperature".to_owned(),
                "Shape: [2, 3] | Rows: lat; columns: lon; pinned: time=0 | Exported: 2023-12-31 23:59 UTC".to_owned(),
            ]
        );
    }

    #[test]
    fn export_format_controls_the_output_extension() {
        let workspace = h5jive_data::TempWorkspace::new("export-format-test").unwrap();
        let directory = workspace.path();

        let png = export_path_for_format(directory.join("figure"), ExportFormat::Png).unwrap();
        assert_eq!(png, canonical_path(&directory.join("figure.png")));
        let jpeg =
            export_path_for_format(directory.join("figure.jpeg"), ExportFormat::Jpeg).unwrap();
        assert_eq!(jpeg, canonical_path(&directory.join("figure.jpeg")));
        assert!(export_path_for_format(directory.join("figure.png"), ExportFormat::Pdf).is_err());
    }

    #[test]
    fn export_paths_resolve_relative_names_in_the_configured_directory() {
        let workspace = h5jive_data::TempWorkspace::new("export-path-test").unwrap();
        let directory = workspace.path();

        assert_eq!(
            export_path_from_input("figures/plot.png", &directory).unwrap(),
            canonical_path(&directory.join("figures/plot.png"))
        );
        let absolute = directory.join("absolute.jpg");
        assert_eq!(
            export_path_from_input(&absolute.to_string_lossy(), &directory).unwrap(),
            canonical_path(&absolute)
        );
        assert!(export_path_from_input("  ", &directory).is_err());
    }
}
