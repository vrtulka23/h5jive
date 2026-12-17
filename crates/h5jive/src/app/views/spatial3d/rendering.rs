use super::*;

/// Annotation strokes use screen pixels so thin/edge-on dimensions cannot hide them.
pub(super) fn inward_axis_tick_tip(point: [f32; 2], outward: [f32; 2], length: f32) -> [f32; 2] {
    [
        point[0] - outward[0] * length,
        point[1] - outward[1] * length,
    ]
}

impl VolumeRotation {
    pub(crate) fn identity() -> Self {
        Self([1.0, 0.0, 0.0, 0.0])
    }

    fn around(axis: [f32; 3], angle: f32) -> Self {
        let (sin, cos) = (angle * 0.5).sin_cos();
        Self([cos, axis[0] * sin, axis[1] * sin, axis[2] * sin])
    }

    pub(crate) fn from_angles(yaw: f32, pitch: f32) -> Self {
        Self::around([1.0, 0.0, 0.0], pitch).multiply(Self::around([0.0, 1.0, 0.0], -yaw))
    }

    fn multiply(self, other: Self) -> Self {
        let [a, b, c, d] = self.0;
        let [e, f, g, h] = other.0;
        Self([
            a * e - b * f - c * g - d * h,
            a * f + b * e + c * h - d * g,
            a * g - b * h + c * e + d * f,
            a * h + b * g - c * f + d * e,
        ])
    }

    fn normalized(self) -> Self {
        let length = self.0.iter().map(|v| v * v).sum::<f32>().sqrt();
        if length <= f32::EPSILON {
            return Self::identity();
        }
        Self(self.0.map(|v| v / length))
    }

    pub(crate) fn transform(self, point: [f32; 3]) -> [f32; 3] {
        let [w, x, y, z] = self.0;
        let q = [x, y, z];
        let cross = |a: [f32; 3], b: [f32; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let t = cross(q, point).map(|v| 2.0 * v);
        let u = cross(q, t);
        std::array::from_fn(|i| point[i] + w * t[i] + u[i])
    }

    pub(crate) fn drag(
        self,
        previous: [f32; 2],
        current: [f32; 2],
        center: [f32; 2],
        radius: f32,
    ) -> Self {
        let sphere = |position: [f32; 2]| {
            let mut x = (position[0] - center[0]) / radius;
            let mut y = (center[1] - position[1]) / radius;
            let distance = x * x + y * y;
            if distance > 1.0 {
                let inverse = distance.sqrt().recip();
                x *= inverse;
                y *= inverse;
                [x, y, 0.0]
            } else {
                [x, y, (1.0 - distance).sqrt()]
            }
        };
        let a = sphere(previous);
        let b = sphere(current);
        let dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        let cross = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let delta = if dot < -0.9999 {
            let reference = if a[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let axis = [
                a[1] * reference[2] - a[2] * reference[1],
                a[2] * reference[0] - a[0] * reference[2],
                a[0] * reference[1] - a[1] * reference[0],
            ];
            Self([0.0, axis[0], axis[1], axis[2]])
        } else {
            Self([1.0 + dot, cross[0], cross[1], cross[2]])
        };
        delta.normalized().multiply(self).normalized()
    }
}

/// Bound the part of the selected volume intersected by rays through the canvas.
/// The full depth interval is retained, including voxels behind the front face.
pub(super) fn visible_volume_slice(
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

type LabelRect = ([f32; 2], [f32; 2]);

fn labels_overlap(position: [f32; 2], size: [f32; 2], other: LabelRect, gap: f32) -> bool {
    (0..2).all(|axis| {
        position[axis] < other.0[axis] + other.1[axis] + gap
            && position[axis] + size[axis] + gap > other.0[axis]
    })
}

/// Move monotonically outward until the measured rectangle clears every label.
/// Each step permanently clears at least one obstacle, bounding the work by its count.
fn separate_axis_name(
    mut position: [f32; 2],
    size: [f32; 2],
    outward: [f32; 2],
    obstacles: &[LabelRect],
    gap: f32,
) -> [f32; 2] {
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
pub(super) fn axis_label_positions(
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
            let position = axis_text_position(screen, size, *outward, hull, 2.0);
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
            let position = axis_text_position(screen, size, *outward, hull, 2.0);
            let position = separate_axis_name(position, size, *outward, &occupied, gap);
            occupied.push((position, size));
            positions[index] = Some(position);
        }
    }
    positions
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_axis_marks(
    ui: &Ui,
    draw: &dear_app::imgui::DrawListMut<'_>,
    marks: &[AxisMark],
    center: [f32; 2],
    scale: [f32; 3],
    rotation: VolumeRotation,
    hull: &[[f32; 2]],
    color: [f32; 4],
    gap: f32,
    tick_length: f32,
) {
    let positions = axis_label_positions(marks, center, scale, rotation, hull, gap, |text| {
        ui.calc_text_size(text)
    });
    for (mark, position) in marks.iter().zip(positions) {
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

pub(super) fn axis_label_direction(from: [f32; 2], to: [f32; 2], center: [f32; 2]) -> [f32; 2] {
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

pub(super) fn axis_text_position(
    screen: [f32; 2],
    size: [f32; 2],
    outward: [f32; 2],
    hull: &[[f32; 2]],
    padding: f32,
) -> [f32; 2] {
    let mut direction = outward;
    let length = direction[0].hypot(direction[1]);
    if length < 0.5 {
        direction = [1.0, 0.0];
    } else {
        direction = [direction[0] / length, direction[1] / length];
    }
    let clearance = if point_in_convex_polygon(hull, screen) {
        ray_exit_distance(hull, screen, direction).max(0.0)
    } else {
        0.0
    };
    let anchor = [
        screen[0] + direction[0] * clearance,
        screen[1] + direction[1] * clearance,
    ];
    let half_extent = size[0] * 0.5 * direction[0].abs() + size[1] * 0.5 * direction[1].abs();
    let distance = half_extent + padding;
    [
        anchor[0] + direction[0] * distance - size[0] * 0.5,
        anchor[1] + direction[1] * distance - size[1] * 0.5,
    ]
}

pub(super) fn projected_volume_hull(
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

pub(super) fn point_in_convex_polygon(hull: &[[f32; 2]], point: [f32; 2]) -> bool {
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
pub(super) fn project(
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

pub(crate) fn project_rotated(
    point: [f32; 3],
    center: [f32; 2],
    scale: [f32; 3],
    rotation: VolumeRotation,
) -> ([f32; 2], f32) {
    let scaled = std::array::from_fn(|axis| point[axis] * scale[axis]);
    let rotated = rotation.transform(scaled);
    let distance = volume_camera_distance(scale);
    let factor = distance / (distance - rotated[2]).max(1e-6);
    (
        [
            center[0] + rotated[0] * factor,
            center[1] - rotated[1] * factor,
        ],
        rotated[2],
    )
}

pub(super) fn front_axis_corner(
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
pub(super) fn volume_projection_center(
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

#[derive(Clone, Copy)]
pub(crate) struct DepthShading {
    pub(super) limit: f32,
    back_brightness: f32,
}

impl DepthShading {
    pub(crate) fn new(rotation: VolumeRotation, back_brightness: f32, scale: [f32; 3]) -> Self {
        let facing = std::array::from_fn::<_, 3, _>(|axis| {
            let mut unit = [0.0; 3];
            unit[axis] = 1.0;
            rotation.transform(unit)[2]
        });
        Self {
            limit: 0.5
                * facing
                    .iter()
                    .zip(scale)
                    .map(|(v, s)| (v * s).abs())
                    .sum::<f32>(),
            back_brightness,
        }
    }

    pub(super) fn brightness(self, depth: f32) -> f32 {
        let fraction = ((depth / self.limit).clamp(-1.0, 1.0) + 1.0) * 0.5;
        self.back_brightness + (1.0 - self.back_brightness) * fraction
    }

    pub(crate) fn shade(self, mut color: [f32; 4], depth: f32) -> [f32; 4] {
        let brightness = self.brightness(depth);
        for channel in &mut color[..3] {
            *channel *= brightness;
        }
        color
    }
}

pub(super) fn draw_volume_box(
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

pub(super) fn opacity_from_slider(position: f32) -> f32 {
    position.clamp(0.0, 1.0).powi(2)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_volume_legend(
    ui: &Ui,
    origin: [f32; 2],
    size: [f32; 2],
    value_label: &str,
    value_units: Option<&str>,
    state: &mut ColorbarState,
    resolved: &mut ResolvedColorRange,
    logarithmic: &mut bool,
    palette: &Palette,
    preset: ColormapPreset,
    decimals: usize,
    tutorial_tips: bool,
    show_toggle: bool,
    drag_enabled: bool,
) -> bool {
    draw_colorbar(
        ui,
        "volume",
        origin,
        size,
        28.0,
        value_label,
        value_units,
        state,
        resolved,
        logarithmic,
        false,
        preset,
        palette,
        decimals,
        tutorial_tips,
        show_toggle,
        drag_enabled,
    )
}
