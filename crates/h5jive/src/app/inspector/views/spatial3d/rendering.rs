use super::*;

/// Annotation strokes use screen pixels so thin/edge-on dimensions cannot hide them.
pub(in crate::app) fn inward_axis_tick_tip(
    point: [f32; 2],
    outward: [f32; 2],
    length: f32,
) -> [f32; 2] {
    [
        point[0] - outward[0] * length,
        point[1] - outward[1] * length,
    ]
}

/// Bound the part of the selected volume intersected by rays through the canvas.
/// The full depth interval is retained, including voxels behind the front face.
pub(in crate::app) fn visible_volume_slice(
    slice: &VolumeSlice,
    shape: &[usize],
    size: [f32; 2],
    center: [f32; 2],
    scale: [f32; 3],
    rotation: VolumeRotation,
) -> VolumeSlice {
    let bounds = volume_visible_bounds(slice, shape);
    let mut depth = [f32::INFINITY, f32::NEG_INFINITY];
    for mask in 0..8 {
        let point = std::array::from_fn(|axis| bounds[axis][(mask >> axis) & 1] * scale[axis]);
        let z = rotation.transform(point)[2];
        depth[0] = depth[0].min(z);
        depth[1] = depth[1].max(z);
    }
    let inverse = VolumeRotation([
        rotation.0[0],
        -rotation.0[1],
        -rotation.0[2],
        -rotation.0[3],
    ]);
    let camera_distance = volume_camera_distance(scale);
    let mut local = [[f32::INFINITY, f32::NEG_INFINITY]; 3];
    for mask in 0..8 {
        let screen = [
            if mask & 1 == 0 { 0.0 } else { size[0] },
            if mask & 2 == 0 { 0.0 } else { size[1] },
            depth[(mask >> 2) & 1],
        ];
        let perspective = (camera_distance - screen[2]) / camera_distance;
        let camera = [
            (screen[0] - center[0]) * perspective,
            (center[1] - screen[1]) * perspective,
            screen[2],
        ];
        let point = inverse.transform(camera);
        for axis in 0..3 {
            let value = point[axis] / scale[axis].max(1e-6);
            local[axis][0] = local[axis][0].min(value);
            local[axis][1] = local[axis][1].max(value);
        }
    }
    let mut cropped = slice.clone();
    for slot in 0..3 {
        let Some(axis) = slice.axes[slot] else {
            continue;
        };
        let [first, last] = slice.ranges[axis];
        let [low, high] = local[slot];
        let needed_first = ((0.5 - high) * shape[axis] as f32)
            .floor()
            .max(first as f32) as usize;
        let needed_end = ((0.5 - low) * shape[axis] as f32)
            .ceil()
            .min((last + 1) as f32) as usize;
        if needed_end <= needed_first {
            continue;
        }
        let full = last - first + 1;
        let needed = needed_end - needed_first;
        let quantum = (needed / 8).max(1).next_power_of_two();
        let padded = needed.saturating_add((needed / 8).max(2));
        let width = padded.div_ceil(quantum).saturating_mul(quantum).min(full);
        if width >= full {
            continue;
        }
        let step = (width / 4).max(1);
        let desired = needed_first.saturating_sub((width - needed) / 2);
        let mut start = first + ((desired.saturating_sub(first)) / step) * step;
        if start + width < needed_end {
            start = (start + step).min(last + 1 - width);
        }
        cropped.ranges[axis] = [start, start + width - 1];
    }
    cropped
}

#[derive(Clone, Copy, Debug)]
pub(in crate::app) enum VolumeAxisElement {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        thickness: f32,
    },
    AxisName {
        point: [f32; 3],
        outward: [f32; 2],
        slot: usize,
        axis: usize,
    },
    Tick {
        point: [f32; 3],
        outward: [f32; 2],
        slot: usize,
        index: usize,
    },
}

/// Compute axis strokes, names, and ticks on the user-facing volume edges.
///
/// All three axes share the camera-facing corner as their origin, so each axis
/// flips to the user-facing side as the view rotates. The shared corner can
/// therefore hold the minimum or maximum bound of an axis depending on the
/// rotation. The outward direction comes from the projected visible-volume
/// center so cropped or panned volumes keep ticks inward and labels on the
/// exterior side.
pub(in crate::app) fn volume_axis_elements(
    slice: &VolumeSlice,
    shape: &[usize],
    bounds: [[f32; 2]; 3],
    rotation: VolumeRotation,
    axis_corner: [f32; 3],
    center: [f32; 2],
    scale: [f32; 3],
) -> Vec<VolumeAxisElement> {
    let mut elements = Vec::new();
    let origin = front_axis_corner(rotation, axis_corner, bounds);
    let visible_center =
        project_rotated(volume_visible_center(slice, shape), center, scale, rotation).0;
    for slot in 0..slice.visible_count() {
        let Some(axis) = slice.axes[slot] else {
            continue;
        };
        let mut end = origin;
        end[slot] = if origin[slot] == bounds[slot][0] {
            bounds[slot][1]
        } else {
            bounds[slot][0]
        };
        let from_screen = project_rotated(origin, center, scale, rotation).0;
        let to_screen = project_rotated(end, center, scale, rotation).0;
        let pixels = (to_screen[0] - from_screen[0]).hypot(to_screen[1] - from_screen[1]);
        let outward = axis_label_direction(from_screen, to_screen, visible_center);
        // Short segments let each part of an axis take its own place in depth order.
        for segment in 0..16 {
            let mut from = origin;
            let mut to = origin;
            from[slot] = origin[slot] + (end[slot] - origin[slot]) * segment as f32 / 16.0;
            to[slot] = origin[slot] + (end[slot] - origin[slot]) * (segment + 1) as f32 / 16.0;
            elements.push(VolumeAxisElement::Line {
                from,
                to,
                thickness: 1.5,
            });
        }
        let mut name_point = end;
        name_point[slot] += (end[slot] - origin[slot]).signum() * 9.0 / scale[slot].max(1.0);
        elements.push(VolumeAxisElement::AxisName {
            point: name_point,
            outward,
            slot,
            axis,
        });
        let tick_budget = if pixels < 90.0 {
            1
        } else if pixels < 180.0 {
            2
        } else if pixels < 300.0 {
            3
        } else {
            4
        };
        let [first, last] = slice.ranges[axis];
        let ticks = if tick_budget == 1 {
            vec![first + (last - first) / 2]
        } else {
            axis_ticks(last - first + 1, tick_budget)
                .into_iter()
                .map(|index| first + index)
                .collect()
        };
        for index in ticks {
            let mut point = origin;
            point[slot] = -axis_center(index, shape[axis]);
            elements.push(VolumeAxisElement::Tick {
                point,
                outward,
                slot,
                index,
            });
        }
    }
    elements
}

type LabelRect = ([f32; 2], [f32; 2]);

fn labels_overlap(position: [f32; 2], size: [f32; 2], other: LabelRect, gap: f32) -> bool {
    (0..2).all(|axis| {
        position[axis] < other.0[axis] + other.1[axis] + gap
            && position[axis] + size[axis] + gap > other.0[axis]
    })
}

/// Move monotonically outward until the measured rectangle clears every label.
/// Each step permanently clears at least one obstacle, bounding the work by its count.
fn separate_label(
    mut position: [f32; 2],
    size: [f32; 2],
    outward: [f32; 2],
    obstacles: &[LabelRect],
    gap: f32,
) -> [f32; 2] {
    let outward = normalized_outward(outward);
    for _ in 0..=obstacles.len() {
        let mut advance = 0.0_f32;
        for &other in obstacles {
            if !labels_overlap(position, size, other, gap) {
                continue;
            }
            let escape = (0..2)
                .filter(|&axis| outward[axis].abs() > 1e-6)
                .map(|axis| {
                    if outward[axis] > 0.0 {
                        (other.0[axis] + other.1[axis] + gap - position[axis]) / outward[axis]
                    } else {
                        (other.0[axis] - gap - position[axis] - size[axis]) / outward[axis]
                    }
                })
                .fold(f32::INFINITY, f32::min);
            advance = advance.max(escape);
        }
        if advance <= 0.0 {
            break;
        }
        // Half a pixel protects the measured gap against final raster rounding.
        for axis in 0..2 {
            position[axis] += outward[axis] * (advance + 0.5);
        }
    }
    position
}

#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn axis_label_positions(
    marks: &[AxisMark],
    center: [f32; 2],
    scale: [f32; 3],
    rotation: VolumeRotation,
    hull: &[[f32; 2]],
    gap: f32,
    measure: impl Fn(&str) -> [f32; 2],
) -> Vec<Option<[f32; 2]>> {
    let mut positions = vec![None; marks.len()];
    let mut occupied = Vec::new();
    for (index, mark) in marks.iter().enumerate() {
        if let AxisMark::Text {
            point,
            outward,
            label,
        } = mark
        {
            let screen = project_rotated(*point, center, scale, rotation).0;
            let size = measure(label);
            let position = axis_tick_label_position(screen, size, *outward, 2.0);
            let position = separate_label(position, size, *outward, &occupied, gap);
            occupied.push((position, size));
            positions[index] = Some(position);
        }
    }
    for (index, mark) in marks.iter().enumerate() {
        if let AxisMark::AxisName {
            point,
            outward,
            label,
        } = mark
        {
            let screen = project_rotated(*point, center, scale, rotation).0;
            let size = measure(label);
            let position = axis_name_position(screen, size, *outward, hull, 2.0);
            let position = separate_label(position, size, *outward, &occupied, gap);
            occupied.push((position, size));
            positions[index] = Some(position);
        }
    }
    positions
}

#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn draw_axis_marks(
    draw: &dear_app::imgui::DrawListMut<'_>,
    marks: &[AxisMark],
    positions: &[Option<[f32; 2]>],
    center: [f32; 2],
    scale: [f32; 3],
    rotation: VolumeRotation,
    color: [f32; 4],
    tick_length: f32,
) {
    for (mark, position) in marks.iter().zip(positions.iter().copied()) {
        match mark {
            AxisMark::Line {
                from,
                to,
                thickness,
            } => {
                let first = project_rotated(*from, center, scale, rotation).0;
                let last = project_rotated(*to, center, scale, rotation).0;
                draw.add_line(first, last, color)
                    .thickness(*thickness)
                    .build();
            }
            AxisMark::Tick { point, outward } => {
                let first = project_rotated(*point, center, scale, rotation).0;
                draw.add_line(
                    first,
                    inward_axis_tick_tip(first, *outward, tick_length),
                    color,
                )
                .thickness(1.3)
                .build();
            }
            AxisMark::Text { label, .. } | AxisMark::AxisName { label, .. } => {
                if let Some(position) = position {
                    draw.add_text(position, color, label);
                }
            }
        }
    }
}

pub(in crate::app) fn axis_label_direction(
    from: [f32; 2],
    to: [f32; 2],
    center: [f32; 2],
) -> [f32; 2] {
    let edge = [to[0] - from[0], to[1] - from[1]];
    let midpoint = [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5];
    let mut direction = [-edge[1], edge[0]];
    let mut length = direction[0].hypot(direction[1]);
    let perpendicular = length >= 0.5;
    if !perpendicular {
        direction = [midpoint[0] - center[0], midpoint[1] - center[1]];
        length = direction[0].hypot(direction[1]);
    }
    if length < 0.5 {
        return [1.0, 0.0];
    }
    direction = [direction[0] / length, direction[1] / length];
    if perpendicular
        && direction[0] * (midpoint[0] - center[0]) + direction[1] * (midpoint[1] - center[1]) < 0.0
    {
        direction = [-direction[0], -direction[1]];
    }
    direction
}

fn normalized_outward(outward: [f32; 2]) -> [f32; 2] {
    let length = outward[0].hypot(outward[1]);
    if length < 0.5 {
        [1.0, 0.0]
    } else {
        [outward[0] / length, outward[1] / length]
    }
}

fn outward_text_position(
    anchor: [f32; 2],
    size: [f32; 2],
    direction: [f32; 2],
    padding: f32,
) -> [f32; 2] {
    let half_extent = size[0] * 0.5 * direction[0].abs() + size[1] * 0.5 * direction[1].abs();
    let distance = half_extent + padding;
    [
        anchor[0] + direction[0] * distance - size[0] * 0.5,
        anchor[1] + direction[1] * distance - size[1] * 0.5,
    ]
}

/// Keep tick labels directly beside their axis, opposite the inward tick stroke.
///
/// Ray-exiting the projected volume hull would slide labels across the thin
/// cross-section of long volumes and anchor them to the opposite silhouette edge.
pub(in crate::app) fn axis_tick_label_position(
    screen: [f32; 2],
    size: [f32; 2],
    outward: [f32; 2],
    padding: f32,
) -> [f32; 2] {
    outward_text_position(screen, size, normalized_outward(outward), padding)
}

/// Place axis names outside the projected volume hull so they stay readable.
pub(in crate::app) fn axis_name_position(
    screen: [f32; 2],
    size: [f32; 2],
    outward: [f32; 2],
    hull: &[[f32; 2]],
    padding: f32,
) -> [f32; 2] {
    let direction = normalized_outward(outward);
    let clearance = if point_in_convex_polygon(hull, screen) {
        ray_exit_distance(hull, screen, direction).max(0.0)
    } else {
        0.0
    };
    let anchor = [
        screen[0] + direction[0] * clearance,
        screen[1] + direction[1] * clearance,
    ];
    outward_text_position(anchor, size, direction, padding)
}

pub(in crate::app) fn projected_volume_hull(
    bounds: [[f32; 2]; 3],
    center: [f32; 2],
    scale: [f32; 3],
    rotation: VolumeRotation,
) -> Vec<[f32; 2]> {
    let mut points = Vec::with_capacity(8);
    for mask in 0..8 {
        let point = std::array::from_fn(|axis| bounds[axis][(mask >> axis) & 1]);
        points.push(project_rotated(point, center, scale, rotation).0);
    }
    convex_hull(points)
}

fn convex_hull(mut points: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup_by(|a, b| a[0] == b[0] && a[1] == b[1]);
    if points.len() <= 2 {
        return points;
    }
    let cross = |origin: [f32; 2], a: [f32; 2], b: [f32; 2]| {
        (a[0] - origin[0]) * (b[1] - origin[1]) - (a[1] - origin[1]) * (b[0] - origin[0])
    };
    let mut lower = Vec::new();
    for &point in &points {
        while lower.len() >= 2
            && cross(lower[lower.len() - 2], lower[lower.len() - 1], point) <= 0.0
        {
            lower.pop();
        }
        lower.push(point);
    }
    let mut upper = Vec::new();
    for &point in points.iter().rev() {
        while upper.len() >= 2
            && cross(upper[upper.len() - 2], upper[upper.len() - 1], point) <= 0.0
        {
            upper.pop();
        }
        upper.push(point);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

pub(in crate::app) fn point_in_convex_polygon(hull: &[[f32; 2]], point: [f32; 2]) -> bool {
    if hull.len() < 3 {
        return false;
    }
    let mut sign = 0.0_f32;
    for index in 0..hull.len() {
        let a = hull[index];
        let b = hull[(index + 1) % hull.len()];
        let cross = (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0]);
        if cross.abs() < 1e-4 {
            continue;
        }
        if sign == 0.0 {
            sign = cross;
        } else if sign * cross < 0.0 {
            return false;
        }
    }
    true
}

fn ray_exit_distance(hull: &[[f32; 2]], origin: [f32; 2], direction: [f32; 2]) -> f32 {
    let mut exit = 0.0_f32;
    for index in 0..hull.len() {
        let a = hull[index];
        let b = hull[(index + 1) % hull.len()];
        let edge = [b[0] - a[0], b[1] - a[1]];
        let denominator = direction[0] * edge[1] - direction[1] * edge[0];
        if denominator.abs() < 1e-6 {
            continue;
        }
        let offset = [a[0] - origin[0], a[1] - origin[1]];
        let distance = (offset[0] * edge[1] - offset[1] * edge[0]) / denominator;
        let edge_fraction = (offset[0] * direction[1] - offset[1] * direction[0]) / denominator;
        if distance >= 0.0 && (-1e-4..=1.0 + 1e-4).contains(&edge_fraction) {
            exit = exit.max(distance);
        }
    }
    exit
}

#[cfg(test)]
pub(in crate::app) fn project(
    point: [f32; 3],
    center: [f32; 2],
    scale: [f32; 3],
    yaw: f32,
    pitch: f32,
) -> ([f32; 2], f32) {
    project_rotated(
        point,
        center,
        scale,
        VolumeRotation::from_angles(yaw, pitch),
    )
}

/// Choose the camera-facing corner of the visible volume. It is the shared
/// origin for all scene axes, so each axis flips to the user-facing side as
/// the view rotates. Edge-on axes use `preferred` so planar projections frame
/// the front face instead of shrinking to the back.
pub(in crate::app) fn front_axis_corner(
    rotation: VolumeRotation,
    preferred: [f32; 3],
    bounds: [[f32; 2]; 3],
) -> [f32; 3] {
    std::array::from_fn(|axis| {
        let mut unit = [0.0; 3];
        unit[axis] = 1.0;
        let facing = rotation.transform(unit)[2];
        if facing.abs() < 1e-5 {
            bounds[axis][usize::from(preferred[axis] >= 0.0)]
        } else {
            bounds[axis][usize::from(facing > 0.0)]
        }
    })
}

/// Offset the projection so the visible solid rotates around its translated center.
pub(in crate::app) fn volume_projection_center(
    screen_center: [f32; 2],
    pivot: [f32; 3],
    scale: [f32; 3],
    rotation: VolumeRotation,
) -> [f32; 2] {
    let projected = project_rotated(pivot, [0.0; 2], scale, rotation).0;
    [
        screen_center[0] - projected[0],
        screen_center[1] - projected[1],
    ]
}

pub(in crate::app) fn draw_volume_box(
    draw: &dear_app::imgui::DrawListMut<'_>,
    center: [f32; 2],
    scale: [f32; 3],
    rotation: VolumeRotation,
    bounds: [[f32; 2]; 3],
    palette: &Palette,
    back_brightness: f32,
) {
    let depth_shading = DepthShading::new(rotation, back_brightness, scale);
    let corners: [[f32; 3]; 8] = std::array::from_fn(|i| {
        std::array::from_fn(|axis| bounds[axis][usize::from(i & (1 << axis) != 0)])
    });
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                let a = project_rotated(corners[i], center, scale, rotation);
                let b = project_rotated(corners[i | bit], center, scale, rotation);
                let color = depth_shading.shade(palette.border, (a.1 + b.1) * 0.5);
                draw.add_line(a.0, b.0, color).build();
            }
        }
    }
}

pub(in crate::app) fn opacity_from_slider(position: f32) -> f32 {
    position.clamp(0.0, 1.0).powi(2)
}
