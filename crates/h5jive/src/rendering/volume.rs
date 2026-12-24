//! Exact, screen-space rendering of native volume cells.
use crate::core::{
    color_fraction, overview_sample_index, sanitize_color_range, ExactVolumeData, SpecialValue,
    ValueVisibility, VolumeSlice,
};
use std::sync::Arc;
use std::thread;

#[cfg(test)]
use crate::core::color_value_at_fraction;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VolumeRotation(pub(crate) [f32; 4]);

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

    /// Compose the view rotation from yaw, pitch, and roll radians.
    pub(crate) fn from_euler(yaw: f32, pitch: f32, roll: f32) -> Self {
        Self::around([1.0, 0.0, 0.0], pitch)
            .multiply(Self::around([0.0, 1.0, 0.0], -yaw))
            .multiply(Self::around([0.0, 0.0, 1.0], roll))
    }

    /// Decompose the view rotation into yaw, pitch, and roll radians using the
    /// same order as [`Self::from_euler`].
    pub(crate) fn euler_angles(self) -> (f32, f32, f32) {
        let x = self.transform([1.0, 0.0, 0.0]);
        let y = self.transform([0.0, 1.0, 0.0]);
        let z = self.transform([0.0, 0.0, 1.0]);
        let sin_beta = z[0].clamp(-1.0, 1.0);
        let yaw = -sin_beta.asin();
        let cos_beta = (1.0 - sin_beta * sin_beta).sqrt();
        let (pitch, roll) = if cos_beta > 1e-5 {
            ((-z[1]).atan2(z[2]), (-y[0]).atan2(x[0]))
        } else {
            (y[2].atan2(y[1]), 0.0)
        };
        (yaw, pitch, roll)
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

pub(crate) fn volume_camera_distance(scale: [f32; 3]) -> f32 {
    (scale.iter().sum::<f32>() * 2.0).max(1.0)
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

#[derive(Clone, Copy)]
pub(crate) struct DepthShading {
    pub(crate) limit: f32,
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

    pub(crate) fn brightness(self, depth: f32) -> f32 {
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

/// Prepared inputs for one exact volume raster or hover pick.
pub(crate) struct VolumeRenderRequest {
    pub(crate) layers: Vec<Arc<ExactVolumeData>>,
    pub(crate) layer_slices: Vec<VolumeSlice>,
    pub(crate) target_slice: VolumeSlice,
    pub(crate) size: [u32; 2],
    pub(crate) render_size: [u32; 2],
    pub(crate) center: [f32; 2],
    pub(crate) scale: [f32; 3],
    pub(crate) rotation: [f32; 4],
    pub(crate) opacity: f32,
    pub(crate) back_brightness: f32,
    pub(crate) range: Option<(f64, f64)>,
    pub(crate) logarithmic: bool,
    pub(crate) visibility: ValueVisibility,
    pub(crate) colors: [[f32; 4]; 256],
    pub(crate) special_colors: [[f32; 4]; 4],
}

fn rotate(q: [f32; 4], point: [f32; 3]) -> [f32; 3] {
    let [w, x, y, z] = q;
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let t = cross([x, y, z], point).map(|value| value * 2.0);
    let u = cross([x, y, z], t);
    std::array::from_fn(|axis| point[axis] + w * t[axis] + u[axis])
}

#[derive(Clone, Copy)]
pub(super) struct VolumeColorScale {
    range: Option<(f64, f64)>,
    logarithmic: bool,
}

impl VolumeColorScale {
    pub(super) fn new(range: Option<(f64, f64)>, logarithmic: bool) -> Self {
        Self {
            range: sanitize_color_range(range, logarithmic),
            logarithmic,
        }
    }

    pub(super) fn fraction(self, value: f64) -> f32 {
        color_fraction(value, self.range, self.logarithmic)
    }

    #[cfg(test)]
    pub(super) fn value(self, fraction: f64) -> Option<f64> {
        color_value_at_fraction(fraction, self.range, self.logarithmic)
    }
}

pub(crate) fn render_exact_volume(
    request: &VolumeRenderRequest,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Vec<u8> {
    let [width, height] = request.render_size;
    let mut image = vec![0; width as usize * height as usize * 4];
    let special_bounds = visible_special_bounds(request);
    let workers = thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    let rows_per_worker = (height as usize + workers - 1) / workers;
    let chunk_bytes = rows_per_worker * width as usize * 4;
    let special_bounds = special_bounds.as_slice();
    thread::scope(|scope| {
        for (worker, chunk) in image.chunks_mut(chunk_bytes).enumerate() {
            scope.spawn(move || {
                for (row, pixels) in chunk.chunks_mut(width as usize * 4).enumerate() {
                    if cancelled() {
                        break;
                    }
                    let y = worker * rows_per_worker + row;
                    for (x, pixel) in pixels.chunks_mut(4).enumerate() {
                        pixel.copy_from_slice(&raycast_pixel_with_special_search(
                            request,
                            (x as f32 + 0.5) * request.size[0] as f32 / width as f32,
                            (y as f32 + 0.5) * request.size[1] as f32 / height as f32,
                            special_bounds,
                        ));
                    }
                }
            });
        }
    });
    image
}

fn ray_bounds_interval(
    bounds: [[f32; 2]; 3],
    origin: [f32; 3],
    direction: [f32; 3],
) -> Option<(f32, f32)> {
    let mut entry = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    for axis in 0..3 {
        let [low, high] = bounds[axis];
        if direction[axis].abs() < 1e-9 {
            if origin[axis] < low || origin[axis] >= high {
                return None;
            }
            continue;
        }
        let a = (low - origin[axis]) / direction[axis];
        let b = (high - origin[axis]) / direction[axis];
        entry = entry.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (exit > entry.max(0.0)).then_some((entry.max(0.0), exit))
}

fn volume_ray_interval(
    data: &ExactVolumeData,
    origin: [f32; 3],
    direction: [f32; 3],
) -> Option<(f32, f32)> {
    ray_bounds_interval(data.bounds, origin, direction)
}

fn visible_special_bounds(request: &VolumeRenderRequest) -> Vec<[[f32; 2]; 3]> {
    if request.opacity >= 1.0 {
        return Vec::new();
    }
    request
        .layers
        .iter()
        .filter_map(|data| {
            let mut min = [usize::MAX; 3];
            let mut max = [0; 3];
            for (offset, &special) in data.specials.iter().enumerate() {
                let visible = match special {
                    1 => request.visibility.fill,
                    2 => request.visibility.nan,
                    3 => request.visibility.positive_inf,
                    4 => request.visibility.negative_inf,
                    _ => false,
                };
                if visible {
                    for axis in 0..3 {
                        let index = (offset / data.strides[axis].max(1)) % data.dimensions[axis];
                        min[axis] = min[axis].min(index);
                        max[axis] = max[axis].max(index);
                    }
                }
            }
            (min[0] != usize::MAX).then(|| {
                std::array::from_fn(|axis| {
                    let [low, high] = data.bounds[axis];
                    let width = (high - low) / data.dimensions[axis] as f32;
                    [
                        high - width * (max[axis] + 1) as f32,
                        high - width * min[axis] as f32,
                    ]
                })
            })
        })
        .collect()
}

fn past_ray_boundary(boundary: f32) -> f32 {
    // A fixed offset is lost to f32 rounding when zoom makes ray distances
    // large. Move several representable steps so the next cell is sampled.
    boundary + (boundary.abs().max(1.0) * f32::EPSILON * 8.0).max(1e-5)
}

fn volume_camera_ray(
    center: [f32; 2],
    scale: [f32; 3],
    rotation: [f32; 4],
    screen: [f32; 2],
) -> ([f32; 3], [f32; 3]) {
    let inverse = [rotation[0], -rotation[1], -rotation[2], -rotation[3]];
    let camera_distance = volume_camera_distance(scale);
    let origin = rotate(inverse, [0.0, 0.0, camera_distance]);
    let direction = rotate(
        inverse,
        [
            (screen[0] - center[0]) / camera_distance,
            (center[1] - screen[1]) / camera_distance,
            -1.0,
        ],
    );
    (
        std::array::from_fn(|axis| origin[axis] / scale[axis].max(1e-6)),
        std::array::from_fn(|axis| direction[axis] / scale[axis].max(1e-6)),
    )
}

#[derive(Clone, Copy)]
struct VolumeRayCell {
    layer: usize,
    index: [usize; 3],
    distance: f32,
}

/// The renderer and hover picker traverse identical cells, finest layer first.
struct VolumeRay<'a> {
    layers: &'a [Arc<ExactVolumeData>],
    origin: [f32; 3],
    direction: [f32; 3],
    intervals: [Option<(f32, f32)>; 8],
    distance: f32,
    exit: f32,
    remaining: usize,
}

impl<'a> VolumeRay<'a> {
    fn new(layers: &'a [Arc<ExactVolumeData>], origin: [f32; 3], direction: [f32; 3]) -> Self {
        let mut intervals = [None; 8];
        for (interval, data) in intervals.iter_mut().zip(layers) {
            *interval = volume_ray_interval(data, origin, direction);
        }
        let entry = intervals
            .iter()
            .flatten()
            .map(|(entry, _)| *entry)
            .min_by(f32::total_cmp);
        let exit = intervals
            .iter()
            .flatten()
            .map(|(_, exit)| *exit)
            .fold(0.0, f32::max);
        Self {
            layers,
            origin,
            direction,
            intervals,
            distance: entry.map_or(exit, past_ray_boundary),
            exit,
            remaining: layers
                .iter()
                .map(|data| data.dimensions.iter().sum::<usize>() + 3)
                .sum::<usize>()
                + 3,
        }
    }
}

impl Iterator for VolumeRay<'_> {
    type Item = VolumeRayCell;

    fn next(&mut self) -> Option<Self::Item> {
        while self.remaining > 0 && self.distance < self.exit {
            self.remaining -= 1;
            let distance = self.distance;
            let intervals = &self.intervals[..self.layers.len()];
            let Some(layer) = intervals.iter().position(|interval| {
                interval.is_some_and(|(start, end)| distance >= start && distance < end)
            }) else {
                let next = intervals
                    .iter()
                    .flatten()
                    .filter_map(|(start, _)| (*start > distance).then_some(*start))
                    .min_by(f32::total_cmp)?;
                self.distance = past_ray_boundary(next);
                continue;
            };
            let data = &self.layers[layer];
            let point = std::array::from_fn::<_, 3, _>(|axis| {
                self.origin[axis] + self.direction[axis] * distance
            });
            let index = std::array::from_fn::<_, 3, _>(|axis| {
                let [low, high] = data.bounds[axis];
                (((high - point[axis]) / (high - low) * data.dimensions[axis] as f32).floor()
                    as isize)
                    .clamp(0, data.dimensions[axis] as isize - 1) as usize
            });
            let mut next = f32::INFINITY;
            for axis in 0..3 {
                let step = self.direction[axis];
                if step.abs() < 1e-9 {
                    continue;
                }
                let [low, high] = data.bounds[axis];
                let boundary_index = index[axis] + usize::from(step < 0.0);
                let boundary =
                    high - (high - low) * boundary_index as f32 / data.dimensions[axis] as f32;
                let crossing = (boundary - self.origin[axis]) / step;
                if crossing > distance {
                    next = next.min(crossing);
                }
            }
            next = next.min(intervals[layer].unwrap().1);
            for interval in intervals.iter().take(layer).flatten() {
                if interval.0 > distance {
                    next = next.min(interval.0);
                }
            }
            self.distance = if next.is_finite() {
                past_ray_boundary(next)
            } else {
                self.exit
            };
            return Some(VolumeRayCell {
                layer,
                index,
                distance,
            });
        }
        None
    }
}

fn volume_special(code: u8) -> Option<SpecialValue> {
    match code {
        1 => Some(SpecialValue::Fill),
        2 => Some(SpecialValue::Nan),
        3 => Some(SpecialValue::PositiveInf),
        4 => Some(SpecialValue::NegativeInf),
        _ => None,
    }
}

fn volume_voxel_color(
    request: &VolumeRenderRequest,
    value: f64,
    special: Option<SpecialValue>,
    scale: VolumeColorScale,
) -> [f32; 4] {
    if let Some(special) = special {
        request.special_colors[match special {
            SpecialValue::Fill => 0,
            SpecialValue::Nan => 1,
            SpecialValue::PositiveInf => 2,
            SpecialValue::NegativeInf => 3,
        }]
    } else {
        request.colors[(scale.fraction(value) * 255.0).round() as usize]
    }
}

fn direct_volume_color(data: &ExactVolumeData, offset: usize) -> Option<[u8; 4]> {
    let colors = data.direct_colors.as_ref()?;
    Some(colors.get(offset).copied().unwrap_or([0; 4]))
}

fn volume_hit_coordinates(
    source: &VolumeSlice,
    data: &ExactVolumeData,
    index: [usize; 3],
    rank: usize,
) -> Vec<usize> {
    let mut coordinates = vec![0; rank];
    if let Some(axis) = source.hidden {
        coordinates[axis] = source.pinned;
    }
    for (slot, axis) in source.axes.iter().enumerate() {
        let Some(axis) = axis else {
            continue;
        };
        let [first, last] = source.ranges[*axis];
        let offset = if data.direct_colors.is_some() {
            overview_sample_index(index[slot], last - first + 1, data.dimensions[slot])
        } else {
            // The scalar preview loader samples axis_ticks: integer division,
            // including endpoints.
            (index[slot] as u128 * (last - first) as u128
                / data.dimensions[slot].saturating_sub(1).max(1) as u128) as usize
        };
        coordinates[*axis] = first + offset.min(last - first);
    }
    coordinates
}

pub(crate) struct VolumeVoxelHit {
    pub(crate) coordinates: Vec<usize>,
    pub(crate) sampled: bool,
    pub(crate) rgb: Option<[u8; 3]>,
}

/// Pick the outermost contributing voxel, never the composited ray color.
pub(crate) fn pick_volume_voxel(
    request: &VolumeRenderRequest,
    screen: [f32; 2],
    rank: usize,
) -> Option<VolumeVoxelHit> {
    let (origin, direction) =
        volume_camera_ray(request.center, request.scale, request.rotation, screen);
    let scale = VolumeColorScale::new(request.range, request.logarithmic);
    for hit in VolumeRay::new(&request.layers, origin, direction) {
        let data = &request.layers[hit.layer];
        let offset = (0..3)
            .map(|axis| hit.index[axis] * data.strides[axis])
            .sum::<usize>();
        let source = &request
            .layer_slices
            .get(hit.layer)
            .unwrap_or(&request.target_slice);
        if let Some(color) = direct_volume_color(data, offset) {
            if color[3] == 0 {
                continue;
            }
            return Some(VolumeVoxelHit {
                coordinates: volume_hit_coordinates(source, data, hit.index, rank),
                sampled: data.sampled,
                rgb: Some([color[0], color[1], color[2]]),
            });
        }
        let value = data.values[offset] as f64;
        let special = volume_special(data.specials[offset]);
        let opacity = if special.is_some() {
            1.0
        } else {
            request.opacity
        };
        if !request.visibility.allows_class(value, special)
            || opacity * volume_voxel_color(request, value, special, scale)[3] <= 0.0
        {
            continue;
        }
        return Some(VolumeVoxelHit {
            coordinates: volume_hit_coordinates(source, data, hit.index, rank),
            sampled: data.sampled,
            rgb: None,
        });
    }
    None
}

#[cfg(test)]
fn raycast_pixel(request: &VolumeRenderRequest, x: f32, y: f32) -> [u8; 4] {
    raycast_pixel_with_special_search(request, x, y, &visible_special_bounds(request))
}

fn raycast_pixel_with_special_search(
    request: &VolumeRenderRequest,
    x: f32,
    y: f32,
    special_bounds: &[[[f32; 2]; 3]],
) -> [u8; 4] {
    let camera_distance = volume_camera_distance(request.scale);
    let (origin, direction) =
        volume_camera_ray(request.center, request.scale, request.rotation, [x, y]);
    let search_specials = special_bounds
        .iter()
        .any(|&bounds| ray_bounds_interval(bounds, origin, direction).is_some());
    let mut accumulated = [0.0_f32; 4];
    let mut found_special = false;
    let color_scale = VolumeColorScale::new(request.range, request.logarithmic);
    let depth_shading = DepthShading::new(
        VolumeRotation(request.rotation),
        request.back_brightness,
        request.scale,
    );
    for hit in VolumeRay::new(&request.layers, origin, direction) {
        if (!search_specials || found_special) && accumulated[3] >= 0.995 {
            break;
        }
        let data = &request.layers[hit.layer];
        let index = hit.index;
        let distance = hit.distance;
        let offset = (0..3)
            .map(|axis| index[axis] * data.strides[axis])
            .sum::<usize>();
        if let Some(color) = direct_volume_color(data, offset) {
            let color = color.map(|channel| channel as f32 / 255.0);
            let contribution = (1.0 - accumulated[3]) * color[3];
            for channel in 0..3 {
                accumulated[channel] += color[channel] * contribution;
            }
            accumulated[3] += contribution;
            continue;
        }
        let value = data.values[offset] as f64;
        let special = volume_special(data.specials[offset]);
        if request.visibility.allows_class(value, special) {
            if special.is_some() && search_specials && !found_special {
                // Many translucent ordinary cells can otherwise saturate the
                // ray before it reaches a special cell. Keep their blended
                // color, but limit their total coverage to the chosen opacity.
                if accumulated[3] > request.opacity {
                    let factor = request.opacity / accumulated[3];
                    for channel in &mut accumulated {
                        *channel *= factor;
                    }
                }
                found_special = true;
            }
            let color = volume_voxel_color(request, value, special, color_scale);
            // The ray's camera-space z decreases by one unit per step.
            let color = depth_shading.shade(color, camera_distance - distance);
            let opacity = if special.is_some() {
                1.0
            } else {
                request.opacity
            };
            let contribution = (1.0 - accumulated[3]) * color[3] * opacity;
            for channel in 0..3 {
                accumulated[channel] += color[channel] * contribution;
            }
            accumulated[3] += contribution;
        }
    }
    let alpha = accumulated[3];
    if alpha > 0.0 {
        for channel in &mut accumulated[..3] {
            *channel /= alpha;
        }
    }
    accumulated.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{load_exact_volume, open_dataset_reader, volume_axis_ratios, PinnedDefault};

    fn picking_request() -> VolumeRenderRequest {
        let slice = VolumeSlice::new(&[2, 2, 2], false, PinnedDefault::Start);
        VolumeRenderRequest {
            layer_slices: vec![slice.clone()],
            target_slice: slice,
            size: [200, 200],
            render_size: [200, 200],
            center: [100.0, 100.0],
            scale: [100.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 1.0,
            back_brightness: 1.0,
            range: Some((-2.0, 1.0)),
            logarithmic: false,
            visibility: ValueVisibility::default(),
            special_colors: [[1.0; 4]; 4],
            layers: vec![Arc::new(ExactVolumeData {
                values: vec![1.0, -2.0, 1.0, -2.0, 1.0, -2.0, 1.0, -2.0],
                specials: vec![0; 8],
                direct_colors: None,
                dimensions: [2, 2, 2],
                strides: [4, 2, 1],
                bounds: [[-0.5, 0.5]; 3],
                color_range: Some((-2.0, 1.0)),
                log_color_range: Some((1.0, 1.0)),
                sampled: false,
            })],
            colors: [[1.0; 4]; 256],
        }
    }

    #[test]
    fn hover_picks_outermost_visible_voxel_and_respects_opacity_and_special_filters() {
        let mut request = picking_request();
        let screen = project_rotated(
            [0.25, 0.25, 0.25],
            request.center,
            request.scale,
            VolumeRotation(request.rotation),
        )
        .0;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 0]
        );
        request.opacity = 0.1;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 0]
        );
        request.visibility.positive = false;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 1]
        );
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[0] = 1;
        request.opacity = 0.0;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 0]
        );
        request.visibility.fill = false;
        assert!(pick_volume_voxel(&request, screen, 3).is_none());
        request.visibility.fill = true;
        request.special_colors[0][3] = 0.0;
        assert!(pick_volume_voxel(&request, screen, 3).is_none());
        assert!(pick_volume_voxel(&request, [1000.0, 1000.0], 3).is_none());
        // A finer crop replaces coarse data even when the coarse sample is visible.
        request = picking_request();
        let mut fine = ExactVolumeData {
            values: vec![5.0; 4],
            specials: vec![0; 4],
            direct_colors: None,
            dimensions: [1, 2, 2],
            strides: [4, 2, 1],
            bounds: [[0.0, 0.5], [-0.5, 0.5], [-0.5, 0.5]],
            color_range: Some((5.0, 5.0)),
            log_color_range: Some((5.0, 5.0)),
            sampled: false,
        };
        Arc::get_mut(&mut request.layers[0]).unwrap().sampled = true;
        let mut fine_slice = request.target_slice.clone();
        fine_slice.ranges[0] = [0, 0];
        request.layer_slices.insert(0, fine_slice);
        fine.specials[0] = 2;
        request.layers.insert(0, Arc::new(fine));
        let hit = pick_volume_voxel(&request, screen, 3).unwrap();
        assert!(!hit.sampled);
        assert_eq!(hit.coordinates, [0, 0, 0]);
    }

    #[test]
    fn hover_picking_tracks_camera_remapping_pins_and_sampled_source_positions() {
        let mut request = picking_request();
        request.center = [170.0, 80.0];
        request.scale = [80.0, 100.0, 120.0];
        request.rotation = [0.0, 0.0, 1.0, 0.0];
        let screen = project_rotated(
            [0.25, 0.25, -0.25],
            request.center,
            request.scale,
            VolumeRotation(request.rotation),
        )
        .0;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 1]
        );
        let slice = VolumeSlice {
            axes: [Some(2), Some(0), Some(1)],
            hidden: Some(3),
            pinned: 7,
            ranges: vec![[10, 14], [20, 26], [30, 38], [0, 9]],
        };
        request.target_slice = slice.clone();
        request.layer_slices[0] = slice;
        Arc::get_mut(&mut request.layers[0]).unwrap().sampled = true;
        let hit = pick_volume_voxel(&request, screen, 4).unwrap();
        assert!(hit.sampled);
        assert_eq!(hit.coordinates, [10, 26, 30, 7]);
    }

    #[test]
    fn rgb_volume_raycast_and_picking_use_direct_colors_without_scalar_styling() {
        let shape = [3, 2, 2];
        let slice = VolumeSlice::for_rgb(&shape);
        let colors = vec![
            [10, 20, 30, 255],
            [40, 50, 60, 255],
            [70, 80, 90, 255],
            [200, 50, 75, 128],
        ];
        let data = Arc::new(ExactVolumeData {
            values: Vec::new(),
            specials: Vec::new(),
            direct_colors: Some(colors),
            dimensions: [2, 2, 1],
            strides: [2, 1, 0],
            bounds: [[-0.5, 0.5], [-0.5, 0.5], [-0.04, 0.04]],
            color_range: None,
            log_color_range: None,
            sampled: false,
        });
        let request = VolumeRenderRequest {
            layer_slices: vec![slice.clone()],
            target_slice: slice,
            size: [200, 200],
            render_size: [200, 200],
            center: [100.0, 100.0],
            scale: [80.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 0.05,
            back_brightness: 0.2,
            range: Some((0.0, 1.0)),
            logarithmic: true,
            visibility: ValueVisibility {
                positive: false,
                zero: false,
                negative: false,
                nan: false,
                positive_inf: false,
                negative_inf: false,
                fill: false,
                ..ValueVisibility::default()
            },
            special_colors: [[1.0, 0.0, 1.0, 1.0]; 4],
            layers: vec![data],
            colors: [[1.0, 0.0, 0.0, 1.0]; 256],
        };
        let cases = [
            ([0.25, 0.25, 0.0], [10, 20, 30, 255], [0, 0, 0]),
            ([0.25, -0.25, 0.0], [40, 50, 60, 255], [0, 0, 1]),
            ([-0.25, 0.25, 0.0], [70, 80, 90, 255], [0, 1, 0]),
            ([-0.25, -0.25, 0.0], [200, 50, 75, 128], [0, 1, 1]),
        ];
        for (point, expected_color, expected_coordinates) in cases {
            let screen = project_rotated(
                point,
                request.center,
                request.scale,
                VolumeRotation(request.rotation),
            )
            .0;
            assert_eq!(
                raycast_pixel(&request, screen[0], screen[1]),
                expected_color
            );
            let hit = pick_volume_voxel(&request, screen, 3).unwrap();
            assert_eq!(hit.coordinates, expected_coordinates);
            assert_eq!(
                hit.rgb,
                Some([expected_color[0], expected_color[1], expected_color[2]])
            );
        }
    }

    #[test]
    fn rgb_volume_sampled_picking_maps_back_to_source_rows_and_columns() {
        let shape = [3, 2, 2];
        let slice = VolumeSlice::for_rgb(&shape);
        let data = Arc::new(ExactVolumeData {
            values: Vec::new(),
            specials: Vec::new(),
            direct_colors: Some(vec![[90, 10, 20, 255], [20, 90, 10, 255]]),
            dimensions: [1, 2, 1],
            strides: [2, 1, 0],
            bounds: [[-0.5, 0.5], [-0.5, 0.5], [-0.04, 0.04]],
            color_range: None,
            log_color_range: None,
            sampled: true,
        });
        let request = VolumeRenderRequest {
            layer_slices: vec![slice.clone()],
            target_slice: slice,
            size: [200, 200],
            render_size: [200, 200],
            center: [100.0, 100.0],
            scale: [80.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 1.0,
            back_brightness: 1.0,
            range: None,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            special_colors: [[1.0; 4]; 4],
            layers: vec![data],
            colors: [[1.0; 4]; 256],
        };
        for (y, expected_rgb) in [(0.25, [90, 10, 20]), (-0.25, [20, 90, 10])] {
            let screen = project_rotated(
                [0.25, y, 0.0],
                request.center,
                request.scale,
                VolumeRotation(request.rotation),
            )
            .0;
            let hit = pick_volume_voxel(&request, screen, 3).unwrap();
            assert!(hit.sampled);
            assert_eq!(hit.coordinates, [0, 1, usize::from(y < 0.0)]);
            assert_eq!(hit.rgb, Some(expected_rgb));
        }
    }

    #[test]
    fn perspective_ray_passes_through_the_projected_voxel() {
        let point = [0.17, -0.23, 0.31];
        let center = [240.0, 180.0];
        let scale = [90.0, 140.0, 200.0];
        let rotation = VolumeRotation::from_angles(0.7, -0.4);
        let screen = project_rotated(point, center, scale, rotation).0;
        let (origin, direction) = volume_camera_ray(center, scale, rotation.0, screen);
        let scaled = std::array::from_fn(|axis| point[axis] * scale[axis]);
        let camera_depth = rotation.transform(scaled)[2];
        let distance = volume_camera_distance(scale) - camera_depth;
        for axis in 0..3 {
            assert!((origin[axis] + direction[axis] * distance - point[axis]).abs() < 1e-5);
        }
    }

    #[test]
    fn refined_voxels_replace_coarse_values_only_inside_their_region() {
        let fine = Arc::new(ExactVolumeData {
            values: vec![1.0; 4],
            specials: vec![0; 4],
            direct_colors: None,
            dimensions: [1, 2, 2],
            strides: [4, 2, 1],
            bounds: [[0.0, 0.5], [-0.5, 0.5], [-0.5, 0.5]],
            color_range: Some((0.0, 1.0)),
            log_color_range: None,
            sampled: true,
        });
        let coarse = Arc::new(ExactVolumeData {
            values: vec![0.0; 8],
            specials: vec![0; 8],
            direct_colors: None,
            dimensions: [2, 2, 2],
            strides: [4, 2, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: Some((0.0, 1.0)),
            log_color_range: None,
            sampled: true,
        });
        let mut request = VolumeRenderRequest {
            layer_slices: Vec::new(),
            target_slice: VolumeSlice::new(&[2, 2, 2], false, PinnedDefault::Start),
            size: [2, 2],
            render_size: [2, 2],
            center: [1.0, 1.0],
            scale: [4.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 1.0,
            back_brightness: 1.0,
            range: Some((0.0, 1.0)),
            logarithmic: false,
            visibility: ValueVisibility::default(),
            special_colors: [[0.0; 4]; 4],
            layers: vec![fine, coarse],
            colors: std::array::from_fn(|index| {
                if index == 255 {
                    [1.0, 0.0, 0.0, 1.0]
                } else {
                    [0.0, 0.0, 1.0, 1.0]
                }
            }),
        };
        assert_eq!(raycast_pixel(&request, 1.5, 0.5), [255, 0, 0, 255]);
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [0, 0, 255, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().bounds[2] = [0.0, 0.5];
        request.opacity = 0.5;
        let mixed = raycast_pixel(&request, 1.5, 0.5);
        assert!(
            mixed[0] > 0 && mixed[2] > 0,
            "coarse voxels behind the fine crop must remain visible"
        );
        request.render_size = [1, 1];
        assert_eq!(
            render_exact_volume(&request, &|| false),
            raycast_pixel(&request, 1.0, 1.0)
        );
    }

    #[test]
    fn ray_traverses_native_front_and_back_voxels() {
        let data = Arc::new(ExactVolumeData {
            values: vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0],
            specials: vec![0; 8],
            direct_colors: None,
            dimensions: [2, 2, 2],
            strides: [4, 2, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: Some((0.0, 1.0)),
            log_color_range: None,
            sampled: false,
        });
        let mut request = VolumeRenderRequest {
            layer_slices: Vec::new(),
            target_slice: VolumeSlice::new(&[2, 2, 2], false, PinnedDefault::Start),
            size: [2, 2],
            render_size: [2, 2],
            center: [1.0, 1.0],
            scale: [4.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 1.0,
            back_brightness: 1.0,
            range: data.color_range,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            special_colors: [[0.0; 4]; 4],
            layers: vec![data],
            colors: std::array::from_fn(|index| {
                if index == 255 {
                    [1.0, 0.0, 0.0, 1.0]
                } else {
                    [0.0, 0.0, 1.0, 1.0]
                }
            }),
        };
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 0, 0, 255]);
        request.visibility.positive = false;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [0, 0, 255, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[4] = 4;
        request.special_colors[3] = [1.0, 1.0, 0.0, 1.0];
        request.visibility.positive = true;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 0, 255]);

        // Special voxels keep their alpha when ordinary values are translucent.
        request.opacity = 0.5;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 0, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[5] = 2;
        request.special_colors[1] = [1.0, 0.0, 1.0, 1.0];
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 0, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[4] = 0;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 0, 128, 255]);
        request.visibility.nan = false;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 0, 0, 128]);
        request.opacity = 0.0;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [0, 0, 0, 0]);
        request.visibility.nan = true;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 0, 255, 255]);

        // Distant ordinary and special voxels dim by the same amount, with
        // alpha unchanged. The near voxel keeps its full color.
        request.opacity = 1.0;
        request.back_brightness = 0.7;
        request.colors.fill([1.0, 1.0, 1.0, 1.0]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[5] = 0;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 255, 255]);
        request.visibility.positive = false;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [217, 217, 217, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[5] = 2;
        request.special_colors[1] = [1.0, 1.0, 1.0, 1.0];
        request.visibility.nan = true;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [217, 217, 217, 255]);
    }

    #[test]
    fn special_voxel_is_solid_from_each_axis() {
        let data = Arc::new(ExactVolumeData {
            values: vec![f32::NAN],
            specials: vec![2],
            direct_colors: None,
            dimensions: [1, 1, 1],
            strides: [1, 1, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: None,
            log_color_range: None,
            sampled: false,
        });
        let mut request = VolumeRenderRequest {
            layer_slices: Vec::new(),
            target_slice: VolumeSlice::new(&[1, 1, 1], false, PinnedDefault::Start),
            size: [9, 9],
            render_size: [9, 9],
            center: [4.5, 4.5],
            scale: [4.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 0.0,
            back_brightness: 1.0,
            range: None,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            special_colors: [[1.0, 0.0, 1.0, 1.0]; 4],
            layers: vec![data],
            colors: [[0.0; 4]; 256],
        };
        for rotation in [
            VolumeRotation::identity(),
            VolumeRotation::from_angles(std::f32::consts::FRAC_PI_2, 0.0),
            VolumeRotation::from_angles(-std::f32::consts::FRAC_PI_2, 0.0),
            VolumeRotation::from_angles(0.0, std::f32::consts::FRAC_PI_2),
            VolumeRotation::from_angles(0.0, -std::f32::consts::FRAC_PI_2),
        ] {
            request.rotation = rotation.0;
            assert_eq!(raycast_pixel(&request, 4.5, 4.5), [255, 0, 255, 255]);
        }
    }

    #[test]
    fn distant_special_survives_translucent_ordinary_voxels() {
        let mut specials = vec![0; 64];
        specials[60] = 2;
        let data = Arc::new(ExactVolumeData {
            values: vec![1.0; 64],
            specials,
            direct_colors: None,
            dimensions: [1, 1, 64],
            strides: [64, 64, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: Some((0.0, 1.0)),
            log_color_range: None,
            sampled: false,
        });
        let mut request = VolumeRenderRequest {
            layer_slices: Vec::new(),
            target_slice: VolumeSlice::new(&[1, 1, 64], false, PinnedDefault::Start),
            size: [1, 1],
            render_size: [1, 1],
            center: [0.5, 0.5],
            scale: [4.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 0.1,
            back_brightness: 1.0,
            range: data.color_range,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            special_colors: [[1.0, 0.0, 1.0, 1.0]; 4],
            layers: vec![data],
            colors: [[1.0, 1.0, 1.0, 1.0]; 256],
        };
        let pixel = raycast_pixel(&request, 0.5, 0.5);
        assert!(pixel[1] < 128, "special should remain visible: {pixel:?}");
        assert_eq!(pixel[3], 255);
        request.rotation = VolumeRotation::from_angles(std::f32::consts::FRAC_PI_2, 0.0).0;
        let special_center = [0.0, 0.0, 0.5 - 60.5 / 64.0];
        let screen = project_rotated(
            special_center,
            request.center,
            request.scale,
            VolumeRotation(request.rotation),
        )
        .0;
        let side_pixel = raycast_pixel(&request, screen[0], screen[1]);
        assert!(
            side_pixel[1] < 128,
            "special should remain visible: {side_pixel:?}"
        );
        assert_eq!(side_pixel[3], 255);
        request.visibility.nan = false;
        assert!(visible_special_bounds(&request).is_empty());
    }

    #[test]
    fn demo_special_regions_remain_filled_at_zoom_in_axis_views() {
        let path = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/arrays/space_demo.hdf5"
        ));
        let file = open_dataset_reader(path).unwrap();
        let shape = [8, 32, 48, 16];
        let mut slice = VolumeSlice::new(&shape, true, PinnedDefault::Middle);
        slice.pinned = 4;
        let data = Arc::new(
            load_exact_volume(&file, "/observations/time_spectral_cube_4d", &shape, &slice)
                .unwrap(),
        );
        let scale = volume_axis_ratios(&slice, &shape).map(|ratio| 220.0 * 3.3 * ratio);
        let mut request = VolumeRenderRequest {
            layer_slices: Vec::new(),
            target_slice: slice,
            size: [640, 480],
            render_size: [640, 480],
            center: [320.0, 240.0],
            scale,
            rotation: VolumeRotation::from_angles(0.5, 0.3).0,
            opacity: 0.025,
            back_brightness: 0.45,
            range: data.color_range,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            special_colors: [
                [1.0, 0.5, 0.5, 1.0],
                [1.0, 0.0, 1.0, 1.0],
                [1.0, 0.6, 0.0, 1.0],
                [0.0, 0.3, 1.0, 1.0],
            ],
            layers: vec![data],
            colors: [[0.3, 0.6, 0.3, 1.0]; 256],
        };
        for rotation in [
            VolumeRotation::from_angles(std::f32::consts::PI, std::f32::consts::PI),
            VolumeRotation::from_angles(std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
            VolumeRotation::from_angles(std::f32::consts::PI, -std::f32::consts::FRAC_PI_2),
        ] {
            request.rotation = rotation.0;
            for (index, special) in [([18, 34, 10], 3), ([24, 37, 5], 4)] {
                let center = std::array::from_fn(|axis| {
                    0.5 - (index[axis] as f32 + 0.5) / request.layers[0].dimensions[axis] as f32
                });
                let screen = project_rotated(center, request.center, request.scale, rotation).0;
                let pixel = raycast_pixel(&request, screen[0], screen[1]);
                assert_eq!(
                    pixel[3], 255,
                    "rotation {:?}, special {special}: {pixel:?}",
                    rotation.0
                );
                match special {
                    3 => assert!(
                        u16::from(pixel[0]) > u16::from(pixel[2]) * 2,
                        "+Inf should fill its center: {pixel:?}"
                    ),
                    4 => assert!(
                        u16::from(pixel[2]) > u16::from(pixel[0]) * 2,
                        "-Inf should fill its center: {pixel:?}"
                    ),
                    _ => unreachable!(),
                }
            }
        }
    }

    #[test]
    fn logarithmic_volume_scale_uses_positive_finite_limits() {
        let linear = VolumeColorScale::new(Some((1.0, 100.0)), false);
        let logarithmic = VolumeColorScale::new(Some((1.0, 100.0)), true);
        assert!(logarithmic.fraction(10.0) > linear.fraction(10.0));
        let fraction = logarithmic.fraction(10.0) as f64;
        assert!((logarithmic.value(fraction).unwrap() - 10.0).abs() < 1e-4);
        assert_eq!(
            VolumeColorScale::new(Some((0.0, 100.0)), true).value(0.0),
            None
        );
        assert_eq!(
            VolumeColorScale::new(Some((-100.0, 100.0)), true).value(0.0),
            None
        );
    }

    #[test]
    fn constant_color_volume_scale_keeps_middle_color_and_range() {
        let linear = VolumeColorScale::new(Some((2.5, 2.5)), false);
        assert_eq!(linear.fraction(2.5), 0.5);
        assert_eq!(linear.value(0.0), Some(2.5));
        assert_eq!(linear.value(1.0), Some(2.5));

        let logarithmic = VolumeColorScale::new(Some((2.5, 2.5)), true);
        assert_eq!(logarithmic.fraction(2.5), 0.5);
        assert_eq!(logarithmic.value(0.25), Some(2.5));
        assert_eq!(logarithmic.value(0.75), Some(2.5));
    }

    #[test]
    fn euler_rotation_roundtrips_and_matches_yaw_pitch_rotation() {
        for (yaw, pitch, roll) in [
            (0.0, 0.0, 0.0),
            (0.65, 0.45, 0.0),
            (-1.2, 0.8, 1.4),
            (2.1, -0.6, -2.2),
        ] {
            let rotation = VolumeRotation::from_euler(yaw, pitch, roll);
            let (decoded_yaw, decoded_pitch, decoded_roll) = rotation.euler_angles();
            let decoded = VolumeRotation::from_euler(decoded_yaw, decoded_pitch, decoded_roll);
            for point in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.25, -0.5, 0.75]] {
                let expected = rotation.transform(point);
                let actual = decoded.transform(point);
                for axis in 0..3 {
                    assert!(
                        (actual[axis] - expected[axis]).abs() < 1e-5,
                        "yaw={yaw} pitch={pitch} roll={roll}: {actual:?} != {expected:?}"
                    );
                }
            }
        }

        let angles = VolumeRotation::from_angles(0.65, 0.45);
        let euler = VolumeRotation::from_euler(0.65, 0.45, 0.0);
        let point = [0.25, -0.5, 0.75];
        assert_eq!(euler.transform(point), angles.transform(point));
        let (yaw, pitch, roll) = VolumeRotation::from_euler(0.65, 0.45, 0.3).euler_angles();
        assert!((yaw - 0.65).abs() < 1e-5);
        assert!((pitch - 0.45).abs() < 1e-5);
        assert!((roll - 0.3).abs() < 1e-5);
    }
}
