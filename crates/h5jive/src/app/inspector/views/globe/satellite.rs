//! Globe satellite-swath loading, playback controls, and overlay rendering.
use super::super::super::*;
use super::super::geo_figure::GeoSource;
use h5jive_data::SatelliteSample;

const SATELLITE_TITLE: &str = "Satellite swath";
const SATELLITE_PANEL_MAX_WIDTH: f32 = 360.0;
const SATELLITE_PANEL_MIN_WIDTH: f32 = 100.0;
const SATELLITE_LINE_GAP: f32 = 1.0;
const SATELLITE_BLOCK_GAP: f32 = 4.0;
// Includes the small Sun's rays, satellite panels, casing, and antialiasing.
const SATELLITE_DIAGRAM_ICON_EXTENT: f32 = 12.0;

fn satellite_inspection_indices(
    scanline: &str,
    pixel: &str,
    shape: &[usize],
) -> Result<(usize, usize), String> {
    let (rows, columns) =
        h5jive_data::satellite_spatial_dimensions(shape).ok_or("Unsupported spatial dimensions")?;
    let scanline = scanline
        .trim()
        .parse::<usize>()
        .map_err(|_| "Enter a nonnegative scanline index")?;
    let pixel = pixel
        .trim()
        .parse::<usize>()
        .map_err(|_| "Enter a nonnegative pixel index")?;
    if scanline >= rows || pixel >= columns {
        return Err(format!(
            "Use scanlines 0..{} and pixels 0..{}",
            rows.saturating_sub(1),
            columns.saturating_sub(1)
        ));
    }
    Ok((scanline, pixel))
}

fn request_satellite_inspection(
    state: &mut SatelliteAnimationState,
    scanline: usize,
    pixel: usize,
) {
    if let Some(source) = state.key.clone() {
        state.playing = false;
        state.last_tick = None;
        state.inspection_inputs_dirty = true;
        state.scanline_input = scanline.to_string();
        state.pixel_input = pixel.to_string();
        let key = SatelliteInspectionKey {
            source,
            scanline,
            pixel,
        };
        if state
            .inspection_cache
            .as_ref()
            .is_some_and(|(cached, result)| cached == &key && result.is_err())
        {
            state.inspection_cache = None;
        }
        state.inspection_key = Some(key);
        state.inspection_active = false;
        state.inspection_job.reset();
    }
}

fn draw_sun_symbol(
    draw: &DrawListMut<'_>,
    point: [f32; 2],
    radius: f32,
    palette: &Palette,
    alpha: f32,
) {
    let (casing, core) = satellite_contrast_colors(palette, alpha);
    draw.add_circle(point, radius + 1.5, casing)
        .filled(true)
        .build();
    draw.add_circle(point, radius, core).thickness(1.7).build();
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.;
        let (s, c) = a.sin_cos();
        draw_contrasting_line(
            draw,
            [point[0] + c * (radius + 3.), point[1] + s * (radius + 3.)],
            [point[0] + c * (radius + 6.), point[1] + s * (radius + 6.)],
            palette,
            alpha,
            1.3,
        );
    }
}

fn draw_satellite_sun_vector(
    draw: &DrawListMut<'_>,
    projection: GlobeProjection,
    track: &SatelliteTrack,
    sample: &SatelliteSample,
    settings: &Settings,
    palette: &Palette,
) {
    if !settings.globe_satellite_sun_enabled {
        return;
    }
    let anchor = projection.project(sample.pixel_longitude, sample.pixel_latitude);
    if anchor.depth < 0. {
        return;
    }
    let Some(sun) = satellite_sun_direction(track, sample) else {
        return;
    };
    let (sl, cl) = f64::from(sample.pixel_longitude).to_radians().sin_cos();
    let (sp, cp) = f64::from(sample.pixel_latitude).to_radians().sin_cos();
    let ground = [cp * sl, sp, cp * cl];
    let scale = f64::from(settings.globe_satellite_sun_vector_length / projection.radius.max(1.));
    let tip =
        projection.project_cartesian(std::array::from_fn(|i| ground[i] + scale * sun.vector[i]));
    let alpha = if sun.above_horizon { 0.96 } else { 0.6 };
    if sun.above_horizon {
        draw_contrasting_line(draw, anchor.point, tip.point, palette, alpha, 1.5);
    } else {
        for i in (0..12).step_by(2) {
            let point = |t: f32| {
                [
                    anchor.point[0] + (tip.point[0] - anchor.point[0]) * t,
                    anchor.point[1] + (tip.point[1] - anchor.point[1]) * t,
                ]
            };
            draw_contrasting_line(
                draw,
                point(i as f32 / 12.),
                point((i + 1) as f32 / 12.),
                palette,
                alpha,
                1.5,
            );
        }
    }
    let delta = [
        tip.point[0] - anchor.point[0],
        tip.point[1] - anchor.point[1],
    ];
    let length = delta[0].hypot(delta[1]);
    if length > 4. {
        let d = [delta[0] / length, delta[1] / length];
        for sign in [-1., 1.] {
            draw_contrasting_line(
                draw,
                tip.point,
                [
                    tip.point[0] - 8. * d[0] + sign * 4. * d[1],
                    tip.point[1] - 8. * d[1] - sign * 4. * d[0],
                ],
                palette,
                alpha,
                1.5,
            );
        }
    }
    draw_sun_symbol(
        draw,
        tip.point,
        settings.globe_satellite_sun_symbol_radius,
        palette,
        alpha,
    );
    let text = if sun.above_horizon {
        "Sun"
    } else {
        "Sun below horizon"
    };
    draw.add_text(
        [
            tip.point[0] + settings.globe_satellite_sun_symbol_radius + 7.,
            tip.point[1] - 6.,
        ],
        palette.text,
        text,
    );
}

fn draw_geometry_arrow(
    draw: &DrawListMut<'_>,
    from: [f32; 2],
    to: [f32; 2],
    palette: &Palette,
    alpha: f32,
) {
    draw_contrasting_line(draw, from, to, palette, alpha, 1.3);
    let delta = [to[0] - from[0], to[1] - from[1]];
    let length = delta[0].hypot(delta[1]);
    if length > 3. {
        let d = [delta[0] / length, delta[1] / length];
        for sign in [-1., 1.] {
            draw_contrasting_line(
                draw,
                to,
                [
                    to[0] - 6. * d[0] + sign * 3. * d[1],
                    to[1] - 6. * d[1] - sign * 3. * d[0],
                ],
                palette,
                alpha,
                1.3,
            );
        }
    }
}

fn draw_geometry_arc(
    draw: &DrawListMut<'_>,
    center: [f32; 2],
    radius: f32,
    angle: f64,
    palette: &Palette,
) {
    let mut previous = [center[0], center[1] - radius];
    for i in 1..=16 {
        let a = angle * i as f64 / 16.;
        let point = [
            center[0] + radius * a.sin() as f32,
            center[1] - radius * a.cos() as f32,
        ];
        draw_contrasting_line(draw, previous, point, palette, 0.65, 1.);
        previous = point;
    }
}

fn draw_satellite_geometry_diagram(
    draw: &DrawListMut<'_>,
    snapshot: &SatellitePanelSnapshot,
    origin: [f32; 2],
    size: [f32; 2],
    line_height: f32,
    palette: &Palette,
) {
    let _clip = draw.push_clip_rect(origin, [origin[0] + size[0], origin[1] + size[1]], true);
    let angles = snapshot.diagram;
    let compass_width = (size[0] * 0.29).clamp(64., 100.);
    let side_width = size[0] - compass_width;
    let ground = [origin[0] + side_width * 0.46, origin[1] + size[1] * 0.70];
    let caption_y = origin[1] + line_height + SATELLITE_BLOCK_GAP;
    let axes_top = caption_y + line_height + SATELLITE_BLOCK_GAP;
    let length = (size[1] * 0.46)
        .min(side_width * 0.39)
        .min((ground[1] - axes_top - SATELLITE_DIAGRAM_ICON_EXTENT).max(0.));
    draw.add_text(
        origin,
        palette.muted,
        if angles.plane.cross_track {
            "Cross-track projection"
        } else {
            "Geographic projection"
        },
    );
    {
        let _caption_clip = draw.push_clip_rect(
            [origin[0], caption_y],
            [origin[0] + side_width - 4., axes_top],
            true,
        );
        let (text, color) = if let Some(view) = angles.view_zenith {
            (
                format!("VZA {:.1} deg (3D)", view.to_degrees()),
                palette.text,
            )
        } else {
            ("View angles unavailable".to_owned(), palette.muted)
        };
        draw.add_text([origin[0] + 4., caption_y], color, text);
    }
    // Keep every axis, vector, arc, and symbol below the caption row.
    {
        let _axes_clip = draw.push_clip_rect(
            [origin[0], axes_top],
            [origin[0] + side_width, origin[1] + size[1]],
            true,
        );
        draw_contrasting_line(
            &draw,
            [origin[0] + 4., ground[1]],
            [origin[0] + side_width - 4., ground[1]],
            palette,
            0.65,
            1.2,
        );
        draw.add_text(
            [origin[0] + 4., ground[1] + 4.],
            palette.muted,
            "Horizon / swath",
        );
        draw_contrasting_line(
            &draw,
            ground,
            [ground[0], ground[1] - length],
            palette,
            0.3,
            1.,
        );
        draw.add_circle(ground, 3., palette.text)
            .filled(true)
            .build();
        if let Some(view) = angles.view_in_plane {
            let satellite = [
                ground[0] + length * view[0] as f32,
                ground[1] - length * view[1] as f32,
            ];
            draw_geometry_arrow(&draw, ground, satellite, palette, 0.95);
            draw_satellite_icon(
                &draw,
                satellite,
                4.,
                [0., -1.],
                [1., 0.],
                palette.background,
                palette.text,
            );
            draw_geometry_arc(
                &draw,
                ground,
                18_f32.min(length),
                view[0].atan2(view[1]),
                palette,
            );
            if let Some(scanner) = snapshot.sample.scanner_angle {
                draw.add_text(
                    [origin[0] + 4., origin[1] + size[1] - 15.],
                    palette.muted,
                    format!(
                        "Scanner {}",
                        format_quantity(f64::from(scanner), snapshot.angle_units.as_deref(), 1)
                    ),
                );
            }
        }
        if let Some(sun) = angles.sun_in_plane {
            let tip = [
                ground[0] + length * sun[0] as f32,
                ground[1] - length * sun[1] as f32,
            ];
            draw_geometry_arrow(&draw, ground, tip, palette, 0.75);
            draw_sun_symbol(&draw, tip, 3.5, palette, 0.8);
            draw.add_text(
                [origin[0] + 4., origin[1] + size[1] - 30.],
                palette.muted,
                if angles
                    .solar_zenith
                    .is_some_and(|z| z > std::f64::consts::FRAC_PI_2)
                {
                    "Sun below horizon (projected)"
                } else if angles.sun_out_of_plane.unwrap_or(0.).abs() > 0.02 {
                    "Sun projected / out of plane"
                } else {
                    "Sun projected"
                },
            );
        }
    }
    let center = [
        origin[0] + side_width + compass_width * 0.5,
        origin[1] + size[1] * 0.40,
    ];
    let radius = (compass_width * 0.30).min(size[1] * 0.25);
    draw.add_circle(center, radius, palette.border)
        .thickness(1.)
        .build();
    draw.add_text(
        [center[0] - 4., center[1] - radius - 16.],
        palette.muted,
        "N",
    );
    draw.add_text(
        [center[0] + radius + 3., center[1] - 7.],
        palette.muted,
        "E",
    );
    let tip = |azimuth: f64| {
        [
            center[0] + radius * azimuth.sin() as f32,
            center[1] - radius * azimuth.cos() as f32,
        ]
    };
    if let Some(view) = angles.view_azimuth {
        draw_geometry_arrow(&draw, center, tip(view), palette, 0.55);
        draw_satellite_icon(
            &draw,
            tip(view),
            3.5,
            [0., -1.],
            [1., 0.],
            palette.background,
            palette.text,
        );
    }
    if let Some(sun) = angles.solar_azimuth {
        draw_geometry_arrow(&draw, center, tip(sun), palette, 0.95);
        draw_sun_symbol(&draw, tip(sun), 3., palette, 0.95);
    }
    if let Some(zenith) = angles.solar_zenith {
        draw.add_text(
            [origin[0] + side_width + 2., origin[1] + size[1] - 45.],
            palette.text,
            format!("SZA {:.1}", zenith.to_degrees()),
        );
    }
    if let Some(delta) = angles.relative_azimuth {
        draw.add_text(
            [origin[0] + side_width + 2., origin[1] + size[1] - 45. + 15.],
            palette.muted,
            format!("dAz {:.1}", delta.to_degrees()),
        );
    }
    if let Some(phase) = angles.sun_view_angle {
        draw.add_text(
            [origin[0] + side_width + 2., origin[1] + size[1] - 45. + 30.],
            palette.muted,
            format!("3D {:.1}", phase.to_degrees()),
        );
    }
}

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
    solar_zenith_units: Option<String>,
    solar_azimuth_units: Option<String>,
    satellite_zenith_units: Option<String>,
    satellite_azimuth_units: Option<String>,
    diagram: SatelliteDiagramAngles,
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
    zenith_units: Option<&str>,
    azimuth_units: Option<&str>,
    decimals: usize,
) -> Option<String> {
    let zenith = zenith.map(|value| format_quantity(f64::from(value), zenith_units, decimals));
    let azimuth = azimuth.map(|value| format_quantity(f64::from(value), azimuth_units, decimals));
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
    context: &SatelliteTrack,
    settings: &Settings,
) -> Option<SatellitePanelSnapshot> {
    let index = satellite_track_sample_index_at_progress(track, progress)?;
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
        solar_zenith_units: track.solar_zenith_units.clone(),
        solar_azimuth_units: track.solar_azimuth_units.clone(),
        satellite_zenith_units: track.satellite_zenith_units.clone(),
        satellite_azimuth_units: track.satellite_azimuth_units.clone(),
        diagram: satellite_diagram_angles(
            track,
            &track.samples[index],
            satellite_diagram_reference(
                context,
                &track.samples[index],
                settings.globe_satellite_diagram_plane,
                settings.globe_satellite_diagram_azimuth,
            ),
        ),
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
        snapshot.solar_zenith_units.as_deref(),
        snapshot.solar_azimuth_units.as_deref(),
        display_decimals,
    ) {
        rows.push(("Solar zenith / azimuth", solar));
    }
    if let Some(satellite) = angle_pair(
        sample.satellite_zenith_angle,
        sample.satellite_azimuth_angle,
        snapshot.satellite_zenith_units.as_deref(),
        snapshot.satellite_azimuth_units.as_deref(),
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
    let Some(active_index) = satellite_track_sample_index_at_progress(track, progress) else {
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
    draw_satellite_sun_vector(draw, surface_projection, track, sample, settings, palette);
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
        self.poll_satellite_observation(source);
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
            sampling: self.settings.globe_satellite_sampling,
        };
        let file_path = self.session.file_paths[file].clone();
        let shape = source.shape.clone();
        let mut load_error = None;
        {
            let state = &mut self.pane.geo.satellite_animation;
            if state.key.as_ref() != Some(&key) {
                state.reset_inspection();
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
                    let sampling = key.sampling;
                    let generation = GenerationToken::capture(&state.generation);
                    state.job.start(key, move |job_cancelled| {
                        let cancelled = || job_cancelled() || generation.is_stale();
                        let file = open_dataset_reader(&file_path)?;
                        h5jive_data::read_satellite_track_with_sampling(
                            &file,
                            &shape,
                            &geometry,
                            max_samples,
                            sampling,
                            &cancelled,
                        )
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

    fn poll_satellite_observation(&mut self, source: &GeoSource) {
        let state = &mut self.pane.geo.satellite_animation;
        let Some(key) = state
            .inspection_key
            .clone()
            .filter(|key| state.key.as_ref() == Some(&key.source))
        else {
            return;
        };
        let decision = request_cached_job(
            &mut state.inspection_cache,
            &mut state.inspection_job,
            key.clone(),
            true,
            "Satellite observation worker stopped unexpectedly",
        );
        match decision {
            CachedJobDecision::Start { .. } => {
                let file_path = self.session.file_paths[source.selection.file].clone();
                let shape = source.shape.clone();
                let generation = GenerationToken::capture(&state.generation);
                state
                    .inspection_job
                    .start(key.clone(), move |job_cancelled| {
                        let cancelled = || job_cancelled() || generation.is_stale();
                        let file = open_dataset_reader(&file_path)?;
                        h5jive_data::read_satellite_observation(
                            &file,
                            &shape,
                            &key.source.geometry,
                            key.scanline,
                            key.pixel,
                            &cancelled,
                        )
                        .map_err(|e| e.to_string())
                    });
            }
            CachedJobDecision::Finished { error } => {
                state.inspection_active = true;
                if let Some(error) = error {
                    self.session
                        .notices
                        .error(format!("Could not inspect satellite observation: {error}"));
                }
            }
            CachedJobDecision::Cached => {
                state.inspection_active = true;
            }
            _ => {}
        }
    }

    fn advance_satellite_playback(&mut self) {
        self.advance_satellite_playback_at(Instant::now());
    }

    fn advance_satellite_playback_at(&mut self, now: Instant) {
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
        let Some(last) = state.last_tick.replace(now) else {
            return;
        };
        let delta = now.saturating_duration_since(last).as_secs_f32();
        if !delta.is_finite() || delta <= 0.0 {
            return;
        }
        state.progress += delta * self.settings.globe_satellite_playback_speed / duration;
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
        let playback_speed = self.settings.globe_satellite_playback_speed;
        let mut retry = false;
        let mut loop_edit = None;
        let mut speed_edit = None;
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
                    state.select_preview();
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

            let snapshot = state.display_track().and_then(|track| {
                satellite_panel_snapshot(
                    track,
                    state.display_progress(),
                    state.track().unwrap_or(track),
                    &self.settings,
                )
            });
            if let Some(snapshot) = &snapshot {
                state.sync_inspection_inputs(snapshot.sample.scanline, snapshot.sample.pixel);
            }
            let busy = state.job.is_busy();
            let mut blocks = Vec::new();
            let mut has_controls = state.track().is_some();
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
                    format!(
                        "{} · {}",
                        snapshot.time_label,
                        if state.inspection_active {
                            "Exact observation".to_owned()
                        } else if matches!(
                            state.display_track().map(|t| t.sampling),
                            Some(h5jive_data::SatelliteSampling::ScanSweep { .. })
                        ) {
                            format!("Sweep preview {sample_tag}")
                        } else {
                            format!("Sample {sample_tag}")
                        }
                    ),
                    body_width,
                    SatellitePanelTextColor::Text,
                    false,
                ));
                if let Some(coverage) = snapshot
                    .coverage
                    .as_deref()
                    .filter(|_| state.details_expanded)
                {
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        coverage,
                        body_width,
                        SatellitePanelTextColor::Muted,
                        true,
                    ));
                }
                if state.details_expanded {
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        format!(
                            "Slice right-axis: {:.1} deg from north{}",
                            snapshot.diagram.plane.azimuth.to_degrees(),
                            if snapshot.diagram.plane.cross_track {
                                " (cross track)"
                            } else {
                                " (geographic)"
                            }
                        ),
                        body_width,
                        SatellitePanelTextColor::Muted,
                        true,
                    ));
                }
                let rows = satellite_readout_rows(snapshot, decimals);
                for (label, value) in &rows {
                    if !state.details_expanded {
                        continue;
                    }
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
                let error = if state.inspection_active {
                    state
                        .inspection_cache
                        .as_ref()
                        .and_then(|(_, result)| result.as_ref().err())
                        .cloned()
                } else {
                    state
                        .cache
                        .as_ref()
                        .and_then(|(_, result)| result.as_ref().err())
                        .cloned()
                };
                if let Some(error) = error {
                    blocks.push(SatellitePanelBlock::new(
                        ui,
                        format!(
                            "{} unavailable: {error}",
                            if state.inspection_active {
                                "Exact observation"
                            } else {
                                "Satellite animation"
                            }
                        ),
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
            let scanline_label_width = ui.calc_text_size("Scanline")[0];
            let pixel_label_width = ui.calc_text_size("Pixel")[0];
            let inspect_width = ui.calc_text_size("Inspect")[0] + 2. * CONTROL_FRAME_PADDING[0];
            let min_input_width = ui.calc_text_size("0000")[0] + 2. * CONTROL_FRAME_PADDING[0];
            let wide = body_width
                >= scanline_label_width
                    + pixel_label_width
                    + inspect_width
                    + 2. * min_input_width
                    + 4. * PANEL_GAP;
            let input_width = if wide {
                (body_width
                    - scanline_label_width
                    - pixel_label_width
                    - inspect_width
                    - 4. * PANEL_GAP)
                    / 2.
            } else {
                (body_width - scanline_label_width.max(pixel_label_width) - PANEL_GAP).max(1.)
            };
            let exact_rows = if wide { 1.0 } else { 3.0 };
            let exact_height = exact_rows * (frame_height + SATELLITE_BLOCK_GAP);
            let play_width = ui.calc_text_size("Pause")[0].max(ui.calc_text_size("Play")[0])
                + 2. * CONTROL_FRAME_PADDING[0];
            let restart_width = ui.calc_text_size("Restart")[0] + 2. * CONTROL_FRAME_PADDING[0];
            let loop_width = frame_height + ui.calc_text_size("Loop")[0] + PANEL_GAP;
            let speed_preview = format!("Speed {playback_speed}x");
            let speed_width = ui.calc_text_size("Speed 0.25x")[0]
                .max(ui.calc_text_size(&speed_preview)[0])
                + frame_height
                + 2. * CONTROL_FRAME_PADDING[0];
            let speed_inline =
                play_width + restart_width + loop_width + speed_width + 3. * PANEL_GAP
                    <= body_width;
            let fixed_without_diagram = exact_height
                + 2.0 * pad[1]
                + frame_height
                + if has_controls {
                    2.0 * SATELLITE_BLOCK_GAP
                        + 2.0 * frame_height
                        + if speed_inline {
                            0.
                        } else {
                            frame_height + SATELLITE_BLOCK_GAP
                        }
                } else {
                    0.0
                }
                + if has_retry {
                    SATELLITE_BLOCK_GAP + frame_height
                } else {
                    0.0
                };
            let diagram_height = if snapshot.is_some() && body_width >= 190. {
                let height = self.settings.globe_satellite_diagram_height.min(
                    (available_height
                        - fixed_without_diagram
                        - 2. * line_height
                        - 3. * SATELLITE_BLOCK_GAP)
                        .max(0.),
                );
                let min_height =
                    ((2. * line_height + 2. * SATELLITE_BLOCK_GAP + SATELLITE_DIAGRAM_ICON_EXTENT)
                        / 0.70)
                        .max(70.);
                if height >= min_height {
                    height
                } else {
                    0.
                }
            } else {
                0.
            };
            let fixed_without_blocks = fixed_without_diagram
                + if diagram_height > 0. {
                    diagram_height + SATELLITE_BLOCK_GAP
                } else {
                    0.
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
            if body_width >= 270. {
                let width = ui.calc_text_size("Details")[0] + 16.;
                ui.set_cursor_screen_pos([
                    panel_right - pad[0] - close_width - width - PANEL_GAP,
                    y,
                ]);
                if draw_dialog_button(ui, "Details##satellite_details", [width, frame_height]) {
                    state.details_expanded = !state.details_expanded;
                }
                item_tip(ui,tutorial_tips,"Show or hide exact numeric values","The side diagram projects both vectors into a stable plane; its arc is the projected view angle. The compass and numeric values retain the true source angles. Change the plane and fallback azimuth in Globe settings.");
            }
            y += frame_height;

            let mut play_toggle = false;
            let mut restart = false;
            let mut progress_edit = None;
            if has_controls {
                y += SATELLITE_BLOCK_GAP;
                ui.set_cursor_screen_pos([panel_left + pad[0], y]);
                if draw_dialog_button(ui, play_label, [play_width, frame_height]) {
                    play_toggle = true;
                }
                ui.same_line_with_spacing(0.0, PANEL_GAP);
                if draw_dialog_button(
                    ui,
                    "Restart##globe_satellite_restart",
                    [restart_width, frame_height],
                ) {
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
                if speed_inline {
                    ui.same_line_with_spacing(0., PANEL_GAP);
                } else {
                    y += frame_height + SATELLITE_BLOCK_GAP;
                    ui.set_cursor_screen_pos([panel_left + pad[0], y]);
                }
                ui.set_next_item_width(if speed_inline {
                    speed_width
                } else {
                    body_width
                });
                if let Some(combo) = ui.begin_combo("##globe_satellite_speed", &speed_preview) {
                    for speed in [0.05_f32, 0.1, 0.25, 0.5, 1., 2., 4.] {
                        let label = format!("{speed}x");
                        if ui
                            .selectable_config(label)
                            .selected(playback_speed == speed)
                            .build()
                        {
                            speed_edit = Some(speed);
                        }
                    }
                    combo.end();
                }
                item_tip(ui, tutorial_tips, "Animation speed", "0.5x is half speed; 0.25x is quarter speed. Changing speed preserves position and paused state. Saved in settings/user/overrides.dip.");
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
                    "Scrub through the sampled animation preview",
                    "The slider visits retained preview samples. Use the exact scanline/pixel controls to access any observation.",
                );
                y += frame_height;
            }
            y += SATELLITE_BLOCK_GAP;
            ui.set_cursor_screen_pos([panel_left + pad[0], y]);
            let label_offset = (frame_height - line_height) * 0.5;
            let label_width = if wide {
                scanline_label_width
            } else {
                scanline_label_width.max(pixel_label_width)
            };
            draw.add_text(
                [panel_left + pad[0], y + label_offset],
                palette.text,
                "Scanline",
            );
            let scanline_x = panel_left + pad[0] + label_width + PANEL_GAP;
            ui.set_cursor_screen_pos([scanline_x, y]);
            ui.set_next_item_width(input_width);
            let scanline_changed = ui
                .input_text("##satellite_exact_scanline", &mut state.scanline_input)
                .hint("Scanline")
                .build();
            let editing_scanline = ui.is_item_active();
            item_tip(
                ui,
                tutorial_tips,
                "Source scanline index (zero-based)",
                "Shows the current observation. Editing pauses playback; press Inspect to read any source scanline/pixel.",
            );
            let pixel_label_x = if wide {
                scanline_x + input_width + PANEL_GAP
            } else {
                y += frame_height + SATELLITE_BLOCK_GAP;
                panel_left + pad[0]
            };
            draw.add_text([pixel_label_x, y + label_offset], palette.text, "Pixel");
            let pixel_x =
                pixel_label_x + if wide { pixel_label_width } else { label_width } + PANEL_GAP;
            ui.set_cursor_screen_pos([pixel_x, y]);
            ui.set_next_item_width(input_width);
            let pixel_changed = ui
                .input_text("##satellite_exact_pixel", &mut state.pixel_input)
                .hint("Pixel")
                .build();
            if scanline_changed || pixel_changed || editing_scanline || ui.is_item_active() {
                state.inspection_inputs_dirty = true;
                state.playing = false;
                state.last_tick = None;
            }
            let exact = satellite_inspection_indices(
                &state.scanline_input,
                &state.pixel_input,
                &source.shape,
            );
            item_tip(
                ui,
                tutorial_tips,
                exact
                    .as_ref()
                    .err()
                    .map(String::as_str)
                    .unwrap_or("Source pixel index (zero-based)"),
                "Inspect the requested source observation without subsampling.",
            );
            if wide {
                ui.set_cursor_screen_pos([pixel_x + input_width + PANEL_GAP, y]);
            } else {
                y += frame_height + SATELLITE_BLOCK_GAP;
                ui.set_cursor_screen_pos([panel_left + pad[0], y]);
            }
            let clicked = {
                let _disabled = ui.begin_disabled_with_cond(exact.is_err());
                draw_dialog_button(
                    ui,
                    "Inspect##satellite_exact_inspect",
                    [if wide { inspect_width } else { body_width }, frame_height],
                )
            };
            if clicked {
                if let Ok((scanline, pixel)) = exact {
                    request_satellite_inspection(state, scanline, pixel);
                }
            }
            y += frame_height;
            if diagram_height > 0. {
                y += SATELLITE_BLOCK_GAP;
                if let Some(snapshot) = &snapshot {
                    draw_satellite_geometry_diagram(
                        &draw,
                        snapshot,
                        [panel_left + pad[0], y],
                        [body_width, diagram_height],
                        line_height,
                        &palette,
                    );
                }
                y += diagram_height;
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
                state.select_preview();
                state.progress = progress.clamp(0.0, 1.0);
                state.playing = false;
                state.last_tick = None;
            }
            if play_toggle {
                state.select_preview();
                if !state.playing && state.progress >= 1.0 {
                    state.progress = 0.0;
                }
                state.playing = !state.playing;
                state.last_tick = state.playing.then(Instant::now);
            }
            if restart {
                state.select_preview();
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
            if state.inspection_active && state.inspection_key.is_some() {
                state.inspection_job.reset();
                state.inspection_cache = None;
                state.inspection_active = false;
            } else {
                state.job.reset();
                state.cache = None;
                self.ensure_satellite_track(source);
            }
        }
        if let Some(speed) = speed_edit {
            if let Err(error) = self.settings.set_globe_satellite_speed(speed) {
                self.settings.globe_satellite_playback_speed = speed;
                self.session
                    .notices
                    .error(format!("Could not save satellite playback speed: {error}"));
            }
            let state = &mut self.pane.geo.satellite_animation;
            state.last_tick = state.playing.then(Instant::now);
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
            sampling: h5jive_data::SatelliteSampling::UniformTime,
            solar_zenith_units: Some("degree".into()),
            solar_azimuth_units: Some("degree".into()),
            satellite_zenith_units: Some("degree".into()),
            satellite_azimuth_units: Some("degree".into()),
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
            shape: vec![400, 64],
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
    fn satellite_exact_selection_validates_indices_pauses_and_rejects_stale_sources() {
        assert_eq!(
            satellite_inspection_indices(" 11 ", "7", &[12, 8]).unwrap(),
            (11, 7)
        );
        for (row, column) in [("12", "0"), ("0", "8"), ("-1", "0"), ("x", "0"), ("", "")] {
            assert!(satellite_inspection_indices(row, column, &[12, 8]).is_err());
        }
        assert!(satellite_inspection_indices("0", "0", &[0, 8]).is_err());
        let source = test_source();
        let key = SatelliteAnimationKey {
            file: 0,
            revision: 0,
            path: source.selection.path.clone(),
            geometry: source.geolocation.satellite.unwrap(),
            max_samples: 100,
            sampling: h5jive_data::SatelliteSampling::UniformTime,
        };
        let mut state = SatelliteAnimationState::default();
        state.key = Some(key.clone());
        state.cache = Some((key.clone(), Ok(track())));
        state.playing = true;
        state.progress = 0.75;
        state.last_tick = Some(Instant::now());
        request_satellite_inspection(&mut state, 11, 7);
        assert!(!state.playing);
        assert!(state.last_tick.is_none());
        let inspection = state.inspection_key.clone().unwrap();
        assert_eq!((inspection.scanline, inspection.pixel), (11, 7));
        let mut exact = track();
        exact.samples[0].scanline = 11;
        exact.samples[0].pixel = 7;
        state.inspection_cache = Some((inspection, Ok(exact)));
        state.inspection_active = true;
        assert_eq!(state.display_track().unwrap().samples[0].scanline, 11);
        assert_eq!(state.display_progress(), 0.0);
        state.inspection_active = false;
        assert_eq!(state.display_track().unwrap().samples[0].scanline, 312);
        assert_eq!(state.display_progress(), 0.75);
        state.inspection_active = true;
        state.key.as_mut().unwrap().revision += 1;
        assert!(state.display_track().is_none());
        state.reset_track();
        assert!(state.inspection_cache.is_none());
        assert!(state.inspection_key.is_none());
        assert!(!state.inspection_active);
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
            sampling: h5jive_data::SatelliteSampling::UniformTime,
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
            sampling: h5jive_data::SatelliteSampling::UniformTime,
        };
        let state = &mut app.pane.geo.satellite_animation;
        state.key = Some(key.clone());
        state.cache = Some((key, Ok(track())));
        app
    }

    fn finish_satellite_playback(app: &mut App) {
        app.settings.globe_satellite_playback_duration = Duration::from_secs(1);
        app.settings.globe_satellite_playback_speed = 1.;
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
    fn satellite_playback_speed_scales_time_and_preserves_selection_and_pause() {
        let source = test_source();
        let mut app = cached_app(&source);
        app.settings.globe_satellite_playback_duration = Duration::from_secs(20);
        app.settings.globe_satellite_loop = false;
        let now = Instant::now();
        let key = app.pane.geo.satellite_animation.key.clone();
        let samples = app
            .pane
            .geo
            .satellite_animation
            .track()
            .unwrap()
            .samples
            .clone();
        for speed in [0.05, 0.1, 0.25, 0.5, 1., 2., 4.] {
            app.settings.globe_satellite_playback_speed = speed;
            let state = &mut app.pane.geo.satellite_animation;
            state.panel_open = true;
            state.playing = true;
            state.progress = 0.1;
            state.last_tick = Some(now);
            app.advance_satellite_playback_at(now + Duration::from_secs(2));
            let state = &app.pane.geo.satellite_animation;
            assert!((state.progress - (0.1 + 0.1 * speed)).abs() < 1e-6);
            assert_eq!(state.key, key);
            assert_eq!(state.track().unwrap().samples, samples);
        }
        // A rate change applies to the next interval, preserving current progress.
        app.settings.globe_satellite_playback_speed = 0.25;
        app.advance_satellite_playback_at(now + Duration::from_secs(4));
        let state = &mut app.pane.geo.satellite_animation;
        assert!((state.progress - 0.525).abs() < 1e-6);
        state.playing = false;
        app.settings.globe_satellite_playback_speed = 0.1;
        app.advance_satellite_playback_at(now + Duration::from_secs(10));
        assert!((app.pane.geo.satellite_animation.progress - 0.525).abs() < 1e-6);
        assert!(!app.pane.geo.satellite_animation.playing);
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
    fn satellite_inputs_follow_observations_and_preserve_inspection_drafts() {
        let source = test_source();
        let mut app = cached_app(&source);
        app.pane.geo.satellite_animation.panel_open = true;
        app.pane.geo.satellite_animation.playing = true;
        let mut context = test_context([800., 600.]);
        let render = |context: &mut Context, app: &mut App| {
            {
                let ui = context.frame();
                let _style = apply_gui_style(&ui, &app.settings);
                ui.window("Satellite indices")
                    .position([0., 0.], Condition::Always)
                    .size([800., 600.], Condition::Always)
                    .flags(WindowFlags::NO_TITLE_BAR)
                    .build(|| {
                        app.draw_satellite_animation_bubble(
                            &ui,
                            &source,
                            [0., 0.],
                            [800., 600.],
                            false,
                        )
                    });
            }
            context.end_frame();
        };
        render(&mut context, &mut app);
        let state = &mut app.pane.geo.satellite_animation;
        assert_eq!((&*state.scanline_input, &*state.pixel_input), ("312", "30"));
        let track = state.cache.as_mut().unwrap().1.as_mut().unwrap();
        let mut next = track.samples[0].clone();
        next.scanline = 313;
        next.pixel = 31;
        next.time_seconds += 1.;
        track.samples.push(next);
        track.valid_sample_count = 2;
        state.progress = 1.;
        render(&mut context, &mut app);
        let state = &mut app.pane.geo.satellite_animation;
        assert_eq!((&*state.scanline_input, &*state.pixel_input), ("313", "31"));
        // A partially typed index must survive future frames, including invalid text.
        state.inspection_inputs_dirty = true;
        state.scanline_input = "7".into();
        state.pixel_input.clear();
        render(&mut context, &mut app);
        let state = &mut app.pane.geo.satellite_animation;
        assert_eq!((&*state.scanline_input, &*state.pixel_input), ("7", ""));
        request_satellite_inspection(state, 7, 5);
        assert!(!state.playing);
        render(&mut context, &mut app);
        let state = &mut app.pane.geo.satellite_animation;
        assert_eq!((&*state.scanline_input, &*state.pixel_input), ("7", "5"));
        // Returning to the preview restores live observation indices.
        state.select_preview();
        render(&mut context, &mut app);
        let state = &mut app.pane.geo.satellite_animation;
        assert_eq!((&*state.scanline_input, &*state.pixel_input), ("313", "31"));
        state.inspection_inputs_dirty = true;
        state.reset_track();
        assert!(!state.inspection_inputs_dirty);
    }

    #[test]
    fn satellite_geometry_panel_renders_with_native_graphics() {
        let source = test_source();
        let mut app = cached_app(&source);
        app.pane.geo.satellite_animation.panel_open = true;
        app.pane.geo.satellite_animation.activated = true;
        let settings = Settings::for_screenshot("").unwrap();
        let image =
            crate::app::figure_consumer::render_annotation_test(&settings, 800, 600, |ui| {
                {
                    let draw = ui.get_window_draw_list();
                    let palette = &settings.palette;
                    draw.add_circle([565., 265.], 190., palette.border).build();
                    draw_satellite_overlay(
                        &draw,
                        [565., 265.],
                        190.,
                        0.,
                        0.,
                        &track(),
                        0.,
                        &settings,
                        &palette,
                    );
                }
                app.draw_satellite_animation_bubble(ui, &source, [0., 0.], [800., 600.], false);
            });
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
        let panel = app.pane.geo.satellite_animation.panel_rect.unwrap();
        assert!(panel[1] >= PLOT_BADGE_INSET);
        assert!(
            panel[3] - panel[1] > 250.,
            "diagram and exact controls must be visible"
        );
        let colors: std::collections::HashSet<_> = image.pixels().map(|pixel| pixel.0).collect();
        assert!(colors.len() > 30, "text and geometry must render");
        if let Some(path) = std::env::var_os("H5JIVE_SATELLITE_TEST_IMAGE") {
            // Synthetic values and neutral dataset paths only; no source paths are rendered.
            image.save(path).unwrap();
        }
    }

    #[test]
    fn satellite_slice_caption_remains_clear_during_geometry_animation() {
        let settings = Settings::for_screenshot("").unwrap();
        let mut track = track();
        for view_zenith in [0., 80.] {
            track.samples[0].satellite_zenith_angle = Some(view_zenith);
            let mut reference_caption = None;
            for solar_zenith in [0., 90., 180.] {
                track.samples[0].solar_zenith_angle = Some(solar_zenith);
                let snapshot = satellite_panel_snapshot(&track, 0., &track, &settings).unwrap();
                let mut caption_y = 0;
                let mut caption_height = 0;
                let result = crate::app::figure_consumer::render_annotation_test(
                    &settings,
                    360,
                    200,
                    |ui| {
                        let line_height = ui.text_line_height();
                        caption_y = (20. + line_height + SATELLITE_BLOCK_GAP) as u32;
                        caption_height = line_height.ceil() as u32;
                        let draw = ui.get_window_draw_list();
                        draw_satellite_geometry_diagram(
                            &draw,
                            &snapshot,
                            [20., 20.],
                            [320., 150.],
                            line_height,
                            &settings.palette,
                        );
                    },
                );
                let image = match result {
                    Ok(image) => image,
                    Err(error)
                        if error.starts_with("No offscreen graphics adapter is available: ") =>
                    {
                        assert!(
                            std::env::var_os("H5JIVE_REQUIRE_FIGURE_GPU").is_none(),
                            "{error}"
                        );
                        eprintln!("Skipping graphics comparison: {error}");
                        return;
                    }
                    Err(error) => panic!("{error}"),
                };
                // The true VZA label is constant while the Sun moves from zenith
                // through the horizon to night. Its pixels must remain identical.
                let caption = image::imageops::crop_imm(&image, 20, caption_y, 200, caption_height)
                    .to_image();
                if let Some(reference) = &reference_caption {
                    assert!(
                        caption == *reference,
                        "Sun geometry covered the VZA caption at SZA {solar_zenith}"
                    );
                } else {
                    let colors: std::collections::HashSet<_> =
                        caption.pixels().map(|pixel| pixel.0).collect();
                    assert!(colors.len() > 1, "VZA caption must remain visible");
                    reference_caption = Some(caption);
                }
            }
        }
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
        let snapshot =
            satellite_panel_snapshot(&track, 0.0, &track, &Settings::for_screenshot("").unwrap())
                .unwrap();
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
        let mut mixed = track;
        mixed.solar_azimuth_units = Some("rad".into());
        mixed.samples[0].solar_azimuth_angle = Some(1.0);
        let mixed =
            satellite_panel_snapshot(&mixed, 0.0, &mixed, &Settings::for_screenshot("").unwrap())
                .unwrap();
        let rows = satellite_readout_rows(&mixed, 2);
        assert_eq!(
            rows.iter()
                .find(|(name, _)| *name == "Solar zenith / azimuth")
                .unwrap()
                .1,
            "68.25 degree / 1 rad"
        );
    }

    #[test]
    fn satellite_readout_omits_unity_units() {
        let mut track = track();
        track.altitude_units = Some("1".into());
        track.angle_units = Some("1".into());
        let snapshot =
            satellite_panel_snapshot(&track, 0.0, &track, &Settings::for_screenshot("").unwrap())
                .unwrap();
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
