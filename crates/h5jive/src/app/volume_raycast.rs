//! App-owned job, cache, and preview coordination for exact volume renders.
use super::view_gpu::{ViewGpu, ViewTexture};
use super::*;
use crate::rendering::{
    textures::{
        upload_volume_raster as upload_rendered_volume, RegisteredTexture, TextureUploadError,
    },
    volume::{pick_volume_voxel, render_exact_volume, VolumeRenderRequest, VolumeVoxelHit},
};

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

pub(super) struct VolumeRasterRequest {
    pub(super) key: VolumeRasterKey,
    pub(super) layers: Vec<Arc<ExactVolumeData>>,
    pub(super) colors: [[f32; 4]; 256],
}

impl VolumeRasterRequest {
    fn render_request(&self) -> VolumeRenderRequest {
        VolumeRenderRequest {
            layers: self.layers.clone(),
            layer_slices: self
                .key
                .layer_keys
                .iter()
                .map(|layer| layer.slice.clone())
                .collect(),
            target_slice: self.key.volume.slice.clone(),
            size: self.key.size,
            render_size: self.key.render_size,
            center: self.key.center,
            scale: self.key.scale,
            rotation: self.key.rotation,
            opacity: self.key.opacity,
            back_brightness: self.key.back_brightness,
            range: self.key.range,
            logarithmic: self.key.logarithmic,
            visibility: self.key.visibility,
            colors: self.colors,
            special_colors: self.key.special_colors,
        }
    }

    pub(super) fn pick_voxel(&self, screen: [f32; 2], rank: usize) -> Option<VolumeVoxelHit> {
        pick_volume_voxel(&self.render_request(), screen, rank)
    }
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
            && layer.rgb == selected.volume.rgb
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

fn upload_volume_raster(
    gpu: &mut impl ViewGpu,
    key: &VolumeRasterKey,
    rgba: &[u8],
) -> Result<RegisteredTexture<ViewTexture>, String> {
    upload_rendered_volume(gpu, key.render_size, rgba).map_err(|error| match error {
        TextureUploadError::InvalidSize => {
            "the rendered image size did not match the requested size".to_owned()
        }
        TextureUploadError::Register => {
            "the GPU could not register the rendered texture".to_owned()
        }
        TextureUploadError::Resolve => "the GPU could not resolve the rendered texture".to_owned(),
    })
}

impl App {
    pub(super) fn poll_volume_raster(&mut self, gpu: &mut impl ViewGpu) {
        if self
            .pane
            .volume
            .raster
            .as_ref()
            .is_some_and(|(_, raster)| raster.generation() != gpu.generation())
        {
            self.pane.volume.raster = None;
        }
        if self
            .pane
            .volume
            .overview_raster
            .as_ref()
            .is_some_and(|(_, raster)| raster.generation() != gpu.generation())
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
        let render_request = request.render_request();
        let generation = GenerationToken::capture(&self.pane.view_load_generation);
        let refinement = GenerationToken::capture(&self.pane.volume.raster_generation);
        let mut job = BackgroundJob::default();
        job.start(key.clone(), move |job_cancelled| {
            let image = render_exact_volume(&render_request, &|| {
                job_cancelled() || generation.is_stale() || refinement.is_stale()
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
                && cached.volume.resolution == key.volume.resolution
                && cached.volume.rgb == key.volume.rgb;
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
        Some((cached.clone(), raster.id(), min, max))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::volume::VolumeRotation;

    fn raster_key(
        slice: VolumeSlice,
        size: [u32; 2],
        center: [f32; 2],
        scale: [f32; 3],
    ) -> VolumeRasterKey {
        VolumeRasterKey {
            volume: VolumeKey {
                version: DatasetVersion::default(),
                file: 0,
                path: "/volume".into(),
                slice,
                resolution: VolumeResolution::adaptive(500_000),
                rgb: None,
            },
            layer_keys: Vec::new(),
            size,
            render_size: size,
            center,
            scale,
            rotation: VolumeRotation::identity().0,
            opacity: 1.0,
            back_brightness: 1.0,
            range: None,
            logarithmic: false,
            visibility: ValueVisibility::default(),
            preset: ColormapPreset::Theme,
            color_stops: [[0.0; 4]; 3],
            special_colors: [[0.0; 4]; 4],
        }
    }

    #[test]
    fn prior_volume_image_follows_pan_and_zoom_while_refining() {
        let old = raster_key(
            VolumeSlice::new(&[8, 8, 8], false, PinnedDefault::Start),
            [400, 300],
            [200.0, 150.0],
            [100.0; 3],
        );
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
        let mut overview = raster_key(full_slice.clone(), [400, 300], [200.0, 150.0], [100.0; 3]);
        overview.layer_keys = vec![VolumeKey {
            version: DatasetVersion::default(),
            file: 0,
            path: "/volume".into(),
            slice: full_slice.clone(),
            resolution: VolumeResolution::adaptive(500_000),
            rgb: None,
        }];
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
    fn rgb_volume_stretch_changes_invalidate_the_full_overview_raster() {
        let full_slice = VolumeSlice::for_rgb(&[3, 8, 8]);
        let fill = [0.2, 0.4, 0.6, 1.0];
        let preference =
            |lower_percentile: f64, upper_percentile: f64, gamma: f64| RgbDisplayPreference {
                stretch: RgbStretchPreference::SharedPercentile,
                lower_percentile,
                upper_percentile,
                fixed_lower: 0.0,
                fixed_upper: 1.0,
                transfer: RgbTransfer::Gamma,
                gamma,
            };
        let mut overview = raster_key(full_slice.clone(), [400, 300], [200.0, 150.0], [100.0; 3]);
        overview.volume.rgb = Some(VolumeRgbKey::new(preference(2.0, 98.0, 1.0), fill));
        overview.layer_keys = vec![overview.volume.clone()];
        let mut selected = overview.clone();
        assert!(raster_has_full_overview(&overview, &selected, &full_slice));
        selected.volume.rgb = Some(VolumeRgbKey::new(preference(5.0, 95.0, 1.0), fill));
        assert!(!raster_has_full_overview(&overview, &selected, &full_slice));
        selected.volume.rgb = Some(VolumeRgbKey::new(preference(2.0, 98.0, 2.0), fill));
        assert!(!raster_has_full_overview(&overview, &selected, &full_slice));
        selected.volume.rgb = Some(VolumeRgbKey::new(
            preference(2.0, 98.0, 1.0),
            [0.1, 0.2, 0.3, 1.0],
        ));
        assert!(!raster_has_full_overview(&overview, &selected, &full_slice));
        selected.volume.rgb = None;
        assert!(!raster_has_full_overview(&overview, &selected, &full_slice));
    }

    #[test]
    fn interactive_raster_size_scales_preview_by_quarter() {
        assert_eq!(interactive_raster_size([400, 300], true), [100, 75]);
        assert_eq!(interactive_raster_size([400, 300], false), [400, 300]);
    }

    #[test]
    fn render_request_preserves_key_slices_and_resolved_colors() {
        let full_slice = VolumeSlice::new(&[4, 4, 4], false, PinnedDefault::Start);
        let mut key = raster_key(full_slice.clone(), [20, 10], [10.0, 5.0], [3.0; 3]);
        key.layer_keys = vec![VolumeKey {
            version: DatasetVersion::default(),
            file: 0,
            path: "/volume".into(),
            slice: full_slice.clone(),
            resolution: VolumeResolution::adaptive(500_000),
            rgb: None,
        }];
        let colors = std::array::from_fn(|index| {
            if index == 255 {
                [1.0, 0.0, 0.0, 1.0]
            } else {
                [0.0, 0.0, 1.0, 1.0]
            }
        });
        let request = VolumeRasterRequest {
            key,
            layers: vec![Arc::new(ExactVolumeData {
                values: vec![1.0; 8],
                specials: vec![0; 8],
                direct_colors: None,
                dimensions: [2, 2, 2],
                strides: [4, 2, 1],
                bounds: [[-0.5, 0.5]; 3],
                color_range: Some((0.0, 1.0)),
                log_color_range: None,
                sampled: false,
            })],
            colors,
        };
        let render = request.render_request();
        assert_eq!(render.layer_slices, vec![full_slice.clone()]);
        assert_eq!(render.target_slice, full_slice);
        assert_eq!(render.colors, colors);
        assert_eq!(render.render_size, [20, 10]);
        assert_eq!(render.layers.len(), 1);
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
                rgb: None,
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
        let rgba = render_exact_volume(&request.render_request(), &|| false);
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
