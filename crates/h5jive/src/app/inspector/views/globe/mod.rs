use super::super::*;
use super::geo_figure::{
    draw_geo_figure_legend, draw_geo_figure_resolution_badge, draw_geo_figure_status,
    draw_geo_fragment, geo_figure_layout, geo_figure_render_badge, geo_hover_heading,
    projected_screen_area, show_geo_nearest_tooltip, GeoFigureData, GeoFigureKind,
};
use super::world_map::{
    draw_grid_label, format_latitude, format_longitude, grid_label_colors,
    with_seamless_footprint_fills, GRID_LABEL_FONT_SIZE, LATITUDE_LABEL_GAP, LONGITUDE_LABEL_GAP,
};
use super::{coastlines, observation_color, pixel_hover_distance};
use crate::rendering::earth::{globe_detail_pixels_per_degree, globe_visible_bounds, EarthBounds};

mod satellite;
use satellite::{draw_satellite_overlay, satellite_animation_captures_pointer};

type Projected = GlobePoint;

#[derive(Clone, Copy)]
pub(in crate::app) struct TextureVertex {
    pub(in crate::app) projected: Projected,
    pub(in crate::app) uv: [f32; 2],
}

/// Share mesh edges across the base and detail textures, including a detail
/// window smaller than a base tile. This also keeps their boundary watertight.
pub(in crate::app) fn earth_texture_axes(
    detail: Option<EarthBounds>,
    visible: EarthBounds,
    radius: f32,
    error: f32,
) -> (Vec<f64>, Vec<f64>) {
    fn axis(low: f64, high: f64, step: f64, detail: Option<(f64, f64)>) -> Vec<f64> {
        let first = (low / step).ceil() as i32;
        let last = (high / step).floor() as i32;
        let mut edges = vec![low, high];
        edges.extend(
            (first..=last)
                .map(|index| f64::from(index) * step)
                .filter(|&value| value > low && value < high),
        );
        if let Some((start, end)) = detail {
            edges.extend(
                [start, end]
                    .into_iter()
                    .filter(|&value| value > low && value < high),
            );
        }
        edges.sort_by(f64::total_cmp);
        edges.dedup();
        edges
    }
    let step = globe_texture_step_degrees(radius, error);
    (
        axis(
            visible.west,
            visible.east,
            step,
            detail.map(|bounds| (bounds.west, bounds.east)),
        ),
        axis(
            visible.south,
            visible.north,
            step,
            detail.map(|bounds| (bounds.south, bounds.north)),
        ),
    )
}

pub(in crate::app) fn draw_visible_texture_patch(
    draw: &dear_app::imgui::DrawListMut<'_>,
    texture: dear_app::imgui::TextureId,
    corners: [TextureVertex; 4],
) {
    let mut polygon = Vec::with_capacity(5);
    for index in 0..4 {
        let current = corners[index];
        let next = corners[(index + 1) % 4];
        let current_visible = current.projected.depth >= 0.0;
        let next_visible = next.projected.depth >= 0.0;
        if current_visible {
            polygon.push(current);
        }
        if current_visible != next_visible {
            let t = current.projected.depth / (current.projected.depth - next.projected.depth);
            polygon.push(TextureVertex {
                projected: Projected {
                    point: [
                        current.projected.point[0]
                            + (next.projected.point[0] - current.projected.point[0]) * t,
                        current.projected.point[1]
                            + (next.projected.point[1] - current.projected.point[1]) * t,
                    ],
                    depth: 0.0,
                },
                uv: [
                    current.uv[0] + (next.uv[0] - current.uv[0]) * t,
                    current.uv[1] + (next.uv[1] - current.uv[1]) * t,
                ],
            });
        }
    }
    if polygon.len() < 3 {
        return;
    }
    let first = polygon[0];
    if polygon.len() == 4 {
        let [a, b, c] = [polygon[1], polygon[2], polygon[3]];
        draw.add_image_quad(
            texture,
            first.projected.point,
            a.projected.point,
            b.projected.point,
            c.projected.point,
            first.uv,
            a.uv,
            b.uv,
            c.uv,
            [1.0, 1.0, 1.0, 1.0],
        );
    } else {
        for index in 1..polygon.len() - 1 {
            let [a, b] = [polygon[index], polygon[index + 1]];
            draw.add_image_quad(
                texture,
                first.projected.point,
                a.projected.point,
                b.projected.point,
                b.projected.point,
                first.uv,
                a.uv,
                b.uv,
                b.uv,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    }
}

fn project(lon: f32, lat: f32, center: [f32; 2], radius: f32, yaw: f32, pitch: f32) -> Projected {
    GlobeProjection {
        center,
        radius,
        yaw,
        pitch,
    }
    .project(lon, lat)
}

fn visible_equator_marks(
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
    step: usize,
) -> Vec<([f32; 2], i32)> {
    let mut marks = Vec::new();
    for longitude in (-180_i32..180).step_by(step) {
        if longitude.abs() == 180 {
            continue;
        }
        let point = project(longitude as f32, 0.0, center, radius, yaw, pitch);
        if point.depth >= 0.0 {
            marks.push((point.point, longitude));
        }
    }
    marks.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    marks
}

fn latitude_limb_y(latitude: f32, center_y: f32, radius: f32, pitch: f32) -> Option<f32> {
    let cos_pitch = pitch.cos();
    if cos_pitch.abs() < 1e-4 {
        return None;
    }
    let normalized_y = latitude.to_radians().sin() / cos_pitch;
    if normalized_y.abs() > 1.0 + 1e-4 {
        return None;
    }
    Some(center_y - radius * normalized_y.clamp(-1.0, 1.0))
}

fn visible_latitude_edge_marks(
    center: [f32; 2],
    radius: f32,
    pitch: f32,
    step: usize,
) -> Vec<(f32, i32)> {
    let mut marks = Vec::new();
    for latitude in (-90_i32..=90).step_by(step) {
        if latitude.abs() == 90 {
            continue;
        }
        let Some(y) = latitude_limb_y(latitude as f32, center[1], radius, pitch) else {
            continue;
        };
        marks.push((y, latitude));
    }
    marks.sort_by(|a, b| b.0.total_cmp(&a.0));
    marks
}

fn visible_latitude_limb_point(
    latitude: f32,
    center: [f32; 2],
    radius: f32,
    pitch: f32,
    min: [f32; 2],
    max: [f32; 2],
) -> Option<([f32; 2], ViewBorder)> {
    let y = latitude_limb_y(latitude, center[1], radius, pitch)?;
    if y < min[1] || y > max[1] {
        return None;
    }
    let dy = y - center[1];
    let half = (radius * radius - dy * dy).max(0.0).sqrt();
    let left_x = center[0] - half;
    if left_x >= min[0] && left_x <= max[0] {
        return Some(([left_x, y], ViewBorder::Left));
    }
    let right_x = center[0] + half;
    if right_x >= min[0] && right_x <= max[0] {
        return Some(([right_x, y], ViewBorder::Right));
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewBorder {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabelAnchor {
    Border,
    Limb,
}

#[derive(Clone, Copy, Debug)]
struct LatitudeLabelMark {
    point: [f32; 2],
    side: ViewBorder,
    anchor: LabelAnchor,
    latitude: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LongitudeAnchor {
    Border(ViewBorder),
    Equator,
}

#[derive(Clone, Copy, Debug)]
struct LongitudeLabelMark {
    point: [f32; 2],
    anchor: LongitudeAnchor,
    longitude: i32,
}

const LONGITUDE_BORDERS: [ViewBorder; 4] = [
    ViewBorder::Bottom,
    ViewBorder::Top,
    ViewBorder::Left,
    ViewBorder::Right,
];
const LATITUDE_BORDERS: [ViewBorder; 4] = [
    ViewBorder::Left,
    ViewBorder::Right,
    ViewBorder::Top,
    ViewBorder::Bottom,
];

fn meridian_samples(
    longitude: f32,
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
) -> Vec<([f32; 2], f32)> {
    (-90..=90)
        .step_by(2)
        .map(|latitude| {
            let point = project(longitude, latitude as f32, center, radius, yaw, pitch);
            (point.point, point.depth)
        })
        .collect()
}

fn parallel_samples(
    latitude: f32,
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
) -> Vec<([f32; 2], f32)> {
    (-180..=180)
        .step_by(2)
        .map(|longitude| {
            let point = project(longitude as f32, latitude, center, radius, yaw, pitch);
            (point.point, point.depth)
        })
        .collect()
}

fn segment_border_intersection(
    start: [f32; 2],
    end: [f32; 2],
    min: [f32; 2],
    max: [f32; 2],
) -> Option<[f32; 2]> {
    let delta = [end[0] - start[0], end[1] - start[1]];
    let mut enter = 0.0_f32;
    let mut exit = 1.0_f32;
    for (direction, distance) in [
        (-delta[0], start[0] - min[0]),
        (delta[0], max[0] - start[0]),
        (-delta[1], start[1] - min[1]),
        (delta[1], max[1] - start[1]),
    ] {
        if direction.abs() < 1e-6 {
            if distance < 0.0 {
                return None;
            }
            continue;
        }
        let fraction = distance / direction;
        if direction < 0.0 {
            enter = enter.max(fraction);
        } else {
            exit = exit.min(fraction);
        }
        if enter > exit {
            return None;
        }
    }
    let fraction = if enter > 1e-5 {
        enter
    } else if exit < 1.0 - 1e-5 {
        exit
    } else {
        return None;
    };
    if !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    Some([
        start[0] + delta[0] * fraction,
        start[1] + delta[1] * fraction,
    ])
}

fn border_side(point: [f32; 2], min: [f32; 2], max: [f32; 2]) -> ViewBorder {
    let epsilon = 0.5;
    if (point[0] - min[0]).abs() <= epsilon {
        ViewBorder::Left
    } else if (point[0] - max[0]).abs() <= epsilon {
        ViewBorder::Right
    } else if (point[1] - min[1]).abs() <= epsilon {
        ViewBorder::Top
    } else {
        ViewBorder::Bottom
    }
}

fn border_crossings(
    points: &[([f32; 2], f32)],
    min: [f32; 2],
    max: [f32; 2],
) -> Vec<([f32; 2], ViewBorder)> {
    let mut crossings = Vec::new();
    for pair in points.windows(2) {
        if pair[0].1 < 0.0 || pair[1].1 < 0.0 {
            continue;
        }
        let Some(point) = segment_border_intersection(pair[0].0, pair[1].0, min, max) else {
            continue;
        };
        let delta = [pair[1].0[0] - pair[0].0[0], pair[1].0[1] - pair[0].0[1]];
        let fraction = if delta[0].abs() >= delta[1].abs() && delta[0].abs() > 1e-6 {
            (point[0] - pair[0].0[0]) / delta[0]
        } else if delta[1].abs() > 1e-6 {
            (point[1] - pair[0].0[1]) / delta[1]
        } else {
            0.0
        };
        let depth = pair[0].1 + (pair[1].1 - pair[0].1) * fraction;
        if depth < 0.0 {
            continue;
        }
        if crossings
            .last()
            .is_some_and(|(previous, _): &([f32; 2], ViewBorder)| {
                (previous[0] - point[0]).hypot(previous[1] - point[1]) < 0.5
            })
        {
            continue;
        }
        crossings.push((point, border_side(point, min, max)));
    }
    crossings
}

fn crosses_visible_interior(points: &[([f32; 2], f32)], min: [f32; 2], max: [f32; 2]) -> bool {
    let margin = 1.5;
    points.iter().any(|(point, depth)| {
        *depth >= 0.0
            && point[0] > min[0] + margin
            && point[0] < max[0] - margin
            && point[1] > min[1] + margin
            && point[1] < max[1] - margin
    })
}

fn choose_border(
    crossings: &[([f32; 2], ViewBorder)],
    order: [ViewBorder; 4],
) -> Option<([f32; 2], ViewBorder)> {
    order.iter().find_map(|side| {
        crossings
            .iter()
            .find(|(_, crossing)| crossing == side)
            .copied()
    })
}

fn border_coordinate(point: [f32; 2], side: ViewBorder) -> f32 {
    match side {
        ViewBorder::Left | ViewBorder::Right => point[1],
        ViewBorder::Top | ViewBorder::Bottom => point[0],
    }
}

fn border_index(side: ViewBorder) -> usize {
    match side {
        ViewBorder::Left => 0,
        ViewBorder::Right => 1,
        ViewBorder::Top => 2,
        ViewBorder::Bottom => 3,
    }
}

fn border_rank(side: ViewBorder, order: [ViewBorder; 4]) -> usize {
    order
        .iter()
        .position(|candidate| *candidate == side)
        .unwrap_or(order.len())
}

fn latitude_label_marks(
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
    min: [f32; 2],
    max: [f32; 2],
) -> Vec<LatitudeLabelMark> {
    let mut marks = Vec::new();
    for latitude in (-90_i32..=90).step_by(30) {
        if latitude.abs() == 90 {
            continue;
        }
        let points = parallel_samples(latitude as f32, center, radius, yaw, pitch);
        if !crosses_visible_interior(&points, min, max) {
            continue;
        }
        if let Some((point, side)) =
            visible_latitude_limb_point(latitude as f32, center, radius, pitch, min, max)
        {
            marks.push(LatitudeLabelMark {
                point,
                side,
                anchor: LabelAnchor::Limb,
                latitude,
            });
            continue;
        }
        let crossings = border_crossings(&points, min, max);
        if let Some((point, side)) = choose_border(&crossings, LATITUDE_BORDERS) {
            marks.push(LatitudeLabelMark {
                point,
                side,
                anchor: LabelAnchor::Border,
                latitude,
            });
        }
    }
    marks.sort_by(|a, b| {
        border_rank(a.side, LATITUDE_BORDERS)
            .cmp(&border_rank(b.side, LATITUDE_BORDERS))
            .then(border_coordinate(a.point, a.side).total_cmp(&border_coordinate(b.point, b.side)))
    });
    marks
}

fn longitude_label_marks(
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
    min: [f32; 2],
    max: [f32; 2],
) -> Vec<LongitudeLabelMark> {
    let mut marks = Vec::new();
    for longitude in (-180_i32..180).step_by(30) {
        if longitude.abs() == 180 {
            continue;
        }
        let points = meridian_samples(longitude as f32, center, radius, yaw, pitch);
        if !crosses_visible_interior(&points, min, max) {
            continue;
        }
        let crossings = border_crossings(&points, min, max);
        if let Some((point, side)) = choose_border(&crossings, LONGITUDE_BORDERS) {
            marks.push(LongitudeLabelMark {
                point,
                anchor: LongitudeAnchor::Border(side),
                longitude,
            });
            continue;
        }
        let equator = project(longitude as f32, 0.0, center, radius, yaw, pitch);
        let inside = equator.point[0] >= min[0]
            && equator.point[0] <= max[0]
            && equator.point[1] >= min[1]
            && equator.point[1] <= max[1];
        if equator.depth >= 0.0 && inside {
            marks.push(LongitudeLabelMark {
                point: equator.point,
                anchor: LongitudeAnchor::Equator,
                longitude,
            });
        }
    }
    marks.sort_by(|a, b| {
        let key = |mark: &LongitudeLabelMark| match mark.anchor {
            LongitudeAnchor::Border(side) => (
                border_rank(side, LONGITUDE_BORDERS),
                border_coordinate(mark.point, side),
            ),
            LongitudeAnchor::Equator => (LONGITUDE_BORDERS.len(), mark.point[0]),
        };
        let (a_rank, a_coordinate) = key(a);
        let (b_rank, b_coordinate) = key(b);
        a_rank
            .cmp(&b_rank)
            .then(a_coordinate.total_cmp(&b_coordinate))
    });
    marks
}

#[allow(clippy::too_many_arguments)]
fn draw_globe_border_labels(
    ui: &Ui,
    draw: &dear_app::imgui::DrawListMut<'_>,
    cursor: [f32; 2],
    area: [f32; 2],
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
    palette: &Palette,
) {
    let min = cursor;
    let max = [cursor[0] + area[0], cursor[1] + area[1]];
    let (text_color, background) = grid_label_colors(palette);
    ui.with_font_and_size(Some(ui.current_font()), GRID_LABEL_FONT_SIZE, || {
        let mut last_longitude = [f32::NEG_INFINITY; 4];
        let mut last_equator = f32::NEG_INFINITY;
        for mark in longitude_label_marks(center, radius, yaw, pitch, min, max) {
            let label = format_longitude(mark.longitude);
            let text_size = ui.calc_text_size(&label);
            let position = match mark.anchor {
                LongitudeAnchor::Border(side) => {
                    let coordinate = border_coordinate(mark.point, side);
                    let slot = border_index(side);
                    if coordinate - last_longitude[slot] < LONGITUDE_LABEL_GAP {
                        continue;
                    }
                    last_longitude[slot] = coordinate;
                    border_label_position(mark.point, side, text_size, min, max)
                }
                LongitudeAnchor::Equator => {
                    let x_min = min[0] + 4.0;
                    let x_max = (max[0] - text_size[0] - 4.0).max(x_min);
                    let y_min = min[1] + 2.0;
                    let y_max = (max[1] - text_size[1] - 2.0).max(y_min);
                    let x = (mark.point[0] - text_size[0] * 0.5).clamp(x_min, x_max);
                    if x - last_equator < LONGITUDE_LABEL_GAP {
                        continue;
                    }
                    last_equator = x;
                    [x, (mark.point[1] + 4.0).clamp(y_min, y_max)]
                }
            };
            draw_grid_label(draw, position, text_size, &label, text_color, background);
        }

        let mut last_latitude = [f32::NEG_INFINITY; 4];
        for mark in latitude_label_marks(center, radius, yaw, pitch, min, max) {
            let coordinate = border_coordinate(mark.point, mark.side);
            let slot = border_index(mark.side);
            if coordinate - last_latitude[slot] < LATITUDE_LABEL_GAP {
                continue;
            }
            last_latitude[slot] = coordinate;
            let label = format_latitude(mark.latitude);
            let text_size = ui.calc_text_size(&label);
            let position = match mark.anchor {
                LabelAnchor::Border => {
                    border_label_position(mark.point, mark.side, text_size, min, max)
                }
                LabelAnchor::Limb => {
                    limb_label_position(mark.point, mark.side, text_size, min, max)
                }
            };
            draw_grid_label(draw, position, text_size, &label, text_color, background);
        }
    });
}

fn border_label_position(
    point: [f32; 2],
    side: ViewBorder,
    size: [f32; 2],
    min: [f32; 2],
    max: [f32; 2],
) -> [f32; 2] {
    let x_min = min[0] + 4.0;
    let x_max = (max[0] - size[0] - 4.0).max(x_min);
    let y_min = min[1] + 2.0;
    let y_max = (max[1] - size[1] - 2.0).max(y_min);
    match side {
        ViewBorder::Left => [x_min, (point[1] - size[1] * 0.5).clamp(y_min, y_max)],
        ViewBorder::Right => [x_max, (point[1] - size[1] * 0.5).clamp(y_min, y_max)],
        ViewBorder::Top => [(point[0] - size[0] * 0.5).clamp(x_min, x_max), y_min],
        ViewBorder::Bottom => [(point[0] - size[0] * 0.5).clamp(x_min, x_max), y_max],
    }
}

fn limb_label_position(
    point: [f32; 2],
    side: ViewBorder,
    size: [f32; 2],
    min: [f32; 2],
    max: [f32; 2],
) -> [f32; 2] {
    let x_min = min[0] + 4.0;
    let x_max = (max[0] - size[0] - 4.0).max(x_min);
    let y_min = min[1] + 2.0;
    let y_max = (max[1] - size[1] - 2.0).max(y_min);
    let y = (point[1] - size[1] * 0.5).clamp(y_min, y_max);
    match side {
        ViewBorder::Left => [(point[0] - size[0] - 8.0).clamp(x_min, x_max), y],
        ViewBorder::Right => [(point[0] + 8.0).clamp(x_min, x_max), y],
        ViewBorder::Top | ViewBorder::Bottom => border_label_position(point, side, size, min, max),
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn draw_globe_grid_labels(
    ui: &Ui,
    draw: &dear_app::imgui::DrawListMut<'_>,
    cursor: [f32; 2],
    area: [f32; 2],
    center: [f32; 2],
    radius: f32,
    yaw: f32,
    pitch: f32,
    palette: &Palette,
) {
    let (text_color, background) = grid_label_colors(palette);
    let right = cursor[0] + area[0];
    let bottom = cursor[1] + area[1];
    let globe_fits = center[0] - radius >= cursor[0]
        && center[0] + radius <= right
        && center[1] - radius >= cursor[1]
        && center[1] + radius <= bottom;
    if !globe_fits {
        draw_globe_border_labels(ui, draw, cursor, area, center, radius, yaw, pitch, palette);
        return;
    }
    ui.with_font_and_size(Some(ui.current_font()), GRID_LABEL_FONT_SIZE, || {
        let mut last_x = f32::NEG_INFINITY;
        for (equator, longitude) in visible_equator_marks(center, radius, yaw, pitch, 30) {
            let label = format_longitude(longitude);
            let text_size = ui.calc_text_size(&label);
            let position_x = (equator[0] - text_size[0] * 0.5).clamp(
                cursor[0] + 4.0,
                (right - text_size[0] - 4.0).max(cursor[0] + 4.0),
            );
            let position_y = (equator[1] + 4.0).clamp(
                cursor[1] + 2.0,
                (bottom - text_size[1] - 2.0).max(cursor[1] + 2.0),
            );
            if position_x - last_x < LONGITUDE_LABEL_GAP {
                continue;
            }
            last_x = position_x;
            draw_grid_label(
                draw,
                [position_x, position_y],
                text_size,
                &label,
                text_color,
                background,
            );
        }

        let mut last_y = f32::INFINITY;
        for (y, latitude) in visible_latitude_edge_marks(center, radius, pitch, 30) {
            let label = format_latitude(latitude);
            let text_size = ui.calc_text_size(&label);
            let dy = y - center[1];
            let left = center[0] - (radius * radius - dy * dy).max(0.0).sqrt() - 8.0;
            let position = [
                (left - text_size[0]).clamp(
                    cursor[0] + 4.0,
                    (right - text_size[0] - 4.0).max(cursor[0] + 4.0),
                ),
                (y - text_size[1] * 0.5).clamp(
                    cursor[1] + 2.0,
                    (bottom - text_size[1] - 2.0).max(cursor[1] + 2.0),
                ),
            ];
            if last_y - y < LATITUDE_LABEL_GAP {
                continue;
            }
            last_y = y;
            draw_grid_label(draw, position, text_size, &label, text_color, background);
        }
    });
}

const AUTO_CENTER_DURATION: Duration = Duration::from_millis(500);

impl GlobeRotation {
    fn toward(start_yaw: f32, start_pitch: f32, longitude: f32, latitude: f32) -> Option<Self> {
        let target_yaw = -longitude.to_radians();
        let target_pitch = latitude.to_radians().clamp(-1.5, 1.5);
        let yaw_delta = (target_yaw - start_yaw + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        if yaw_delta.abs() < 0.01 && (target_pitch - start_pitch).abs() < 0.01 {
            return None;
        }
        Some(Self {
            start_yaw,
            yaw_delta,
            start_pitch,
            target_pitch,
            started_at: Instant::now(),
        })
    }

    fn angles_at(self, now: Instant) -> (f32, f32, bool) {
        let progress = (now.saturating_duration_since(self.started_at).as_secs_f32()
            / AUTO_CENTER_DURATION.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = progress * progress * (3.0 - 2.0 * progress);
        (
            self.start_yaw + self.yaw_delta * eased,
            self.start_pitch + (self.target_pitch - self.start_pitch) * eased,
            progress >= 1.0,
        )
    }
}

pub(in crate::app) fn globe_fit_zoom(
    extent: &GeospatialExtent,
    zoom_min: f32,
    zoom_max: f32,
) -> f32 {
    let half_lon = (extent.longitude_span * 0.5)
        .to_radians()
        .min(std::f32::consts::FRAC_PI_2);
    let half_lat = (extent.latitude_span * 0.5)
        .to_radians()
        .min(std::f32::consts::FRAC_PI_2);
    let angular = half_lon.sin().max(half_lat.sin()).max(1e-6);
    let fill = 0.85 * 0.5 / 0.43;
    (fill / angular)
        .max(1.0)
        .clamp(zoom_min, zoom_max.max(zoom_min))
}

impl App {
    fn try_center_dataset(&mut self, key: Option<&MapKey>, scan_filter: ScanFilter) {
        if !self.pane.geo.globe_auto_center_pending {
            return;
        }
        let (Some(key), Some((cached, result))) = (key, self.pane.geo.map_overview_cache.as_ref())
        else {
            return;
        };
        if cached != key {
            return;
        }
        let extent = result
            .as_ref()
            .ok()
            .and_then(|data| geospatial_extent(&data.points, scan_filter));
        self.pane.geo.globe_auto_center_pending = false;
        if let Some(extent) = extent {
            let [longitude, latitude] = extent.center;
            self.pane.geo.globe_rotation = GlobeRotation::toward(
                self.pane.geo.globe_yaw,
                self.pane.geo.globe_pitch,
                longitude,
                latitude,
            );
            if self.pane.geo.globe_auto_fit {
                self.pane.geo.globe_zoom = globe_fit_zoom(
                    &extent,
                    self.settings.globe_zoom_min,
                    self.settings.globe_zoom_max,
                );
            }
        }
    }

    pub(crate) fn draw_globe_view(&mut self, ui: &Ui) {
        let exporting = self.session.pending_export.is_some();
        let GeoFigureData {
            source,
            options,
            encoding_supported,
            overview_key,
        } = self.prepare_geo_figure(GeoFigureKind::Globe);
        self.poll_satellite_animation(source.as_ref());
        let quartile_selection = source.as_ref().map(|source| source.selection.clone());
        let quantile_ranges = if self.pane.geo.globe_colorbar.wants_quartiles(&self.settings) {
            quartile_selection
                .as_ref()
                .map(|selection| self.poll_statistics_quantile_ranges(selection))
                .unwrap_or_default()
        } else {
            QuantileRanges::default()
        };
        let Some(layout) = geo_figure_layout(
            ui,
            &self.settings,
            source.as_ref(),
            self.pane.geo.globe_footer_height,
            GeoFigureKind::Globe,
        ) else {
            return;
        };
        self.pane.view_rect = layout.view_rect();
        self.pane.figure_rect = [
            layout.cursor[0],
            layout.cursor[1],
            layout.area[0],
            layout.area[1],
        ];
        let legend_width = layout.legend_width;
        let value_name = self.value_name();
        let value_units = self.value_units();
        let area = layout.area;
        let cursor = layout.cursor;
        let center = [cursor[0] + area[0] * 0.5, cursor[1] + area[1] * 0.5];
        let radius = (area[0].min(area[1]) * 0.43 * self.pane.geo.globe_zoom).max(10.0);
        let captured = resolution_captures_pointer(ui, &self.pane.geo.resolution)
            || self.pane.spectrum.captures_pointer(ui)
            || satellite_animation_captures_pointer(ui, &self.pane.geo.satellite_animation);
        ui.set_next_item_allow_overlap();
        ui.invisible_button("##globe_canvas", area);
        let controls_cursor = ui.cursor_screen_pos();
        let mouse = ui.io().mouse_pos();
        let within =
            (mouse[0] - center[0]).powi(2) + (mouse[1] - center[1]).powi(2) <= radius.powi(2);
        let hovered = ui.is_item_hovered() && within && !captured;
        if hovered && ui.io().mouse_wheel() != 0.0 {
            self.pane.geo.globe_auto_center_pending = false;
            self.pane.geo.globe_zoom = (self.pane.geo.globe_zoom
                * self.settings.globe_zoom_factor.powf(ui.io().mouse_wheel()))
            .clamp(self.settings.globe_zoom_min, self.settings.globe_zoom_max);
        }
        if !captured
            && ui.is_item_active()
            && ui.is_mouse_dragging(dear_app::imgui::MouseButton::Left)
        {
            self.pane.geo.globe_auto_center_pending = false;
            self.pane.geo.globe_rotation = None;
            let d = ui.io().mouse_delta();
            self.pane.geo.globe_yaw += d[0] / radius;
            self.pane.geo.globe_pitch =
                (self.pane.geo.globe_pitch + d[1] / radius).clamp(-1.5, 1.5);
        }
        self.try_center_dataset(overview_key.as_ref(), options.scan_filter);
        if let Some(rotation) = self.pane.geo.globe_rotation {
            let (yaw, pitch, finished) = rotation.angles_at(Instant::now());
            self.pane.geo.globe_yaw = yaw;
            self.pane.geo.globe_pitch = pitch;
            if finished {
                self.pane.geo.globe_rotation = None;
            }
        }
        let visible = globe_visible_bounds(
            radius,
            area,
            self.pane.geo.globe_yaw,
            self.pane.geo.globe_pitch,
        );
        let yaw = self.pane.geo.globe_yaw;
        let pitch = self.pane.geo.globe_pitch;
        let screen_area = |overview: &MapData, window: MapSourceWindow| {
            projected_screen_area(
                overview,
                window,
                [
                    cursor[0],
                    cursor[1],
                    cursor[0] + area[0],
                    cursor[1] + area[1],
                ],
                |_point, corner| {
                    let projected = project(corner[0], corner[1], center, radius, yaw, pitch);
                    (projected.depth >= 0.0).then_some(projected.point)
                },
            )
        };
        let (resolution_limit, max_points, key) = self.resolve_geo_detail(
            source.as_ref(),
            options,
            overview_key.as_ref(),
            [visible.west, visible.south, visible.east, visible.north],
            self.pane.geo.globe_zoom,
            screen_area,
        );
        let detail_enabled = self.pane.geo.globe_zoom >= self.settings.earth_background_globe_zoom;
        if detail_enabled {
            let pixels_per_degree =
                globe_detail_pixels_per_degree(radius, ui.io().display_framebuffer_scale());
            self.ensure_earth_detail(
                visible,
                pixels_per_degree,
                self.settings.earth_background_detail_buffer,
            );
        }
        let earth_textures = self.earth_render_textures(detail_enabled);
        let draw = ui.get_window_draw_list();
        let clip = draw.push_clip_rect(cursor, [cursor[0] + area[0], cursor[1] + area[1]], true);
        let palette = &self.settings.palette;
        let ocean = palette.panel;
        draw.add_circle(center, radius, ocean).filled(true).build();
        draw.add_circle(center, radius, palette.border).build();
        if let Some(textures) = earth_textures {
            let (longitudes, latitudes) = earth_texture_axes(
                textures.detail.map(|(_, bounds)| bounds),
                visible,
                radius,
                self.settings.globe_texture_error
                    / ui.io()
                        .display_framebuffer_scale()
                        .into_iter()
                        .fold(1.0_f32, f32::max),
            );
            for latitude in latitudes.windows(2) {
                let [south, north] = [latitude[0], latitude[1]];
                for longitude in longitudes.windows(2) {
                    let [west, east] = [longitude[0], longitude[1]];
                    let (texture, u0, v0, u1, v1) = match textures.detail {
                        Some((detail, bounds))
                            if bounds.contains_span(west, south, east, north) =>
                        {
                            let longitude_span = bounds.width().max(1e-9);
                            let latitude_span = bounds.height().max(1e-9);
                            (
                                detail,
                                ((west - bounds.west) / longitude_span).clamp(0.0, 1.0) as f32,
                                ((bounds.north - north) / latitude_span).clamp(0.0, 1.0) as f32,
                                ((east - bounds.west) / longitude_span).clamp(0.0, 1.0) as f32,
                                ((bounds.north - south) / latitude_span).clamp(0.0, 1.0) as f32,
                            )
                        }
                        _ => (
                            textures.base,
                            (west as f32 + 180.0) / 360.0,
                            (90.0 - north as f32) / 180.0,
                            (east as f32 + 180.0) / 360.0,
                            (90.0 - south as f32) / 180.0,
                        ),
                    };
                    let projection = GlobeProjection {
                        center,
                        radius,
                        yaw: self.pane.geo.globe_yaw,
                        pitch: self.pane.geo.globe_pitch,
                    };
                    let corners = [
                        projection.project_f64(west, north),
                        projection.project_f64(east, north),
                        projection.project_f64(east, south),
                        projection.project_f64(west, south),
                    ];
                    draw_visible_texture_patch(
                        &draw,
                        texture,
                        [
                            TextureVertex {
                                projected: corners[0],
                                uv: [u0, v0],
                            },
                            TextureVertex {
                                projected: corners[1],
                                uv: [u1, v0],
                            },
                            TextureVertex {
                                projected: corners[2],
                                uv: [u1, v1],
                            },
                            TextureVertex {
                                projected: corners[3],
                                uv: [u0, v1],
                            },
                        ],
                    );
                }
            }
        }
        // Graticule and bundled coastlines are depth-tested against the visible hemisphere.
        for lon in (-150..=180).step_by(30) {
            let mut last = None;
            for lat in (-90..=90).step_by(2) {
                let p = project(
                    lon as f32,
                    lat as f32,
                    center,
                    radius,
                    self.pane.geo.globe_yaw,
                    self.pane.geo.globe_pitch,
                );
                if p.depth >= 0.0 {
                    if let Some(prev) = last {
                        draw.add_line(prev, p.point, mix_color(palette.border, ocean, 0.25))
                            .build();
                    }
                    last = Some(p.point);
                } else {
                    last = None;
                }
            }
        }
        for lat in (-60..=60).step_by(30) {
            let mut last = None;
            for lon in (-180..=180).step_by(2) {
                let p = project(
                    lon as f32,
                    lat as f32,
                    center,
                    radius,
                    self.pane.geo.globe_yaw,
                    self.pane.geo.globe_pitch,
                );
                if p.depth >= 0.0 {
                    if let Some(prev) = last {
                        draw.add_line(prev, p.point, mix_color(palette.border, ocean, 0.25))
                            .build();
                    }
                    last = Some(p.point);
                } else {
                    last = None;
                }
            }
        }
        let shore = mix_color(palette.text, palette.muted, 0.35);
        for line in coastlines() {
            for seg in line.windows(2) {
                let a = project(
                    seg[0][0],
                    seg[0][1],
                    center,
                    radius,
                    self.pane.geo.globe_yaw,
                    self.pane.geo.globe_pitch,
                );
                let b = project(
                    seg[1][0],
                    seg[1][1],
                    center,
                    radius,
                    self.pane.geo.globe_yaw,
                    self.pane.geo.globe_pitch,
                );
                if a.depth >= 0.0 && b.depth >= 0.0 {
                    draw.add_line(a.point, b.point, shore)
                        .thickness(1.15)
                        .build();
                }
            }
        }
        if let Some(source) = &source {
            if source.spectrum_canvas_eligible() {
                self.pane.spectrum.canvas = Some(super::spectrum::SpectrumCanvas::geographic(
                    [
                        cursor[0],
                        cursor[1],
                        cursor[0] + area[0],
                        cursor[1] + area[1],
                    ],
                    source.geolocation.clone(),
                    SpectrumProjection::Globe(GlobeProjection {
                        center,
                        radius,
                        yaw: self.pane.geo.globe_yaw,
                        pitch: self.pane.geo.globe_pitch,
                    }),
                ));
            }
        }
        let visible = self.visible_geo_data(overview_key.as_ref(), key.as_ref());
        let mut log_scale = self.pane.geo.globe_log_scale;
        let auto_range = self
            .geo_overview_data(overview_key.as_ref())
            .and_then(|data| data.ranges.select(log_scale));
        let mut resolved = self.pane.geo.globe_colorbar.resolve(
            &self.settings,
            auto_range,
            quantile_ranges,
            log_scale,
        );
        let range = resolved.range;
        let mut hover_heading = "Map point";
        let map_ok = visible.top().is_some();
        let map_error = visible.error.map(str::to_owned);
        let mut nearest: Option<(&MapPoint, f32)> = None;
        let mut nearest_rgb = None;
        let mut export_legend_rect = None;
        let filled_footprints = options.pixel_style == 2;
        for (data, overlay) in visible.layers() {
            let Some(data) = data else {
                continue;
            };
            let stride = geo_render_stride(
                data.points.len(),
                max_points,
                options.pixel_style,
                data.has_footprints,
            );
            let dense = data.points.len().div_ceil(stride) > DENSE_GEO_POINT_THRESHOLD;
            let overlay_window = if overlay {
                key.as_ref().map(|key| key.window)
            } else {
                None
            };
            let layer_clip = visible.layer_clip(overlay, key.as_ref().map(|key| key.window));
            let draw_points = || {
                for (point_index, point) in data.points.iter().enumerate().step_by(stride) {
                    if let (Some(window), Some(cells)) =
                        (overlay_window, data.source_cells.as_ref())
                    {
                        if cells
                            .get(point_index)
                            .is_some_and(|cell| !cell.intersects(window))
                        {
                            continue;
                        }
                    }
                    if !options.scan_filter.allows(point.scan_direction) {
                        continue;
                    }
                    if !self
                        .pane
                        .geo
                        .visibility
                        .allows_class(point.value, point.special)
                    {
                        continue;
                    }
                    let cell = data
                        .source_cells
                        .as_ref()
                        .and_then(|cells| cells.get(point_index))
                        .copied();
                    let p = project(
                        point.longitude,
                        point.latitude,
                        center,
                        radius,
                        self.pane.geo.globe_yaw,
                        self.pane.geo.globe_pitch,
                    );
                    if p.depth < 0. {
                        continue;
                    }
                    let mut color =
                        observation_color(point, range, &self.settings, palette, log_scale);
                    let brightness = 0.48 + 0.52 * p.depth.clamp(0., 1.);
                    for channel in &mut color[..3] {
                        *channel *= brightness;
                    }
                    color[3] *= options.opacity;
                    let mut hover_distance: Option<f32> = None;
                    if options.pixel_style != 0 && point.footprint.is_some() {
                        let fragments = layer_clip.fragments(point.footprint.unwrap(), cell);
                        if fragments.is_empty() {
                            continue;
                        }
                        for fragment in fragments.iter() {
                            let projected = fragment.polygon.map(|corner| {
                                project(
                                    corner[0],
                                    corner[1],
                                    center,
                                    radius,
                                    self.pane.geo.globe_yaw,
                                    self.pane.geo.globe_pitch,
                                )
                            });
                            if projected.iter().any(|corner| corner.depth < 0.) {
                                continue;
                            }
                            let polygon = projected.map(|corner| corner.point);
                            draw_geo_fragment(
                                &draw,
                                polygon,
                                fragment.edges,
                                color,
                                options.pixel_style,
                            );
                            if hovered {
                                if let Some(distance) = pixel_hover_distance(
                                    mouse,
                                    p.point,
                                    Some(&polygon),
                                    options.pixel_style,
                                ) {
                                    hover_distance = Some(
                                        hover_distance.map_or(distance, |old| old.min(distance)),
                                    );
                                }
                            }
                        }
                    } else {
                        if !layer_clip.allows_marker(cell)
                            || p.point[0] < cursor[0] - 32.
                            || p.point[0] > cursor[0] + area[0] + 32.
                            || p.point[1] < cursor[1] - 32.
                            || p.point[1] > cursor[1] + area[1] + 32.
                        {
                            continue;
                        }
                        if filled_footprints && !dense {
                            draw.with_draw_flags(dear_app::imgui::DrawFlags::AA_FILL, true, || {
                                draw_geo_point(
                                    &draw,
                                    p.point,
                                    self.settings.map_point_radius,
                                    color,
                                    false,
                                )
                            });
                        } else {
                            draw_geo_point(
                                &draw,
                                p.point,
                                self.settings.map_point_radius,
                                color,
                                dense,
                            );
                        }
                        if hovered {
                            hover_distance =
                                pixel_hover_distance(mouse, p.point, None, options.pixel_style);
                        }
                    }
                    if let Some(distance) = hover_distance {
                        if nearest.is_none_or(|(_, old)| distance <= old) {
                            nearest = Some((point, distance));
                            hover_heading = geo_hover_heading(data);
                            nearest_rgb = data
                                .rgb_samples
                                .as_ref()
                                .map(|samples| samples.values[point_index]);
                        }
                    }
                }
            };
            with_seamless_footprint_fills(&draw, filled_footprints, draw_points);
        }
        let render_badge = geo_figure_render_badge(visible.top(), visible.current, exporting);
        let mut hovered_pics = false;
        if options.show_pics {
            for (i, site) in self.settings.pics_sites.iter().enumerate() {
                if self
                    .pane
                    .geo
                    .selected_site_group
                    .as_deref()
                    .is_some_and(|group| site.category != group)
                {
                    continue;
                }
                let p = project(
                    site.center[0],
                    site.center[1],
                    center,
                    radius,
                    self.pane.geo.globe_yaw,
                    self.pane.geo.globe_pitch,
                );
                if p.depth < 0.0 {
                    continue;
                }
                for region in &site.regions {
                    let [w, s, e, n] = region.bounds;
                    let corners = [[w, s], [e, s], [e, n], [w, n]].map(|c| {
                        project(
                            c[0],
                            c[1],
                            center,
                            radius,
                            self.pane.geo.globe_yaw,
                            self.pane.geo.globe_pitch,
                        )
                    });
                    if corners.iter().all(|p| p.depth >= 0.0) {
                        let c = if i + 1 == self.pane.geo.selected_pics {
                            palette.accent
                        } else {
                            palette.pics_region
                        };
                        let mut fill = c;
                        fill[3] = 0.12;
                        draw.add_quad_filled(
                            corners[0].point,
                            corners[1].point,
                            corners[2].point,
                            corners[3].point,
                            fill,
                        );
                        draw.add_quad(
                            corners[0].point,
                            corners[1].point,
                            corners[2].point,
                            corners[3].point,
                            c,
                            1.4,
                            dear_app::imgui::DrawFlags::NONE,
                        );
                    }
                }
                draw.add_circle(p.point, 3.5, palette.accent)
                    .filled(true)
                    .build();
                let d = (p.point[0] - mouse[0]).powi(2) + (p.point[1] - mouse[1]).powi(2);
                if hovered && d < 100.0 {
                    hovered_pics = true;
                    show_plain_tip(
                        ui,
                        &format!(
                            "{} ({})\n{:.3}°, {:.3}°",
                            site.name, site.country, site.center[1], site.center[0]
                        ),
                    );
                }
            }
        }
        if self.pane.geo.satellite_animation.panel_open && !exporting {
            if let Some(track) = self.pane.geo.satellite_animation.display_track() {
                let progress = self.pane.geo.satellite_animation.display_progress();
                draw_satellite_overlay(
                    &draw,
                    center,
                    radius,
                    self.pane.geo.globe_yaw,
                    self.pane.geo.globe_pitch,
                    track,
                    progress,
                    &self.settings,
                    palette,
                );
            }
        }
        if self.settings.map_grid_labels {
            draw_globe_grid_labels(
                ui,
                &draw,
                cursor,
                area,
                center,
                radius,
                self.pane.geo.globe_yaw,
                self.pane.geo.globe_pitch,
                palette,
            );
        }
        drop(clip);
        drop(draw);
        let nearest =
            nearest.map(|(point, _)| (point.latitude, point.longitude, point.value, point.special));
        if map_ok {
            draw_value_badge(
                ui,
                palette,
                cursor,
                [cursor[0] + area[0], cursor[1] + area[1]],
                &value_name,
                value_units.as_deref(),
            );
        }
        draw_geo_figure_resolution_badge(
            ui,
            palette,
            cursor,
            [cursor[0] + area[0], cursor[1] + area[1]],
            render_badge,
            resolution_limit,
            &mut self.pane.geo.resolution,
            self.settings.tutorial_tips,
            "globe",
            exporting,
        );
        if map_ok {
            let legend = layout.legend_geometry(encoding_supported, exporting);
            export_legend_rect = if source.as_ref().is_some_and(|source| source.rgb) {
                None
            } else {
                Some(legend.export_rect)
            };
            let interaction = draw_geo_figure_legend(
                ui,
                "globe",
                legend,
                value_units.as_deref(),
                &mut self.pane.geo.globe_colorbar,
                &mut resolved,
                source.as_ref().is_some_and(|source| source.rgb),
                &mut log_scale,
                exporting,
                &self.settings,
            );
            self.handle_colorbar_interaction(interaction);
            show_geo_nearest_tooltip(
                &mut self.pane.hover_tip,
                ui,
                nearest,
                nearest_rgb,
                hover_heading,
                hovered && !exporting,
                hovered_pics,
                source.as_ref(),
                &self.pane.label_metadata,
                &self.settings,
            );
        }
        draw_geo_figure_status(
            ui,
            GeoFigureKind::Globe,
            &self.settings.palette,
            map_ok,
            map_error.as_deref(),
            source.is_some(),
        );
        self.pane.figure_legend_rect = export_legend_rect;
        self.pane.geo.globe_log_scale = log_scale;
        let nav = self.draw_geo_figure_navigation(
            ui,
            "globe",
            layout.navigation_origin(),
            legend_width,
            self.pane.geo.globe_zoom,
            exporting,
            source.is_some(),
            encoding_supported,
        );
        match nav {
            PlotNavAction::Reset => {
                self.pane.geo.globe_auto_center_pending = false;
                self.pane.geo.globe_rotation = None;
                self.pane.geo.globe_yaw = 0.0;
                self.pane.geo.globe_pitch = 0.0;
                self.pane.geo.globe_zoom = 1.0;
            }
            PlotNavAction::Center => {
                self.pane.geo.globe_auto_center_pending = true;
                self.pane.geo.globe_rotation = None;
                self.try_center_dataset(overview_key.as_ref(), options.scan_filter);
            }
            PlotNavAction::ZoomOut | PlotNavAction::ZoomIn => {
                self.pane.geo.globe_auto_center_pending = false;
                let step = if nav == PlotNavAction::ZoomIn { 1 } else { -1 };
                self.pane.geo.globe_zoom = (self.pane.geo.globe_zoom
                    * self.settings.globe_zoom_factor.powi(step))
                .clamp(self.settings.globe_zoom_min, self.settings.globe_zoom_max);
            }
            PlotNavAction::None => {}
        }
        ui.set_cursor_screen_pos(controls_cursor);
        if self.draw_geo_figure_controls(ui, GeoFigureKind::Globe, source.as_ref()) {
            self.pane.geo.globe_auto_center_pending = false;
            self.pane.geo.globe_rotation = None;
            if let Some(site) = self
                .pane
                .geo
                .selected_pics
                .checked_sub(1)
                .and_then(|i| self.settings.pics_sites.get(i))
            {
                self.pane.geo.globe_yaw = -site.center[0].to_radians();
                self.pane.geo.globe_pitch = site.center[1].to_radians().clamp(-1.5, 1.5);
                self.pane.geo.globe_zoom = self
                    .settings
                    .map_site_zoom
                    .min(self.settings.globe_zoom_max);
            } else {
                self.pane.geo.globe_yaw = 0.0;
                self.pane.geo.globe_pitch = 0.0;
                self.pane.geo.globe_zoom = 1.0;
            }
        }
        self.pane.geo.globe_footer_height = layout.footer_height(ui);
        let satellite_source = source
            .as_ref()
            .filter(|source| source.geolocation.satellite.is_some());
        if let Some(source) = satellite_source {
            self.draw_satellite_animation_bubble(
                ui,
                source,
                cursor,
                [cursor[0] + area[0], cursor[1] + area[1]],
                exporting,
            );
        } else if self.pane.geo.satellite_animation.panel_open {
            self.pane.geo.satellite_animation.close_panel();
        }
    }
}

#[cfg(test)]
mod centering_tests {
    use super::*;

    fn point(longitude: f32, latitude: f32) -> MapPoint {
        MapPoint {
            rgb: None,
            longitude,
            latitude,
            value: 1.0,
            special: None,
            scan_direction: None,
            footprint: None,
        }
    }

    #[test]
    fn globe_texture_interpolation_stays_within_physical_pixel_error() {
        // The first location previously had a reproducible 42-pixel offset.
        for (longitude, latitude) in [(-83.55_f32, 9.0_f32), (35.0, 80.0), (179.95, -45.0)] {
            for (zoom, scale) in [(2.0, 1.0), (1024.0, 1.0), (4096.0, 2.0)] {
                let radius = 800.0 * 0.43 * zoom;
                let yaw = -longitude.to_radians();
                let pitch = latitude.to_radians();
                let visible = globe_visible_bounds(radius, [1000., 800.], yaw, pitch);
                let (longitudes, latitudes) =
                    earth_texture_axes(None, visible, radius, 0.5 / scale);
                let projection = GlobeProjection {
                    center: [500., 400.],
                    radius,
                    yaw,
                    pitch,
                };
                let mut checked = 0;
                for ys in latitudes.windows(2) {
                    for xs in longitudes.windows(2) {
                        let nw = projection.project_f64(xs[0], ys[1]).point;
                        let ne = projection.project_f64(xs[1], ys[1]).point;
                        let se = projection.project_f64(xs[1], ys[0]).point;
                        let sw = projection.project_f64(xs[0], ys[0]).point;
                        for (u, v) in [(0.5_f32, 0.5_f32), (0.25, 0.75), (0.75, 0.25)] {
                            let sample = projection
                                .project_f64(
                                    xs[0] + f64::from(u) * (xs[1] - xs[0]),
                                    ys[1] - f64::from(v) * (ys[1] - ys[0]),
                                )
                                .point;
                            // Offscreen patches are irrelevant to visible alignment.
                            if !(0.0..=1000.0).contains(&sample[0])
                                || !(0.0..=800.0).contains(&sample[1])
                            {
                                continue;
                            }
                            let at = |i: usize| {
                                if v <= u {
                                    (1.0 - u) * nw[i] + (u - v) * ne[i] + v * se[i]
                                } else {
                                    (1.0 - v) * nw[i] + u * se[i] + (v - u) * sw[i]
                                }
                            };
                            let error = (sample[0] - at(0)).hypot(sample[1] - at(1)) * scale;
                            checked += 1;
                            assert!(error <= 0.55, "{longitude},{latitude}, zoom {zoom}, scale {scale}: {error} pixels");
                        }
                    }
                }
                assert!(checked > 0, "alignment check must include visible samples");
            }
        }
    }

    #[test]
    fn close_zoom_texture_mesh_covers_the_entire_detail_window() {
        let detail = EarthBounds {
            west: -85.7,
            east: -81.416_666_666_666_67,
            south: 6.866_666_666_666_674,
            north: 11.150_000_000_000_006,
        };
        let (longitudes, latitudes) = earth_texture_axes(
            Some(detail),
            EarthBounds {
                west: -180.0,
                east: 180.0,
                south: -90.0,
                north: 90.0,
            },
            100.0,
            0.5,
        );
        let mut detail_area = 0.0;
        let mut world_area = 0.0;
        for latitude in latitudes.windows(2) {
            for longitude in longitudes.windows(2) {
                let [west, east] = [longitude[0], longitude[1]];
                let [south, north] = [latitude[0], latitude[1]];
                let area = (east - west) * (north - south);
                assert!(area > 0.0);
                world_area += area;
                if detail.contains_span(west, south, east, north) {
                    detail_area += area;
                }
            }
        }
        assert!((world_area - 360.0 * 180.0).abs() < 1e-6);
        assert!((detail_area - detail.width() * detail.height()).abs() < 1e-9);
        // Exact base-grid boundaries must not create zero-area patches.
        let (longitudes, latitudes) = earth_texture_axes(
            Some(EarthBounds {
                west: -85.0,
                east: -80.0,
                south: 5.0,
                north: 10.0,
            }),
            EarthBounds {
                west: -180.0,
                east: 180.0,
                south: -90.0,
                north: 90.0,
            },
            100.0,
            0.5,
        );
        assert!(longitudes.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(latitudes.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn date_line_dataset_centers_on_visible_hemisphere() {
        let points = [point(179.0, 20.0), point(-179.0, 20.0)];
        let [longitude, latitude] = geospatial_center(&points, ScanFilter::Both).unwrap();
        assert!((longitude.abs() - 180.0).abs() < 0.01);
        assert!((latitude - 20.0).abs() < 0.01);
        for point in points {
            let projected = project(
                point.longitude,
                point.latitude,
                [0.0, 0.0],
                1.0,
                -longitude.to_radians(),
                latitude.to_radians(),
            );
            assert!(projected.depth > 0.99);
        }
    }

    #[test]
    fn invalid_and_globally_balanced_coordinates_do_not_move_globe() {
        assert_eq!(
            geospatial_center(&[point(f32::NAN, 0.0)], ScanFilter::Both),
            None
        );
        assert_eq!(
            geospatial_center(&[point(0.0, 0.0), point(180.0, 0.0)], ScanFilter::Both),
            None
        );
    }

    #[test]
    fn fit_zoom_makes_small_swaths_reachable_and_keeps_the_world_at_zoom_one() {
        let swath = GeospatialExtent {
            center: [-83.55, 9.0],
            longitude_span: 0.06,
            latitude_span: 0.05,
        };
        assert_eq!(globe_fit_zoom(&swath, 0.55, 1024.0), 1024.0);
        let world = GeospatialExtent {
            center: [0.0, 0.0],
            longitude_span: 360.0,
            latitude_span: 180.0,
        };
        assert_eq!(globe_fit_zoom(&world, 0.55, 1024.0), 1.0);
    }

    #[test]
    fn rotation_takes_short_path_from_current_orientation() {
        let start_yaw = 179.0_f32.to_radians();
        let rotation = GlobeRotation::toward(start_yaw, 0.0, 179.0, 30.0).unwrap();
        assert!(rotation.yaw_delta.abs() < 5.0_f32.to_radians());
        let (yaw, pitch, finished) = rotation.angles_at(rotation.started_at + AUTO_CENTER_DURATION);
        assert!(finished);
        assert!((yaw - (start_yaw + rotation.yaw_delta)).abs() < 1e-5);
        assert!((pitch - 30.0_f32.to_radians()).abs() < 1e-5);
    }
}

#[cfg(test)]
mod grid_label_tests {
    use super::*;

    #[test]
    fn longitude_labels_follow_the_visible_equator() {
        let marks = visible_equator_marks([100.0, 100.0], 80.0, 0.0, 0.0, 60);
        assert_eq!(
            marks
                .iter()
                .map(|(_, longitude)| *longitude)
                .collect::<Vec<_>>(),
            vec![-60, 0, 60]
        );
        assert!(marks.windows(2).all(|pair| pair[0].0[0] <= pair[1].0[0]));
        assert!(marks
            .iter()
            .all(|(point, _)| (point[1] - 100.0).abs() < 0.001));
    }

    #[test]
    fn latitude_labels_use_the_limb_height_of_each_parallel() {
        let level = visible_latitude_edge_marks([100.0, 100.0], 80.0, 0.0, 30);
        assert_eq!(
            level
                .iter()
                .map(|(_, latitude)| *latitude)
                .collect::<Vec<_>>(),
            vec![-60, -30, 0, 30, 60]
        );
        assert!(level.windows(2).all(|pair| pair[0].0 >= pair[1].0));

        let pitched = visible_latitude_edge_marks([100.0, 100.0], 80.0, 30.0_f32.to_radians(), 30);
        let north_60 = pitched
            .iter()
            .find(|(_, latitude)| *latitude == 60)
            .unwrap()
            .0;
        assert!((north_60 - 20.0).abs() < 0.5);
    }

    #[test]
    fn latitude_labels_skip_parallels_that_miss_the_limb() {
        let marks = visible_latitude_edge_marks([100.0, 100.0], 80.0, 45.0_f32.to_radians(), 30);
        assert_eq!(
            marks
                .iter()
                .map(|(_, latitude)| *latitude)
                .collect::<Vec<_>>(),
            vec![-30, 0, 30]
        );
    }

    #[test]
    fn zoomed_longitude_ticks_snap_to_the_border_intersection() {
        let min = [-100.0, -50.0];
        let max = [100.0, 50.0];
        let points = meridian_samples(0.0, [0.0, 0.0], 1000.0, 0.0, 0.0);
        let crossings = border_crossings(&points, min, max);
        let (point, side) = choose_border(&crossings, LONGITUDE_BORDERS).unwrap();
        assert_eq!(side, ViewBorder::Bottom);
        assert!(point[0].abs() < 0.1);
        assert!((point[1] - 50.0).abs() < 0.1);
    }

    #[test]
    fn zoomed_latitude_ticks_snap_to_the_border_intersection() {
        let min = [-100.0, -50.0];
        let max = [100.0, 50.0];
        let points = parallel_samples(0.0, [0.0, 0.0], 1000.0, 0.0, 0.0);
        let crossings = border_crossings(&points, min, max);
        let (point, side) = choose_border(&crossings, LATITUDE_BORDERS).unwrap();
        assert_eq!(side, ViewBorder::Left);
        assert!((point[0] + 100.0).abs() < 0.1);
        assert!(point[1].abs() < 0.1);
    }

    #[test]
    fn border_labels_sit_just_inside_the_viewport() {
        let min = [-100.0, -50.0];
        let max = [100.0, 50.0];
        let bottom = border_label_position([0.0, 50.0], ViewBorder::Bottom, [20.0, 10.0], min, max);
        assert!((bottom[0] + 10.0).abs() < 0.1);
        assert!((bottom[1] - 38.0).abs() < 0.1);
        let left = border_label_position([-100.0, 0.0], ViewBorder::Left, [20.0, 10.0], min, max);
        assert!((left[0] + 96.0).abs() < 0.1);
        assert!((left[1] + 5.0).abs() < 0.1);
    }

    #[test]
    fn grid_lines_tangent_to_the_border_are_not_labeled() {
        let min = [-100.0, -50.0];
        let max = [100.0, 50.0];
        let tangent = [([0.0, -50.0], 1.0), ([100.0, -50.0], 1.0)];
        assert!(!crosses_visible_interior(&tangent, min, max));
        let through = [([0.0, -50.0], 1.0), ([0.0, 0.0], 1.0)];
        assert!(crosses_visible_interior(&through, min, max));
    }

    #[test]
    fn top_bottom_clipped_globe_labels_visible_side_limbs() {
        let min = [-150.0, -60.0];
        let max = [150.0, 60.0];
        let marks = latitude_label_marks([0.0, 0.0], 100.0, 0.0, 0.0, min, max);
        let mut latitudes = marks.iter().map(|mark| mark.latitude).collect::<Vec<_>>();
        latitudes.sort();
        assert_eq!(latitudes, vec![-30, 0, 30]);
        assert!(marks.iter().all(|mark| mark.anchor == LabelAnchor::Limb));
        assert!(marks.iter().all(|mark| mark.side == ViewBorder::Left));
        let equator = marks.iter().find(|mark| mark.latitude == 0).unwrap();
        assert!((equator.point[0] + 100.0).abs() < 0.1);
        assert!(equator.point[1].abs() < 0.1);
        let north = marks.iter().find(|mark| mark.latitude == 30).unwrap();
        assert!((north.point[0] + 86.6025).abs() < 0.1);
        assert!((north.point[1] + 50.0).abs() < 0.1);

        let longitudes = longitude_label_marks([0.0, 0.0], 100.0, 0.0, 0.0, min, max);
        assert!(!longitudes.is_empty());
        assert!(longitudes
            .iter()
            .all(|mark| matches!(mark.anchor, LongitudeAnchor::Border(_))));
    }

    #[test]
    fn left_right_clipped_globe_labels_borders_and_central_meridians() {
        let min = [-60.0, -150.0];
        let max = [60.0, 150.0];
        let longitude_marks = longitude_label_marks([0.0, 0.0], 100.0, 0.0, 0.0, min, max);
        for longitude in [-30, 0, 30] {
            let mark = longitude_marks
                .iter()
                .find(|mark| mark.longitude == longitude)
                .unwrap_or_else(|| panic!("missing longitude label {longitude}"));
            assert_eq!(mark.anchor, LongitudeAnchor::Equator);
            assert!((mark.point[1]).abs() < 0.1);
        }
        let west = longitude_marks
            .iter()
            .find(|mark| mark.longitude == -60)
            .unwrap();
        assert_eq!(west.anchor, LongitudeAnchor::Border(ViewBorder::Left));
        let east = longitude_marks
            .iter()
            .find(|mark| mark.longitude == 60)
            .unwrap();
        assert_eq!(east.anchor, LongitudeAnchor::Border(ViewBorder::Right));

        let latitude_marks = latitude_label_marks([0.0, 0.0], 100.0, 0.0, 0.0, min, max);
        for latitude in [-30, 0, 30] {
            let mark = latitude_marks
                .iter()
                .find(|mark| mark.latitude == latitude)
                .unwrap_or_else(|| panic!("missing latitude label {latitude}"));
            assert_eq!(mark.anchor, LabelAnchor::Border);
        }
        for latitude in [-60, 60] {
            let mark = latitude_marks
                .iter()
                .find(|mark| mark.latitude == latitude)
                .unwrap_or_else(|| panic!("missing latitude label {latitude}"));
            assert_eq!(mark.anchor, LabelAnchor::Limb);
        }
    }

    #[test]
    fn fully_clipped_globe_uses_border_longitude_labels() {
        let min = [-60.0, -60.0];
        let max = [60.0, 60.0];
        let marks = longitude_label_marks([0.0, 0.0], 100.0, 0.0, 0.0, min, max);
        assert!(!marks.is_empty());
        assert!(marks
            .iter()
            .all(|mark| matches!(mark.anchor, LongitudeAnchor::Border(_))));
    }

    #[test]
    fn tilted_top_bottom_clipped_globe_prefers_limb_labels_when_visible() {
        let min = [-150.0, -60.0];
        let max = [150.0, 60.0];
        let pitch = 30.0_f32.to_radians();
        let marks = latitude_label_marks([0.0, 0.0], 100.0, 0.0, pitch, min, max);
        let by_latitude = |latitude: i32| {
            marks
                .iter()
                .find(|mark| mark.latitude == latitude)
                .unwrap_or_else(|| panic!("missing latitude label {latitude}"))
        };
        for latitude in [-30, 0, 30] {
            let mark = by_latitude(latitude);
            assert_eq!(mark.anchor, LabelAnchor::Limb);
            assert_eq!(mark.side, ViewBorder::Left);
        }
        assert_eq!(by_latitude(60).anchor, LabelAnchor::Border);
        assert_eq!(by_latitude(60).side, ViewBorder::Top);
        assert!(marks.iter().all(|mark| mark.latitude != -60));
    }

    #[test]
    fn clipped_left_globe_moves_latitude_labels_to_the_visible_limb() {
        let min = [-60.0, -150.0];
        let max = [150.0, 150.0];
        let marks = latitude_label_marks([0.0, 0.0], 100.0, 0.0, 0.0, min, max);
        let equator = marks.iter().find(|mark| mark.latitude == 0).unwrap();
        assert_eq!(equator.anchor, LabelAnchor::Limb);
        assert_eq!(equator.side, ViewBorder::Right);
        assert!((equator.point[0] - 100.0).abs() < 0.1);
        let north = marks.iter().find(|mark| mark.latitude == 60).unwrap();
        assert_eq!(north.anchor, LabelAnchor::Limb);
        assert_eq!(north.side, ViewBorder::Left);
    }

    #[test]
    fn fully_clipped_globe_falls_back_to_border_latitude_labels() {
        let min = [-40.0, -40.0];
        let max = [40.0, 40.0];
        let marks = latitude_label_marks([0.0, 0.0], 100.0, 0.0, 0.0, min, max);
        assert!(!marks.is_empty());
        assert!(marks.iter().all(|mark| mark.anchor == LabelAnchor::Border));
        assert!(marks
            .iter()
            .all(|mark| mark.side == ViewBorder::Left || mark.side == ViewBorder::Right));
    }

    #[test]
    fn limb_labels_stay_outside_the_globe_and_inside_the_viewport() {
        let min = [-150.0, -60.0];
        let max = [150.0, 60.0];
        let left = limb_label_position([-100.0, 0.0], ViewBorder::Left, [20.0, 10.0], min, max);
        assert!((left[0] + 128.0).abs() < 0.1);
        assert!((left[1] + 5.0).abs() < 0.1);
        let right = limb_label_position([100.0, 0.0], ViewBorder::Right, [20.0, 10.0], min, max);
        assert!((right[0] - 108.0).abs() < 0.1);
    }
}
