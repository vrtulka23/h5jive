use super::*;
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use flate2::{write::ZlibEncoder, Compression};
use image::{DynamicImage, GenericImage, ImageFormat, Rgba, RgbaImage};
use std::{fs::OpenOptions as FileOptions, io::Write as IoWrite};

const EXPORT_FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Cantarell-Regular.ttf"
));
const TITLE_FONT_SIZE: f32 = 22.0;
const CAPTION_FONT_SIZE: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExportFormat {
    Png,
    Jpeg,
    Pdf,
}

impl ExportFormat {
    const LABELS: [&'static str; 3] = ["PNG", "JPEG", "PDF"];

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "png" => Some(Self::Png),
            "jpeg" | "jpg" => Some(Self::Jpeg),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Png => 0,
            Self::Jpeg => 1,
            Self::Pdf => 2,
        }
    }

    fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Jpeg,
            2 => Self::Pdf,
            _ => Self::Png,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Pdf => "pdf",
        }
    }

    fn accepts_extension(self, extension: &str) -> bool {
        match self {
            Self::Png => extension.eq_ignore_ascii_case("png"),
            Self::Jpeg => {
                extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
            }
            Self::Pdf => extension.eq_ignore_ascii_case("pdf"),
        }
    }

    fn label(self) -> &'static str {
        Self::LABELS[self.index()]
    }
}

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
            self.workspace.view.key(),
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
        let selection = self.session.selection.as_ref();
        let geo_options = match self.workspace.view {
            ViewMode::WorldMap => Some(self.geo.map_controls.applied),
            ViewMode::Globe => Some(self.geo.globe_controls.applied),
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
        let figure_rect = self.session.figure_rect;
        if !figure_rect_ready(figure_rect) {
            return Err("The current figure is not ready to export yet. Try again.".into());
        }
        let legend_rect = self.session.figure_legend_rect;
        if legend_rect.is_some_and(|rect| !figure_rect_ready(rect)) {
            return Err("The figure legend is not ready to export yet. Try again.".into());
        }
        let title = format!("{} | H5Jive", self.workspace.view.title());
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
        if geo_options.is_some_and(|options| options.show_pics) {
            details.push("PICS site source: runtime DIPL catalog".into());
        }
        match self.workspace.view {
            ViewMode::Slice2d | ViewMode::Data => {
                let slice = if self.workspace.view == ViewMode::Slice2d {
                    self.heatmap.applied_slice.as_ref()
                } else {
                    self.dataset.applied_table.as_ref()
                };
                if let Some(slice) = slice {
                    let rows = slice
                        .row_axis
                        .map(|axis| axis_name(&self.dataset.axis_names, axis))
                        .unwrap_or_else(|| "None".into());
                    let mut summary = format!(
                        "Rows: {rows}; columns: {}",
                        axis_name(&self.dataset.axis_names, slice.column_axis)
                    );
                    let pins = slice
                        .pinned
                        .iter()
                        .enumerate()
                        .filter(|(axis, _)| {
                            Some(*axis) != slice.row_axis && *axis != slice.column_axis
                        })
                        .map(|(axis, index)| {
                            format!("{}={index}", axis_name(&self.dataset.axis_names, axis))
                        })
                        .collect::<Vec<_>>();
                    if !pins.is_empty() {
                        summary.push_str(&format!("; pinned: {}", pins.join(", ")));
                    }
                    details.push(summary);
                }
            }
            ViewMode::Profiles1d => {
                if let Some(slice) = &self.profile.applied_slice {
                    let mut summary = format!(
                        "Profile: {}",
                        axis_name(&self.dataset.axis_names, slice.x_axis)
                    );
                    if let Some(axis) = slice.y_axis {
                        summary.push_str(&format!(
                            "; compare across {}: {}",
                            axis_name(&self.dataset.axis_names, axis),
                            slice.y_indexes
                        ));
                    }
                    let pins = slice
                        .pinned
                        .iter()
                        .enumerate()
                        .filter(|(axis, _)| *axis != slice.x_axis && Some(*axis) != slice.y_axis)
                        .map(|(axis, index)| {
                            format!("{}={index}", axis_name(&self.dataset.axis_names, axis))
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
                if let Some(slice) = &self.volume.applied_slice {
                    let axes = slice
                        .axes
                        .iter()
                        .flatten()
                        .map(|&axis| axis_name(&self.dataset.axis_names, axis))
                        .collect::<Vec<_>>();
                    let mut summary = format!("Axes: {}", axes.join(", "));
                    if let Some(hidden) = slice.hidden {
                        summary.push_str(&format!(
                            "; pinned: {}={}",
                            axis_name(&self.dataset.axis_names, hidden),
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
    let window = xcap::Window::all()
        .map_err(|error| error.to_string())?
        .into_iter()
        .find(|window| window.pid().ok() == Some(std::process::id()))
        .ok_or("Application window was not available for capture.")?;
    let screenshot = window.capture_image().map_err(|error| error.to_string())?;
    let output = compose_export_image(request, &screenshot)?;
    let mut file = FileOptions::new()
        .write(true)
        .create_new(true)
        .open(&request.path)
        .map_err(|error| error.to_string())?;
    let result = match request.format {
        ExportFormat::Png => DynamicImage::ImageRgba8(output)
            .write_to(&mut file, ImageFormat::Png)
            .map_err(|error| error.to_string()),
        ExportFormat::Jpeg => DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(output).to_rgb8())
            .write_to(&mut file, ImageFormat::Jpeg)
            .map_err(|error| error.to_string()),
        ExportFormat::Pdf => pdf_document(&output)
            .and_then(|bytes| file.write_all(&bytes).map_err(|error| error.to_string())),
    };
    if let Err(error) = result {
        drop(file);
        let _ = std::fs::remove_file(&request.path);
        return Err(error);
    }
    Ok(())
}

fn pdf_image_stream(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity(image.width() as usize * image.height() as usize * 3);
    for pixel in image.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&rgb).map_err(|error| error.to_string())?;
    encoder.finish().map_err(|error| error.to_string())
}

fn pdf_document(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let stream = pdf_image_stream(image)?;
    let width = image.width();
    let height = image.height();
    let content = format!("q\n{width} 0 0 {height} 0 0 cm\n/Im0 Do\nQ\n");
    let mut pdf = Vec::new();
    let mut offsets = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        format!(
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>\nendobj\n"
        )
        .as_bytes(),
    );
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        format!(
            "4 0 obj\n<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            stream.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&stream);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    offsets.push(pdf.len());
    pdf.extend_from_slice(format!("5 0 obj\n<< /Length {} >>\nstream\n", content.len()).as_bytes());
    pdf.extend_from_slice(content.as_bytes());
    pdf.extend_from_slice(b"endstream\nendobj\n");

    let xref_start = pdf.len();
    let size = offsets.len() + 1;
    pdf.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in &offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_start}\n%%EOF\n")
            .as_bytes(),
    );
    Ok(pdf)
}

fn compose_export_image(
    request: &PendingExport,
    screenshot: &RgbaImage,
) -> Result<RgbaImage, String> {
    let logical_width = request.display_size[0].max(1.0);
    let logical_height = request.display_size[1].max(1.0);
    let scale = screenshot.width() as f32 / logical_width;
    let title_height = (screenshot.height() as f32 - logical_height * scale).max(0.0);
    let figure = crop_export_rect(screenshot, scale, title_height, request.figure_rect)?;
    let margin = (20.0 * scale).round().max(1.0) as u32;
    let gap = (PANEL_GAP * scale).round().max(1.0) as u32;
    let title_size = TITLE_FONT_SIZE * scale;
    let caption_size = CAPTION_FONT_SIZE * scale;
    let title_line_height = (title_size * 1.3).ceil() as u32;
    let caption_line_height = (caption_size * 1.35).ceil() as u32;
    let background = if request.white_background {
        Rgba([255, 255, 255, 255])
    } else {
        export_background(&figure)
    };
    let (title_color, caption_color) = export_text_colors(background);
    let header_height = if request.include_title {
        title_line_height + gap
    } else {
        0
    };
    let (content_width, content_height, view, background) =
        if let Some(legend_rect) = request.legend_rect {
            let legend = crop_export_rect(screenshot, scale, title_height, legend_rect)?;
            let width = figure.width() + gap + legend.width();
            let height = figure.height().max(legend.height());
            let mut composite = RgbaImage::from_pixel(width, height, background);
            composite
                .copy_from(&figure, 0, 0)
                .map_err(|error| error.to_string())?;
            composite
                .copy_from(&legend, figure.width() + gap, 0)
                .map_err(|error| error.to_string())?;
            (width, height, composite, background)
        } else {
            (figure.width(), figure.height(), figure, background)
        };
    let font = FontRef::try_from_slice(EXPORT_FONT)
        .map_err(|_| "Could not load the embedded export font.".to_owned())?;
    let lines = request
        .description
        .iter()
        .flat_map(|line| wrap_text(line, content_width as f32, &font, caption_size))
        .collect::<Vec<_>>();
    let width = content_width + 2 * margin;
    let height = margin
        + header_height
        + content_height
        + gap
        + lines.len() as u32 * caption_line_height
        + margin;
    let mut output = RgbaImage::from_pixel(width, height, background);
    if request.include_title {
        draw_text(
            &mut output,
            &font,
            margin,
            margin,
            &request.title,
            title_size,
            title_color,
        );
    }
    let content_top = margin + header_height;
    output
        .copy_from(&view, margin, content_top)
        .map_err(|error| error.to_string())?;
    for (line_number, line) in lines.iter().enumerate() {
        draw_text(
            &mut output,
            &font,
            margin,
            content_top + content_height + gap + line_number as u32 * caption_line_height,
            line,
            caption_size,
            caption_color,
        );
    }
    Ok(output)
}

fn export_text_colors(background: Rgba<u8>) -> ([u8; 3], [u8; 3]) {
    let luminance = 0.2126 * f32::from(background[0])
        + 0.7152 * f32::from(background[1])
        + 0.0722 * f32::from(background[2]);
    if luminance > 140.0 {
        ([28, 31, 29], [65, 70, 67])
    } else {
        ([238, 242, 236], [190, 200, 193])
    }
}

fn export_background(image: &RgbaImage) -> Rgba<u8> {
    use std::collections::HashMap;

    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Rgba([0, 0, 0, 255]);
    }
    let step = (width.max(height) / 256).max(1);
    let mut counts = HashMap::<[u8; 4], usize>::new();
    let mut record = |x: u32, y: u32| {
        let pixel = image.get_pixel(x, y);
        let key = [pixel[0], pixel[1], pixel[2], 255];
        *counts.entry(key).or_default() += 1;
    };
    let mut x = 0;
    while x < width {
        record(x, 0);
        if height > 1 {
            record(x, height - 1);
        }
        x += step;
    }
    let mut y = 0;
    while y < height {
        record(0, y);
        if width > 1 {
            record(width - 1, y);
        }
        y += step;
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map_or(Rgba([0, 0, 0, 255]), |(pixel, _)| Rgba(pixel))
}

fn crop_export_rect(
    screenshot: &RgbaImage,
    scale: f32,
    title_height: f32,
    rect: [f32; 4],
) -> Result<RgbaImage, String> {
    let [x, y, width, height] = rect;
    let left = (x * scale).round().max(0.0) as u32;
    let top = (title_height + y * scale).round().max(0.0) as u32;
    let width = (width * scale).round().max(1.0) as u32;
    let height = (height * scale).round().max(1.0) as u32;
    if left >= screenshot.width() || top >= screenshot.height() {
        return Err("The current view is outside the captured window.".into());
    }
    let width = width.min(screenshot.width() - left);
    let height = height.min(screenshot.height() - top);
    Ok(image::imageops::crop_imm(screenshot, left, top, width, height).to_image())
}

fn export_path_from_input(input: &str, directory: &std::path::Path) -> Result<PathBuf, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter a filename for the image.".into());
    }
    let path = PathBuf::from(input);
    let path = if path.is_absolute() {
        path
    } else {
        directory.join(path)
    };
    Ok(canonical_path(&path))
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

fn wrap_text(text: &str, max_width: f32, font: &FontRef<'_>, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if text_width(font, size, &candidate) <= max_width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if text_width(font, size, word) <= max_width {
            current = word.to_owned();
            continue;
        }
        for ch in word.chars() {
            let candidate = format!("{current}{ch}");
            if !current.is_empty() && text_width(font, size, &candidate) > max_width {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn text_width(font: &FontRef<'_>, size: f32, text: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    text.chars()
        .map(|ch| scaled.h_advance(font.glyph_id(ch)))
        .sum()
}

fn draw_text(
    image: &mut RgbaImage,
    font: &FontRef<'_>,
    x: u32,
    y: u32,
    text: &str,
    size: f32,
    color: [u8; 3],
) {
    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let baseline = y as f32 + scaled.ascent();
    let mut caret = x as f32;
    for ch in text.chars() {
        let glyph_id = font.glyph_id(ch);
        let glyph = glyph_id.with_scale_and_position(scale, point(caret, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|glyph_x, glyph_y, coverage| {
                let px = bounds.min.x as i32 + glyph_x as i32;
                let py = bounds.min.y as i32 + glyph_y as i32;
                if px < 0 || py < 0 || px as u32 >= image.width() || py as u32 >= image.height() {
                    return;
                }
                let pixel = image.get_pixel_mut(px as u32, py as u32);
                let coverage = coverage.clamp(0.0, 1.0);
                for channel in 0..3 {
                    pixel[channel] = (f32::from(pixel[channel]) * (1.0 - coverage)
                        + f32::from(color[channel]) * coverage)
                        .round() as u8;
                }
            });
        }
        caret += scaled.h_advance(glyph_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_view_crops_window_and_adds_source_caption() {
        let screenshot = RgbaImage::from_pixel(400, 300, Rgba([180, 20, 30, 255]));
        let request = PendingExport {
            path: PathBuf::from("unused.png"),
            format: ExportFormat::Png,
            title: "2D slice | H5Jive".into(),
            description: vec!["File: sample.nc".into(), "Dataset: /data".into()],
            white_background: false,
            include_title: true,
            figure_rect: [100.0, 20.0, 300.0, 280.0],
            legend_rect: None,
            display_size: [400.0, 300.0],
            frames_remaining: 0,
        };
        let result = compose_export_image(&request, &screenshot).unwrap();
        assert_eq!(result.width(), 340);
        assert_eq!(result.height(), 403);
        assert_eq!(*result.get_pixel(0, 0), Rgba([180, 20, 30, 255]));
        assert_eq!(
            *result.get_pixel(0, result.height() - 1),
            Rgba([180, 20, 30, 255])
        );
        assert_eq!(*result.get_pixel(20, 57), Rgba([180, 20, 30, 255]));
        assert!(result
            .enumerate_pixels()
            .any(|(_, y, pixel)| y >= 345 && *pixel != Rgba([180, 20, 30, 255])));
    }

    #[test]
    fn export_requires_a_rendered_figure_rect() {
        assert!(!figure_rect_ready([0.0; 4]));
        assert!(!figure_rect_ready([10.0, 20.0, f32::NAN, 30.0]));
        assert!(figure_rect_ready([10.0, 20.0, 300.0, 280.0]));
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
    fn white_background_and_title_toggle_change_the_composition() {
        let screenshot = RgbaImage::from_pixel(400, 300, Rgba([180, 20, 30, 255]));
        let request = PendingExport {
            path: PathBuf::from("unused.png"),
            format: ExportFormat::Png,
            title: "2D slice | H5Jive".into(),
            description: vec!["Dataset: /data".into()],
            white_background: true,
            include_title: false,
            figure_rect: [100.0, 20.0, 300.0, 280.0],
            legend_rect: None,
            display_size: [400.0, 300.0],
            frames_remaining: 0,
        };
        let result = compose_export_image(&request, &screenshot).unwrap();
        assert_eq!(result.width(), 340);
        assert_eq!(result.height(), 347);
        assert_eq!(*result.get_pixel(0, 0), Rgba([255, 255, 255, 255]));
        assert_eq!(*result.get_pixel(20, 20), Rgba([180, 20, 30, 255]));
    }

    #[test]
    fn pdf_export_embeds_the_composed_image() {
        let image = RgbaImage::from_pixel(4, 3, Rgba([10, 20, 30, 255]));
        let pdf = pdf_document(&image).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/MediaBox [0 0 4 3]"));
        assert!(text.contains("/Width 4 /Height 3"));
        assert!(text.contains("/Filter /FlateDecode"));
        assert!(text.ends_with("%%EOF\n"));
        let xref = text.find("xref\n0 6\n").unwrap();
        for (object, entry) in text[xref..].lines().skip(3).take(5).enumerate() {
            let offset = entry[..10].parse::<usize>().unwrap();
            assert!(pdf[offset..].starts_with(format!("{} 0 obj", object + 1).as_bytes()));
        }
    }

    #[test]
    fn export_format_controls_the_output_extension() {
        let directory = std::env::temp_dir().join(format!(
            "h5jive-export-format-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();

        let png = export_path_for_format(directory.join("figure"), ExportFormat::Png).unwrap();
        assert_eq!(png, canonical_path(&directory.join("figure.png")));
        let jpeg =
            export_path_for_format(directory.join("figure.jpeg"), ExportFormat::Jpeg).unwrap();
        assert_eq!(jpeg, canonical_path(&directory.join("figure.jpeg")));
        assert!(export_path_for_format(directory.join("figure.png"), ExportFormat::Pdf).is_err());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn export_paths_resolve_relative_names_in_the_configured_directory() {
        let directory = std::env::temp_dir().join(format!(
            "h5jive-export-path-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();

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

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn exported_legend_is_composited_beside_the_figure() {
        let mut screenshot = RgbaImage::from_pixel(400, 300, Rgba([180, 20, 30, 255]));
        for y in 0..100 {
            for x in 200..250 {
                screenshot.put_pixel(x, y, Rgba([30, 160, 60, 255]));
            }
        }
        let request = PendingExport {
            path: PathBuf::from("unused.png"),
            format: ExportFormat::Png,
            title: "World map | H5Jive".into(),
            description: vec!["Dataset: /data".into()],
            white_background: false,
            include_title: true,
            figure_rect: [0.0, 0.0, 100.0, 100.0],
            legend_rect: Some([200.0, 0.0, 50.0, 100.0]),
            display_size: [400.0, 300.0],
            frames_remaining: 0,
        };
        let result = compose_export_image(&request, &screenshot).unwrap();
        assert_eq!(result.width(), 198);
        assert_eq!(*result.get_pixel(0, 0), Rgba([180, 20, 30, 255]));
        assert_eq!(*result.get_pixel(20, 57), Rgba([180, 20, 30, 255]));
        assert_eq!(*result.get_pixel(128, 57), Rgba([30, 160, 60, 255]));
    }
}
