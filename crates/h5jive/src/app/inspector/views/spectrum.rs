//! Pane-local, explicitly requested native-spectrum bubble.
use super::super::*;
use dear_app::imgui::MouseButton;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct SpectrumCanvasFrame {
    rect: [f32; 4],
    bounds: [f32; 4],
}

impl SpectrumCanvasFrame {
    fn new(rect: [f32; 4], bounds: [f32; 4]) -> Self {
        Self { rect, bounds }
    }
}

#[derive(Clone)]
pub(in crate::app) enum SpectrumCanvas {
    Image {
        frame: SpectrumCanvasFrame,
        x: SpectrumImageAxis,
        y: SpectrumImageAxis,
        row_axis: usize,
        shape: [usize; 2],
    },
    Geographic {
        frame: SpectrumCanvasFrame,
        geolocation: Geolocation,
        projection: SpectrumProjection,
    },
}

#[derive(Clone, Copy, Debug)]
pub(in crate::app) struct SpectrumImageAxis {
    anchor_value: f64,
    anchor_pixel: f64,
    pixels_per_value: f64,
}
impl SpectrumImageAxis {
    pub(in crate::app) fn new(
        value_a: f64,
        pixel_a: f32,
        value_b: f64,
        pixel_b: f32,
    ) -> Option<Self> {
        let value_span = value_b - value_a;
        let pixel_span = f64::from(pixel_b) - f64::from(pixel_a);
        if !value_span.is_finite()
            || !pixel_span.is_finite()
            || value_span == 0.0
            || pixel_span == 0.0
        {
            return None;
        }
        let pixels_per_value = pixel_span / value_span;
        pixels_per_value.is_finite().then_some(Self {
            anchor_value: value_a,
            anchor_pixel: f64::from(pixel_a),
            pixels_per_value,
        })
    }
    fn value_at(&self, pixel: f32) -> f64 {
        self.anchor_value + (f64::from(pixel) - self.anchor_pixel) / self.pixels_per_value
    }
    fn pixel_at(&self, value: f64) -> f32 {
        (self.anchor_pixel + (value - self.anchor_value) * self.pixels_per_value) as f32
    }
}

impl SpectrumCanvas {
    pub(in crate::app) fn image(
        rect: [f32; 4],
        bounds: [f32; 4],
        x: SpectrumImageAxis,
        y: SpectrumImageAxis,
        row_axis: usize,
        shape: [usize; 2],
    ) -> Self {
        Self::Image {
            frame: SpectrumCanvasFrame::new(rect, bounds),
            x,
            y,
            row_axis,
            shape,
        }
    }

    pub(in crate::app) fn geographic(
        rect: [f32; 4],
        geolocation: Geolocation,
        projection: SpectrumProjection,
    ) -> Self {
        Self::Geographic {
            frame: SpectrumCanvasFrame::new(rect, rect),
            geolocation,
            projection,
        }
    }

    fn frame(&self) -> &SpectrumCanvasFrame {
        match self {
            Self::Image { frame, .. } | Self::Geographic { frame, .. } => frame,
        }
    }

    fn rect(&self) -> [f32; 4] {
        self.frame().rect
    }

    fn bounds(&self) -> [f32; 4] {
        self.frame().bounds
    }

    fn pick(
        &self,
        start: [f32; 2],
        end: [f32; 2],
        area: bool,
        radius: f32,
    ) -> Option<SpectrumPick> {
        match self {
            Self::Image { shape, .. } => {
                spectrum_image_bounds(self.image_point(start), self.image_point(end), *shape)
                    .map(SpectrumPick::Image)
            }
            Self::Geographic {
                geolocation,
                projection,
                ..
            } => Some(SpectrumPick::Geographic {
                geolocation: geolocation.clone(),
                projection: projection.clone(),
                screen: [
                    start[0].min(end[0]),
                    start[1].min(end[1]),
                    start[0].max(end[0]),
                    start[1].max(end[1]),
                ],
                pixel: !area,
                radius,
            }),
        }
    }

    fn draw_selection(&self, data: &SpectrumData, draw: &DrawListMut<'_>, color: [f32; 4]) {
        match self {
            Self::Image { .. } => {
                let [r0, r1, c0, c1] = data.bounds;
                let a = self.image_screen(r0 as f64, c0 as f64);
                let b = self.image_screen(r1 as f64, c1 as f64);
                draw.add_rect(
                    [a[0].min(b[0]), a[1].min(b[1])],
                    [a[0].max(b[0]), a[1].max(b[1])],
                    color,
                )
                .thickness(2.0)
                .build();
            }
            Self::Geographic { projection, .. } => {
                for &[lon, lat] in &data.markers {
                    if let Some(point) = projection.project(lon, lat) {
                        draw.add_circle(point, 3.0, color).build();
                    }
                }
            }
        }
    }

    fn image_point(&self, point: [f32; 2]) -> [f64; 2] {
        let Self::Image { x, y, row_axis, .. } = self else {
            return [0.0; 2];
        };
        let x = x.value_at(point[0]);
        let y = y.value_at(point[1]);
        if *row_axis == 1 {
            [y, x]
        } else {
            [x, y]
        }
    }
    fn image_screen(&self, row: f64, col: f64) -> [f32; 2] {
        let Self::Image {
            x: x_axis,
            y: y_axis,
            row_axis,
            ..
        } = self
        else {
            return [0.0; 2];
        };
        let (x, y) = if *row_axis == 1 {
            (col, row)
        } else {
            (row, col)
        };
        [x_axis.pixel_at(x), y_axis.pixel_at(y)]
    }
}

static NEXT_SPECTRUM_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const SPECTRUM_TITLE: &str = "Spectrum";
const SPECTRUM_PICK_MODE_LABELS: [&str; 2] = ["Pixel", "Area"];
const SPECTRUM_CONTROL_GROUP_GAP: f32 = PANEL_GAP * 2.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct SpectrumAvailabilityKey {
    selection: Selection,
    version: DatasetVersion,
    view: ViewMode,
    max_bands: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SpectrumAvailability {
    Checking,
    Supported,
    Unavailable(String),
}

pub(in crate::app) struct SpectrumState {
    pub(in crate::app) id: usize,
    pub(in crate::app) job: BackgroundJob<u64, SpectrumData>,
    pub(in crate::app) export_job: BackgroundJob<PathBuf, ()>,
    availability_job: BackgroundJob<SpectrumAvailabilityKey, SpectrumSupport>,
    availability: Option<(SpectrumAvailabilityKey, SpectrumAvailability)>,
    pub(in crate::app) canvas: Option<SpectrumCanvas>,
    pub(in crate::app) export_path: String,
    source: Option<(Selection, DatasetVersion, ViewMode)>,
    data: Option<Arc<SpectrumData>>,
    request: Option<SpectrumRequest>,
    enabled: bool,
    area: bool,
    physical: bool,
    logarithmic: bool,
    panel: Option<[f32; 4]>,
    badge: Option<[f32; 4]>,
    press: Option<([f32; 2], SpectrumCanvas)>,
    error: Option<String>,
    sequence: u64,
    resize: bool,
    fit_plot: bool,
    resize_drag: bool,
    hover: HoverTooltipState,
}
impl Default for SpectrumState {
    fn default() -> Self {
        Self {
            id: NEXT_SPECTRUM_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            job: BackgroundJob::default(),
            export_job: BackgroundJob::default(),
            availability_job: BackgroundJob::default(),
            availability: None,
            canvas: None,
            export_path: String::new(),
            source: None,
            data: None,
            request: None,
            enabled: false,
            area: false,
            physical: true,
            logarithmic: false,
            panel: None,
            badge: None,
            press: None,
            error: None,
            sequence: 0,
            resize: true,
            fit_plot: true,
            resize_drag: false,
            hover: HoverTooltipState::default(),
        }
    }
}
impl SpectrumState {
    pub(in crate::app) fn invalidate(&mut self) {
        self.job.reset();
        self.availability_job.reset();
        self.availability = None;
        self.data = None;
        self.fit_plot = true;
        self.request = None;
        self.canvas = None;
        self.press = None;
        self.error = None;
        self.source = None;
        self.resize_drag = false;
        self.hover.reset();
    }
    pub(in crate::app) fn leave_view(&mut self) {
        self.job.reset();
        self.availability_job.reset();
        self.availability = None;
        self.data = None;
        self.fit_plot = true;
        self.request = None;
        self.canvas = None;
        self.press = None;
        self.panel = None;
        self.badge = None;
        self.error = None;
        self.source = None;
        self.resize_drag = false;
        self.hover.reset();
    }
    pub(in crate::app) fn captures_pointer(&self, ui: &Ui) -> bool {
        let mouse = ui.io().mouse_pos();
        self.resize_drag
            || self.panel.is_some_and(|r| contains(r, mouse))
            || self.badge.is_some_and(|r| contains(r, mouse))
            || (self.enabled
                && self.area
                && matches!(
                    self.availability
                        .as_ref()
                        .map(|(_, availability)| availability),
                    Some(SpectrumAvailability::Supported)
                ))
    }
    pub(in crate::app) fn availability_busy(&self) -> bool {
        self.availability_job.is_busy()
    }
    pub(in crate::app) fn hover_deadline(&self, delay: Duration) -> Option<Instant> {
        self.hover.deadline(delay)
    }
    fn close(&mut self) {
        self.enabled = false;
        self.job.reset();
        self.press = None;
        self.panel = None;
        self.resize_drag = false;
        self.hover.reset();
    }
}
fn contains(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[2] && point[1] >= rect[1] && point[1] <= rect[3]
}

fn spectrum_surface_color(mut color: [f32; 4], opacity: f32) -> [f32; 4] {
    color[3] *= opacity.clamp(0.0, 1.0);
    color
}

fn spectrum_badge_rect(ui: &Ui, rect: [f32; 4], corner: FigureBadgeCorner) -> Option<[f32; 4]> {
    let text = ui.calc_text_size(SPECTRUM_TITLE);
    figure_badge_rect(
        [rect[0], rect[1]],
        [rect[2], rect[3]],
        [text[0] + 2. * PLOT_BADGE_PADDING, text[1] + 14.],
        corner,
    )
    .map(|(min, max)| [min[0], min[1], max[0], max[1]])
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SpectrumControlLayout {
    encoding_origin: [f32; 2],
    scale_origin: [f32; 2],
    next_row_y: f32,
}

fn spectrum_control_layout(
    controls_origin: [f32; 2],
    available_width: f32,
    pick_width: f32,
    encoding_width: f32,
    scale_width: f32,
) -> SpectrumControlLayout {
    let row_step = PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP;
    let same_row_width = pick_width
        + SPECTRUM_CONTROL_GROUP_GAP
        + encoding_width
        + SPECTRUM_CONTROL_GROUP_GAP
        + scale_width;
    if same_row_width <= available_width {
        return SpectrumControlLayout {
            encoding_origin: [
                controls_origin[0] + pick_width + SPECTRUM_CONTROL_GROUP_GAP,
                controls_origin[1],
            ],
            scale_origin: [
                controls_origin[0]
                    + pick_width
                    + SPECTRUM_CONTROL_GROUP_GAP
                    + encoding_width
                    + SPECTRUM_CONTROL_GROUP_GAP,
                controls_origin[1],
            ],
            next_row_y: controls_origin[1] + row_step,
        };
    }
    let encoding_origin = [controls_origin[0], controls_origin[1] + row_step];
    if encoding_width + SPECTRUM_CONTROL_GROUP_GAP + scale_width <= available_width {
        SpectrumControlLayout {
            encoding_origin,
            scale_origin: [
                encoding_origin[0] + encoding_width + SPECTRUM_CONTROL_GROUP_GAP,
                encoding_origin[1],
            ],
            next_row_y: encoding_origin[1] + row_step,
        }
    } else {
        SpectrumControlLayout {
            encoding_origin,
            scale_origin: [controls_origin[0], encoding_origin[1] + row_step],
            next_row_y: encoding_origin[1] + 2.0 * row_step,
        }
    }
}

fn padded_linear_limits(min: f64, max: f64, fraction: f64) -> (f64, f64) {
    let span = max - min;
    if !span.is_finite() || span <= 0.0 || !fraction.is_finite() || fraction <= 0.0 {
        return (min, max);
    }
    let pad = span * fraction;
    let (lo, hi) = (min - pad, max + pad);
    if lo.is_finite() && hi.is_finite() && hi > lo {
        (lo, hi)
    } else {
        (min, max)
    }
}

fn padded_log_limits(min: f64, max: f64, fraction: f64) -> (f64, f64) {
    if !min.is_finite() || !max.is_finite() || min <= 0.0 || max <= min {
        return (min, max);
    }
    let lo = min.log10();
    let hi = max.log10();
    let pad = (hi - lo) * fraction;
    if !pad.is_finite() || pad <= 0.0 {
        return (min, max);
    }
    let (padded_lo, padded_hi) = (10.0_f64.powf(lo - pad), 10.0_f64.powf(hi + pad));
    if padded_lo.is_finite() && padded_hi.is_finite() && padded_lo > 0.0 && padded_hi > padded_lo {
        (padded_lo, padded_hi)
    } else {
        (min, max)
    }
}

fn spectrum_plot_limits(
    data: &SpectrumData,
    log: bool,
    x_padding: f64,
    y_padding: f64,
) -> Option<[f64; 4]> {
    let mut xmin = f64::INFINITY;
    let mut xmax = f64::NEG_INFINITY;
    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    for curve in &data.curves {
        for (&wave, value) in curve.wavelengths.iter().zip(&curve.values) {
            xmin = xmin.min(wave);
            xmax = xmax.max(wave);
            if let Some(value) = value.filter(|v| !log || *v > 0.0) {
                ymin = ymin.min(value);
                ymax = ymax.max(value);
            }
        }
    }
    if !xmin.is_finite() || !xmax.is_finite() || !ymin.is_finite() || !ymax.is_finite() {
        return None;
    }
    if xmin == xmax {
        xmin -= 0.5;
        xmax += 0.5;
    }
    if ymin == ymax {
        if let Some((lo, hi)) = centered_constant_color_range(ymin, log) {
            ymin = lo;
            ymax = hi;
        }
    }
    let (xmin, xmax) = padded_linear_limits(xmin, xmax, x_padding);
    let (ymin, ymax) = if log {
        padded_log_limits(ymin, ymax, y_padding)
    } else {
        padded_linear_limits(ymin, ymax, y_padding)
    };
    Some([xmin, xmax, ymin, ymax])
}

impl App {
    fn request_spectrum(&mut self, request: SpectrumRequest) {
        let Some(selection) = self.session.selection.as_ref() else {
            return;
        };
        let file_path = self.session.file_paths[selection.file].clone();
        self.pane.spectrum.request = Some(request.clone());
        self.pane.spectrum.sequence = self.pane.spectrum.sequence.wrapping_add(1);
        self.pane.spectrum.error = None;
        self.pane.spectrum.hover.reset();
        let sequence = self.pane.spectrum.sequence;
        self.pane.spectrum.job.start(sequence, move |cancelled| {
            if cancelled() {
                return Err("Spectrum reading cancelled".into());
            }
            let file = open_dataset_reader(&file_path)?;
            load_spectrum(&file, &request, cancelled)
        });
    }

    pub(in crate::app) fn poll_spectrum_jobs(&mut self) {
        if self.workspace.workspace_mode != WorkspaceMode::DataInspector {
            self.pane.spectrum.leave_view();
        }
        if let Some((_, result)) = self
            .pane
            .spectrum
            .export_job
            .poll("Spectrum export worker stopped unexpectedly")
        {
            match result {
                Ok(()) => self.show_notice(NoticeKind::Success, "Spectrum CSV saved"),
                Err(e) => {
                    self.show_notice(NoticeKind::Error, format!("Could not export spectrum: {e}"))
                }
            }
        }
        if let Some((key, result)) = self
            .pane
            .spectrum
            .availability_job
            .poll("Spectrum availability worker stopped unexpectedly")
        {
            let availability = match result {
                Ok(SpectrumSupport::Supported) => SpectrumAvailability::Supported,
                Ok(SpectrumSupport::Unavailable(reason)) => {
                    SpectrumAvailability::Unavailable(reason)
                }
                Err(error) => {
                    self.show_notice(
                        NoticeKind::Error,
                        format!("Could not check spectrum support: {error}"),
                    );
                    SpectrumAvailability::Unavailable(
                        "Spectral support could not be checked".into(),
                    )
                }
            };
            self.pane.spectrum.availability = Some((key, availability));
        }
        if let Some((_, result)) = self
            .pane
            .spectrum
            .job
            .poll("Spectrum worker stopped unexpectedly")
        {
            match result {
                Ok(data) => {
                    self.pane.spectrum.data = Some(Arc::new(data));
                    self.pane.spectrum.fit_plot = true;
                    self.pane.spectrum.error = None;
                }
                Err(e) => {
                    self.pane.spectrum.error = Some(e.clone());
                    self.show_notice(NoticeKind::Error, format!("Could not read spectrum: {e}"));
                }
            }
        }
    }

    fn spectrum_availability(&mut self) -> SpectrumAvailability {
        let Some(selection) = self.session.selection.clone() else {
            return SpectrumAvailability::Checking;
        };
        let key = SpectrumAvailabilityKey {
            version: self.dataset_version(selection.file),
            selection,
            view: self.pane.view,
            max_bands: self.settings.spectrum.max_bands.min(SPECTRUM_BAND_CEILING),
        };
        if let Some((cached, availability)) = &self.pane.spectrum.availability {
            if cached == &key {
                return availability.clone();
            }
        }
        if self.pane.spectrum.availability_job.key() == Some(&key) {
            return SpectrumAvailability::Checking;
        }
        self.pane.spectrum.availability = None;
        let file_path = self.session.file_paths[key.selection.file].clone();
        let path = key.selection.path.clone();
        let max_bands = key.max_bands;
        self.pane
            .spectrum
            .availability_job
            .start(key, move |cancelled| {
                if cancelled() {
                    return Err("Spectrum availability check cancelled".into());
                }
                let file = open_dataset_reader(&file_path)?;
                Ok(spectrum_support(&file, &path, max_bands))
            });
        SpectrumAvailability::Checking
    }

    pub(in crate::app) fn draw_spectrum_bubble(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>) {
        let identity = self
            .session
            .selection
            .as_ref()
            .map(|s| (s.clone(), self.dataset_version(s.file), self.pane.view));
        if self.pane.spectrum.source != identity {
            let canvas = self.pane.spectrum.canvas.take();
            self.pane.spectrum.invalidate();
            self.pane.spectrum.source = identity;
            self.pane.spectrum.canvas = canvas;
        }
        self.poll_spectrum_jobs();
        let Some(canvas) = self.pane.spectrum.canvas.clone() else {
            self.pane.spectrum.leave_view();
            return;
        };
        if self.session.pending_export.is_some() {
            self.pane.spectrum.panel = None;
            self.pane.spectrum.badge = None;
            return;
        }
        let rect = canvas.rect();
        let bounds = canvas.bounds();
        if rect[2] - rect[0] < 1.0
            || rect[3] - rect[1] < 1.0
            || bounds[2] - bounds[0] < 180.0
            || bounds[3] - bounds[1] < 120.0
        {
            self.pane.spectrum.panel = None;
            self.pane.spectrum.badge = None;
            return;
        }
        let availability = self.spectrum_availability();
        let available = availability == SpectrumAvailability::Supported;
        let (support_tip, support_tutorial) = match &availability {
            SpectrumAvailability::Supported => (
                "Toggle the native spectrum bubble.".to_owned(),
                "Enable, then click a spatial pixel or drag an area to read its full spectrum.",
            ),
            SpectrumAvailability::Checking => (
                "Checking spectral support...".to_owned(),
                "H5Jive is checking the source shape, wavelength coordinate, and band limit before enabling native spectrum reads.",
            ),
            SpectrumAvailability::Unavailable(reason) => (
                format!("Spectrum unavailable: {reason}"),
                "Select a spatial numeric cube with a leading nm or um wavelength coordinate, or select an individual cube from a validated RGB product.",
            ),
        };
        let old_cursor = ui.cursor_screen_pos();
        let Some(badge) = spectrum_badge_rect(ui, rect, self.settings.spectrum.badge_corner) else {
            self.pane.spectrum.badge = None;
            self.pane.spectrum.panel = None;
            return;
        };
        let size = [badge[2] - badge[0], badge[3] - badge[1]];
        self.pane.spectrum.badge = Some(badge);
        ui.set_cursor_screen_pos([badge[0], badge[1]]);
        let button_clicked = ui
            .child_window(format!("##spectrum_badge_{}", self.pane.spectrum.id))
            .size(size)
            .child_flags(ChildFlags::NONE)
            .flags(
                WindowFlags::NO_BACKGROUND
                    | WindowFlags::NO_SCROLLBAR
                    | WindowFlags::NO_SCROLL_WITH_MOUSE
                    | WindowFlags::NO_SAVED_SETTINGS,
            )
            .build(ui, || {
                let clicked = {
                    let _disabled = ui.begin_disabled_with_cond(!available);
                    ui.invisible_button("##spectrum_toggle", size)
                };
                {
                    let draw = ui.get_window_draw_list();
                    draw_figure_badge_surface(
                        &draw,
                        &self.settings.palette,
                        [badge[0], badge[1]],
                        [badge[2], badge[3]],
                    );
                    draw.add_text(
                        [badge[0] + PLOT_BADGE_PADDING, badge[1] + 7.],
                        if available {
                            self.settings.palette.accent
                        } else {
                            self.settings.palette.muted
                        },
                        SPECTRUM_TITLE,
                    );
                }
                if available && ui.is_item_hovered() {
                    ui.set_mouse_cursor(Some(MouseCursor::Hand));
                }
                if available {
                    item_tip(
                        ui,
                        self.settings.tutorial_tips,
                        &support_tip,
                        support_tutorial,
                    );
                } else {
                    item_tip_allowing_disabled(
                        ui,
                        self.settings.tutorial_tips,
                        &support_tip,
                        support_tutorial,
                    );
                }
                clicked
            })
            .unwrap_or(false);
        if button_clicked {
            if self.pane.spectrum.enabled {
                self.pane.spectrum.close();
            } else {
                self.pane.spectrum.enabled = true;
                self.pane.spectrum.resize = true;
            }
        }
        ui.set_cursor_screen_pos(old_cursor);
        ui.dummy([0.0, 0.0]);
        if !available {
            if matches!(availability, SpectrumAvailability::Unavailable(_)) {
                self.pane.spectrum.close();
            } else {
                self.pane.spectrum.press = None;
            }
            return;
        }
        if !self.pane.spectrum.enabled {
            return;
        }
        let mouse = ui.io().mouse_pos();
        let on_panel = self.pane.spectrum.panel.is_some_and(|r| contains(r, mouse));
        let on_badge = contains(badge, mouse);
        let inside = contains(rect, mouse)
            && !on_panel
            && !on_badge
            && ui.is_window_hovered_with_flags(
                dear_app::imgui::WindowHoveredFlags::CHILD_WINDOWS
                    | dear_app::imgui::WindowHoveredFlags::ALLOW_WHEN_BLOCKED_BY_ACTIVE_ITEM,
            );
        if inside && ui.is_mouse_clicked(MouseButton::Left) {
            self.pane.spectrum.press = Some((mouse, canvas.clone()));
        }
        if let Some((start, _)) = &self.pane.spectrum.press {
            if self.pane.spectrum.area && ui.is_mouse_down(MouseButton::Left) {
                let draw = ui.get_window_draw_list();
                let _clip = draw.push_clip_rect([rect[0], rect[1]], [rect[2], rect[3]], true);
                draw.add_rect(*start, mouse, self.settings.data_colors().series[0])
                    .thickness(1.5)
                    .build();
            }
        }
        if ui.is_mouse_released(MouseButton::Left) {
            if let Some((start, pressed_canvas)) = self.pane.spectrum.press.take() {
                let moved = (mouse[0] - start[0]).hypot(mouse[1] - start[1]);
                if inside && (self.pane.spectrum.area || moved <= 4.0) {
                    let end = if self.pane.spectrum.area {
                        mouse
                    } else {
                        start
                    };
                    let pick = pressed_canvas.pick(
                        start,
                        end,
                        self.pane.spectrum.area,
                        self.settings.spectrum.pick_radius,
                    );
                    if let (Some(pick), Some(selection)) = (pick, self.session.selection.as_ref()) {
                        self.request_spectrum(SpectrumRequest {
                            path: selection.path.clone(),
                            pick,
                            encoding: if self.pane.spectrum.physical {
                                h5jive_data::ValueEncoding::Physical
                            } else {
                                h5jive_data::ValueEncoding::Stored
                            },
                            max_bands: self.settings.spectrum.max_bands,
                            max_cells: self.settings.spectrum.max_cells,
                        });
                    }
                }
            }
        }
        if let Some(data) = &self.pane.spectrum.data {
            let draw = ui.get_window_draw_list();
            let _clip = draw.push_clip_rect([rect[0], rect[1]], [rect[2], rect[3]], true);
            canvas.draw_selection(data, &draw, self.settings.data_colors().series[0]);
        }
        self.draw_spectrum_panel(ui, plot_ui, bounds, badge);
        ui.set_cursor_screen_pos(old_cursor);
        ui.dummy([0.0, 0.0]);
    }

    fn draw_spectrum_panel(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        bounds: [f32; 4],
        badge: [f32; 4],
    ) {
        let max_size = [bounds[2] - bounds[0] - 8.0, bounds[3] - bounds[1] - 8.0];
        let desired = [
            self.settings.spectrum.width.min(max_size[0]),
            self.settings.spectrum.height.min(max_size[1]),
        ];
        let resize = std::mem::take(&mut self.pane.spectrum.resize);
        let size = self
            .pane
            .spectrum
            .panel
            .filter(|_| !resize)
            .map_or(desired, |p| {
                [
                    (p[2] - p[0]).min(max_size[0]),
                    (p[3] - p[1]).min(max_size[1]),
                ]
            });
        let badge_center = [(badge[0] + badge[2]) * 0.5, (badge[1] + badge[3]) * 0.5];
        let default_pos = if contains(bounds, badge_center) {
            let badge_height = badge[3] - badge[1];
            [
                bounds[2] - size[0] - 4.0,
                bounds[3] - size[1] - badge_height - 12.0,
            ]
        } else {
            [bounds[2] - size[0] - 4.0, bounds[3] - size[1] - 4.0]
        };
        let pos = self
            .pane
            .spectrum
            .panel
            .map_or(default_pos, |p| [p[0], p[1]]);
        let pos = [
            pos[0].clamp(bounds[0] + 4.0, bounds[2] - size[0] - 4.0),
            pos[1].clamp(bounds[1] + 4.0, bounds[3] - size[1] - 4.0),
        ];
        let mut panel = [pos[0], pos[1], pos[0] + size[0], pos[1] + size[1]];
        let handle_rect = [panel[2] - 18.0, panel[3] - 18.0, panel[2], panel[3]];
        let handle_pressed =
            contains(handle_rect, ui.io().mouse_pos()) && ui.is_mouse_clicked(MouseButton::Left);
        let mut opened = true;
        let mut refresh = false;
        let mut export = false;
        let mut browse = false;
        let title = format!("##spectrum_panel_{}", self.pane.spectrum.id);
        let _padding = dialog_padding(ui);
        let background =
            spectrum_surface_color(self.settings.palette.panel, self.settings.spectrum.opacity);
        ui.set_cursor_screen_pos(pos);
        ui.child_window(&title)
            .size(size)
            .child_flags(ChildFlags::ALWAYS_USE_WINDOW_PADDING)
            .flags(
                WindowFlags::NO_BACKGROUND
                    | WindowFlags::NO_SCROLL_WITH_MOUSE
                    | WindowFlags::NO_SCROLLBAR,
            )
            .build(ui, || {
                let palette = self.settings.palette.clone();
                let tutorial_tips = self.settings.tutorial_tips;
                let origin = ui.window_pos();
                let window_size = ui.window_size();
                let rounding = ui.clone_style().child_rounding();
                {
                    let draw = ui.get_window_draw_list();
                    draw_control_surface(
                        &draw,
                        origin,
                        [origin[0] + window_size[0], origin[1] + window_size[1]],
                        background,
                        palette.border,
                        rounding,
                    );
                }
                let header_start = ui.cursor_screen_pos();
                let frame_height = ui.frame_height();
                let close_width = (ui.calc_text_size("x")[0] + 2.0 * CONTROL_FRAME_PADDING[0])
                    .max(frame_height);
                let drag_width = (ui.content_region_avail()[0]
                    - close_width
                    - CONTROL_INLINE_GAP)
                    .max(1.0);
                ui.invisible_button("##spectrum_drag", [drag_width, frame_height]);
                if ui.is_item_active() && ui.is_mouse_down(MouseButton::Left) {
                    let delta = ui.io().mouse_delta();
                    let x = (pos[0] + delta[0])
                        .clamp(bounds[0] + 4.0, bounds[2] - size[0] - 4.0);
                    let y = (pos[1] + delta[1])
                        .clamp(bounds[1] + 4.0, bounds[3] - size[1] - 4.0);
                    panel = [x, y, x + size[0], y + size[1]];
                }
                item_tip(
                    ui,
                    tutorial_tips,
                    "Drag to move the spectrum bubble.",
                    "Move this bubble within the spatial view; drag its lower-right corner to resize it.",
                );
                let title_width = ui.calc_text_size(SPECTRUM_TITLE)[0] + CONTROL_FRAME_PADDING[0];
                if title_width <= drag_width {
                    ui.get_window_draw_list().add_text(
                        [
                            header_start[0] + CONTROL_FRAME_PADDING[0],
                            header_start[1] + (frame_height - ui.text_line_height()) * 0.5,
                        ],
                        palette.accent,
                        SPECTRUM_TITLE,
                    );
                }
                ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
                if draw_dialog_button(ui, "x##spectrum_close", [close_width, frame_height]) {
                    opened = false;
                }
                item_tip(
                    ui,
                    tutorial_tips,
                    "Close the spectrum bubble.",
                    "Close the bubble and cancel pending spectrum reads. The Spectrum button opens it again.",
                );

                let controls_origin = ui.cursor_screen_pos();
                let available_width = ui.content_region_avail()[0];
                let pick_width = segmented_toggle_min_width(ui, SPECTRUM_PICK_MODE_LABELS);
                let encoding_width = segmented_toggle_min_width(ui, VALUE_ENCODING_LABELS);
                let scale_width = segmented_toggle_min_width(ui, COLOR_SCALE_LABELS);
                let control_layout = spectrum_control_layout(
                    controls_origin,
                    available_width,
                    pick_width,
                    encoding_width,
                    scale_width,
                );
                let pick_selected = usize::from(self.pane.spectrum.area);
                if let Some(index) = draw_segmented_toggle(
                    ui,
                    "spectrum_pick_mode",
                    controls_origin,
                    pick_width,
                    pick_selected,
                    SPECTRUM_PICK_MODE_LABELS,
                    [
                        "Read the spectrum of the clicked pixel.",
                        "Drag a rectangle to average native pixels per band.",
                    ],
                    tutorial_tips,
                ) {
                    if (index == 1) != self.pane.spectrum.area {
                        self.pane.spectrum.area = index == 1;
                        self.pane.spectrum.press = None;
                    }
                }
                let encoding_selected = usize::from(!self.pane.spectrum.physical);
                if let Some(index) = draw_segmented_toggle(
                    ui,
                    "spectrum_value_encoding",
                    control_layout.encoding_origin,
                    encoding_width,
                    encoding_selected,
                    VALUE_ENCODING_LABELS,
                    [
                        "Use calibrated physical values.",
                        "Use exact stored values without calibration.",
                    ],
                    tutorial_tips,
                ) {
                    let physical = index == 0;
                    if physical != self.pane.spectrum.physical {
                        self.pane.spectrum.physical = physical;
                        refresh = true;
                    }
                }
                if draw_color_scale_toggle(
                    ui,
                    "spectrum_scale",
                    control_layout.scale_origin,
                    scale_width,
                    &mut self.pane.spectrum.logarithmic,
                    tutorial_tips,
                ) {
                    self.pane.spectrum.fit_plot = true;
                }
                ui.set_cursor_screen_pos([controls_origin[0], control_layout.next_row_y]);
                ui.separator();

                if let Some(error) = &self.pane.spectrum.error {
                    inline_error(ui, &palette, error);
                    if draw_dialog_button(ui, "Retry", [0.0, 0.0]) {
                        refresh = true;
                    }
                }
                if let Some(data) = self.pane.spectrum.data.clone() {
                    muted_paragraph(ui, &palette, &data.selection);
                    for (index, curve) in data.curves.iter().enumerate() {
                        let label = format!(
                            "{}{}",
                            curve.label,
                            curve
                                .units
                                .as_ref()
                                .map(|units| format!(" ({units})"))
                                .unwrap_or_default()
                        );
                        let _color = ui.push_style_color(
                            StyleColor::Text,
                            self.settings.data_colors().series[index % 6],
                        );
                        ui.text_wrapped(label);
                    }
                    let browse_label = "Browse";
                    let save_label = "Save CSV";
                    let browse_width =
                        ui.calc_text_size(browse_label)[0] + 2.0 * CONTROL_FRAME_PADDING[0];
                    let save_width =
                        ui.calc_text_size(save_label)[0] + 2.0 * CONTROL_FRAME_PADDING[0];
                    let input_width = (ui.content_region_avail()[0]
                        - browse_width
                        - save_width
                        - 2.0 * CONTROL_INLINE_GAP)
                        .max(40.0);
                    ui.set_next_item_width(input_width);
                    ui.input_text("##spectrum_csv_path", &mut self.pane.spectrum.export_path)
                        .build();
                    ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
                    browse = draw_dialog_button(ui, browse_label, [browse_width, 0.0]);
                    item_tip(
                        ui,
                        tutorial_tips,
                        "Choose spectrum CSV output.",
                        "Choose a new CSV filename; existing files are never overwritten.",
                    );
                    ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
                    export = draw_dialog_button(ui, save_label, [save_width, 0.0]);
                    item_tip(
                        ui,
                        tutorial_tips,
                        "Export the extracted spectrum.",
                        "Write wavelength, value, valid pixel count, units, encoding, and selection for every source band.",
                    );
                    let plot_size = ui.content_region_avail();
                    if plot_size[1] >= 40.0 {
                        let _ = self.draw_spectrum_plot(
                            ui,
                            plot_ui,
                            &data,
                            [plot_size[0], (plot_size[1] - 18.0).max(1.0)],
                        );
                    }
                } else if self.pane.spectrum.error.is_none() {
                    empty_state(
                        ui,
                        &palette,
                        if self.pane.spectrum.area {
                            "Drag an area in the spatial view."
                        } else {
                            "Click a pixel in the spatial view."
                        },
                    );
                }
                let handle = [pos[0] + size[0] - 15.0, pos[1] + size[1] - 15.0];
                ui.get_window_draw_list()
                    .add_line(
                        [handle[0] + 3.0, handle[1] + 11.0],
                        [handle[0] + 11.0, handle[1] + 3.0],
                        palette.muted,
                    )
                    .build();
            });
        if handle_pressed {
            self.pane.spectrum.resize_drag = true;
        }
        if contains(handle_rect, ui.io().mouse_pos()) {
            ui.set_mouse_cursor(Some(MouseCursor::ResizeNWSE));
        }
        if self.pane.spectrum.resize_drag {
            if contains(handle_rect, ui.io().mouse_pos()) || ui.is_mouse_down(MouseButton::Left) {
                ui.set_mouse_cursor(Some(MouseCursor::ResizeNWSE));
            }
            if ui.is_mouse_down(MouseButton::Left) {
                let delta = ui.io().mouse_delta();
                panel[2] = (panel[2] + delta[0]).clamp(panel[0] + 160.0, bounds[2] - 4.0);
                panel[3] = (panel[3] + delta[1]).clamp(panel[1] + 110.0, bounds[3] - 4.0);
            } else {
                self.pane.spectrum.resize_drag = false;
            }
        }
        self.pane.spectrum.panel = Some(panel);
        if !opened {
            self.pane.spectrum.close();
        }
        if refresh {
            if let Some(mut request) = self.pane.spectrum.request.clone() {
                request.encoding = if self.pane.spectrum.physical {
                    h5jive_data::ValueEncoding::Physical
                } else {
                    h5jive_data::ValueEncoding::Stored
                };
                self.request_spectrum(request);
            }
        }
        if browse {
            let slot = self.pane.spectrum.id;
            let path = if self.pane.spectrum.export_path.trim().is_empty() {
                display_path(&self.settings.figure_export_directory.join("spectrum.csv"))
            } else {
                export_path_from_input(
                    &self.pane.spectrum.export_path,
                    &self.settings.figure_export_directory,
                )
                .map(|path| display_path(&path))
                .unwrap_or_else(|_| display_path(&self.settings.figure_export_directory))
            };
            self.open_file_picker_for(FilePickerTarget::SpectrumExport(slot), path);
        }
        if export {
            self.export_spectrum();
        }
    }

    fn draw_spectrum_plot(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        data: &SpectrumData,
        size: [f32; 2],
    ) -> Option<[f64; 4]> {
        let log = self.pane.spectrum.logarithmic;
        let y_label = if data.encoding == h5jive_data::ValueEncoding::Stored {
            "Stored value".to_owned()
        } else {
            data.curves
                .first()
                .map_or("Physical value".into(), |c| match &c.units {
                    Some(u) => format!("Value ({u})"),
                    None => "Physical value".into(),
                })
        };
        let Some([xmin, xmax, ymin, ymax]) = spectrum_plot_limits(
            data,
            log,
            self.settings.spectrum.x_padding,
            self.settings.spectrum.y_padding,
        ) else {
            ui.text_wrapped("No finite values on this scale.");
            return None;
        };
        let fit = self.pane.spectrum.fit_plot;
        let mut rendered_limits = None;
        let plot_id = format!("spectrum-{}", self.pane.spectrum.id);
        let _plot_id = ui.push_id(&plot_id);
        let mut hovered = None;
        let mut inside = false;
        let _ = plot_ui.with_style_color(PlotColorElement::PlotBg, [0.0; 4], || {
            super::slice2d::with_plot_axis_style(
                plot_ui,
                [0.0; 4],
                self.settings.palette.view_selected,
                || {
                    plot_ui.with_plot_setup(
                        "##native_spectrum",
                        size,
                        |setup| {
                            setup.setup_axes(
                                Some("Wavelength (nm)"),
                                Some(&y_label),
                                AxisFlags::empty(),
                                AxisFlags::empty(),
                            );
                            setup.setup_y_axis_scale(
                                YAxis::Y1,
                                if log {
                                    dear_implot::AxisScale::Log10
                                } else {
                                    dear_implot::AxisScale::Linear
                                },
                            );
                            setup.setup_axes_limits(
                                xmin,
                                xmax,
                                ymin,
                                ymax,
                                if fit {
                                    PlotCond::Always
                                } else {
                                    PlotCond::Once
                                },
                            );
                        },
                        |plot| {
                            let limits = plot.plot_limits_axes(XAxis::X1, YAxis::Y1);
                            rendered_limits =
                                Some([limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max]);
                            let draw = ui.get_window_draw_list();
                            let p = plot.plot_pos();
                            let s = plot.plot_size();
                            let _clip = draw.push_clip_rect(p, [p[0] + s[0], p[1] + s[1]], true);
                            inside = plot.is_plot_hovered()
                                && !ui.is_mouse_down(MouseButton::Left)
                                && !ui.is_mouse_down(MouseButton::Right);
                            let mouse = ui.io().mouse_pos();
                            let mut best = f32::INFINITY;
                            for (index, curve) in data.curves.iter().enumerate() {
                                let values: Vec<f64> = curve
                                    .values
                                    .iter()
                                    .map(|value| {
                                        value.filter(|v| !log || *v > 0.0).unwrap_or(f64::NAN)
                                    })
                                    .collect();
                                let label = format!("{}###spectrum_curve_{index}", curve.label);
                                let mut line =
                                    dear_implot::LinePlot::new(&label, &curve.wavelengths, &values)
                                        .with_item_flags(ItemFlags::NO_LEGEND)
                                        .with_line_color(
                                            self.settings.data_colors().series[index % 6],
                                        );
                                if values.len() == 1 {
                                    line = line.with_marker(dear_implot::Marker::Circle);
                                }
                                line.plot(plot);
                                for (band, (&wave, value)) in
                                    curve.wavelengths.iter().zip(&curve.values).enumerate()
                                {
                                    let Some(value) = value.filter(|v| !log || *v > 0.0) else {
                                        continue;
                                    };
                                    let point = plot.plot_to_pixels_axes(
                                        ImPlotPoint { x: wave, y: value },
                                        XAxis::X1,
                                        YAxis::Y1,
                                    );
                                    if inside {
                                        let distance =
                                            (point[0] - mouse[0]).hypot(point[1] - mouse[1]);
                                        if distance <= self.settings.spectrum.hover_radius
                                            && distance < best
                                        {
                                            best = distance;
                                            hovered = Some(
                                                HoverValueTooltip::new(
                                                    "Spectrum sample",
                                                    &format_value(
                                                        value,
                                                        self.settings.display_decimals,
                                                    ),
                                                    None,
                                                    curve.units.as_deref(),
                                                )
                                                .position("Wavelength", &format!("{wave} nm"))
                                                .detail("Band", &(band + 1).to_string())
                                                .detail(
                                                    "Valid pixels",
                                                    &curve.counts[band].to_string(),
                                                )
                                                .detail("Source", &curve.source)
                                                .render(),
                                            );
                                        }
                                    }
                                }
                            }
                        },
                    )
                },
            )
        });
        if rendered_limits.is_some() {
            self.pane.spectrum.fit_plot = false;
        }
        show_hover_tip(
            &mut self.pane.spectrum.hover,
            ui,
            inside,
            hovered.as_deref(),
            self.settings.hover_tooltip_delay,
        );
        rendered_limits
    }

    fn export_spectrum(&mut self) {
        let Some(data) = self.pane.spectrum.data.as_ref() else {
            return;
        };
        let input = self.pane.spectrum.export_path.trim();
        if input.is_empty() {
            self.show_notice(NoticeKind::Warning, "Choose a spectrum CSV filename first");
            return;
        }
        let path = match export_path_from_input(input, &self.settings.figure_export_directory) {
            Ok(path) => path,
            Err(error) => {
                self.show_notice(NoticeKind::Warning, error);
                return;
            }
        };
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("csv"))
        {
            self.show_notice(NoticeKind::Warning, "Choose a .csv filename");
            return;
        }
        self.pane.spectrum.export_path = display_path(&path);
        let rows = data.csv_rows();
        self.pane.spectrum.export_job.start(path.clone(), move |_| {
            h5jive_data::export_spectrum_csv(&path, &rows).map_err(|e| e.to_string())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::inspector::views::figure_layout::ImageFigureLayout;
    use h5jive_data::TempWorkspace;
    use std::sync::atomic::AtomicBool;

    fn app() -> (TempWorkspace, App) {
        let workspace = TempWorkspace::new("spectrum-ui-test").unwrap();
        let path = workspace.path().join("scene.bsq");
        std::fs::write(workspace.path().join("scene.hdr"),"ENVI\nsamples = 3\nlines = 2\nbands = 3\ndata type = 5\nwavelength = {450, 550, 850}\nwavelength units = nm\n").unwrap();
        std::fs::write(
            &path,
            (1..=18)
                .flat_map(|i| (i as f64).to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let settings = Settings::for_screenshot("").unwrap();
        let file = File::open(&path).unwrap();
        let selection = Selection {
            file: 0,
            path: "/scene/data".into(),
        };
        let app = App {
            session: SessionState::new(vec![file], &[(path, None)], Some(selection)),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, ViewMode::Slice2d),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        };
        (workspace, app)
    }
    fn context() -> dear_app::imgui::Context {
        let mut ctx = dear_app::imgui::Context::create();
        ctx.set_ini_filename(None::<String>).unwrap();
        ctx.io_mut().set_display_size([1200., 850.]);
        ctx.io_mut().set_delta_time(1. / 60.);
        ctx.font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        ctx
    }
    fn draw_app(ctx: &mut dear_app::imgui::Context, plot: &PlotContext, app: &mut App) {
        {
            let ui = ctx.frame();
            let _style = apply_gui_style(ui, &app.settings);
            let plot_ui = plot.get_plot_ui(ui);
            ui.window("###viewing_window")
                .position([0., 0.], Condition::Always)
                .size([1200., 850.], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    ui.child_window("##active_view_content")
                        .size([0.0, 0.0])
                        .build(ui, || {
                            app.pane.spectrum.canvas = Some(SpectrumCanvas::image(
                                [20., 20., 1100., 700.],
                                [20., 20., 1100., 700.],
                                SpectrumImageAxis::new(0.0, 20.0, 1.0, 120.0).unwrap(),
                                SpectrumImageAxis::new(0.0, 20.0, 1.0, 120.0).unwrap(),
                                1,
                                [2, 3],
                            ));
                            app.draw_spectrum_bubble(ui, &plot_ui);
                        });
                });
        }
    }

    fn render(ctx: &mut dear_app::imgui::Context, plot: &PlotContext, app: &mut App) {
        draw_app(ctx, plot, app);
        ctx.end_frame();
    }

    fn rendered_active_button_rects(
        ctx: &mut dear_app::imgui::Context,
        plot: &PlotContext,
        app: &mut App,
        panel: [f32; 4],
        active_color: u32,
    ) -> Vec<[f32; 4]> {
        draw_app(ctx, plot, app);
        let frame = ctx.render_legacy();
        active_button_rects(frame.draw_data(), panel, active_color)
    }

    fn active_button_rects(
        draw_data: &dear_app::imgui::DrawData,
        panel: [f32; 4],
        active_color: u32,
    ) -> Vec<[f32; 4]> {
        let mut rects = Vec::new();
        let mut current: Option<[f32; 4]> = None;
        let mut flush = |rect: &mut Option<[f32; 4]>| {
            if let Some(rect) = rect.take() {
                if rect[2] - rect[0] > 1.0 && rect[3] - rect[1] > 1.0 {
                    rects.push(rect);
                }
            }
        };
        for list in draw_data.draw_lists() {
            for vertex in list.vtx_buffer() {
                let inside = vertex.col == active_color
                    && vertex.pos[0] >= panel[0] - 1.0
                    && vertex.pos[0] <= panel[2] + 1.0
                    && vertex.pos[1] >= panel[1] - 1.0
                    && vertex.pos[1] <= panel[3] + 1.0;
                if inside {
                    let p = vertex.pos;
                    current = Some(match current {
                        Some(rect) => [
                            rect[0].min(p[0]),
                            rect[1].min(p[1]),
                            rect[2].max(p[0]),
                            rect[3].max(p[1]),
                        ],
                        None => [p[0], p[1], p[0], p[1]],
                    });
                } else {
                    flush(&mut current);
                }
            }
        }
        flush(&mut current);
        rects
    }

    fn color_matches_surface(actual: u32, expected: u32) -> bool {
        (actual & 0x00ff_ffff) == (expected & 0x00ff_ffff)
            && ((actual >> 24) as i32 - (expected >> 24) as i32).abs() <= 1
    }

    #[test]
    fn spectrum_actual_slice_click_reads_after_implot_activates_item() {
        let (_workspace, mut app) = app();
        let shape = [3, 2, 3];
        app.pane.heatmap.applied_slice = Some(TableSlice {
            row_axis: Some(1),
            column_axis: 2,
            pinned: vec![0; 3],
        });
        let selection = app.session.selection.clone().unwrap();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        let draw_frame = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
            let ui = ctx.frame();
            let _style = apply_gui_style(ui, &app.settings);
            let plot_ui = plot.get_plot_ui(ui);
            ui.window("###viewing_window")
                .position([0., 0.], Condition::Always)
                .size([1200., 850.], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    ui.child_window("##active_view_content")
                        .size([0.0, 0.0])
                        .build(ui, || {
                            let height = ui.content_region_avail()[1].max(1.0);
                            ui.child_window("heatmap_panel")
                                .size([0.0, height])
                                .flags(
                                    WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE,
                                )
                                .build(ui, || {
                                    app.draw_heatmap(ui, &plot_ui, &plot, &selection, &shape);
                                });
                            app.draw_spectrum_bubble(ui, &plot_ui);
                        });
                });
        };
        let draw = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
            draw_frame(ctx, app);
            ctx.end_frame();
        };
        draw(&mut ctx, &mut app);
        for _ in 0..200 {
            if app.pane.spectrum.availability.is_some() {
                break;
            }
            draw(&mut ctx, &mut app);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            app.pane
                .spectrum
                .availability
                .as_ref()
                .map(|(_, availability)| availability),
            Some(&SpectrumAvailability::Supported)
        );
        let canvas = app.pane.spectrum.canvas.clone().expect("canvas");
        let rect = canvas.rect();
        let center = [(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5];
        app.pane.spectrum.enabled = true;
        ctx.io_mut().add_mouse_pos_event(center);
        draw(&mut ctx, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        draw(&mut ctx, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut ctx, &mut app);
        for _ in 0..200 {
            draw(&mut ctx, &mut app);
            if app.pane.spectrum.data.is_some() || app.pane.spectrum.error.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            app.pane.spectrum.data.is_some(),
            "error={:?} rect={rect:?}",
            app.pane.spectrum.error
        );
    }

    #[test]
    fn spectrum_2d_panel_background_survives_actual_slice_rendering() {
        let (_workspace, mut app) = app();
        let shape = [3, 2, 3];
        app.pane.heatmap.applied_slice = Some(TableSlice {
            row_axis: Some(1),
            column_axis: 2,
            pinned: vec![0; 3],
        });
        let selection = app.session.selection.clone().unwrap();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        let draw_frame = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
            let ui = ctx.frame();
            let _style = apply_gui_style(ui, &app.settings);
            let plot_ui = plot.get_plot_ui(ui);
            ui.window("###viewing_window")
                .position([0., 0.], Condition::Always)
                .size([1200., 850.], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    ui.child_window("##active_view_content")
                        .size([0.0, 0.0])
                        .build(ui, || {
                            let height = ui.content_region_avail()[1].max(1.0);
                            ui.child_window("heatmap_panel")
                                .size([0.0, height])
                                .flags(
                                    WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE,
                                )
                                .build(ui, || {
                                    app.draw_heatmap(ui, &plot_ui, &plot, &selection, &shape);
                                });
                            app.draw_spectrum_bubble(ui, &plot_ui);
                        });
                });
        };
        let draw = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
            draw_frame(ctx, app);
            ctx.end_frame();
        };
        draw(&mut ctx, &mut app);
        for _ in 0..200 {
            if app.pane.spectrum.availability.is_some() {
                break;
            }
            draw(&mut ctx, &mut app);
            std::thread::sleep(Duration::from_millis(2));
        }
        let canvas = app.pane.spectrum.canvas.clone().expect("canvas");
        let rect = canvas.rect();
        let center = [(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5];
        app.pane.spectrum.enabled = true;
        ctx.io_mut().add_mouse_pos_event(center);
        draw(&mut ctx, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        draw(&mut ctx, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut ctx, &mut app);
        for _ in 0..200 {
            draw(&mut ctx, &mut app);
            if app.pane.spectrum.data.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.pane.spectrum.data.is_some());
        draw_frame(&mut ctx, &mut app);
        let panel = app.pane.spectrum.panel.expect("enabled bubble panel");
        let expected = dear_app::imgui::Color::from_array(spectrum_surface_color(
            app.settings.palette.panel,
            app.settings.spectrum.opacity,
        ))
        .to_imgui_u32();
        let frame = ctx.render_legacy();
        let title_color =
            dear_app::imgui::Color::from_array(app.settings.palette.accent).to_imgui_u32();
        let in_panel = |pos: [f32; 2]| {
            pos[0] >= panel[0] - 1.0
                && pos[0] <= panel[2] + 1.0
                && pos[1] >= panel[1] - 1.0
                && pos[1] <= panel[3] + 1.0
        };
        let mut background_list = None;
        let mut title_list = None;
        for (list_index, list) in frame.draw_data().draw_lists().enumerate() {
            let has_background = list
                .vtx_buffer()
                .iter()
                .any(|vertex| color_matches_surface(vertex.col, expected) && in_panel(vertex.pos));
            let has_title = list.vtx_buffer().iter().any(|vertex| {
                vertex.col == title_color
                    && vertex.pos[0] >= panel[0]
                    && vertex.pos[0] <= panel[2]
                    && vertex.pos[1] >= panel[1]
                    && vertex.pos[1] <= panel[1] + 40.0
            });
            if has_background {
                assert!(
                    background_list.is_none(),
                    "spectrum background must be drawn in exactly one list"
                );
                background_list = Some(list_index);
            }
            if has_title {
                title_list = Some(list_index);
            }
        }
        let background_list = background_list.expect("2D spectrum panel background is missing");
        let title_list = title_list.expect("2D spectrum panel title is missing");
        assert_eq!(
            background_list, title_list,
            "spectrum background must render in the panel's own draw list, above the 2D heatmap child"
        );
    }

    #[test]
    fn spectrum_unavailable_source_disables_bubble_without_reading() {
        let workspace = TempWorkspace::new("spectrum-unavailable-ui").unwrap();
        let path = workspace.path().join("plain.bsq");
        std::fs::write(
            workspace.path().join("plain.hdr"),
            "ENVI\nsamples = 2\nlines = 2\nbands = 2\ndata type = 5\ninterleave = bsq\nbyte order = 0\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            (1..=8)
                .flat_map(|value| (value as f64).to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let settings = Settings::for_screenshot("").unwrap();
        let file = File::open(&path).unwrap();
        let selection = Selection {
            file: 0,
            path: "/plain/data".into(),
        };
        let mut app = App {
            session: SessionState::new(vec![file], &[(path, None)], Some(selection)),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, ViewMode::Slice2d),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        };
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        let availability = wait_for_spectrum_availability(&mut ctx, &plot, &mut app);
        assert!(matches!(
            availability,
            SpectrumAvailability::Unavailable(reason) if reason.contains("wavelength")
        ));
        app.pane.spectrum.enabled = true;
        ctx.io_mut().add_mouse_pos_event([70., 70.]);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        assert!(!app.pane.spectrum.enabled);
        assert!(!app.pane.spectrum.job.is_busy());
        assert!(app.pane.spectrum.data.is_none());
    }

    fn wait_for_spectrum_data(
        ctx: &mut dear_app::imgui::Context,
        plot: &PlotContext,
        app: &mut App,
    ) -> Arc<SpectrumData> {
        for _ in 0..200 {
            render(ctx, plot, app);
            if let Some(data) = &app.pane.spectrum.data {
                return Arc::clone(data);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("spectrum read did not complete");
    }

    fn wait_for_spectrum_availability(
        ctx: &mut dear_app::imgui::Context,
        plot: &PlotContext,
        app: &mut App,
    ) -> SpectrumAvailability {
        for _ in 0..200 {
            render(ctx, plot, app);
            if let Some((_, availability)) = &app.pane.spectrum.availability {
                return availability.clone();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("spectrum availability check did not complete");
    }

    #[test]
    fn spectrum_image_axes_are_local_swappable_and_inverted() {
        let deep_zoom = SpectrumImageAxis::new(1_000_000.0, 80.0, 1_000_000.000_01, 380.0).unwrap();
        let value = deep_zoom.value_at(230.0);
        assert!((value - 1_000_000.000_005).abs() < 1e-9, "{value}");
        assert!((deep_zoom.pixel_at(value) - 230.0).abs() < 0.01);

        let canvas = SpectrumCanvas::image(
            [0.0, 0.0, 400.0, 300.0],
            [0.0, 0.0, 400.0, 300.0],
            SpectrumImageAxis::new(0.0, 380.0, 3.0, 80.0).unwrap(),
            SpectrumImageAxis::new(0.0, 40.0, 2.0, 240.0).unwrap(),
            2,
            [2, 3],
        );
        assert_eq!(canvas.image_point([280.0, 240.0]), [1.0, 2.0]);
        assert_eq!(canvas.image_screen(1.0, 2.0), [280.0, 240.0]);
    }

    #[test]
    fn spectrum_badge_and_control_layouts_are_consistent() {
        let origin = [30.0, 40.0];
        let figure_width = 500.0;
        let layout = ImageFigureLayout::new([620., 400.], 110., figure_width, origin);
        assert_eq!(
            layout.navigation_origin(),
            [origin[0] + figure_width + PANEL_GAP, origin[1]]
        );

        let controls_origin = [10.0, 20.0];
        let row_step = PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP;
        let one_row = spectrum_control_layout(controls_origin, 400.0, 90.0, 100.0, 80.0);
        assert_eq!(
            one_row.encoding_origin,
            [
                controls_origin[0] + 90.0 + SPECTRUM_CONTROL_GROUP_GAP,
                controls_origin[1],
            ]
        );
        assert_eq!(
            one_row.scale_origin,
            [
                controls_origin[0]
                    + 90.0
                    + SPECTRUM_CONTROL_GROUP_GAP
                    + 100.0
                    + SPECTRUM_CONTROL_GROUP_GAP,
                controls_origin[1],
            ]
        );
        assert_eq!(one_row.next_row_y, controls_origin[1] + row_step);

        let two_rows = spectrum_control_layout(controls_origin, 220.0, 90.0, 100.0, 80.0);
        assert_eq!(
            two_rows.encoding_origin,
            [controls_origin[0], controls_origin[1] + row_step]
        );
        assert_eq!(two_rows.scale_origin[1], controls_origin[1] + row_step);
        assert_eq!(two_rows.next_row_y, controls_origin[1] + 2.0 * row_step);

        let three_rows = spectrum_control_layout(controls_origin, 120.0, 90.0, 100.0, 80.0);
        assert_eq!(
            three_rows.scale_origin,
            [controls_origin[0], controls_origin[1] + 2.0 * row_step]
        );
        assert_eq!(three_rows.next_row_y, controls_origin[1] + 3.0 * row_step);
    }

    #[test]
    fn spectrum_map_and_globe_badges_overlay_the_main_figure_and_open_without_picking() {
        for view in [ViewMode::WorldMap, ViewMode::Globe] {
            let (_workspace, mut app) = app();
            app.pane.view = view;
            let mut ctx = context();
            let plot = PlotContext::create(&ctx);
            let rect = [20., 20., 1100., 700.];
            let geolocation = Geolocation {
                latitude: "/latitude".into(),
                longitude: "/longitude".into(),
                latitude_bounds: None,
                longitude_bounds: None,
                projected: None,
                scan_direction: None,
                satellite: None,
                deduce_bounds: false,
                default_time: 0,
            };
            let projection = if view == ViewMode::WorldMap {
                SpectrumProjection::Map {
                    origin: [20., 20.],
                    size: [1080., 680.],
                    view: MapViewport::default(),
                }
            } else {
                SpectrumProjection::Globe(GlobeProjection {
                    center: [560., 360.],
                    radius: 300.,
                    yaw: 0.,
                    pitch: 0.,
                })
            };
            let canvas = SpectrumCanvas::geographic(rect, geolocation, projection);
            let draw = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
                {
                    let ui = ctx.frame();
                    let _style = apply_gui_style(ui, &app.settings);
                    let plot_ui = plot.get_plot_ui(ui);
                    ui.window("Geographic spectrum badge")
                        .position([0., 0.], Condition::Always)
                        .size([1200., 850.], Condition::Always)
                        .build(|| {
                            app.pane.spectrum.canvas = Some(canvas.clone());
                            app.draw_spectrum_bubble(ui, &plot_ui);
                        });
                }
                ctx.end_frame();
            };
            for _ in 0..200 {
                draw(&mut ctx, &mut app);
                if matches!(
                    app.pane.spectrum.availability.as_ref(),
                    Some((_, SpectrumAvailability::Supported))
                ) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let badge = app.pane.spectrum.badge.unwrap();
            assert!(contains(rect, [badge[0], badge[1]]) && contains(rect, [badge[2], badge[3]]));
            assert!((rect[2] - badge[2] - PLOT_BADGE_INSET).abs() < 0.5);
            assert!((rect[3] - badge[3] - PLOT_BADGE_INSET).abs() < 0.5);
            ctx.io_mut()
                .add_mouse_pos_event([(badge[0] + badge[2]) / 2., (badge[1] + badge[3]) / 2.]);
            draw(&mut ctx, &mut app);
            ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
            draw(&mut ctx, &mut app);
            ctx.io_mut()
                .add_mouse_button_event(MouseButton::Left, false);
            draw(&mut ctx, &mut app);
            assert!(
                app.pane.spectrum.enabled,
                "{view:?} badge must open the bubble"
            );
            assert!(!app.pane.spectrum.job.is_busy());
            assert!(
                app.pane.spectrum.request.is_none(),
                "opening the badge must not pick a spectrum"
            );
        }
    }

    #[test]
    fn spectrum_canvas_picking_is_shared_by_image_and_geographic_views() {
        let image = SpectrumCanvas::image(
            [0.0, 0.0, 300.0, 200.0],
            [0.0, 0.0, 300.0, 200.0],
            SpectrumImageAxis::new(0.0, 0.0, 2.0, 300.0).unwrap(),
            SpectrumImageAxis::new(0.0, 0.0, 1.0, 200.0).unwrap(),
            1,
            [2, 3],
        );
        let Some(SpectrumPick::Image(bounds)) =
            image.pick([75.0, 50.0], [225.0, 150.0], true, 12.0)
        else {
            panic!("image rectangle must produce native image bounds");
        };
        assert_eq!(bounds, [0, 1, 0, 2]);
        let Some(SpectrumPick::Image(bounds)) = image.pick([75.0, 50.0], [75.0, 50.0], false, 12.0)
        else {
            panic!("image click must produce one native pixel");
        };
        assert_eq!(bounds, [0, 1, 0, 1]);

        let geolocation = Geolocation {
            latitude: "/latitude".into(),
            longitude: "/longitude".into(),
            latitude_bounds: None,
            longitude_bounds: None,
            projected: None,
            scan_direction: None,
            satellite: None,
            deduce_bounds: false,
            default_time: 0,
        };
        let geographic = SpectrumCanvas::geographic(
            [0.0, 0.0, 300.0, 200.0],
            geolocation,
            SpectrumProjection::Map {
                origin: [0.0, 0.0],
                size: [300.0, 200.0],
                view: MapViewport::default(),
            },
        );
        let Some(SpectrumPick::Geographic {
            screen,
            pixel,
            radius,
            ..
        }) = geographic.pick([80.0, 90.0], [20.0, 10.0], true, 12.0)
        else {
            panic!("geographic rectangle must produce geographic bounds");
        };
        assert_eq!(screen, [20.0, 10.0, 80.0, 90.0]);
        assert!(!pixel);
        assert_eq!(radius, 12.0);
        let Some(SpectrumPick::Geographic {
            screen,
            pixel,
            radius,
            ..
        }) = geographic.pick([40.0, 50.0], [40.0, 50.0], false, 7.0)
        else {
            panic!("geographic click must produce a geographic point");
        };
        assert_eq!(screen, [40.0, 50.0, 40.0, 50.0]);
        assert!(pixel);
        assert_eq!(radius, 7.0);
    }

    #[test]
    fn spectrum_plot_limits_keep_endpoints_inside_a_small_axis_buffer() {
        let data = SpectrumData {
            curves: vec![SpectrumCurve {
                source: "/scene/data".into(),
                label: "scene".into(),
                units: Some("W".into()),
                wavelengths: vec![450.0, 550.0, 850.0],
                values: vec![Some(1.0), Some(2.0), Some(4.0)],
                counts: vec![1, 1, 1],
            }],
            bounds: [0, 1, 0, 1],
            selection: "Pixel".into(),
            markers: Vec::new(),
            encoding: h5jive_data::ValueEncoding::Physical,
        };
        let [xmin, xmax, ymin, ymax] = spectrum_plot_limits(&data, false, 0.02, 0.05).unwrap();
        assert!(xmin < 450.0 && xmax > 850.0, "{xmin}..{xmax}");
        assert!(ymin < 1.0 && ymax > 4.0, "{ymin}..{ymax}");
        let [xmin, xmax, ymin, ymax] = spectrum_plot_limits(&data, true, 0.02, 0.05).unwrap();
        assert!(xmin < 450.0 && xmax > 850.0, "{xmin}..{xmax}");
        assert!(ymin > 0.0 && ymin < 1.0 && ymax > 4.0, "{ymin}..{ymax}");

        let custom = spectrum_plot_limits(&data, false, 0.1, 0.2).unwrap();
        for (actual, expected) in custom.into_iter().zip([410., 890., 0.4, 4.6]) {
            assert!((actual - expected).abs() < 1e-12);
        }

        let constant = SpectrumData {
            curves: vec![SpectrumCurve {
                source: "/scene/data".into(),
                label: "scene".into(),
                units: None,
                wavelengths: vec![550.0],
                values: vec![Some(7.0)],
                counts: vec![1],
            }],
            bounds: [0, 1, 0, 1],
            selection: "Pixel".into(),
            markers: Vec::new(),
            encoding: h5jive_data::ValueEncoding::Stored,
        };
        let [xmin, xmax, ymin, ymax] = spectrum_plot_limits(&constant, false, 0.02, 0.05).unwrap();
        assert!(xmin < 550.0 && xmax > 550.0, "{xmin}..{xmax}");
        assert!(ymin < 7.0 && ymax > 7.0, "{ymin}..{ymax}");
    }

    #[test]
    fn spectrum_axes_refit_each_completed_selection_after_drawing_old_data() {
        let (_workspace, mut app) = app();
        app.workspace.workspace_mode = WorkspaceMode::DataInspector;
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        let read = |app: &mut App, bounds| {
            app.request_spectrum(SpectrumRequest {
                path: "/scene/data".into(),
                pick: SpectrumPick::Image(bounds),
                encoding: h5jive_data::ValueEncoding::Physical,
                max_bands: 32,
                max_cells: 32,
            });
        };
        let finish = |app: &mut App| {
            for _ in 0..500 {
                app.poll_spectrum_jobs();
                if !app.pane.spectrum.job.is_busy() {
                    assert!(
                        app.pane.spectrum.error.is_none(),
                        "{:?}",
                        app.pane.spectrum.error
                    );
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            panic!("spectrum job did not finish");
        };
        let draw = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
            let mut limits = None;
            {
                let ui = ctx.frame();
                let _style = apply_gui_style(ui, &app.settings);
                let plot_ui = plot.get_plot_ui(ui);
                let data = app.pane.spectrum.data.clone().unwrap();
                ui.window("Spectrum refit regression")
                    .position([0., 0.], Condition::Always)
                    .size([800., 500.], Condition::Always)
                    .build(|| limits = app.draw_spectrum_plot(ui, &plot_ui, &data, [700., 400.]));
            }
            ctx.end_frame();
            limits.unwrap()
        };
        read(&mut app, [0, 1, 0, 1]);
        finish(&mut app);
        let first = draw(&mut ctx, &mut app);
        assert!(first[0] < 450. && first[1] > 850. && first[2] < 1. && first[3] > 13.);
        assert!(!app.pane.spectrum.fit_plot);
        // Force a frame with old data under the new request: this triggered the bug.
        read(&mut app, [1, 2, 2, 3]);
        assert_eq!(draw(&mut ctx, &mut app), first);
        finish(&mut app);
        assert!(app.pane.spectrum.fit_plot);
        let second = draw(&mut ctx, &mut app);
        assert!(second[2] < 6. && second[3] > 18., "{second:?}");
        assert!(second[2] > first[2] && second[3] > first[3]);
        // A subsequent lower spectrum must shrink again and keep the same padding.
        read(&mut app, [0, 1, 0, 1]);
        assert_eq!(draw(&mut ctx, &mut app), second);
        finish(&mut app);
        let third = draw(&mut ctx, &mut app);
        for (a, b) in first.into_iter().zip(third) {
            assert!((a - b).abs() < 1e-8);
        }
        app.pane.spectrum.logarithmic = true;
        app.pane.spectrum.fit_plot = true;
        let logarithmic = draw(&mut ctx, &mut app);
        assert!(logarithmic[2] > 0. && logarithmic[2] < 1. && logarithmic[3] > 13.);
        let mut negative = (*app.pane.spectrum.data.clone().unwrap()).clone();
        negative.curves[0].values = vec![Some(-5.), Some(0.), Some(5.)];
        app.pane.spectrum.data = Some(Arc::new(negative));
        app.pane.spectrum.logarithmic = false;
        app.pane.spectrum.fit_plot = true;
        let linear = draw(&mut ctx, &mut app);
        assert!(linear[2] < -5. && linear[3] > 5., "{linear:?}");
    }

    #[test]
    fn spectrum_2d_badge_overlays_figure_and_bubble_uses_full_figure_bounds() {
        let (_workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        assert_eq!(
            wait_for_spectrum_availability(&mut ctx, &plot, &mut app),
            SpectrumAvailability::Supported
        );
        let image = [120.0, 100.0, 620.0, 500.0];
        let bounds = [20.0, 20.0, 1100.0, 700.0];
        let draw = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
            {
                let ui = ctx.frame();
                let _style = apply_gui_style(ui, &app.settings);
                let plot_ui = plot.get_plot_ui(ui);
                ui.window("###spectrum_figure_bounds")
                    .position([0.0, 0.0], Condition::Always)
                    .size([1200.0, 850.0], Condition::Always)
                    .flags(WindowFlags::NO_TITLE_BAR)
                    .build(|| {
                        ui.child_window("##active_view_content")
                            .size([0.0, 0.0])
                            .build(ui, || {
                                app.pane.spectrum.canvas = Some(SpectrumCanvas::image(
                                    image,
                                    bounds,
                                    SpectrumImageAxis::new(0.0, 120.0, 1.0, 620.0).unwrap(),
                                    SpectrumImageAxis::new(0.0, 100.0, 1.0, 500.0).unwrap(),
                                    1,
                                    [2, 3],
                                ));
                                app.draw_spectrum_bubble(ui, &plot_ui);
                            });
                    });
            }
            ctx.end_frame();
        };
        draw(&mut ctx, &mut app);
        let badge = app.pane.spectrum.badge.expect("2D spectrum badge");
        assert!(badge[0] > image[0] && badge[1] > image[1]);
        assert!(badge[2] < image[2] && badge[3] < image[3]);
        assert!((image[2] - badge[2] - PLOT_BADGE_INSET).abs() < 0.5);
        assert!((image[3] - badge[3] - PLOT_BADGE_INSET).abs() < 0.5);

        let badge_center = [(badge[0] + badge[2]) * 0.5, (badge[1] + badge[3]) * 0.5];
        ctx.io_mut().add_mouse_pos_event(badge_center);
        draw(&mut ctx, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        draw(&mut ctx, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut ctx, &mut app);
        assert!(
            app.pane.spectrum.enabled,
            "figure badge must open the bubble"
        );

        let panel = app.pane.spectrum.panel.expect("opened spectrum bubble");
        assert!(
            panel[0] >= bounds[0]
                && panel[1] >= bounds[1]
                && panel[2] <= bounds[2]
                && panel[3] <= bounds[3],
            "bubble must stay within the figure panel: panel={panel:?} bounds={bounds:?}"
        );
        assert!(
            panel[2] > image[2] && panel[3] > image[3],
            "default bubble should use the figure area beyond the image: panel={panel:?} image={image:?}"
        );

        let header = [panel[0] + 60.0, panel[1] + 10.0];
        ctx.io_mut().add_mouse_pos_event(header);
        draw(&mut ctx, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        draw(&mut ctx, &mut app);
        ctx.io_mut().add_mouse_pos_event([30.0, 30.0]);
        draw(&mut ctx, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut ctx, &mut app);
        let moved = app.pane.spectrum.panel.expect("moved spectrum bubble");
        assert!(
            moved[0] >= bounds[0] + 4.0
                && moved[1] >= bounds[1] + 4.0
                && moved[2] <= bounds[2]
                && moved[3] <= bounds[3],
            "bubble drag must clamp to the full figure bounds: moved={moved:?} bounds={bounds:?}"
        );
        assert!(
            moved[0] < image[0] && moved[1] < image[1],
            "bubble must be movable over the figure margins outside the image: moved={moved:?} image={image:?}"
        );
    }

    #[test]
    fn spectrum_bubble_restores_cursor_without_extending_parent_bounds() {
        let (_workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        {
            let ui = ctx.frame();
            let _style = apply_gui_style(ui, &app.settings);
            let plot_ui = plot.get_plot_ui(ui);
            ui.window("Spectrum boundary regression test")
                .position([0.0, 0.0], Condition::Always)
                .size([1200.0, 850.0], Condition::Always)
                .build(|| {
                    app.pane.spectrum.canvas = Some(SpectrumCanvas::image(
                        [20.0, 20.0, 500.0, 500.0],
                        [20.0, 20.0, 500.0, 500.0],
                        SpectrumImageAxis::new(0.0, 20.0, 1.0, 120.0).unwrap(),
                        SpectrumImageAxis::new(0.0, 20.0, 1.0, 120.0).unwrap(),
                        1,
                        [2, 3],
                    ));
                    ui.set_cursor_screen_pos([20.0, 600.0]);
                    ui.dummy([100.0, 40.0]);
                    app.draw_spectrum_bubble(ui, &plot_ui);
                });
        }
        ctx.end_frame();
    }

    #[test]
    fn spectrum_bubble_background_is_translucent_and_clamped() {
        let base = [0.2, 0.4, 0.6, 0.8];
        let half = spectrum_surface_color(base, 0.5);
        assert_eq!(&half[..3], &base[..3]);
        assert!((half[3] - 0.4).abs() < 1e-6);
        assert!((spectrum_surface_color(base, 2.0)[3] - 0.8).abs() < 1e-6);
        assert_eq!(spectrum_surface_color(base, -1.0)[3], 0.0);

        let (_workspace, mut app) = app();
        app.settings.spectrum.opacity = 0.45;
        app.pane.spectrum.enabled = true;
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        assert_eq!(
            wait_for_spectrum_availability(&mut ctx, &plot, &mut app),
            SpectrumAvailability::Supported
        );
        {
            let ui = ctx.frame();
            let _style = apply_gui_style(ui, &app.settings);
            let plot_ui = plot.get_plot_ui(ui);
            ui.window("###viewing_window")
                .position([0., 0.], Condition::Always)
                .size([1200., 850.], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    ui.child_window("##active_view_content")
                        .size([0.0, 0.0])
                        .build(ui, || {
                            app.pane.spectrum.canvas = Some(SpectrumCanvas::image(
                                [20.0, 20.0, 1100.0, 700.0],
                                [20.0, 20.0, 1100.0, 700.0],
                                SpectrumImageAxis::new(0.0, 20.0, 1.0, 120.0).unwrap(),
                                SpectrumImageAxis::new(0.0, 20.0, 1.0, 120.0).unwrap(),
                                1,
                                [2, 3],
                            ));
                            app.draw_spectrum_bubble(ui, &plot_ui);
                        });
                });
        }
        let panel = app.pane.spectrum.panel.expect("enabled bubble panel");
        let expected = dear_app::imgui::Color::from_array(spectrum_surface_color(
            app.settings.palette.panel,
            app.settings.spectrum.opacity,
        ))
        .to_imgui_u32();
        assert!(
            (expected >> 24) < 255,
            "panel background must be translucent"
        );
        let frame = ctx.render_legacy();
        let found = frame
            .draw_data()
            .draw_lists()
            .flat_map(|list| list.vtx_buffer().iter())
            .any(|vertex| {
                color_matches_surface(vertex.col, expected)
                    && vertex.pos[0] >= panel[0] - 1.0
                    && vertex.pos[0] <= panel[2] + 1.0
                    && vertex.pos[1] >= panel[1] - 1.0
                    && vertex.pos[1] <= panel[3] + 1.0
            });
        assert!(
            found,
            "spectrum panel did not render its translucent background"
        );
    }

    #[test]
    fn spectrum_bubble_keeps_translucent_background_after_selection() {
        let (_workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        app.pane.spectrum.enabled = true;
        assert_eq!(
            wait_for_spectrum_availability(&mut ctx, &plot, &mut app),
            SpectrumAvailability::Supported
        );
        render(&mut ctx, &plot, &mut app);
        app.request_spectrum(SpectrumRequest {
            path: "/scene/data".into(),
            pick: SpectrumPick::Image([0, 1, 0, 1]),
            encoding: h5jive_data::ValueEncoding::Physical,
            max_cells: 1,
            max_bands: 3,
        });
        let _ = wait_for_spectrum_data(&mut ctx, &plot, &mut app);
        draw_app(&mut ctx, &plot, &mut app);
        let panel = app.pane.spectrum.panel.expect("enabled bubble panel");
        let expected = dear_app::imgui::Color::from_array(spectrum_surface_color(
            app.settings.palette.panel,
            app.settings.spectrum.opacity,
        ))
        .to_imgui_u32();
        let frame = ctx.render_legacy();
        let found = frame
            .draw_data()
            .draw_lists()
            .flat_map(|list| list.vtx_buffer().iter())
            .any(|vertex| {
                color_matches_surface(vertex.col, expected)
                    && vertex.pos[0] >= panel[0] - 1.0
                    && vertex.pos[0] <= panel[2] + 1.0
                    && vertex.pos[1] >= panel[1] - 1.0
                    && vertex.pos[1] <= panel[3] + 1.0
            });
        assert!(
            found,
            "spectrum panel lost its translucent background after selection"
        );
    }

    #[test]
    fn spectrum_rgb_2d_badge_sits_above_nested_rgb_panel_and_reads_native_spectrum() {
        let workspace = TempWorkspace::new("spectrum-rgb-ui").unwrap();
        let path = workspace.path().join("rgb.bsq");
        let (rows, columns, bands) = (2, 3, 3);
        std::fs::write(
            workspace.path().join("rgb.hdr"),
            "ENVI\nsamples = 3\nlines = 2\nbands = 3\ndata type = 5\nwavelength = {490, 560, 665}\nwavelength units = nm\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            (1..=(rows * columns * bands))
                .flat_map(|value| (value as f64).to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let settings = Settings::for_screenshot("").unwrap();
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.rgb.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.label() == "True Color [2, 1, 0]")
            .expect("true-color RGB recipe");
        assert_eq!(
            file.derived_semantics(&rgb.path()),
            Some(h5jive_data::DerivedSemantics::Rgb)
        );
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(vec![file], &[(path, None)], Some(selection)),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, ViewMode::Slice2d),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        };
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        let draw = |ctx: &mut dear_app::imgui::Context, app: &mut App| {
            {
                let ui = ctx.frame();
                let _style = apply_gui_style(ui, &app.settings);
                let plot_ui = plot.get_plot_ui(ui);
                ui.window("###viewing_window")
                    .position([0., 0.], Condition::Always)
                    .size([1200., 850.], Condition::Always)
                    .flags(WindowFlags::NO_TITLE_BAR)
                    .build(|| {
                        ui.child_window("##active_view_content")
                            .size([0.0, 0.0])
                            .build(ui, || {
                                app.draw_data_view(ui, &plot_ui, &plot);
                                app.draw_spectrum_bubble(ui, &plot_ui);
                            });
                    });
            }
            ctx.end_frame();
        };
        for _ in 0..200 {
            draw(&mut ctx, &mut app);
            if matches!(
                app.pane
                    .spectrum
                    .availability
                    .as_ref()
                    .map(|(_, availability)| availability),
                Some(SpectrumAvailability::Supported)
            ) && app.pane.spectrum.canvas.is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            app.pane
                .spectrum
                .availability
                .as_ref()
                .map(|(_, availability)| availability),
            Some(&SpectrumAvailability::Supported)
        );
        let canvas = app.pane.spectrum.canvas.clone().expect("RGB canvas");
        let badge = app.pane.spectrum.badge.expect("RGB spectrum badge");
        assert!(
            contains(canvas.rect(), [badge[0], badge[1]])
                && contains(canvas.rect(), [badge[2], badge[3]]),
            "RGB spectrum badge must overlay the figure: badge={badge:?} bounds={:?}",
            canvas.bounds()
        );
        let badge_center = [(badge[0] + badge[2]) * 0.5, (badge[1] + badge[3]) * 0.5];
        ctx.io_mut().add_mouse_pos_event(badge_center);
        draw(&mut ctx, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        draw(&mut ctx, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut ctx, &mut app);
        assert!(
            app.pane.spectrum.enabled,
            "RGB spectrum badge must be clickable"
        );

        let rect = canvas.rect();
        let target = [
            rect[0] + (rect[2] - rect[0]) * 0.25,
            rect[1] + (rect[3] - rect[1]) * 0.25,
        ];
        assert!(!app
            .pane
            .spectrum
            .panel
            .is_some_and(|panel| contains(panel, target)));
        ctx.io_mut().add_mouse_pos_event(target);
        draw(&mut ctx, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        draw(&mut ctx, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut ctx, &mut app);
        for _ in 0..200 {
            draw(&mut ctx, &mut app);
            if app.pane.spectrum.data.is_some() || app.pane.spectrum.error.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            app.pane.spectrum.data.is_some(),
            "RGB figure click did not load a spectrum: error={:?}",
            app.pane.spectrum.error
        );
        let data = app.pane.spectrum.data.as_ref().unwrap();
        let [r0, r1, c0, c1] = data.bounds;
        assert_eq!((r1 - r0, c1 - c0), (1, 1));
        let curve = &data.curves[0];
        assert_eq!(curve.wavelengths, [490.0, 560.0, 665.0]);
        let pixel = r0 * columns + c0;
        assert_eq!(
            curve.values,
            [
                Some((pixel + 1) as f64),
                Some((rows * columns + pixel + 1) as f64),
                Some((2 * rows * columns + pixel + 1) as f64),
            ]
        );
    }

    #[test]
    fn spectrum_bubble_reads_only_on_selection_and_moves_without_repicking() {
        let (_workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        assert!(!app.pane.spectrum.enabled);
        render(&mut ctx, &plot, &mut app);
        app.pane.spectrum.enabled = true;
        assert_eq!(
            wait_for_spectrum_availability(&mut ctx, &plot, &mut app),
            SpectrumAvailability::Supported
        );
        ctx.io_mut().add_mouse_pos_event([70., 70.]);
        for _ in 0..3 {
            render(&mut ctx, &plot, &mut app);
        }
        assert!(!app.pane.spectrum.job.is_busy());
        assert!(app.pane.spectrum.data.is_none());
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        for _ in 0..100 {
            render(&mut ctx, &plot, &mut app);
            if app.pane.spectrum.data.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let data = app
            .pane
            .spectrum
            .data
            .as_ref()
            .expect("click should load native spectrum")
            .clone();
        assert_eq!(data.curves[0].values, [Some(1.), Some(7.), Some(13.)]);
        let before = app.pane.spectrum.panel.unwrap();
        ctx.io_mut()
            .add_mouse_pos_event([before[0] + 120., before[1] + 10.]);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_pos_event([before[0] + 80., before[1] - 10.]);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        let after = app.pane.spectrum.panel.unwrap();
        assert!(
            after[0] != before[0] || after[1] != before[1],
            "bubble must be movable"
        );
        assert!(after[0] >= 20. && after[1] >= 20. && after[2] <= 1100. && after[3] <= 700.);
        assert!(Arc::ptr_eq(&data, app.pane.spectrum.data.as_ref().unwrap()));
        assert!(!app.pane.spectrum.job.is_busy());
        app.pane.spectrum.logarithmic = true;
        render(&mut ctx, &plot, &mut app);
        assert!(Arc::ptr_eq(&data, app.pane.spectrum.data.as_ref().unwrap()));
        assert!(!app.pane.spectrum.job.is_busy());
        app.pane.spectrum.resize = true;
        render(&mut ctx, &plot, &mut app);
        assert!(Arc::ptr_eq(&data, app.pane.spectrum.data.as_ref().unwrap()));
        let expanded = app.pane.spectrum.panel.unwrap();
        assert!((expanded[3] - expanded[1] - app.settings.spectrum.height).abs() <= 1.0);
        assert!(!app.pane.spectrum.job.is_busy());
    }

    #[test]
    fn spectrum_paired_mode_controls_switch_pixel_area_and_physical_stored() {
        let (_workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        let active_color = {
            let color = {
                let ui = ctx.frame();
                let _style = apply_gui_style(ui, &app.settings);
                dear_app::imgui::Color::from(ui.style_color(StyleColor::ButtonActive))
                    .to_imgui_u32()
            };
            ctx.end_frame();
            color
        };
        app.pane.spectrum.enabled = true;
        assert_eq!(
            wait_for_spectrum_availability(&mut ctx, &plot, &mut app),
            SpectrumAvailability::Supported
        );

        draw_app(&mut ctx, &plot, &mut app);
        let panel = app.pane.spectrum.panel.expect("enabled bubble panel");
        let mut selected = {
            let frame = ctx.render_legacy();
            active_button_rects(frame.draw_data(), panel, active_color)
        };
        selected.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(
            selected.len(),
            3,
            "Pixel, Physical, and Linear should be the three active segments: {selected:?}"
        );

        let pick_center_y = (selected[0][1] + selected[0][3]) * 0.5;
        let area_click = [selected[0][2] + SEGMENTED_TOGGLE_GAP + 6.0, pick_center_y];
        ctx.io_mut().add_mouse_pos_event(area_click);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        assert!(app.pane.spectrum.area, "Area segment should activate");

        ctx.io_mut().add_mouse_pos_event([5.0, 5.0]);
        let mut selected =
            rendered_active_button_rects(&mut ctx, &plot, &mut app, panel, active_color);
        selected.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(selected.len(), 3);
        let encoding_center_y = (selected[1][1] + selected[1][3]) * 0.5;
        let stored_click = [
            selected[1][2] + SEGMENTED_TOGGLE_GAP + 6.0,
            encoding_center_y,
        ];
        ctx.io_mut().add_mouse_pos_event(stored_click);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        assert!(
            !app.pane.spectrum.physical,
            "Stored segment should activate"
        );

        ctx.io_mut().add_mouse_pos_event([5.0, 5.0]);
        let mut selected =
            rendered_active_button_rects(&mut ctx, &plot, &mut app, panel, active_color);
        selected.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(selected.len(), 3);
        let scale_center_y = (selected[2][1] + selected[2][3]) * 0.5;
        let log_click = [selected[2][2] + SEGMENTED_TOGGLE_GAP + 6.0, scale_center_y];
        ctx.io_mut().add_mouse_pos_event(log_click);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        assert!(app.pane.spectrum.logarithmic, "Log segment should activate");

        ctx.io_mut().add_mouse_pos_event([5.0, 5.0]);
        let mut selected =
            rendered_active_button_rects(&mut ctx, &plot, &mut app, panel, active_color);
        selected.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(selected.len(), 3);
        let pick_center_y = (selected[0][1] + selected[0][3]) * 0.5;
        let pixel_click = [selected[0][0] - SEGMENTED_TOGGLE_GAP - 6.0, pick_center_y];
        ctx.io_mut().add_mouse_pos_event(pixel_click);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        assert!(!app.pane.spectrum.area, "Pixel segment should activate");
        assert!(!app.pane.spectrum.physical);
        assert!(app.pane.spectrum.logarithmic);
    }

    #[test]
    fn spectrum_close_and_invalidation_cancel_work_and_keep_panes_independent() {
        let (_workspace, mut app) = app();
        let other = SpectrumState::default();
        assert_ne!(app.pane.spectrum.id, other.id);
        let request = SpectrumRequest {
            path: "/scene/data".into(),
            pick: SpectrumPick::Image([0, 2, 0, 3]),
            encoding: h5jive_data::ValueEncoding::Physical,
            max_cells: 6,
            max_bands: 3,
        };
        app.pane.spectrum.enabled = true;
        app.request_spectrum(request.clone());
        assert!(app.pane.spectrum.job.is_busy());
        app.pane.spectrum.close();
        assert!(!app.pane.spectrum.job.is_busy());
        assert!(!app.pane.spectrum.enabled);
        app.request_spectrum(request);
        app.pane.spectrum.invalidate();
        app.poll_spectrum_jobs();
        assert!(!app.pane.spectrum.job.is_busy());
        assert!(app.pane.spectrum.request.is_none());
        assert!(app.pane.spectrum.data.is_none());
        assert!(!other.enabled);
        assert!(!other.job.is_busy());
        assert_ne!(
            FilePickerTarget::SpectrumExport(app.pane.spectrum.id),
            FilePickerTarget::SpectrumExport(other.id)
        );
        assert!(FilePickerTarget::SpectrumExport(app.pane.spectrum.id)
            .accepts(std::path::Path::new("spectrum.CSV")));
        assert!(!FilePickerTarget::SpectrumExport(app.pane.spectrum.id)
            .accepts(std::path::Path::new("spectrum.png")));
    }

    #[test]
    fn spectrum_view_switch_clears_cached_selection() {
        let (_workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        app.pane.spectrum.enabled = true;
        render(&mut ctx, &plot, &mut app);
        app.request_spectrum(SpectrumRequest {
            path: "/scene/data".into(),
            pick: SpectrumPick::Image([0, 2, 0, 3]),
            encoding: h5jive_data::ValueEncoding::Physical,
            max_cells: 6,
            max_bands: 3,
        });
        let _ = wait_for_spectrum_data(&mut ctx, &plot, &mut app);
        assert!(app.pane.spectrum.panel.is_some());
        app.request_spectrum(SpectrumRequest {
            path: "/scene/data".into(),
            pick: SpectrumPick::Image([0, 1, 0, 1]),
            encoding: h5jive_data::ValueEncoding::Physical,
            max_cells: 1,
            max_bands: 3,
        });
        assert!(app.pane.spectrum.job.is_busy());
        app.switch_view(ViewMode::WorldMap);
        assert!(!app.pane.spectrum.job.is_busy());
        assert!(app.pane.spectrum.data.is_none());
        assert!(app.pane.spectrum.request.is_none());
        assert!(app.pane.spectrum.canvas.is_none());
        assert!(app.pane.spectrum.panel.is_none());
    }

    #[test]
    fn spectrum_overlay_and_padded_plot_render_with_native_graphics() {
        let (_workspace, mut app) = app();
        let settings = Settings::for_screenshot("").unwrap();
        app.workspace.workspace_mode = WorkspaceMode::DataInspector;
        let selection = app.session.selection.clone().unwrap();
        let version = app.dataset_version(selection.file);
        app.pane.spectrum.source = Some((selection.clone(), version.clone(), app.pane.view));
        app.pane.spectrum.availability = Some((
            SpectrumAvailabilityKey {
                selection,
                version,
                view: app.pane.view,
                max_bands: app.settings.spectrum.max_bands.min(SPECTRUM_BAND_CEILING),
            },
            SpectrumAvailability::Supported,
        ));
        app.pane.spectrum.enabled = true;
        let request = SpectrumRequest {
            path: "/scene/data".into(),
            pick: SpectrumPick::Image([1, 2, 2, 3]),
            encoding: h5jive_data::ValueEncoding::Physical,
            max_bands: 32,
            max_cells: 32,
        };
        app.pane.spectrum.data = Some(Arc::new(
            load_spectrum(&app.session.files[0], &request, &|| false).unwrap(),
        ));
        let rect = [20., 20., 1000., 680.];
        let image = crate::app::figure_consumer::render_plot_overlay_test(
            &settings,
            1100,
            720,
            |ui, plot_ui| {
                ui.set_cursor_screen_pos([20., 20.]);
                ui.child_window("Synthetic RGB figure")
                    .size([980., 660.])
                    .build(ui, || {
                        let draw = ui.get_window_draw_list();
                        draw.add_rect([20., 20.], [1000., 680.], settings.palette.panel)
                            .filled(true)
                            .build();
                    });
                app.pane.spectrum.canvas = Some(SpectrumCanvas::image(
                    rect,
                    rect,
                    SpectrumImageAxis::new(0., 20., 3., 1000.).unwrap(),
                    SpectrumImageAxis::new(0., 20., 2., 680.).unwrap(),
                    1,
                    [2, 3],
                ));
                app.draw_spectrum_bubble(ui, plot_ui);
            },
        );
        let image = match image {
            Ok(image) => image,
            Err(error) if error.starts_with("No offscreen graphics adapter is available: ") => {
                assert!(
                    std::env::var_os("H5JIVE_REQUIRE_FIGURE_GPU").is_none(),
                    "{error}"
                );
                eprintln!("Skipping graphics comparison: {error}");
                return;
            }
            Err(error) => panic!("{error}"),
        };
        let badge = app.pane.spectrum.badge.unwrap();
        assert!(contains(rect, [badge[0], badge[1]]) && contains(rect, [badge[2], badge[3]]));
        assert!(app.pane.spectrum.panel.is_some());
        if let Some(path) = std::env::var_os("H5JIVE_SPECTRUM_TEST_IMAGE") {
            // Synthetic values and neutral dataset paths; no home-directory text.
            image.save(path).unwrap();
        }
    }

    #[test]
    fn spectrum_runtime_settings_have_valid_units_and_limits() {
        let settings = Settings::for_screenshot("").unwrap();
        assert!(settings.spectrum.width >= 260.);
        assert!(settings.spectrum.height >= 220.);
        assert!((settings.spectrum.opacity - 0.96).abs() < 1e-6);
        assert!((1..=SPECTRUM_CELL_CEILING).contains(&settings.spectrum.max_cells));
        assert!((1..=SPECTRUM_BAND_CEILING).contains(&settings.spectrum.max_bands));
        assert!((settings.spectrum.pick_radius - 12.0).abs() < 1e-6);
        assert!((settings.spectrum.hover_radius - 6.0).abs() < 1e-6);
        assert_eq!(
            settings.spectrum.badge_corner,
            FigureBadgeCorner::BottomRight
        );
        assert_eq!(settings.spectrum.x_padding, 0.02);
        assert_eq!(settings.spectrum.y_padding, 0.05);
        let schema = include_str!("../../../../../../settings/runtime/schemas/spectrum.dip");
        assert!(schema.contains("width float = 480 px"));
        assert!(schema.contains("height float = 340 px"));
        assert!(schema.contains("opacity float = 0.96"));
        assert!(schema.contains("pick_radius float = 12 px"));
        assert!(schema.contains("hover_radius float = 6.0 px"));
        let rgb_schema = include_str!("../../../../../../settings/runtime/schemas/rgb.dip");
        assert!(rgb_schema.contains("stretch_sample_values int = 65536"));
        assert!(rgb_schema.contains("presets map : rgb_preset"));
    }

    #[test]
    fn spectrum_area_drag_and_resize_update_the_selection_without_repicking() {
        let (_workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        app.pane.spectrum.enabled = true;
        app.pane.spectrum.area = true;
        assert_eq!(
            wait_for_spectrum_availability(&mut ctx, &plot, &mut app),
            SpectrumAvailability::Supported
        );
        ctx.io_mut().add_mouse_pos_event([70.0, 70.0]);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_pos_event([220.0, 170.0]);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        let data = wait_for_spectrum_data(&mut ctx, &plot, &mut app);
        assert_eq!(data.bounds, [0, 2, 0, 3]);
        assert_eq!(data.curves[0].values, [Some(3.5), Some(9.5), Some(15.5)]);
        assert_eq!(data.curves[0].counts, [6, 6, 6]);

        let before = app
            .pane
            .spectrum
            .panel
            .expect("area selection opens bubble");
        ctx.io_mut()
            .add_mouse_pos_event([before[2] - 9.0, before[3] - 9.0]);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut().add_mouse_button_event(MouseButton::Left, true);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_pos_event([before[2] - 69.0, before[3] - 49.0]);
        render(&mut ctx, &plot, &mut app);
        ctx.io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut ctx, &plot, &mut app);
        let after = app.pane.spectrum.panel.unwrap();
        assert!(
            ((before[2] - before[0]) - (after[2] - after[0]) - 60.0).abs() <= 2.0,
            "before={before:?} after={after:?}"
        );
        assert!(
            ((before[3] - before[1]) - (after[3] - after[1]) - 40.0).abs() <= 2.0,
            "before={before:?} after={after:?}"
        );
        assert!(after[0] >= 20.0 && after[1] >= 20.0);
        assert!(after[2] <= 1100.0 && after[3] <= 700.0);
        assert!(Arc::ptr_eq(&data, app.pane.spectrum.data.as_ref().unwrap()));
        assert!(!app.pane.spectrum.job.is_busy());
    }

    #[test]
    fn spectrum_csv_export_resolves_relative_paths_and_refuses_overwrite() {
        let (workspace, mut app) = app();
        let mut ctx = context();
        let plot = PlotContext::create(&ctx);
        app.pane.spectrum.enabled = true;
        render(&mut ctx, &plot, &mut app);
        app.request_spectrum(SpectrumRequest {
            path: "/scene/data".into(),
            pick: SpectrumPick::Image([0, 2, 0, 3]),
            encoding: h5jive_data::ValueEncoding::Physical,
            max_bands: 3,
            max_cells: 6,
        });
        let _ = wait_for_spectrum_data(&mut ctx, &plot, &mut app);
        app.settings.figure_export_directory = workspace.path().to_path_buf();
        app.pane.spectrum.export_path = "relative-spectrum.csv".into();
        app.export_spectrum();
        for _ in 0..200 {
            app.poll_spectrum_jobs();
            if !app.pane.spectrum.export_job.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!app.pane.spectrum.export_job.is_busy());
        let path = workspace.path().join("relative-spectrum.csv");
        let csv = std::fs::read_to_string(&path).unwrap();
        assert!(csv.contains(
            "\"/scene/data\",1,450,3.5,6,\"\",physical,\"Rows 0..2, columns 0..3; 6 native pixels\""
        ));
        assert!(csv.contains("\"/scene/data\",3,850,15.5,6,\"\",physical"));

        app.export_spectrum();
        for _ in 0..200 {
            app.poll_spectrum_jobs();
            if !app.pane.spectrum.export_job.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!app.pane.spectrum.export_job.is_busy());
        assert!(app
            .session
            .notices
            .iter()
            .any(|notice| notice.kind == NoticeKind::Error
                && notice.message.contains("Could not export spectrum")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), csv);
        let remaining = std::fs::read_dir(workspace.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert_eq!(remaining.len(), 3);
        assert!(remaining
            .iter()
            .all(|name| !name.to_string_lossy().starts_with(".h5jive-spectrum")));

        app.pane.spectrum.export_path.clear();
        app.export_spectrum();
        assert!(app.session.notices.iter().any(|notice| {
            notice.kind == NoticeKind::Warning
                && notice.message == "Choose a spectrum CSV filename first"
        }));
        app.pane.spectrum.export_path = "relative-spectrum.txt".into();
        app.export_spectrum();
        assert!(app.session.notices.iter().any(|notice| {
            notice.kind == NoticeKind::Warning && notice.message == "Choose a .csv filename"
        }));
        assert!(!app.pane.spectrum.export_job.is_busy());
    }
}
