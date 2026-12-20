//! Globe satellite-swath loading, playback controls, and overlay rendering.
use super::super::super::*;
use super::super::geo_figure::GeoSource;
use h5jive_data::SatelliteSample;

const SATELLITE_TITLE: &str = "Satellite swath";
const SATELLITE_PANEL_MAX_WIDTH: f32 = 360.0;
const SATELLITE_PANEL_MIN_WIDTH: f32 = 100.0;
const SATELLITE_LINE_GAP: f32 = 1.0;
const SATELLITE_BLOCK_GAP: f32 = 4.0;

fn rect_contains(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[2] && point[1] >= rect[1] && point[1] <= rect[3]
}

/// True when the pointer is over the collapsed badge or expanded bubble from
/// the previous frame, so globe rotation and zoom stay out of the way.
pub(super) fn satellite_animation_captures_pointer(
    ui: &Ui,
    state: &SatelliteAnimationState,
) -> bool {
    let mouse = ui.io().mouse_pos();
    state
        .badge_rect
        .is_some_and(|rect| rect_contains(rect, mouse))
        || state
            .panel_rect
            .is_some_and(|rect| rect_contains(rect, mouse))
}

fn satellite_badge_geometry(
    ui: &Ui,
    figure_min: [f32; 2],
    figure_max: [f32; 2],
) -> Option<([f32; 2], [f32; 2])> {
    let text_size = ui.calc_text_size(SATELLITE_TITLE);
    let badge_size = [text_size[0] + 2.0 * PLOT_BADGE_PADDING, text_size[1] + 14.0];
    figure_badge_rect(
        figure_min,
        figure_max,
        badge_size,
        FigureBadgeCorner::BottomLeft,
    )
}

fn satellite_panel_width(figure_min: [f32; 2], figure_max: [f32; 2]) -> Option<f32> {
    let available = figure_max[0] - figure_min[0] - 2.0 * PLOT_BADGE_INSET;
    (available >= SATELLITE_PANEL_MIN_WIDTH).then(|| available.min(SATELLITE_PANEL_MAX_WIDTH))
}

fn wrap_panel_text(ui: &Ui, text: &str, width: f32) -> Vec<String> {
    wrap_plot_label(text.trim(), width.max(1.0), |line| {
        ui.calc_text_size(line)[0]
    })
}

fn panel_text_height(ui: &Ui, lines: &[String]) -> f32 {
    if lines.is_empty() {
        return 0.0;
    }
    lines.len() as f32 * ui.text_line_height()
        + lines.len().saturating_sub(1) as f32 * SATELLITE_LINE_GAP
}

#[derive(Clone, Copy)]
enum SatellitePanelTextColor {
    Text,
    Muted,
    Error,
}

struct SatellitePanelBlock {
    lines: Vec<String>,
    color: SatellitePanelTextColor,
    optional: bool,
}

impl SatellitePanelBlock {
    fn new(
        ui: &Ui,
        text: impl AsRef<str>,
        width: f32,
        color: SatellitePanelTextColor,
        optional: bool,
    ) -> Self {
        Self {
            lines: wrap_panel_text(ui, text.as_ref(), width),
            color,
            optional,
        }
    }
}

fn panel_block_color(palette: &Palette, color: SatellitePanelTextColor) -> [f32; 4] {
    match color {
        SatellitePanelTextColor::Text => palette.text,
        SatellitePanelTextColor::Muted => palette.muted,
        SatellitePanelTextColor::Error => palette.notice_error,
    }
}

fn satellite_contrast_colors(palette: &Palette, alpha: f32) -> ([f32; 4], [f32; 4]) {
    let mut casing = palette.background;
    casing[3] = (alpha + 0.12).clamp(0.0, 1.0);
    let mut core = palette.text;
    core[3] = alpha;
    (casing, core)
}

fn draw_contrasting_line(
    draw: &DrawListMut<'_>,
    from: [f32; 2],
    to: [f32; 2],
    palette: &Palette,
    alpha: f32,
    thickness: f32,
) {
    let (casing, core) = satellite_contrast_colors(palette, alpha);
    draw.add_line(from, to, casing)
        .thickness(thickness + 2.2)
        .build();
    draw.add_line(from, to, core).thickness(thickness).build();
}

fn satellite_icon_axes(
    previous: Option<[f32; 2]>,
    next: Option<[f32; 2]>,
    marker: [f32; 2],
) -> ([f32; 2], [f32; 2]) {
    let delta = match (previous, next) {
        (Some(previous), Some(next)) => [next[0] - previous[0], next[1] - previous[1]],
        (None, Some(next)) => [next[0] - marker[0], next[1] - marker[1]],
        (Some(previous), None) => [marker[0] - previous[0], marker[1] - previous[1]],
        (None, None) => [0.0, 0.0],
    };
    let length = delta[0].hypot(delta[1]);
    let along = if (0.5..=120.0).contains(&length) {
        [delta[0] / length, delta[1] / length]
    } else {
        [0.0, -1.0]
    };
    let across = [-along[1], along[0]];
    (along, across)
}

#[allow(clippy::too_many_arguments)]
fn draw_satellite_icon(
    draw: &DrawListMut<'_>,
    center: [f32; 2],
    radius: f32,
    along: [f32; 2],
    across: [f32; 2],
    casing: [f32; 4],
    contrast: [f32; 4],
) {
    let p = |x: f32, y: f32| {
        [
            center[0] + across[0] * x + along[0] * y,
            center[1] + across[1] * x + along[1] * y,
        ]
    };
    let quad = |x0: f32, y0: f32, x1: f32, y1: f32| [p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)];
    let fill_quad = |x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 4]| {
        let points = quad(x0, y0, x1, y1);
        draw.add_quad_filled(points[0], points[1], points[2], points[3], color);
    };
    let pad = (radius * 0.22).clamp(1.0, 2.4);
    let grid = (radius * 0.13).max(0.7);

    for (x0, x1) in [
        (-2.05 * radius, -0.95 * radius),
        (0.95 * radius, 2.05 * radius),
    ] {
        let y0 = -0.40 * radius;
        let y1 = 0.40 * radius;
        fill_quad(x0 - pad, y0 - pad, x1 + pad, y1 + pad, casing);
        fill_quad(x0, y0, x1, y1, contrast);
        let mid = (x0 + x1) * 0.5;
        draw.add_line(
            p(mid, y0 + 0.08 * radius),
            p(mid, y1 - 0.08 * radius),
            casing,
        )
        .thickness(grid)
        .build();
        draw.add_line(
            p(x0 + 0.10 * radius, 0.0),
            p(x1 - 0.10 * radius, 0.0),
            casing,
        )
        .thickness(grid)
        .build();
    }

    let bx0 = -0.64 * radius;
    let bx1 = 0.64 * radius;
    let by0 = -0.72 * radius;
    let by1 = 0.72 * radius;
    fill_quad(bx0 - pad, by0 - pad, bx1 + pad, by1 + pad, casing);
    fill_quad(bx0, by0, bx1, by1, contrast);
    draw.add_circle(p(0.0, 0.0), (radius * 0.20).max(0.9), casing)
        .filled(true)
        .build();

    let mast_end = by0 - 0.34 * radius;
    draw.add_line(p(0.0, by0), p(0.0, mast_end), casing)
        .thickness((radius * 0.26).max(1.0))
        .build();
    draw.add_line(p(0.0, by0), p(0.0, mast_end), contrast)
        .thickness((radius * 0.11).max(0.5))
        .build();
    let dish = p(0.0, mast_end - 0.20 * radius);
    draw.add_circle(dish, (radius * 0.44).max(1.5), casing)
        .filled(true)
        .build();
    draw.add_circle(dish, (radius * 0.30).max(1.0), contrast)
        .filled(true)
        .build();
    draw.add_circle(dish, (radius * 0.11).max(0.5), casing)
        .filled(true)
        .build();
}

#[derive(Clone)]
pub(super) struct SatellitePanelSnapshot {
    sample: SatelliteSample,
    time_label: String,
    coverage: Option<String>,
    sample_number: usize,
    sample_count: usize,
    valid_sample_count: usize,
    sampled: bool,
    altitude_units: Option<String>,
    angle_units: Option<String>,
}

fn format_quantity(value: f64, units: Option<&str>, decimals: usize) -> String {
    let value = if value.is_finite() && value.abs() >= 1000.0 {
        format!("{value:.0}")
    } else {
        format_value(value, decimals)
    };
    value_with_units(&value, units)
}

fn angle_pair(
    zenith: Option<f32>,
    azimuth: Option<f32>,
    units: Option<&str>,
    decimals: usize,
) -> Option<String> {
    let zenith = zenith.map(|value| format_quantity(f64::from(value), units, decimals));
    let azimuth = azimuth.map(|value| format_quantity(f64::from(value), units, decimals));
    match (zenith, azimuth) {
        (Some(zenith), Some(azimuth)) => Some(format!("{zenith} / {azimuth}")),
        (Some(zenith), None) => Some(format!("{zenith} / -")),
        (None, Some(azimuth)) => Some(format!("- / {azimuth}")),
        (None, None) => None,
    }
}

fn coverage_label(track: &SatelliteTrack) -> Option<String> {
    let start = track
        .coverage_start
        .as_deref()
        .map(satellite_coverage_label)
        .filter(|value| !value.is_empty());
    let end = track
        .coverage_end
        .as_deref()
        .map(satellite_coverage_label)
        .filter(|value| !value.is_empty());
    match (start, end) {
        (Some(start), Some(end)) => Some(format!("Coverage: {start} to {end}")),
        (Some(start), None) => Some(format!("Coverage start: {start}")),
        (None, Some(end)) => Some(format!("Coverage end: {end}")),
        (None, None) => track
            .time_reference
            .as_deref()
            .map(satellite_coverage_label)
            .map(|reference| format!("Time reference: {reference}")),
    }
}

pub(super) fn satellite_panel_snapshot(
    track: &SatelliteTrack,
    progress: f32,
) -> Option<SatellitePanelSnapshot> {
    let index = satellite_sample_index_at_progress(&track.samples, progress)?;
    let sample = track.samples[index].clone();
    let time_label = satellite_time_label(track, &sample);
    let coverage = coverage_label(track);
    Some(SatellitePanelSnapshot {
        sample,
        time_label,
        coverage,
        sample_number: index + 1,
        sample_count: track.samples.len(),
        valid_sample_count: track.valid_sample_count,
        sampled: track.sampled,
        altitude_units: track.altitude_units.clone(),
        angle_units: track.angle_units.clone(),
    })
}

fn satellite_readout_rows(
    snapshot: &SatellitePanelSnapshot,
    display_decimals: usize,
) -> Vec<(&'static str, String)> {
    let sample = &snapshot.sample;
    let mut rows = vec![
        ("Scanline", sample.scanline.to_string()),
        ("Pixel", sample.pixel.to_string()),
        ("Time", snapshot.time_label.clone()),
        (
            "Altitude",
            format_quantity(
                sample.altitude,
                snapshot.altitude_units.as_deref(),
                display_decimals,
            ),
        ),
        (
            "Sub-satellite",
            format!(
                "lat {:.3}°, lon {:.3}°",
                sample.subsatellite_latitude, sample.subsatellite_longitude
            ),
        ),
        (
            "Pixel position",
            format!(
                "lat {:.3}°, lon {:.3}°",
                sample.pixel_latitude, sample.pixel_longitude
            ),
        ),
    ];
    if let Some(scanner_angle) = sample.scanner_angle {
        rows.push((
            "Scanner angle",
            format_quantity(
                f64::from(scanner_angle),
                snapshot.angle_units.as_deref(),
                display_decimals,
            ),
        ));
    }
    if let Some(solar) = angle_pair(
        sample.solar_zenith_angle,
        sample.solar_azimuth_angle,
        snapshot.angle_units.as_deref(),
        display_decimals,
    ) {
        rows.push(("Solar zenith / azimuth", solar));
    }
    if let Some(satellite) = angle_pair(
        sample.satellite_zenith_angle,
        sample.satellite_azimuth_angle,
        snapshot.angle_units.as_deref(),
        display_decimals,
    ) {
        rows.push(("Satellite zenith / azimuth", satellite));
    }
    rows
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_satellite_overlay(
    draw: &dear_app::imgui::DrawListMut<'_>,
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
    track: &SatelliteTrack,
    progress: f32,
    settings: &Settings,
    palette: &Palette,
) {
    let Some(active_index) = satellite_sample_index_at_progress(&track.samples, progress) else {
        return;
    };
    let visual_radius =
        satellite_visual_orbit_radius(radius, settings.globe_satellite_radius_factor);
    let orbit_projection = GlobeProjection {
        center,
        radius: visual_radius,
        yaw,
        pitch,
    };
    let surface_projection = GlobeProjection {
        center,
        radius,
        yaw,
        pitch,
    };
    let sample = &track.samples[active_index];
    let marker =
        orbit_projection.project(sample.subsatellite_longitude, sample.subsatellite_latitude);
    let pixel = surface_projection.project(sample.pixel_longitude, sample.pixel_latitude);

    let window = (track.samples.len() / 16).clamp(4, 96);
    let start = active_index.saturating_sub(window);
    let end = (active_index + window + 1).min(track.samples.len());
    let step = ((end - start) / 64).max(1);
    let mut previous: Option<(GlobePoint, f32, f32)> = None;
    for index in (start..end).step_by(step) {
        let sample = &track.samples[index];
        let projected =
            orbit_projection.project(sample.subsatellite_longitude, sample.subsatellite_latitude);
        if let Some((previous_point, previous_longitude, previous_latitude)) = previous {
            let longitude_delta =
                ((sample.subsatellite_longitude - previous_longitude + 540.0) % 360.0) - 180.0;
            let latitude_delta = sample.subsatellite_latitude - previous_latitude;
            if longitude_delta.abs() < 30.0
                && latitude_delta.abs() < 30.0
                && projected.depth >= -0.20
                && previous_point.depth >= -0.20
            {
                let (alpha, thickness) = if projected.depth >= 0.0 && previous_point.depth >= 0.0 {
                    (0.82, 1.25)
                } else {
                    (0.38, 1.1)
                };
                draw_contrasting_line(
                    &draw,
                    previous_point.point,
                    projected.point,
                    palette,
                    alpha,
                    thickness,
                );
            }
        }
        previous = Some((
            projected,
            sample.subsatellite_longitude,
            sample.subsatellite_latitude,
        ));
    }

    if pixel.depth >= 0.0 && marker.depth >= -0.10 {
        draw_contrasting_line(&draw, marker.point, pixel.point, palette, 0.92, 1.4);
        let pixel_radius = (settings.map_point_radius + 2.0).max(4.0);
        let (pixel_casing, pixel_contrast) = satellite_contrast_colors(palette, 0.96);
        draw.add_circle(pixel.point, pixel_radius + 1.5, pixel_casing)
            .filled(true)
            .build();
        draw.add_circle(pixel.point, pixel_radius, pixel_contrast)
            .thickness(2.0)
            .build();
        draw.add_circle(pixel.point, (pixel_radius * 0.38).max(1.2), pixel_contrast)
            .filled(true)
            .build();
    }

    let marker_radius = settings.globe_satellite_marker_radius.max(2.0);
    let projected = |index: usize| {
        let sample = &track.samples[index];
        let point =
            orbit_projection.project(sample.subsatellite_longitude, sample.subsatellite_latitude);
        (point.depth >= -0.10).then_some(point.point)
    };
    let previous = active_index.checked_sub(1).and_then(projected);
    let next = (active_index + 1 < track.samples.len())
        .then(|| projected(active_index + 1))
        .flatten();
    let (along, across) = satellite_icon_axes(previous, next, marker.point);
    if marker.depth >= 0.0 {
        let (marker_casing, marker_contrast) = satellite_contrast_colors(palette, 0.96);
        let mut glow = marker_contrast;
        glow[3] = 0.14;
        draw.add_circle(marker.point, marker_radius * 2.6, glow)
            .filled(true)
            .build();
        draw_satellite_icon(
            &draw,
            marker.point,
            marker_radius,
            along,
            across,
            marker_casing,
            marker_contrast,
        );
    } else {
        let (back_casing, back_contrast) = satellite_contrast_colors(palette, 0.42);
        draw_satellite_icon(
            &draw,
            marker.point,
            marker_radius,
            along,
            across,
            back_casing,
            back_contrast,
        );
    }
}

impl App {
    pub(super) fn poll_satellite_animation(&mut self, source: Option<&GeoSource>) {
        let available = source
            .and_then(|source| source.geolocation.satellite.as_ref())
            .is_some();
        if !available {
            if self.pane.geo.satellite_animation.has_state() {
                self.pane.geo.satellite_animation.reset_all();
            }
            return;
        }
        if !self.pane.geo.satellite_animation.activated
            && !self.pane.geo.satellite_animation.panel_open
        {
            self.pane.geo.satellite_animation.last_tick = None;
            return;
        }
        let Some(source) = source else {
            return;
        };
        self.ensure_satellite_track(source);
        self.advance_satellite_playback();
    }

    fn ensure_satellite_track(&mut self, source: &GeoSource) {
        let Some(geometry) = source.geolocation.satellite.clone() else {
            return;
        };
        let file = source.selection.file;
        let key = SatelliteAnimationKey {
            file,
            revision: self.session.file_revisions[file],
            path: source.selection.path.clone(),
            geometry,
            max_samples: self.settings.globe_satellite_max_samples,
        };
        let file_path = self.session.file_paths[file].clone();
        let shape = source.shape.clone();
        let mut load_error = None;
        {
            let state = &mut self.pane.geo.satellite_animation;
            if state.key.as_ref() != Some(&key) {
                state.key = Some(key.clone());
                state.progress = 0.0;
                state.last_tick = None;
            }
            match request_cached_job(
                &mut state.cache,
                &mut state.job,
                key.clone(),
                true,
                "Satellite animation worker stopped unexpectedly",
            ) {
                CachedJobDecision::Start { .. } => {
                    let geometry = key.geometry.clone();
                    let max_samples = key.max_samples;
                    let generation = GenerationToken::capture(&state.generation);
                    state.job.start(key, move |job_cancelled| {
                        let cancelled = || job_cancelled() || generation.is_stale();
                        let file = open_dataset_reader(&file_path)?;
                        read_satellite_track(&file, &shape, &geometry, max_samples, &cancelled)
                            .map_err(|error| error.to_string())
                    });
                }
                CachedJobDecision::Finished { error: Some(error) } => {
                    load_error = Some(error);
                }
                CachedJobDecision::Cached
                | CachedJobDecision::Waiting { .. }
                | CachedJobDecision::Cancelled
                | CachedJobDecision::Finished { error: None } => {}
            }
        }
        if let Some(error) = load_error {
            self.session
                .notices
                .error(format!("Could not load satellite animation: {error}"));
        }
    }

    fn advance_satellite_playback(&mut self) {
        let duration = self
            .settings
            .globe_satellite_playback_duration
            .as_secs_f32()
            .max(0.1);
        let loop_playback = self.settings.globe_satellite_loop;
        let state = &mut self.pane.geo.satellite_animation;
        if !state.panel_open || !state.playing || state.track().is_none() {
            state.last_tick = None;
            return;
        }
        let now = Instant::now();
        let Some(last) = state.last_tick.replace(now) else {
            return;
        };
        let delta = now.saturating_duration_since(last).as_secs_f32();
        if !delta.is_finite() || delta <= 0.0 {
            return;
        }
        state.progress += delta / duration;
        if state.progress >= 1.0 {
            if loop_playback {
                state.progress = state.progress.fract();
            } else {
                state.progress = 1.0;
                state.playing = false;
                state.last_tick = None;
            }
        }
    }

    pub(super) fn draw_satellite_animation_bubble(
        &mut self,
        ui: &Ui,
        source: &GeoSource,
        figure_min: [f32; 2],
        figure_max: [f32; 2],
        exporting: bool,
    ) {
        if exporting {
            self.pane.geo.satellite_animation.clear_rects();
            return;
        }
        let palette = self.settings.palette.clone();
        let tutorial_tips = self.settings.tutorial_tips;
        let decimals = self.settings.display_decimals;
        let radius_factor = self.settings.globe_satellite_radius_factor;
        let mut loop_enabled = self.settings.globe_satellite_loop;
        let mut retry = false;
        let mut loop_edit = None;
        {
            let state = &mut self.pane.geo.satellite_animation;
            let Some((badge_min, badge_max)) = satellite_badge_geometry(ui, figure_min, figure_max)
            else {
                state.clear_rects();
                return;
            };
            if !state.panel_open {
                let badge_rect = [badge_min[0], badge_min[1], badge_max[0], badge_max[1]];
                state.badge_rect = Some(badge_rect);
                state.panel_rect = None;
                let draw = ui.get_window_draw_list();
                draw_figure_badge_surface(&draw, &palette, badge_min, badge_max);
                draw.add_text(
                    [badge_min[0] + PLOT_BADGE_PADDING, badge_min[1] + 7.0],
                    palette.accent,
                    SATELLITE_TITLE,
                );
                let restore_cursor = ui.cursor_screen_pos();
                ui.set_cursor_screen_pos(badge_min);
                let clicked = ui.invisible_button(
                    "##globe_satellite_badge",
                    [badge_max[0] - badge_min[0], badge_max[1] - badge_min[1]],
                );
                if ui.is_item_hovered() {
                    ui.set_mouse_cursor(Some(MouseCursor::Hand));
                }
                item_tip(
                    ui,
                    tutorial_tips,
                    "Open satellite swath animation",
                    "Play the swath over time and inspect stored scanlines, pixels, altitude, positions, and viewing angles. The marker uses a compressed illustrative orbit distance.",
                );
                ui.set_cursor_screen_pos(restore_cursor);
                ui.dummy([0.0, 0.0]);
                if clicked {
                    state.job.reset();
                    state.panel_open = true;
                    state.activated = true;
                    state.playing = true;
                    state.progress = 0.0;
                    state.last_tick = Some(Instant::now());
                }
                return;
            }

            let Some(panel_width) = satellite_panel_width(figure_min, figure_max) else {
                state.clear_rects();
                return;
            };
            let pad = DIALOG_PADDING;
            let body_width = (panel_width - 2.0 * pad[0]).max(1.0);
            let line_height = ui.text_line_height();
            let frame_height = ui.frame_height();
            let close_width =
                (ui.calc_text_size("Close")[0] + 2.0 * CONTROL_FRAME_PADDING[0]).max(44.0);
            let title =
                if ui.calc_text_size(SATELLITE_TITLE)[0] + close_width + PANEL_GAP <= body_width {
                    SATELLITE_TITLE
                } else {
                    ""
                };

            let snapshot = state
                .track()
                .and_then(|track| satellite_panel_snapshot(track, state.progress));
            let busy = state.job.is_busy();
            let mut blocks = Vec::new();
            let mut has_controls = false;
            let mut has_retry = false;
            let mut play_label = "Play##globe_satellite_play";
            if let Some(snapshot) = snapshot.as_ref() {
                has_controls = true;
                play_label = if state.playing {
                    "Pause##globe_satellite_play"
                } else {
                    "Play##globe_satellite_play"
                };
                let sample_tag = if snapshot.sampled {
                    format!(
                        "{}/{} sampled from {}",
                        snapshot.sample_number, snapshot.sample_count, snapshot.valid_sample_count
                    )
                } else {
                    format!("{}/{}", snapshot.sample_number, snapshot.sample_count)
                };
                blocks.push(SatellitePanelBlock::new(
                    ui,
                    format!("{} · Sample {}", snapshot.time_label, sample_tag),
                    body_width,
                    SatellitePanelTextColor::Text,
                    false,
                ));
                if let Some(coverage) = snapshot.coverage.as_deref() {
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        coverage,
                        body_width,
                        SatellitePanelTextColor::Muted,
                        true,
                    ));
                }
                let rows = satellite_readout_rows(snapshot, decimals);
                let row = |label: &str| {
                    rows.iter()
                        .find(|(name, _)| *name == label)
                        .map(|(_, value)| value.as_str())
                        .unwrap_or("")
                };
                blocks.push(SatellitePanelBlock::new(
                    ui,
                    format!("Scanline {} · Pixel {}", row("Scanline"), row("Pixel")),
                    body_width,
                    SatellitePanelTextColor::Text,
                    false,
                ));
                for (label, value) in &rows {
                    if matches!(*label, "Scanline" | "Pixel" | "Time") {
                        continue;
                    }
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        format!("{label}: {value}"),
                        body_width,
                        SatellitePanelTextColor::Text,
                        false,
                    ));
                }
                blocks.push(SatellitePanelBlock::new(
                    ui,
                    format!("Orbit radius {:.2}× (illustrative)", radius_factor),
                    body_width,
                    SatellitePanelTextColor::Muted,
                    true,
                ));
            } else if busy {
                blocks.push(SatellitePanelBlock::new(
                    ui,
                    "Loading satellite swath samples...",
                    body_width,
                    SatellitePanelTextColor::Muted,
                    false,
                ));
            } else {
                has_retry = true;
                let error = state
                    .cache
                    .as_ref()
                    .and_then(|(_, result)| result.as_ref().err())
                    .cloned();
                if let Some(error) = error {
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        format!("Satellite animation unavailable: {error}"),
                        body_width,
                        SatellitePanelTextColor::Error,
                        false,
                    ));
                } else if state
                    .key
                    .as_ref()
                    .is_some_and(|key| state.job.is_cancelled_for(key))
                {
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        "Satellite swath loading was cancelled.",
                        body_width,
                        SatellitePanelTextColor::Muted,
                        false,
                    ));
                } else {
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        "Preparing satellite animation...",
                        body_width,
                        SatellitePanelTextColor::Muted,
                        false,
                    ));
                }
            }

            let available_height =
                (figure_max[1] - figure_min[1] - 2.0 * PLOT_BADGE_INSET).max(0.0);
            let fixed_without_blocks = 2.0 * pad[1]
                + frame_height
                + if has_controls {
                    2.0 * SATELLITE_BLOCK_GAP + 2.0 * frame_height
                } else {
                    0.0
                }
                + if has_retry {
                    SATELLITE_BLOCK_GAP + frame_height
                } else {
                    0.0
                };
            let mut block_layout: Vec<(SatellitePanelBlock, f32)> = blocks
                .into_iter()
                .map(|block| {
                    let height = panel_text_height(ui, &block.lines);
                    (block, height)
                })
                .collect();
            let blocks_height = |items: &[(SatellitePanelBlock, f32)]| -> f32 {
                if items.is_empty() {
                    0.0
                } else {
                    SATELLITE_BLOCK_GAP
                        + items.iter().map(|(_, height)| *height).sum::<f32>()
                        + items.len().saturating_sub(1) as f32 * SATELLITE_BLOCK_GAP
                }
            };
            while !block_layout.is_empty()
                && fixed_without_blocks + blocks_height(&block_layout) > available_height
            {
                if let Some(index) = block_layout.iter().rposition(|(block, _)| block.optional) {
                    block_layout.remove(index);
                } else {
                    block_layout.pop();
                }
            }
            let panel_height = fixed_without_blocks + blocks_height(&block_layout);
            if panel_height > available_height {
                state.clear_rects();
                return;
            }

            let panel_left = figure_min[0] + PLOT_BADGE_INSET;
            let panel_right = panel_left + panel_width;
            let panel_bottom = figure_max[1] - PLOT_BADGE_INSET;
            let panel_top = panel_bottom - panel_height;
            state.panel_rect = Some([panel_left, panel_top, panel_right, panel_bottom]);
            state.badge_rect = None;

            let draw = ui.get_window_draw_list();
            let mut background = palette.panel;
            background[3] = 0.96;
            draw_control_surface(
                &draw,
                [panel_left, panel_top],
                [panel_right, panel_bottom],
                background,
                palette.border,
                PLOT_BADGE_ROUNDING,
            );

            let restore_cursor = ui.cursor_screen_pos();
            let mut y = panel_top + pad[1];
            draw.add_text(
                [panel_left + pad[0], y + (frame_height - line_height) * 0.5],
                palette.accent,
                title,
            );
            ui.set_cursor_screen_pos([panel_right - pad[0] - close_width, y]);
            let close_clicked = draw_dialog_button(
                ui,
                "Close##globe_satellite_close",
                [close_width, frame_height],
            );
            y += frame_height;

            let mut play_toggle = false;
            let mut restart = false;
            let mut progress_edit = None;
            if has_controls {
                y += SATELLITE_BLOCK_GAP;
                ui.set_cursor_screen_pos([panel_left + pad[0], y]);
                if draw_dialog_button(ui, play_label, [0.0, 0.0]) {
                    play_toggle = true;
                }
                ui.same_line_with_spacing(0.0, PANEL_GAP);
                if draw_dialog_button(ui, "Restart##globe_satellite_restart", [0.0, 0.0]) {
                    restart = true;
                }
                ui.same_line_with_spacing(0.0, PANEL_GAP);
                if ui.checkbox("Loop##globe_satellite_loop", &mut loop_enabled) {
                    loop_edit = Some(loop_enabled);
                }
                item_tip(
                    ui,
                    tutorial_tips,
                    "Loop satellite playback",
                    "Restart the swath from the beginning when playback reaches the end. When unchecked, playback stops at the end. Saved in settings/user/overrides.dip.",
                );
                y += frame_height + SATELLITE_BLOCK_GAP;
                ui.set_cursor_screen_pos([panel_left + pad[0], y]);
                ui.set_next_item_width(body_width);
                let mut percent = state.progress * 100.0;
                if ui
                    .slider_config("##globe_satellite_progress", 0.0, 100.0)
                    .build(&mut percent)
                {
                    progress_edit = Some(percent / 100.0);
                }
                item_tip(
                    ui,
                    tutorial_tips,
                    "Scrub through the stored swath",
                    "Dragging pauses playback so you can inspect one stored scanline and pixel.",
                );
                y += frame_height;
            }
            for (block, height) in &block_layout {
                y += SATELLITE_BLOCK_GAP;
                let color = panel_block_color(&palette, block.color);
                let mut line_y = y;
                for line in &block.lines {
                    draw.add_text([panel_left + pad[0], line_y], color, line);
                    line_y += line_height + SATELLITE_LINE_GAP;
                }
                y += *height;
            }
            if has_retry {
                y += SATELLITE_BLOCK_GAP;
                ui.set_cursor_screen_pos([panel_left + pad[0], y]);
                if draw_dialog_button(ui, "Retry##globe_satellite_retry", [0.0, 0.0]) {
                    retry = true;
                }
            }
            ui.set_cursor_screen_pos(restore_cursor);
            ui.dummy([0.0, 0.0]);

            if let Some(progress) = progress_edit {
                state.progress = progress.clamp(0.0, 1.0);
                state.playing = false;
                state.last_tick = None;
            }
            if play_toggle {
                if !state.playing && state.progress >= 1.0 {
                    state.progress = 0.0;
                }
                state.playing = !state.playing;
                state.last_tick = state.playing.then(Instant::now);
            }
            if restart {
                state.progress = 0.0;
                state.playing = true;
                state.last_tick = Some(Instant::now());
            }
            if close_clicked {
                state.close_panel();
            }
        }
        if retry {
            let state = &mut self.pane.geo.satellite_animation;
            state.job.reset();
            state.cache = None;
            self.ensure_satellite_track(source);
        }
        if let Some(enabled) = loop_edit {
            if let Err(error) = self.settings.set_globe_satellite_loop(enabled) {
                self.settings.globe_satellite_loop = enabled;
                self.session
                    .notices
                    .error(format!("Could not save satellite loop setting: {error}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context, MouseButton};

    fn track() -> SatelliteTrack {
        SatelliteTrack {
            samples: vec![SatelliteSample {
                scanline: 312,
                pixel: 30,
                time_seconds: 36809.7,
                source_time: 36809.7,
                pixel_latitude: 5.0,
                pixel_longitude: 10.0,
                subsatellite_latitude: 4.0,
                subsatellite_longitude: 9.0,
                altitude: 829_422.0,
                scanner_angle: Some(25.5),
                solar_zenith_angle: Some(68.25),
                solar_azimuth_angle: Some(171.5),
                satellite_zenith_angle: Some(34.5),
                satellite_azimuth_angle: Some(202.25),
            }],
            valid_sample_count: 1,
            sampled: false,
            time_reference: Some("2013-01-06T00:00:00.000Z".into()),
            coverage_start: Some("2013-01-06T10:13:29.000Z".into()),
            coverage_end: Some("2013-01-06T10:23:29.000Z".into()),
            altitude_units: Some("m".into()),
            time_units: Some("s".into()),
            angle_units: Some("degree".into()),
        }
    }

    fn test_app() -> App {
        let settings = Settings::load().unwrap();
        App {
            session: SessionState::new(vec![], &[], None),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, ViewMode::Globe),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        }
    }

    fn test_source() -> GeoSource {
        GeoSource {
            rgb: false,
            selection: Selection {
                file: 0,
                path: "/radiance".into(),
            },
            shape: vec![2, 2],
            geolocation: Geolocation {
                latitude: "lat".into(),
                longitude: "lon".into(),
                latitude_bounds: None,
                longitude_bounds: None,
                projected: None,
                scan_direction: None,
                satellite: Some(SatelliteGeometry {
                    pixel_latitude: "lat".into(),
                    pixel_longitude: "lon".into(),
                    delta_time: "delta_time".into(),
                    subsatellite_latitude: "sub_lat".into(),
                    subsatellite_longitude: "sub_lon".into(),
                    altitude: "altitude".into(),
                    scanner_angle: None,
                    solar_zenith_angle: None,
                    solar_azimuth_angle: None,
                    satellite_zenith_angle: None,
                    satellite_azimuth_angle: None,
                    angle_sample_index: 0,
                    time_reference_attribute: None,
                    coverage_start_attribute: None,
                    coverage_end_attribute: None,
                }),
                deduce_bounds: false,
                default_time: 0,
            },
            latitude_unit: Some("°".into()),
            longitude_unit: Some("°".into()),
            has_pixel_bounds: false,
            slice_axis_name: String::new(),
            pinned_axis_name: String::new(),
            slice_axis_tip: String::new(),
            pinned_axis_tip: String::new(),
        }
    }

    #[test]
    fn globe_interaction_does_not_close_the_paused_satellite_panel() {
        let mut app = test_app();
        let source = test_source();
        let geometry = source.geolocation.satellite.clone().unwrap();
        let key = SatelliteAnimationKey {
            file: 0,
            revision: 0,
            path: source.selection.path.clone(),
            geometry,
            max_samples: 100,
        };
        {
            let state = &mut app.pane.geo.satellite_animation;
            state.key = Some(key.clone());
            state.cache = Some((key, Ok(track())));
            state.panel_open = true;
            state.activated = true;
            state.playing = false;
        }

        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([900.0, 650.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();

        let render = |context: &mut Context, app: &mut App| {
            let canvas_state = {
                let ui = context.frame();
                let _style = apply_gui_style(&ui, &app.settings);
                let mut canvas_state = (false, false);
                ui.window("Globe interaction")
                    .position([0.0, 0.0], Condition::Always)
                    .size([900.0, 650.0], Condition::Always)
                    .flags(WindowFlags::NO_TITLE_BAR)
                    .build(|| {
                        ui.invisible_button("##globe_test_canvas", [900.0, 650.0]);
                        canvas_state = (ui.is_item_active(), ui.is_item_hovered());
                        app.draw_satellite_animation_bubble(
                            &ui,
                            &source,
                            [0.0, 0.0],
                            [900.0, 650.0],
                            false,
                        );
                    });
                canvas_state
            };
            context.end_frame();
            canvas_state
        };

        render(&mut context, &mut app);
        context.io_mut().add_mouse_pos_event([100.0, 100.0]);
        let (_, hovered) = render(&mut context, &mut app);
        assert!(hovered);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert!(render(&mut context, &mut app).0);
        assert!(app.pane.geo.satellite_animation.panel_open);
        context.io_mut().add_mouse_pos_event([140.0, 130.0]);
        assert!(render(&mut context, &mut app).0);
        assert!(app.pane.geo.satellite_animation.panel_open);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut context, &mut app);
        assert!(app.pane.geo.satellite_animation.panel_open);
    }

    fn cached_app(source: &GeoSource) -> App {
        let mut app = test_app();
        let geometry = source.geolocation.satellite.clone().unwrap();
        let key = SatelliteAnimationKey {
            file: 0,
            revision: 0,
            path: source.selection.path.clone(),
            geometry,
            max_samples: 100,
        };
        let state = &mut app.pane.geo.satellite_animation;
        state.key = Some(key.clone());
        state.cache = Some((key, Ok(track())));
        app
    }

    fn finish_satellite_playback(app: &mut App) {
        app.settings.globe_satellite_playback_duration = Duration::from_secs(1);
        {
            let state = &mut app.pane.geo.satellite_animation;
            state.panel_open = true;
            state.activated = true;
            state.playing = true;
            state.progress = 0.0;
            state.last_tick = Some(Instant::now() - Duration::from_millis(2250));
        }
        app.advance_satellite_playback();
    }

    #[test]
    fn satellite_playback_stops_at_the_end_without_looping() {
        let source = test_source();
        let mut app = cached_app(&source);
        app.settings.globe_satellite_loop = false;
        finish_satellite_playback(&mut app);
        let state = &app.pane.geo.satellite_animation;
        assert_eq!(state.progress, 1.0);
        assert!(!state.playing);
        assert!(state.last_tick.is_none());
    }

    #[test]
    fn satellite_playback_loops_when_enabled() {
        let source = test_source();
        let mut app = cached_app(&source);
        app.settings.globe_satellite_loop = true;
        finish_satellite_playback(&mut app);
        let state = &app.pane.geo.satellite_animation;
        assert!(state.playing);
        assert!(state.progress > 0.0 && state.progress < 1.0);
        assert!(state.last_tick.is_some());
    }

    fn test_context(display: [f32; 2]) -> Context {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size(display);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        context
    }

    #[test]
    fn satellite_badge_click_expands_compact_panel() {
        let source = test_source();
        let mut app = cached_app(&source);
        let mut context = test_context([900.0, 650.0]);
        let badge_text_width = std::cell::Cell::new(0.0_f32);
        let render = |context: &mut Context, app: &mut App| {
            {
                let ui = context.frame();
                let _style = apply_gui_style(&ui, &app.settings);
                ui.window("Satellite bubble")
                    .position([0.0, 0.0], Condition::Always)
                    .size([900.0, 650.0], Condition::Always)
                    .flags(WindowFlags::NO_TITLE_BAR)
                    .build(|| {
                        badge_text_width.set(ui.calc_text_size(SATELLITE_TITLE)[0]);
                        app.draw_satellite_animation_bubble(
                            &ui,
                            &source,
                            [0.0, 0.0],
                            [900.0, 650.0],
                            false,
                        );
                    });
            }
            context.end_frame();
        };

        render(&mut context, &mut app);
        let badge = app
            .pane
            .geo
            .satellite_animation
            .badge_rect
            .expect("collapsed satellite badge");
        assert_eq!(badge[0], PLOT_BADGE_INSET);
        assert_eq!(badge[3], 650.0 - PLOT_BADGE_INSET);
        assert_eq!(SATELLITE_TITLE, "Satellite swath");
        assert!(
            (badge[2] - badge[0] - (badge_text_width.get() + 2.0 * PLOT_BADGE_PADDING)).abs() < 0.5
        );
        assert!(badge[2] - badge[0] < 160.0);
        let center = [(badge[0] + badge[2]) * 0.5, (badge[1] + badge[3]) * 0.5];

        context.io_mut().add_mouse_pos_event(center);
        render(&mut context, &mut app);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        render(&mut context, &mut app);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        render(&mut context, &mut app);
        assert!(app.pane.geo.satellite_animation.panel_open);
        assert!(app.pane.geo.satellite_animation.playing);
        render(&mut context, &mut app);

        let panel = app
            .pane
            .geo
            .satellite_animation
            .panel_rect
            .expect("expanded satellite panel");
        assert!(app.pane.geo.satellite_animation.badge_rect.is_none());
        assert_eq!(panel[0], PLOT_BADGE_INSET);
        assert_eq!(panel[3], 650.0 - PLOT_BADGE_INSET);
        assert!(panel[2] - panel[0] <= SATELLITE_PANEL_MAX_WIDTH);
        assert!(panel[2] <= 900.0 - PLOT_BADGE_INSET + 0.5);
        assert!(panel[1] >= PLOT_BADGE_INSET);
    }

    #[test]
    fn satellite_panel_fits_small_figure() {
        let mut app = cached_app(&test_source());
        let source = test_source();
        app.pane.geo.satellite_animation.panel_open = true;
        app.pane.geo.satellite_animation.activated = true;
        let mut context = test_context([320.0, 240.0]);
        {
            let ui = context.frame();
            let _style = apply_gui_style(&ui, &app.settings);
            ui.window("Small satellite bubble")
                .position([0.0, 0.0], Condition::Always)
                .size([320.0, 240.0], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    app.draw_satellite_animation_bubble(
                        &ui,
                        &source,
                        [0.0, 0.0],
                        [320.0, 240.0],
                        false,
                    );
                });
        }
        context.end_frame();
        let panel = app
            .pane
            .geo
            .satellite_animation
            .panel_rect
            .expect("small figure satellite panel");
        assert!(panel[0] >= PLOT_BADGE_INSET);
        assert!(panel[1] >= PLOT_BADGE_INSET);
        assert!(panel[2] <= 320.0 - PLOT_BADGE_INSET + 0.5);
        assert!(panel[3] <= 240.0 - PLOT_BADGE_INSET + 0.5);
        assert!(panel[2] - panel[0] <= 320.0 - 2.0 * PLOT_BADGE_INSET + 0.5);
        assert!(panel[3] - panel[1] <= 240.0 - 2.0 * PLOT_BADGE_INSET + 0.5);
    }

    #[test]
    fn satellite_pointer_capture_stays_on_badge_and_panel() {
        let state = SatelliteAnimationState {
            badge_rect: Some([10.0, 20.0, 110.0, 50.0]),
            panel_rect: Some([10.0, 100.0, 220.0, 300.0]),
            ..SatelliteAnimationState::default()
        };
        let mut context = test_context([800.0, 600.0]);
        let check = |context: &mut Context, point: [f32; 2]| {
            context.io_mut().add_mouse_pos_event(point);
            let ui = context.frame();
            let captured = satellite_animation_captures_pointer(&ui, &state);
            context.end_frame();
            captured
        };
        assert!(check(&mut context, [50.0, 30.0]));
        assert!(check(&mut context, [100.0, 200.0]));
        assert!(!check(&mut context, [300.0, 350.0]));
    }

    #[test]
    fn satellite_readout_uses_real_values_and_declared_units() {
        let track = track();
        let snapshot = satellite_panel_snapshot(&track, 0.0).unwrap();
        let rows = satellite_readout_rows(&snapshot, 2);
        let row = |label: &str| {
            rows.iter()
                .find(|(name, _)| *name == label)
                .map(|(_, value)| value.as_str())
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        assert_eq!(row("Scanline"), "312");
        assert_eq!(row("Pixel"), "30");
        assert_eq!(row("Time"), "2013-01-06 10:13:29.7 UTC");
        assert_eq!(row("Altitude"), "829422 m");
        assert_eq!(row("Sub-satellite"), "lat 4.000°, lon 9.000°");
        assert_eq!(row("Pixel position"), "lat 5.000°, lon 10.000°");
        assert_eq!(row("Scanner angle"), "25.5 degree");
        assert_eq!(row("Solar zenith / azimuth"), "68.25 degree / 171.5 degree");
        assert_eq!(
            row("Satellite zenith / azimuth"),
            "34.5 degree / 202.25 degree"
        );
    }

    #[test]
    fn satellite_readout_omits_unity_units() {
        let mut track = track();
        track.altitude_units = Some("1".into());
        track.angle_units = Some("1".into());
        let snapshot = satellite_panel_snapshot(&track, 0.0).unwrap();
        let rows = satellite_readout_rows(&snapshot, 2);
        let altitude = rows
            .iter()
            .find(|(label, _)| *label == "Altitude")
            .unwrap()
            .1
            .clone();
        let scanner = rows
            .iter()
            .find(|(label, _)| *label == "Scanner angle")
            .unwrap()
            .1
            .clone();
        assert_eq!(altitude, "829422");
        assert_eq!(scanner, "25.5");
        assert!(rows.iter().all(|(_, value)| !value.ends_with(" 1")));
    }

    #[test]
    fn satellite_overlay_uses_contrasting_icon_and_swath_label() {
        assert_eq!(SATELLITE_TITLE, "Satellite swath");
        let (along, across) =
            satellite_icon_axes(Some([0.0, 10.0]), Some([12.0, 10.0]), [6.0, 10.0]);
        assert!((along[0] - 1.0).abs() < 1e-5);
        assert!(along[1].abs() < 1e-5);
        assert!(along[0] * across[0] + along[1] * across[1] < 1e-5);
        assert!((across[0].hypot(across[1]) - 1.0).abs() < 1e-5);
        let (fallback_along, fallback_across) = satellite_icon_axes(None, None, [4.0, 2.0]);
        assert_eq!(fallback_along, [0.0, -1.0]);
        assert_eq!(fallback_across, [1.0, 0.0]);

        let settings = Settings::load().unwrap();
        let luminance = |color: [f32; 4]| {
            let linear = |channel: f32| {
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
        };
        for profile in &settings.profiles {
            let (casing, core) = satellite_contrast_colors(&profile.palette, 0.9);
            assert!(
                (luminance(casing) - luminance(core)).abs() > 0.5,
                "{} satellite overlay lacks dark/light contrast",
                profile.name
            );
        }
    }
}
