//! Exact, screen-space rendering of native volume cells.
use super::*;
use dear_app::{ExternalTextureHandle, GpuApi, GpuGeneration};

#[derive(Clone, PartialEq)]
pub(super) struct VolumeRasterKey {
    pub(super) volume: VolumeKey,
    pub(super) layer_keys: Vec<VolumeKey>,
    pub(super) size: [u32; 2],
    pub(super) render_size: [u32; 2],
    pub(super) center: [f32; 2],
    pub(super) scale: [f32; 3],
    pub(super) rotation: [f32; 4],
    pub(super) opacity: f32,
    pub(super) back_brightness: f32,
    pub(super) range: Option<(f64, f64)>,
    pub(super) logarithmic: bool,
    pub(super) visibility: ValueVisibility,
    pub(super) preset: ColormapPreset,
    pub(super) color_stops: [[f32; 4]; 3],
    pub(super) special_colors: [[f32; 4]; 4],
}

pub(super) struct RegisteredVolumeRaster {
    _texture: wgpu::Texture,
    _view: wgpu::TextureView,
    _handle: ExternalTextureHandle,
    pub(super) id: dear_app::imgui::TextureId,
    generation: GpuGeneration,
}

pub(super) struct VolumeRasterRequest {
    pub(super) key: VolumeRasterKey,
    pub(super) layers: Vec<Arc<ExactVolumeData>>,
    pub(super) colors: [[f32; 4]; 256],
}

pub(super) struct VolumeRasterJob {
    pub(super) job: BackgroundJob<VolumeRasterKey, Vec<u8>>,
    pub(super) started_at: Instant,
}

const STALE_RASTER_AFTER: Duration = Duration::from_millis(120);

pub(super) fn interactive_raster_size(size: [u32; 2], moving: bool) -> [u32; 2] {
    if moving {
        size.map(|dimension| dimension.div_ceil(4).max(1))
    } else {
        size
    }
}

fn raster_has_full_overview(
    raster: &VolumeRasterKey,
    selected: &VolumeRasterKey,
    full_slice: &VolumeSlice,
) -> bool {
    raster.layer_keys.iter().any(|layer| {
        layer.version == selected.volume.version
            && layer.file == selected.volume.file
            && layer.path == selected.volume.path
            && layer.resolution == selected.volume.resolution
            && &layer.slice == full_slice
    })
}

fn prefer_wider_overview(
    current: &VolumeRasterKey,
    overview: &VolumeRasterKey,
    requested: &VolumeRasterKey,
) -> bool {
    current.scale[0] > requested.scale[0]
        && overview.scale[0] < current.scale[0]
        && overview.rotation == requested.rotation
}

impl App {
    pub(super) fn poll_volume_raster(&mut self, gpu: &mut GpuApi<'_>) {
        if self
            .pane
            .volume
            .raster
            .as_ref()
            .is_some_and(|(_, raster)| raster.generation != gpu.generation())
        {
            self.pane.volume.raster = None;
        }
        if self
            .pane
            .volume
            .overview_raster
            .as_ref()
            .is_some_and(|(_, raster)| raster.generation != gpu.generation())
        {
            self.pane.volume.overview_raster = None;
        }
        if let Some((key, result)) = self.pane.volume.raster_job.as_mut().and_then(|job| {
            job.job
                .poll("Could not render 3D view: worker stopped unexpectedly.")
        }) {
            self.pane.volume.raster_job = None;
            match result {
                Ok(rgba) => match upload_volume_raster(gpu, &key, &rgba) {
                    Ok(raster) => {
                        if let Some(old) = self.pane.volume.raster.take() {
                            let has_full_overview = self
                                .pane
                                .volume
                                .applied_slice
                                .as_ref()
                                .is_some_and(|slice| raster_has_full_overview(&old.0, &key, slice));
                            let is_wider = self
                                .pane
                                .volume
                                .overview_raster
                                .as_ref()
                                .is_none_or(|(cached, _)| old.0.scale[0] < cached.scale[0]);
                            if has_full_overview && is_wider {
                                self.pane.volume.overview_raster = Some(old);
                            }
                        }
                        self.pane.volume.raster = Some((key, raster));
                    }
                    Err(error) => {
                        self.session
                            .notices
                            .error(format!("Could not display the 3D render: {error}"));
                    }
                },
                Err(error) => self.session.notices.error(error),
            }
        }
    }

    pub(super) fn request_volume_raster(&mut self, request: VolumeRasterRequest) {
        if self
            .pane
            .volume
            .raster
            .as_ref()
            .is_some_and(|(key, _)| *key == request.key)
        {
            return;
        }
        if self.pane.volume.raster_cancelled.as_ref() == Some(&request.key) {
            return;
        }
        self.pane.volume.raster_cancelled = None;
        if let Some(job) = &self.pane.volume.raster_job {
            // Finish one low-resolution frame before replacing it, so continuous
            // dragging cannot starve the preview. A full render yields to motion.
            let working = job.job.key().expect("active raster job has a key");
            let preview_in_progress = working.render_size != working.size;
            let requesting_preview = request.key.render_size != request.key.size;
            if *working == request.key
                || preview_in_progress
                || !requesting_preview && job.started_at.elapsed() < STALE_RASTER_AFTER
            {
                return;
            }
            self.pane
                .volume
                .raster_generation
                .fetch_add(1, Ordering::Relaxed);
            self.pane.volume.raster_job.as_mut().unwrap().job.cancel();
            self.pane.volume.raster_job = None;
        }
        let key = request.key.clone();
        let generation = Arc::clone(&self.pane.view_load_generation);
        let expected = generation.load(Ordering::Relaxed);
        let refinement = Arc::clone(&self.pane.volume.raster_generation);
        let expected_refinement = refinement.load(Ordering::Relaxed);
        let mut job = BackgroundJob::default();
        job.start(key.clone(), move |job_cancelled| {
            let image = render_exact_volume_with_cancel(&request, &|| {
                job_cancelled()
                    || generation.load(Ordering::Relaxed) != expected
                    || refinement.load(Ordering::Relaxed) != expected_refinement
            });
            Ok(image)
        });
        self.pane.volume.raster_job = Some(VolumeRasterJob {
            job,
            started_at: Instant::now(),
        });
    }

    pub(super) fn cancel_volume_raster(&mut self) {
        let Some(job) = self.pane.volume.raster_job.as_mut() else {
            return;
        };
        if let Some(key) = job.job.key().cloned() {
            self.pane.volume.raster_cancelled = Some(key);
        }
        job.job.cancel();
        self.pane.volume.raster_job = None;
    }

    pub(super) fn volume_raster_preview(
        &self,
        key: &VolumeRasterKey,
        desired: &VolumeKey,
    ) -> Option<(
        VolumeRasterKey,
        dear_app::imgui::TextureId,
        [f32; 2],
        [f32; 2],
    )> {
        let compatible = |cached: &VolumeRasterKey| {
            let compatible = cached.volume.version == key.volume.version
                && cached.volume.file == key.volume.file
                && cached.volume.path == key.volume.path
                && cached.volume.slice.axes == key.volume.slice.axes
                && cached.volume.slice.hidden == key.volume.slice.hidden
                && cached.volume.slice.pinned == key.volume.slice.pinned
                && cached.volume.resolution == key.volume.resolution;
            compatible
        };
        let covers = |cached: &VolumeRasterKey| {
            cached.layer_keys.iter().any(|layer| {
                layer
                    .slice
                    .ranges
                    .iter()
                    .zip(&desired.slice.ranges)
                    .all(|(old, new)| old[0] <= new[0] && old[1] >= new[1])
            })
        };
        let current = self
            .pane
            .volume
            .raster
            .as_ref()
            .filter(|(cached, _)| compatible(cached));
        let overview = self
            .pane
            .volume
            .overview_raster
            .as_ref()
            .filter(|(cached, _)| compatible(cached));
        let wider_overview = current.zip(overview).and_then(|(current, overview)| {
            prefer_wider_overview(&current.0, &overview.0, key).then_some(overview)
        });
        let (cached, raster) = wider_overview
            .or_else(|| current.filter(|(cached, _)| covers(cached)))
            .or(overview)
            .or(current)?;
        let (min, max) = volume_preview_rect(cached, key);
        Some((cached.clone(), raster.id, min, max))
    }
}

/// Move and scale the last image with the camera while a fresh ray cast runs.
/// A rotation cannot be represented by a flat image transform, so retain it
/// in place until the new orientation is rendered.
fn volume_preview_rect(old: &VolumeRasterKey, new: &VolumeRasterKey) -> ([f32; 2], [f32; 2]) {
    if old.rotation != new.rotation || old.scale[0] <= 0.0 {
        return ([0.0; 2], new.size.map(|length| length as f32));
    }
    let factor = new.scale[0] / old.scale[0];
    if !factor.is_finite() || factor <= 0.0 {
        return ([0.0; 2], new.size.map(|length| length as f32));
    }
    let min = std::array::from_fn(|axis| new.center[axis] - factor * old.center[axis]);
    let max = std::array::from_fn(|axis| min[axis] + factor * old.size[axis] as f32);
    (min, max)
}

fn upload_volume_raster(
    gpu: &mut GpuApi<'_>,
    key: &VolumeRasterKey,
    rgba: &[u8],
) -> Result<RegisteredVolumeRaster, String> {
    let [width, height] = key.render_size;
    if rgba.len() != width as usize * height as usize * 4 {
        return Err("the rendered image size did not match the requested size".to_owned());
    }
    let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("Exact 3D projection ray cast"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        // ImGui's legend sends its colors as vertex values. Keep the raster
        // texture in the same color space so both take the same output path.
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue().write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        texture.size(),
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let handle = gpu
        .register_external_texture(&view)
        .map_err(|_| "the GPU could not register the rendered texture".to_owned())?;
    let id = gpu
        .resolve_external_texture(handle)
        .map_err(|_| "the GPU could not resolve the rendered texture".to_owned())?;
    Ok(RegisteredVolumeRaster {
        _texture: texture,
        _view: view,
        _handle: handle,
        id,
        generation: gpu.generation(),
    })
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
            range: sanitize_color_range(range, logarithmic).filter(|(min, max)| max > min),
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

#[cfg(test)]
fn render_exact_volume(request: &VolumeRasterRequest) -> Vec<u8> {
    render_exact_volume_with_cancel(request, &|| false)
}

fn render_exact_volume_with_cancel(
    request: &VolumeRasterRequest,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Vec<u8> {
    let [width, height] = request.key.render_size;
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
                            (x as f32 + 0.5) * request.key.size[0] as f32 / width as f32,
                            (y as f32 + 0.5) * request.key.size[1] as f32 / height as f32,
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

fn visible_special_bounds(request: &VolumeRasterRequest) -> Vec<[[f32; 2]; 3]> {
    if request.key.opacity >= 1.0 {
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
                    1 => request.key.visibility.fill,
                    2 => request.key.visibility.nan,
                    3 => request.key.visibility.positive_inf,
                    4 => request.key.visibility.negative_inf,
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
    request: &VolumeRasterRequest,
    value: f64,
    special: Option<SpecialValue>,
    scale: VolumeColorScale,
) -> [f32; 4] {
    if let Some(special) = special {
        request.key.special_colors[match special {
            SpecialValue::Fill => 0,
            SpecialValue::Nan => 1,
            SpecialValue::PositiveInf => 2,
            SpecialValue::NegativeInf => 3,
        }]
    } else {
        request.colors[(scale.fraction(value) * 255.0).round() as usize]
    }
}

pub(super) struct VolumeVoxelHit {
    pub(super) coordinates: Vec<usize>,
    pub(super) sampled: bool,
}

/// Pick the outermost contributing voxel, never the composited ray color.
pub(super) fn pick_volume_voxel(
    request: &VolumeRasterRequest,
    screen: [f32; 2],
    rank: usize,
) -> Option<VolumeVoxelHit> {
    let (origin, direction) = volume_camera_ray(
        request.key.center,
        request.key.scale,
        request.key.rotation,
        screen,
    );
    let scale = VolumeColorScale::new(request.key.range, request.key.logarithmic);
    for hit in VolumeRay::new(&request.layers, origin, direction) {
        let data = &request.layers[hit.layer];
        let offset = (0..3)
            .map(|axis| hit.index[axis] * data.strides[axis])
            .sum::<usize>();
        let value = data.values[offset] as f64;
        let special = volume_special(data.specials[offset]);
        let opacity = if special.is_some() {
            1.0
        } else {
            request.key.opacity
        };
        if !request.key.visibility.allows_class(value, special)
            || opacity * volume_voxel_color(request, value, special, scale)[3] <= 0.0
        {
            continue;
        }
        let source = &request
            .key
            .layer_keys
            .get(hit.layer)
            .unwrap_or(&request.key.volume)
            .slice;
        let mut coordinates = vec![0; rank];
        if let Some(axis) = source.hidden {
            coordinates[axis] = source.pinned;
        }
        for (slot, axis) in source.axes.iter().enumerate() {
            if let Some(axis) = axis {
                let [first, last] = source.ranges[*axis];
                // The preview loader samples axis_ticks: integer division, including endpoints.
                let offset = hit.index[slot] as u128 * (last - first) as u128
                    / data.dimensions[slot].saturating_sub(1).max(1) as u128;
                coordinates[*axis] = first + offset as usize;
            }
        }
        return Some(VolumeVoxelHit {
            coordinates,
            sampled: data.sampled,
        });
    }
    None
}

#[cfg(test)]
fn raycast_pixel(request: &VolumeRasterRequest, x: f32, y: f32) -> [u8; 4] {
    raycast_pixel_with_special_search(request, x, y, &visible_special_bounds(request))
}

fn raycast_pixel_with_special_search(
    request: &VolumeRasterRequest,
    x: f32,
    y: f32,
    special_bounds: &[[[f32; 2]; 3]],
) -> [u8; 4] {
    let key = &request.key;
    let camera_distance = volume_camera_distance(key.scale);
    let (origin, direction) = volume_camera_ray(key.center, key.scale, key.rotation, [x, y]);
    let search_specials = special_bounds
        .iter()
        .any(|&bounds| ray_bounds_interval(bounds, origin, direction).is_some());
    let mut accumulated = [0.0_f32; 4];
    let mut found_special = false;
    let color_scale = VolumeColorScale::new(key.range, key.logarithmic);
    let depth_shading =
        DepthShading::new(VolumeRotation(key.rotation), key.back_brightness, key.scale);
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
        let value = data.values[offset] as f64;
        let special = volume_special(data.specials[offset]);
        if key.visibility.allows_class(value, special) {
            if special.is_some() && search_specials && !found_special {
                // Many translucent ordinary cells can otherwise saturate the
                // ray before it reaches a special cell. Keep their blended
                // color, but limit their total coverage to the chosen opacity.
                if accumulated[3] > key.opacity {
                    let factor = key.opacity / accumulated[3];
                    for channel in &mut accumulated {
                        *channel *= factor;
                    }
                }
                found_special = true;
            }
            let color = volume_voxel_color(request, value, special, color_scale);
            // The ray's camera-space z decreases by one unit per step.
            let color = depth_shading.shade(color, camera_distance - distance);
            let opacity = if special.is_some() { 1.0 } else { key.opacity };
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

    fn picking_request() -> VolumeRasterRequest {
        let volume = VolumeKey {
            version: DatasetVersion::default(),
            file: 0,
            path: "/volume".into(),
            slice: VolumeSlice::new(&[2, 2, 2], false, PinnedDefault::Start),
            resolution: VolumeResolution::adaptive(500_000),
        };
        VolumeRasterRequest {
            key: VolumeRasterKey {
                layer_keys: vec![volume.clone()],
                volume,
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
                preset: ColormapPreset::Theme,
                color_stops: [[1.0; 4]; 3],
                special_colors: [[1.0; 4]; 4],
            },
            layers: vec![Arc::new(ExactVolumeData {
                values: vec![1.0, -2.0, 1.0, -2.0, 1.0, -2.0, 1.0, -2.0],
                specials: vec![0; 8],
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
            request.key.center,
            request.key.scale,
            VolumeRotation(request.key.rotation),
        )
        .0;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 0]
        );
        request.key.opacity = 0.1;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 0]
        );
        request.key.visibility.positive = false;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 1]
        );
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[0] = 1;
        request.key.opacity = 0.0;
        assert_eq!(
            pick_volume_voxel(&request, screen, 3).unwrap().coordinates,
            [0, 0, 0]
        );
        request.key.visibility.fill = false;
        assert!(pick_volume_voxel(&request, screen, 3).is_none());
        request.key.visibility.fill = true;
        request.key.special_colors[0][3] = 0.0;
        assert!(pick_volume_voxel(&request, screen, 3).is_none());
        assert!(pick_volume_voxel(&request, [1000.0, 1000.0], 3).is_none());
        // A finer crop replaces coarse data even when the coarse sample is visible.
        request = picking_request();
        let mut fine = ExactVolumeData {
            values: vec![5.0; 4],
            specials: vec![0; 4],
            dimensions: [1, 2, 2],
            strides: [4, 2, 1],
            bounds: [[0.0, 0.5], [-0.5, 0.5], [-0.5, 0.5]],
            color_range: Some((5.0, 5.0)),
            log_color_range: Some((5.0, 5.0)),
            sampled: false,
        };
        Arc::get_mut(&mut request.layers[0]).unwrap().sampled = true;
        let mut fine_key = request.key.volume.clone();
        fine_key.slice.ranges[0] = [0, 0];
        request.key.layer_keys.insert(0, fine_key);
        fine.specials[0] = 2;
        request.layers.insert(0, Arc::new(fine));
        let hit = pick_volume_voxel(&request, screen, 3).unwrap();
        assert!(!hit.sampled);
        assert_eq!(hit.coordinates, [0, 0, 0]);
    }

    #[test]
    fn hover_picking_tracks_camera_remapping_pins_and_sampled_source_positions() {
        let mut request = picking_request();
        request.key.center = [170.0, 80.0];
        request.key.scale = [80.0, 100.0, 120.0];
        request.key.rotation = [0.0, 0.0, 1.0, 0.0];
        let screen = project_rotated(
            [0.25, 0.25, -0.25],
            request.key.center,
            request.key.scale,
            VolumeRotation(request.key.rotation),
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
        request.key.volume.slice = slice.clone();
        request.key.layer_keys[0].slice = slice;
        Arc::get_mut(&mut request.layers[0]).unwrap().sampled = true;
        let hit = pick_volume_voxel(&request, screen, 4).unwrap();
        assert!(hit.sampled);
        assert_eq!(hit.coordinates, [10, 26, 30, 7]);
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
            dimensions: [2, 2, 2],
            strides: [4, 2, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: Some((0.0, 1.0)),
            log_color_range: None,
            sampled: true,
        });
        let mut request = VolumeRasterRequest {
            key: VolumeRasterKey {
                volume: VolumeKey {
                    version: DatasetVersion::default(),
                    file: 0,
                    path: "/volume".into(),
                    slice: VolumeSlice::new(&[2, 2, 2], false, PinnedDefault::Start),
                    resolution: VolumeResolution::adaptive(500_000),
                },
                layer_keys: Vec::new(),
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
                preset: ColormapPreset::Theme,
                color_stops: [[0.0; 4]; 3],
                special_colors: [[0.0; 4]; 4],
            },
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
        request.key.opacity = 0.5;
        let mixed = raycast_pixel(&request, 1.5, 0.5);
        assert!(
            mixed[0] > 0 && mixed[2] > 0,
            "coarse voxels behind the fine crop must remain visible"
        );
        assert_eq!(interactive_raster_size([400, 300], true), [100, 75]);
        assert_eq!(interactive_raster_size([400, 300], false), [400, 300]);
        request.key.render_size = [1, 1];
        assert_eq!(
            render_exact_volume(&request),
            raycast_pixel(&request, 1.0, 1.0)
        );
    }

    #[test]
    fn prior_volume_image_follows_pan_and_zoom_while_refining() {
        let old = VolumeRasterKey {
            volume: VolumeKey {
                version: DatasetVersion::default(),
                file: 0,
                path: "/volume".into(),
                slice: VolumeSlice::new(&[8, 8, 8], false, PinnedDefault::Start),
                resolution: VolumeResolution::adaptive(500_000),
            },
            layer_keys: Vec::new(),
            size: [400, 300],
            render_size: [400, 300],
            center: [200.0, 150.0],
            scale: [100.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 1.0,
            back_brightness: 1.0,
            range: None,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            preset: ColormapPreset::Theme,
            color_stops: [[0.0; 4]; 3],
            special_colors: [[0.0; 4]; 4],
        };
        let mut new = old.clone();
        new.center = [230.0, 140.0];
        assert_eq!(
            volume_preview_rect(&old, &new),
            ([30.0, -10.0], [430.0, 290.0])
        );
        new.scale = [200.0; 3];
        assert_eq!(
            volume_preview_rect(&old, &new),
            ([-170.0, -160.0], [630.0, 440.0])
        );
        new.rotation = VolumeRotation::from_angles(0.3, 0.4).0;
        assert_eq!(
            volume_preview_rect(&old, &new),
            ([0.0, 0.0], [400.0, 300.0])
        );
    }

    #[test]
    fn zooming_out_prefers_a_wider_raster_with_the_full_overview() {
        let full_slice = VolumeSlice::new(&[8, 8, 8], false, PinnedDefault::Start);
        let overview = VolumeRasterKey {
            volume: VolumeKey {
                version: DatasetVersion::default(),
                file: 0,
                path: "/volume".into(),
                slice: full_slice.clone(),
                resolution: VolumeResolution::adaptive(500_000),
            },
            layer_keys: vec![VolumeKey {
                version: DatasetVersion::default(),
                file: 0,
                path: "/volume".into(),
                slice: full_slice.clone(),
                resolution: VolumeResolution::adaptive(500_000),
            }],
            size: [400, 300],
            render_size: [400, 300],
            center: [200.0, 150.0],
            scale: [100.0; 3],
            rotation: VolumeRotation::identity().0,
            opacity: 1.0,
            back_brightness: 1.0,
            range: None,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            preset: ColormapPreset::Theme,
            color_stops: [[0.0; 4]; 3],
            special_colors: [[0.0; 4]; 4],
        };
        let mut cropped = overview.clone();
        cropped.scale = [200.0; 3];
        cropped.volume.slice.ranges[0] = [2, 5];
        let mut zoomed_out = overview.clone();
        zoomed_out.scale = [80.0; 3];
        assert!(raster_has_full_overview(&cropped, &zoomed_out, &full_slice));
        assert!(prefer_wider_overview(&cropped, &overview, &zoomed_out));
        let current_rect = volume_preview_rect(&cropped, &zoomed_out);
        let overview_rect = volume_preview_rect(&overview, &zoomed_out);
        assert!(overview_rect.1[0] - overview_rect.0[0] > current_rect.1[0] - current_rect.0[0]);
    }

    #[test]
    fn ray_traverses_native_front_and_back_voxels() {
        let data = Arc::new(ExactVolumeData {
            values: vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0],
            specials: vec![0; 8],
            dimensions: [2, 2, 2],
            strides: [4, 2, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: Some((0.0, 1.0)),
            log_color_range: None,
            sampled: false,
        });
        let mut request = VolumeRasterRequest {
            key: VolumeRasterKey {
                volume: VolumeKey {
                    version: DatasetVersion::default(),
                    file: 0,
                    path: String::new(),
                    slice: VolumeSlice::new(&[2, 2, 2], false, PinnedDefault::Start),
                    resolution: VolumeResolution::adaptive(500_000),
                },
                layer_keys: Vec::new(),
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
                preset: ColormapPreset::Theme,
                color_stops: [[0.0; 4]; 3],
                special_colors: [[0.0; 4]; 4],
            },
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
        request.key.visibility.positive = false;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [0, 0, 255, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[4] = 4;
        request.key.special_colors[3] = [1.0, 1.0, 0.0, 1.0];
        request.key.visibility.positive = true;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 0, 255]);

        // Special voxels keep their alpha when ordinary values are translucent.
        request.key.opacity = 0.5;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 0, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[5] = 2;
        request.key.special_colors[1] = [1.0, 0.0, 1.0, 1.0];
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 0, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[4] = 0;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 0, 128, 255]);
        request.key.visibility.nan = false;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 0, 0, 128]);
        request.key.opacity = 0.0;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [0, 0, 0, 0]);
        request.key.visibility.nan = true;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 0, 255, 255]);

        // Distant ordinary and special voxels dim by the same amount, with
        // alpha unchanged. The near voxel keeps its full color.
        request.key.opacity = 1.0;
        request.key.back_brightness = 0.7;
        request.colors.fill([1.0, 1.0, 1.0, 1.0]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[5] = 0;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [255, 255, 255, 255]);
        request.key.visibility.positive = false;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [217, 217, 217, 255]);
        Arc::get_mut(&mut request.layers[0]).unwrap().specials[5] = 2;
        request.key.special_colors[1] = [1.0, 1.0, 1.0, 1.0];
        request.key.visibility.nan = true;
        assert_eq!(raycast_pixel(&request, 0.5, 0.5), [217, 217, 217, 255]);
    }

    #[test]
    fn special_voxel_is_solid_from_each_axis() {
        let data = Arc::new(ExactVolumeData {
            values: vec![f32::NAN],
            specials: vec![2],
            dimensions: [1, 1, 1],
            strides: [1, 1, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: None,
            log_color_range: None,
            sampled: false,
        });
        let mut request = VolumeRasterRequest {
            key: VolumeRasterKey {
                volume: VolumeKey {
                    version: DatasetVersion::default(),
                    file: 0,
                    path: String::new(),
                    slice: VolumeSlice::new(&[1, 1, 1], false, PinnedDefault::Start),
                    resolution: VolumeResolution::adaptive(500_000),
                },
                layer_keys: Vec::new(),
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
                preset: ColormapPreset::Theme,
                color_stops: [[0.0; 4]; 3],
                special_colors: [[1.0, 0.0, 1.0, 1.0]; 4],
            },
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
            request.key.rotation = rotation.0;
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
            dimensions: [1, 1, 64],
            strides: [64, 64, 1],
            bounds: [[-0.5, 0.5]; 3],
            color_range: Some((0.0, 1.0)),
            log_color_range: None,
            sampled: false,
        });
        let mut request = VolumeRasterRequest {
            key: VolumeRasterKey {
                volume: VolumeKey {
                    version: DatasetVersion::default(),
                    file: 0,
                    path: String::new(),
                    slice: VolumeSlice::new(&[1, 1, 64], false, PinnedDefault::Start),
                    resolution: VolumeResolution::adaptive(500_000),
                },
                layer_keys: Vec::new(),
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
                preset: ColormapPreset::Theme,
                color_stops: [[0.0; 4]; 3],
                special_colors: [[1.0, 0.0, 1.0, 1.0]; 4],
            },
            layers: vec![data],
            colors: [[1.0, 1.0, 1.0, 1.0]; 256],
        };
        let pixel = raycast_pixel(&request, 0.5, 0.5);
        assert!(pixel[1] < 128, "special should remain visible: {pixel:?}");
        assert_eq!(pixel[3], 255);
        request.key.rotation = VolumeRotation::from_angles(std::f32::consts::FRAC_PI_2, 0.0).0;
        let special_center = [0.0, 0.0, 0.5 - 60.5 / 64.0];
        let screen = project_rotated(
            special_center,
            request.key.center,
            request.key.scale,
            VolumeRotation(request.key.rotation),
        )
        .0;
        let side_pixel = raycast_pixel(&request, screen[0], screen[1]);
        assert!(
            side_pixel[1] < 128,
            "special should remain visible: {side_pixel:?}"
        );
        assert_eq!(side_pixel[3], 255);
        request.key.visibility.nan = false;
        assert!(visible_special_bounds(&request).is_empty());
    }

    #[test]
    fn demo_special_regions_remain_filled_at_zoom_in_axis_views() {
        let path = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/arrays/space_demo.hdf5"
        ));
        let file = File::open(path).unwrap();
        let shape = [8, 32, 48, 16];
        let mut slice = VolumeSlice::new(&shape, true, PinnedDefault::Middle);
        slice.pinned = 4;
        let data = Arc::new(
            load_exact_volume(&file, "/observations/time_spectral_cube_4d", &shape, &slice)
                .unwrap(),
        );
        let scale = volume_axis_ratios(&slice, &shape).map(|ratio| 220.0 * 3.3 * ratio);
        let mut request = VolumeRasterRequest {
            key: VolumeRasterKey {
                volume: VolumeKey {
                    version: DatasetVersion::default(),
                    file: 0,
                    path: String::new(),
                    slice,
                    resolution: VolumeResolution::adaptive(500_000),
                },
                layer_keys: Vec::new(),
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
                preset: ColormapPreset::Theme,
                color_stops: [[0.0; 4]; 3],
                special_colors: [
                    [1.0, 0.5, 0.5, 1.0],
                    [1.0, 0.0, 1.0, 1.0],
                    [1.0, 0.6, 0.0, 1.0],
                    [0.0, 0.3, 1.0, 1.0],
                ],
            },
            layers: vec![data],
            colors: [[0.3, 0.6, 0.3, 1.0]; 256],
        };
        for rotation in [
            VolumeRotation::from_angles(std::f32::consts::PI, std::f32::consts::PI),
            VolumeRotation::from_angles(std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
            VolumeRotation::from_angles(std::f32::consts::PI, -std::f32::consts::FRAC_PI_2),
        ] {
            request.key.rotation = rotation.0;
            for (index, special) in [([18, 34, 10], 3), ([24, 37, 5], 4)] {
                let center = std::array::from_fn(|axis| {
                    0.5 - (index[axis] as f32 + 0.5) / request.layers[0].dimensions[axis] as f32
                });
                let screen =
                    project_rotated(center, request.key.center, request.key.scale, rotation).0;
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
    #[ignore = "manual image check with the external GOME-2 product"]
    fn render_gome2_radiance_preview() {
        let path = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../mock_datasets/GOME2/01/15/20130115084607Z_32387_gome.nc"
        ));
        let file = File::open(path).unwrap();
        let shape = [1, 592, 32, 1024];
        let slice = VolumeSlice::new(&shape, true, PinnedDefault::Middle);
        let data = Arc::new(
            load_exact_volume(
                &file,
                "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance",
                &shape,
                &slice,
            )
            .unwrap(),
        );
        let ordinary = data
            .specials
            .iter()
            .filter(|&&special| special == 0)
            .count();
        println!(
            "GOME-2 radiance: {ordinary} ordinary / {} total, range {:?}",
            data.values.len(),
            data.color_range
        );
        let special_counts = (0..=4)
            .map(|kind| data.specials.iter().filter(|&&value| value == kind).count())
            .collect::<Vec<_>>();
        println!("special counts [ordinary, fill, nan, +inf, -inf]: {special_counts:?}");
        let mut ordinary_values: Vec<f32> = data
            .values
            .iter()
            .zip(&data.specials)
            .filter_map(|(&value, &special)| (special == 0).then_some(value))
            .collect();
        for percentile in [0.01, 0.05, 0.1, 0.5, 0.9, 0.95, 0.99] {
            let index = (ordinary_values.len() as f32 * percentile) as usize;
            let (_, value, _) = ordinary_values.select_nth_unstable_by(index, f32::total_cmp);
            println!("percentile {percentile}: {value}");
        }
        let rotation = VolumeRotation::from_angles(0.65, 0.45);
        let base = 360.0 * 0.53;
        let scale = volume_axis_ratios(&slice, &shape).map(|ratio| base * ratio);
        let settings = Settings::load().unwrap();
        let palette = &settings.palette;
        let key = VolumeRasterKey {
            volume: VolumeKey {
                version: DatasetVersion::default(),
                file: 0,
                path: String::new(),
                slice,
                resolution: VolumeResolution::adaptive(500_000),
            },
            layer_keys: Vec::new(),
            size: [480, 360],
            render_size: [480, 360],
            center: [240.0, 180.0],
            scale,
            rotation: rotation.0,
            opacity: 1.0,
            back_brightness: settings.volume_back_brightness,
            range: data.color_range,
            logarithmic: false,
            visibility: ValueVisibility {
                fill: false,
                ..ValueVisibility::default()
            },
            preset: settings.data_colormap(),
            color_stops: [
                palette.heatmap_low,
                palette.heatmap_mid,
                palette.heatmap_high,
            ],
            special_colors: [
                palette.fill,
                palette.nan,
                palette.positive_inf,
                palette.negative_inf,
            ],
        };
        let request = VolumeRasterRequest {
            key,
            layers: vec![data],
            colors: std::array::from_fn(|index| {
                continuous_color(index as f32 / 255.0, settings.data_colormap(), palette)
            }),
        };
        let rgba = render_exact_volume(&request);
        assert!(rgba.chunks_exact(4).any(|pixel| pixel[3] != 0));
        let distinct: std::collections::HashSet<[u8; 4]> = rgba
            .chunks_exact(4)
            .filter(|pixel| pixel[3] != 0)
            .map(|pixel| pixel.try_into().unwrap())
            .collect();
        println!("visible colors: {}", distinct.len());
        let mut frequencies = std::collections::HashMap::new();
        for pixel in rgba.chunks_exact(4).filter(|pixel| pixel[3] != 0) {
            *frequencies
                .entry(<[u8; 4]>::try_from(pixel).unwrap())
                .or_insert(0usize) += 1;
        }
        let mut common: Vec<_> = frequencies.into_iter().collect();
        common.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        println!("most common colors: {:?}", &common[..common.len().min(8)]);
        assert!(distinct.len() > 16);
        image::save_buffer(
            "/private/tmp/h5jive-gome2-exact-volume.png",
            &rgba,
            480,
            360,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}
