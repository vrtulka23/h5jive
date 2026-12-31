//! Windowless figure consumer over the shared preparation and drawing seams for recipes, CLI plotting, and regressions.
use super::view_gpu::{OffscreenGpu, ViewTexture};
use super::*;
use crate::rendering::earth::{embedded_earth_rgba, globe_visible_bounds};
use crate::rendering::layout::heatmap_axis_ticks;
use crate::rendering::rgb::{color_rgb_map, render_rgb_with_limits};
use crate::rendering::textures::{
    upload_earth_rgba, upload_rgba_texture, upload_volume_raster, RegisteredTexture,
    RgbaTextureUpload,
};
use crate::rendering::volume::{render_exact_volume, VolumeRenderRequest, VolumeRotation};
use dear_app::imgui::{ConfigFlags, Context, ThemePreset};
use dear_imgui_wgpu::{FramebufferExtent, GammaMode, WgpuInitInfo, WgpuRenderer};
use image::RgbaImage;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FigureCanvas {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixel_ratio: u32,
}

impl FigureCanvas {
    pub(crate) fn from_logical(width: u32, height: u32, pixel_ratio: u32) -> Result<Self, String> {
        if width == 0 || height == 0 || pixel_ratio == 0 {
            return Err("Figure canvas dimensions must be nonzero".into());
        }
        let framebuffer_width = width
            .checked_mul(pixel_ratio)
            .ok_or("Figure canvas width overflows the framebuffer")?;
        let framebuffer_height = height
            .checked_mul(pixel_ratio)
            .ok_or("Figure canvas height overflows the framebuffer")?;
        Ok(Self {
            width: framebuffer_width,
            height: framebuffer_height,
            pixel_ratio,
        })
    }

    pub(crate) fn logical_size(self) -> [f32; 2] {
        let scale = self.pixel_ratio.max(1) as f32;
        [self.width as f32 / scale, self.height as f32 / scale]
    }
}

/// Applied axis state, independent of hover, navigation jobs, and plot caches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FigureViewport {
    pub(crate) limits: [f64; 4],
    pub(crate) x_inverted: bool,
    pub(crate) y_inverted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeatmapFigurePresentation {
    pub(crate) viewport: FigureViewport,
    pub(crate) color_mode: ColorRangeMode,
    pub(crate) logarithmic: bool,
    pub(crate) visibility: ValueVisibility,
}

impl HeatmapFigurePresentation {
    #[cfg(test)]
    pub(crate) fn capture(
        viewport: FigureViewport,
        colorbar: &ColorbarState,
        logarithmic: bool,
        visibility: ValueVisibility,
        settings: &Settings,
    ) -> Self {
        Self {
            viewport,
            color_mode: colorbar.selected_mode(settings),
            logarithmic,
            visibility,
        }
    }
}

/// The settled GUI scans smaller planes and uses overview extrema for large ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScalarRangeSource {
    FullPlane,
    Overview,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scalar2dFigureRequest {
    pub(crate) slice: Slice2dRequest,
    pub(crate) grid: [usize; 2],
    pub(crate) presentation: HeatmapFigurePresentation,
    pub(crate) range_source: ScalarRangeSource,
    pub(crate) quantiles: QuantileRanges,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RgbFigureRequest {
    pub(crate) rgb: RgbRequest,
    pub(crate) viewport: FigureViewport,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueComparisonFigureRequest {
    pub(crate) comparison: ValueComparisonRequest,
    pub(crate) presentation: HeatmapFigurePresentation,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Profile1dFigureRequest {
    pub(crate) selection: Selection,
    pub(crate) shape: Vec<usize>,
    pub(crate) slice: ProfileSlice,
    pub(crate) encoding: h5jive_data::ValueEncoding,
    pub(crate) resolution: ProfileResolution,
    pub(crate) viewport: ProfileViewport,
    pub(crate) x_inverted: bool,
    pub(crate) invert_value_axis: bool,
    pub(crate) logarithmic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spatial3dFigureRequest {
    pub(crate) selection: Selection,
    pub(crate) shape: Vec<usize>,
    pub(crate) slice: VolumeSlice,
    pub(crate) encoding: h5jive_data::ValueEncoding,
    pub(crate) resolution: VolumeResolution,
    pub(crate) opacity: f32,
    pub(crate) rotation: VolumeRotation,
    pub(crate) axis_corner: [f32; 3],
    pub(crate) zoom: f32,
    pub(crate) pan: [f32; 2],
    pub(crate) color_mode: ColorRangeMode,
    pub(crate) quantiles: QuantileRanges,
    pub(crate) logarithmic: bool,
    pub(crate) visibility: ValueVisibility,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum GeoFigureView {
    Map {
        auto_fit: bool,
        center: [f32; 2],
        zoom: f32,
        max_zoom: f32,
    },
    Globe {
        auto_fit: bool,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        zoom_min: f32,
        zoom_max: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ResolvedGeoView {
    Map(MapViewport),
    Globe { yaw: f32, pitch: f32, zoom: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GeoFigureRequest {
    pub(crate) selection: Selection,
    pub(crate) shape: Vec<usize>,
    pub(crate) geolocation: Geolocation,
    pub(crate) rgb: bool,
    pub(crate) time: Option<usize>,
    pub(crate) pinned: usize,
    pub(crate) pixel_style: usize,
    pub(crate) scan_filter: ScanFilter,
    pub(crate) opacity: f32,
    pub(crate) show_pics: bool,
    pub(crate) grid_labels: bool,
    pub(crate) max_points: usize,
    pub(crate) encoding: h5jive_data::ValueEncoding,
    pub(crate) color_mode: ColorRangeMode,
    pub(crate) quantiles: QuantileRanges,
    pub(crate) logarithmic: bool,
    pub(crate) visibility: ValueVisibility,
    pub(crate) rgb_display: RgbDisplayPreference,
    pub(crate) rgb_stretch_sample_budget: usize,
    pub(crate) rgb_show_missing: bool,
    pub(crate) rgb_fill: [f32; 4],
    pub(crate) view: GeoFigureView,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FigureConsumerRequest {
    Scalar2d(Scalar2dFigureRequest),
    Rgb(RgbFigureRequest),
    ValueComparison(ValueComparisonFigureRequest),
    Profile1d(Profile1dFigureRequest),
    Plot1d(PlotRequest),
    Spatial3d(Spatial3dFigureRequest),
    WorldMap(GeoFigureRequest),
    Globe(GeoFigureRequest),
}

#[derive(Clone, Debug)]
pub(crate) struct FigureAxesMetadata {
    pub(crate) axis_names: Vec<String>,
    pub(crate) coordinate_axes: Vec<CoordinateAxis>,
    pub(crate) row_axis: usize,
    pub(crate) column_axis: usize,
    row_coordinates: Vec<(usize, Option<f64>)>,
    column_coordinates: Vec<(usize, Option<f64>)>,
}

impl FigureAxesMetadata {
    fn load(
        file: &File,
        path: &str,
        shape: &[usize],
        row_axis: usize,
        column_axis: usize,
        rows: usize,
        columns: usize,
        viewport: FigureViewport,
    ) -> Self {
        let axis_names = file
            .axis_names(path)
            .ok()
            .filter(|names| names.len() == shape.len())
            .unwrap_or_default();
        let coordinate_axes = file
            .coordinate_axes(path)
            .ok()
            .filter(|axes| axes.len() == shape.len())
            .unwrap_or_default();
        let bounds = heatmap_visible_bounds(rows, columns, viewport.limits);
        let sample = |axis: usize, start: usize, end: usize| {
            heatmap_axis_ticks(start, end, 6)
                .into_iter()
                .map(|index| {
                    (
                        index,
                        load_coordinate_value(file, coordinate_axes.get(axis), index),
                    )
                })
                .collect::<Vec<_>>()
        };
        Self {
            row_coordinates: sample(row_axis, bounds[0], bounds[1]),
            column_coordinates: sample(column_axis, bounds[2], bounds[3]),
            axis_names,
            coordinate_axes,
            row_axis,
            column_axis,
        }
    }

    pub(crate) fn coordinate(&self, axis: usize, index: usize) -> Option<f64> {
        let samples = if axis == self.column_axis {
            &self.column_coordinates
        } else if axis == self.row_axis {
            &self.row_coordinates
        } else {
            return None;
        };
        samples
            .iter()
            .find_map(|&(sample_index, value)| (sample_index == index).then_some(value))
            .flatten()
    }

    fn tick_label(&self, ui: &Ui, axis: usize, index: usize, decimals: usize) -> String {
        let label = coordinate_tick_label(index, self.coordinate(axis, index), decimals);
        AxisTickLabel::new(index, &label).centered(ui)
    }

    fn figure_axis_label(&self, axis: usize, settings: &Settings) -> String {
        figure_axis_label(&self.axis_names, &self.coordinate_axes, axis, settings)
    }
}

fn load_coordinate_value(file: &File, axis: Option<&CoordinateAxis>, index: usize) -> Option<f64> {
    let axis = axis?;
    let variable = axis.variable.as_deref()?;
    if index >= axis.length {
        return None;
    }
    let info = file.dataset_info(variable).ok()?;
    let (start, count) = match info.shape.as_slice() {
        [_] => (vec![index], vec![1]),
        [_, _] => (vec![0, index], vec![1, 1]),
        _ => return None,
    };
    let region = file.masked_region(variable, &start, &count).ok()?;
    (!region.is_missing(0))
        .then(|| region.data.first().copied())
        .flatten()
}

pub(crate) struct PreparedScalar2dFigure {
    pub(crate) request: Scalar2dFigureRequest,
    pub(crate) image: HeatmapImage,
    pub(crate) ranges: ColorRanges,
    pub(crate) axes: FigureAxesMetadata,
    pub(crate) label: DatasetLabelMetadata,
}

pub(crate) struct PreparedRgbFigure {
    pub(crate) viewport: FigureViewport,
    pub(crate) prepared: PreparedRgb,
    pub(crate) axes: FigureAxesMetadata,
    pub(crate) rows: usize,
    pub(crate) columns: usize,
}

pub(crate) struct PreparedValueComparisonFigure {
    pub(crate) request: ValueComparisonFigureRequest,
    pub(crate) preview: PreparedValueComparison,
    pub(crate) axes: FigureAxesMetadata,
    pub(crate) left_label: DatasetLabelMetadata,
    pub(crate) right_label: DatasetLabelMetadata,
    pub(crate) rows: usize,
    pub(crate) columns: usize,
}

pub(crate) struct PreparedProfile1dFigure {
    pub(crate) request: Profile1dFigureRequest,
    pub(crate) data: ProfileData,
    pub(crate) domain: Option<ProfileData>,
    pub(crate) axis_names: Vec<String>,
    pub(crate) coordinate_axes: Vec<CoordinateAxis>,
    pub(crate) x_coordinates: Vec<Option<f64>>,
    pub(crate) y_coordinates: Vec<Option<f64>>,
    pub(crate) label: DatasetLabelMetadata,
}

pub(crate) struct PreparedSpatial3dFigure {
    pub(crate) request: Spatial3dFigureRequest,
    pub(crate) data: Arc<ExactVolumeData>,
    pub(crate) axis_names: Vec<String>,
    pub(crate) coordinate_values: Vec<Vec<Option<f64>>>,
    pub(crate) label: DatasetLabelMetadata,
}

pub(crate) struct PreparedGeoFigure {
    pub(crate) request: GeoFigureRequest,
    pub(crate) view: ResolvedGeoView,
    pub(crate) data: MapData,
    pub(crate) label: DatasetLabelMetadata,
}

pub(crate) enum PreparedFigure {
    Scalar2d(PreparedScalar2dFigure),
    Rgb(PreparedRgbFigure),
    ValueComparison(PreparedValueComparisonFigure),
    Profile1d(PreparedProfile1dFigure),
    Plot1d(PlotRequest, PlotData),
    Spatial3d(PreparedSpatial3dFigure),
    WorldMap(PreparedGeoFigure),
    Globe(PreparedGeoFigure),
}

fn prepare_geo(
    file: &File,
    request: &GeoFigureRequest,
    cancelled: &dyn Fn() -> bool,
) -> Result<PreparedGeoFigure, String> {
    if !(2..=4).contains(&request.shape.len()) {
        return Err(
            "Geographic figures require a numeric dataset with two to four dimensions".into(),
        );
    }
    if request.max_points == 0 {
        return Err("Geographic figures require a positive point budget".into());
    }
    if request.pixel_style > 2 {
        return Err("Geographic figures require a supported pixel style".into());
    }
    if !request.opacity.is_finite() || !(0.0..=1.0).contains(&request.opacity) {
        return Err("Geographic figure opacity must be between 0 and 1".into());
    }
    let path = request.selection.path.as_str();
    let map_request = MapLoadRequest::new(
        path,
        &request.shape,
        &request.geolocation,
        request.max_points,
    )
    .time(request.time)
    .spectral(request.pinned)
    .encoding(request.encoding);
    let mut data = load_map_data_with_cancel(file, &map_request, cancelled)
        .map_err(|error| format!("Could not load geographic data: {error}"))?;
    if request.rgb {
        let display = resolve_rgb_display(file, path, request.rgb_display);
        let stretch_key = RgbStretchSampleKey {
            version: DatasetVersion {
                revision: 0,
                encoding: h5jive_data::ValueEncoding::Physical,
            },
            path: path.to_owned(),
            max_cells: request.rgb_stretch_sample_budget,
        };
        let limits = rgb_stretch_limits(file, display, stretch_key, cancelled)?;
        color_rgb_map(&mut data, display, limits, request.rgb_fill, cancelled)?;
    }
    let mut effective = request.clone();
    if effective.rgb {
        effective.visibility.encoding = h5jive_data::ValueEncoding::Physical;
        effective.visibility.positive = true;
        effective.visibility.zero = true;
        effective.visibility.negative = true;
        effective.visibility.nan = effective.rgb_show_missing;
        effective.visibility.positive_inf = effective.rgb_show_missing;
        effective.visibility.negative_inf = effective.rgb_show_missing;
        effective.visibility.fill = effective.rgb_show_missing;
    }
    let extent = geospatial_extent(&data.points, effective.scan_filter);
    let view = match effective.view {
        GeoFigureView::Map {
            auto_fit,
            center,
            zoom,
            max_zoom,
        } => {
            if !zoom.is_finite() || zoom < 1.0 {
                return Err("World map zoom must be at least 1.0".into());
            }
            let viewport = if auto_fit {
                extent.as_ref().map_or_else(MapViewport::default, |extent| {
                    MapViewport::fit(
                        extent.center,
                        extent.longitude_span,
                        extent.latitude_span,
                        max_zoom,
                    )
                })
            } else {
                let mut viewport = MapViewport { center, zoom };
                viewport.clamp();
                viewport
            };
            ResolvedGeoView::Map(viewport)
        }
        GeoFigureView::Globe {
            auto_fit,
            yaw,
            pitch,
            zoom,
            zoom_min,
            zoom_max,
        } => {
            if !zoom_min.is_finite()
                || !zoom_max.is_finite()
                || zoom_min <= 0.0
                || zoom_min > zoom_max
            {
                return Err("Globe zoom limits are invalid".into());
            }
            let (yaw, pitch, zoom) = if auto_fit {
                extent.as_ref().map_or_else(
                    || (0.0, 0.0, 1.0_f32.clamp(zoom_min, zoom_max)),
                    |extent| {
                        (
                            -extent.center[0].to_radians(),
                            extent.center[1].to_radians().clamp(-1.5, 1.5),
                            globe_fit_zoom(extent, zoom_min, zoom_max),
                        )
                    },
                )
            } else {
                (yaw, pitch.clamp(-1.5, 1.5), zoom.clamp(zoom_min, zoom_max))
            };
            ResolvedGeoView::Globe { yaw, pitch, zoom }
        }
    };
    let label = DatasetLabelMetadata::read(file, path).unwrap_or_default();
    Ok(PreparedGeoFigure {
        request: effective,
        view,
        data,
        label,
    })
}

fn prepare_profile1d(
    file: &File,
    request: &Profile1dFigureRequest,
    cancelled: &dyn Fn() -> bool,
) -> Result<PreparedProfile1dFigure, String> {
    let shape = request.shape.as_slice();
    if shape.is_empty() || shape.len() > 4 {
        return Err("Profile figures require a numeric dataset with one to four dimensions".into());
    }
    if request.slice.x_axis >= shape.len() {
        return Err("The profile x axis is outside the dataset rank".into());
    }
    if let Some(axis) = request.slice.y_axis {
        if axis >= shape.len() || axis == request.slice.x_axis {
            return Err("The profile y axis is invalid for this dataset".into());
        }
    }
    if request.slice.pinned.len() != shape.len() {
        return Err("The profile pins do not match the dataset dimensions".into());
    }
    let x_len = shape[request.slice.x_axis];
    let path = request.selection.path.as_str();
    let visibility = ValueVisibility {
        encoding: request.encoding,
        ..ValueVisibility::default()
    };
    let full = load_profile_range_with_cancel(
        file,
        path,
        shape,
        &request.slice,
        &visibility,
        [0, x_len],
        request.resolution.budget(),
        cancelled,
    )
    .map_err(|error| format!("Could not load profile: {error}"))?;
    if !full.min.is_finite() || !full.max.is_finite() {
        return Err("No finite, non-fill values to plot in the selected profile".into());
    }
    if request.logarithmic && full.log_range.is_none() {
        return Err(
            "No positive finite values to plot logarithmically in the selected profile".into(),
        );
    }
    let source = request.viewport.source_range(x_len);
    let (data, domain) = if source != [0, x_len] {
        let window = load_profile_range_with_cancel(
            file,
            path,
            shape,
            &request.slice,
            &visibility,
            source,
            request.resolution.budget(),
            cancelled,
        )
        .map_err(|error| format!("Could not load visible profile window: {error}"))?;
        if !window.min.is_finite() || !window.max.is_finite() {
            return Err("No finite, non-fill values in the visible profile window".into());
        }
        if request.logarithmic && window.log_range.is_none() {
            return Err("No positive finite values in the visible profile window".into());
        }
        (window, Some(full))
    } else {
        (full, None)
    };
    let axis_names = file
        .axis_names(path)
        .ok()
        .filter(|names| names.len() == shape.len())
        .unwrap_or_default();
    let coordinate_axes = file
        .coordinate_axes(path)
        .ok()
        .filter(|axes| axes.len() == shape.len())
        .unwrap_or_default();
    let x_coordinates = load_coordinate_values(file, coordinate_axes.get(request.slice.x_axis));
    let y_coordinates = request
        .slice
        .y_axis
        .and_then(|axis| coordinate_axes.get(axis))
        .map(|axis| load_coordinate_values(file, Some(axis)))
        .unwrap_or_default();
    let label = DatasetLabelMetadata::read(file, path).unwrap_or_default();
    Ok(PreparedProfile1dFigure {
        request: request.clone(),
        data,
        domain,
        axis_names,
        coordinate_axes,
        x_coordinates,
        y_coordinates,
        label,
    })
}

fn prepare_spatial3d(
    file: &File,
    request: &Spatial3dFigureRequest,
    cancelled: &dyn Fn() -> bool,
) -> Result<PreparedSpatial3dFigure, String> {
    let shape = request.shape.as_slice();
    if shape.is_empty() || shape.len() > 4 {
        return Err("3D figures require a numeric dataset with one to four dimensions".into());
    }
    if request.slice.ranges.len() != shape.len() {
        return Err("The 3D crop does not match the dataset dimensions".into());
    }
    let mut visible_axes = Vec::new();
    for axis in request.slice.axes.iter().flatten().copied() {
        if axis >= shape.len() || visible_axes.contains(&axis) {
            return Err("The 3D visible axes are invalid for this dataset".into());
        }
        visible_axes.push(axis);
    }
    if let Some(hidden) = request.slice.hidden {
        if hidden >= shape.len() || visible_axes.contains(&hidden) {
            return Err("The 3D hidden axis is invalid for this dataset".into());
        }
        if request.slice.pinned >= shape[hidden] {
            return Err("The 3D pinned index is outside the hidden dimension".into());
        }
    }
    for (axis, &[first, last]) in request.slice.ranges.iter().enumerate() {
        if first > last || last >= shape[axis] {
            return Err("A 3D crop range is outside the dataset dimensions".into());
        }
    }
    let path = request.selection.path.as_str();
    let data = load_volume_data_with_resolution_and_cancel(
        file,
        path,
        shape,
        &request.slice,
        request.resolution,
        request.encoding,
        cancelled,
    )
    .map_err(|error| format!("Could not load 3D volume: {error}"))?;
    let axis_names = file
        .axis_names(path)
        .ok()
        .filter(|names| names.len() == shape.len())
        .unwrap_or_default();
    let coordinate_axes = file
        .coordinate_axes(path)
        .ok()
        .filter(|axes| axes.len() == shape.len())
        .unwrap_or_default();
    let coordinate_values = coordinate_axes
        .iter()
        .map(|axis| load_coordinate_values(file, Some(axis)))
        .collect();
    let label = DatasetLabelMetadata::read(file, path).unwrap_or_default();
    Ok(PreparedSpatial3dFigure {
        request: request.clone(),
        data: Arc::new(data),
        axis_names,
        coordinate_values,
        label,
    })
}

pub(crate) fn prepare_figure(
    request: &FigureConsumerRequest,
    files: &[File],
    cancelled: &dyn Fn() -> bool,
) -> Result<PreparedFigure, String> {
    if cancelled() {
        return Err("Figure preparation cancelled".into());
    }
    match request {
        FigureConsumerRequest::Scalar2d(request) => {
            let file = files
                .get(request.slice.selection.file)
                .ok_or("The selected figure file is not loaded")?;
            let row_axis = request
                .slice
                .slice
                .row_axis
                .ok_or("A 2D figure requires two varying axes")?;
            let rows = request.slice.rows();
            let columns = request.slice.columns();
            let image = request.slice.load_overview(
                file,
                request.slice.full_bounds(),
                request.grid,
                cancelled,
            )?;
            let axes = FigureAxesMetadata::load(
                file,
                &request.slice.selection.path,
                &request.slice.shape,
                row_axis,
                request.slice.slice.column_axis,
                rows,
                columns,
                request.presentation.viewport,
            );
            let ranges = match request.range_source {
                ScalarRangeSource::FullPlane => request.slice.scan_ranges(file, cancelled)?,
                ScalarRangeSource::Overview => image.ranges,
            };
            let label =
                DatasetLabelMetadata::read(file, &request.slice.selection.path).unwrap_or_default();
            Ok(PreparedFigure::Scalar2d(PreparedScalar2dFigure {
                request: request.clone(),
                image,
                ranges,
                axes,
                label,
            }))
        }
        FigureConsumerRequest::Rgb(figure_request) => {
            let request = &figure_request.rgb;
            let file = files
                .get(request.selection.file)
                .ok_or("The selected figure file is not loaded")?;
            let info = file
                .dataset_info(&request.selection.path)
                .map_err(|error| error.to_string())?;
            if info.shape.len() != 3 || info.shape[0] != 3 {
                return Err("RGB figures require a three-channel dataset".into());
            }
            let prepared = request.prepare(file, |_, _, _, _| {}, cancelled)?;
            let axes = FigureAxesMetadata::load(
                file,
                &request.selection.path,
                &info.shape,
                1,
                2,
                info.shape[1],
                info.shape[2],
                figure_request.viewport,
            );
            Ok(PreparedFigure::Rgb(PreparedRgbFigure {
                viewport: figure_request.viewport,
                prepared,
                axes,
                rows: info.shape[1],
                columns: info.shape[2],
            }))
        }
        FigureConsumerRequest::ValueComparison(request) => {
            let left = files
                .get(request.comparison.left.file)
                .ok_or("The selected left comparison file is not loaded")?;
            let right = files
                .get(request.comparison.right.file)
                .ok_or("The selected right comparison file is not loaded")?;
            let row_axis = request
                .comparison
                .slice
                .row_axis
                .ok_or("A comparison figure requires two varying axes")?;
            let preview = prepare_value_comparison(left, right, &request.comparison, cancelled)?;
            let rows = request
                .comparison
                .slice
                .rows(&request.comparison.left.shape);
            let columns = request
                .comparison
                .slice
                .columns(&request.comparison.left.shape);
            let axes = FigureAxesMetadata::load(
                left,
                &request.comparison.left.path,
                &request.comparison.left.shape,
                row_axis,
                request.comparison.slice.column_axis,
                rows,
                columns,
                request.presentation.viewport,
            );
            let left_label =
                DatasetLabelMetadata::read(left, &request.comparison.left.path).unwrap_or_default();
            let right_label = DatasetLabelMetadata::read(right, &request.comparison.right.path)
                .unwrap_or_default();
            Ok(PreparedFigure::ValueComparison(
                PreparedValueComparisonFigure {
                    request: request.clone(),
                    preview,
                    axes,
                    left_label,
                    right_label,
                    rows,
                    columns,
                },
            ))
        }
        FigureConsumerRequest::Profile1d(request) => {
            let file = files
                .get(request.selection.file)
                .ok_or("The selected profile file is not loaded")?;
            Ok(PreparedFigure::Profile1d(prepare_profile1d(
                file, request, cancelled,
            )?))
        }
        FigureConsumerRequest::Plot1d(request) => {
            let data = prepare_plot(files, request, cancelled, &mut |_, _| {})?;
            if data.valid == 0 {
                return Err(
                    "There are no finite plotted values on the selected scales and range".into(),
                );
            }
            if crate::rendering::plots::plot_bounds(&data, &request.spec)
                .or(request.spec.limits)
                .is_none()
            {
                return Err(
                    "The plot axis range is not representable; select narrower fixed axis limits"
                        .into(),
                );
            }
            Ok(PreparedFigure::Plot1d(request.clone(), data))
        }
        FigureConsumerRequest::Spatial3d(request) => {
            let file = files
                .get(request.selection.file)
                .ok_or("The selected 3D figure file is not loaded")?;
            Ok(PreparedFigure::Spatial3d(prepare_spatial3d(
                file, request, cancelled,
            )?))
        }
        FigureConsumerRequest::WorldMap(request) => {
            let file = files
                .get(request.selection.file)
                .ok_or("The selected map figure file is not loaded")?;
            Ok(PreparedFigure::WorldMap(prepare_geo(
                file, request, cancelled,
            )?))
        }
        FigureConsumerRequest::Globe(request) => {
            let file = files
                .get(request.selection.file)
                .ok_or("The selected globe figure file is not loaded")?;
            Ok(PreparedFigure::Globe(prepare_geo(
                file, request, cancelled,
            )?))
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct FigureGeometry {
    pub(crate) plot: Option<[f32; 4]>,
    pub(crate) legend: Option<[f32; 4]>,
}

impl FigureGeometry {
    fn settled_with(self, previous: Self) -> bool {
        let same_rect = |a: Option<[f32; 4]>, b: Option<[f32; 4]>| match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => a.into_iter().zip(b).all(|(a, b)| (a - b).abs() <= 0.01),
            _ => false,
        };
        // Aspect fitting can cycle at f32 roundoff far below a logical pixel.
        same_rect(self.plot, previous.plot) && same_rect(self.legend, previous.legend)
    }
}

pub(crate) struct RenderedFigure {
    pub(crate) image: RgbaImage,
    pub(crate) geometry: FigureGeometry,
}

fn pair_rect(first: [f32; 2], second: [f32; 2]) -> [f32; 4] {
    [first[0], first[1], second[0], second[1]]
}

fn legend_rect(origin: [f32; 2], size: [f32; 2]) -> [f32; 4] {
    [
        origin[0],
        origin[1],
        origin[0] + size[0],
        origin[1] + size[1],
    ]
}

fn plot_axes(
    ui: &Ui,
    axes: &FigureAxesMetadata,
    rows: usize,
    columns: usize,
    viewport: FigureViewport,
    settings: &Settings,
    edge_x_label: bool,
    hide_axis_controls: bool,
) -> Plot2dAxes {
    Plot2dAxes::new(
        Plot2dAxesRequest {
            rows,
            columns,
            tick_limits: viewport.limits,
            row_axis: axes.row_axis,
            column_axis: axes.column_axis,
            x_inverted: viewport.x_inverted,
            y_inverted: viewport.y_inverted,
            locked: true,
            hide_axis_controls,
            edge_x_label,
        },
        |axis, index| axes.tick_label(ui, axis, index, settings.display_decimals),
    )
}

fn plot_clip(plot: &PlotScope<'_>) -> ([f32; 2], [f32; 2]) {
    let position = plot.plot_pos();
    let size = plot.plot_size();
    (position, [position[0] + size[0], position[1] + size[1]])
}

fn draw_scalar2d(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    settings: &Settings,
    figure: &PreparedScalar2dFigure,
) -> Result<FigureGeometry, String> {
    let layout = ImageFigureLayout::for_ui(ui);
    if layout.plot_width < 180.0 || layout.available[1] < 150.0 {
        return Err("Figure canvas is too small to lay out a 2D plot".into());
    }
    let plot_height = (layout.available[1] - 2.0).max(1.0);
    let rows = figure.request.slice.rows();
    let columns = figure.request.slice.columns();
    let presentation = figure.request.presentation;
    let viewport = presentation.viewport;
    let axes = plot_axes(
        ui,
        &figure.axes,
        rows,
        columns,
        viewport,
        settings,
        true,
        true,
    );
    let x_name = figure
        .axes
        .figure_axis_label(figure.axes.column_axis, settings);
    let y_name = figure
        .axes
        .figure_axis_label(figure.axes.row_axis, settings);
    let auto_range = figure.ranges.select(presentation.logarithmic);
    let mut colorbar = ColorbarState::from_mode(presentation.color_mode);
    let mut resolved = colorbar.resolve(
        settings,
        auto_range,
        figure.request.quantiles,
        presentation.logarithmic,
    );
    let range = resolved.range.unwrap_or((0.0, 1.0));
    let mut logarithmic = presentation.logarithmic;
    let value_name = figure.label.value_name(settings).to_owned();
    let value_units = figure.label.display_units(settings).map(str::to_owned);
    let colormap = registered_data_colormap(settings, plot_context);
    let mut plot = None;
    let mut edge = None;
    ui.set_cursor_screen_pos(layout.panel_origin);
    plot_ui.with_colormap(colormap, || {
        with_plot_axis_style(
            plot_ui,
            settings.palette.background,
            settings.palette.view_selected,
            || {
                plot_ui.with_plot_setup(
                    "##figure_consumer_scalar",
                    [layout.plot_width, plot_height],
                    |setup| {
                        axes.apply_setup(setup, &x_name, &y_name);
                        setup.setup_axes_limits(
                            viewport.limits[0],
                            viewport.limits[1],
                            viewport.limits[2],
                            viewport.limits[3],
                            PlotCond::Once,
                        );
                    },
                    |plot_ui| {
                        let [r0, r1, c0, c1] = figure.image.bounds;
                        draw_heatmap_grid_plot(
                            ui,
                            plot_ui,
                            HeatmapGridPlot {
                                label: "scalar",
                                values: &figure.image.values,
                                plotted: &figure.image.plotted,
                                specials: &figure.image.specials,
                                fill_value: figure.image.fill_value,
                                grid: figure.image.grid,
                                bounds: [c0 as f64, r0 as f64, c1 as f64, r1 as f64],
                                range,
                                logarithmic,
                                visibility: presentation.visibility,
                                palette: &settings.palette,
                                clip_rect: plot_clip(plot_ui),
                                visible: None,
                            },
                        );
                        let (min, max) = plot_bounds(plot_ui, viewport.limits);
                        plot = Some(pair_rect(min, max));
                        edge =
                            axes.edge_x_geometry(plot_ui, plot_ui.plot_pos(), plot_ui.plot_size());
                    },
                );
            },
        );
    });
    draw_edge_x_label(ui, edge, axes.edge_x_label(), settings.palette.text);
    let legend = layout.legend_geometry(layout.available[1] - 2.0, 0.0, 0.0, true);
    let _ = draw_colorbar(
        ui,
        ColorbarDrawContext {
            id: "figure_consumer_scalar",
            origin: legend.origin,
            size: legend.size,
            value_units: value_units.as_deref(),
            state: &mut colorbar,
            resolved: &mut resolved,
            logarithmic: &mut logarithmic,
            pending: false,
            presentation: ColorbarPresentation::from_settings(settings, false),
        },
    );
    if let Some([min_x, min_y, max_x, max_y]) = plot {
        draw_value_badge(
            ui,
            &settings.palette,
            [min_x, min_y],
            [max_x, max_y],
            &value_name,
            value_units.as_deref(),
        );
    }
    Ok(FigureGeometry {
        plot,
        legend: Some(legend_rect(legend.origin, legend.size)),
    })
}

fn draw_rgb(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    settings: &Settings,
    figure: &PreparedRgbFigure,
    texture: &RegisteredTexture<ViewTexture>,
    insets: &mut [f32; 2],
) -> Result<FigureGeometry, String> {
    let layout = ImageFigureLayout::for_ui(ui);
    if layout.plot_width < 180.0 || layout.available[1] < 150.0 {
        return Err("Figure canvas is too small to lay out an RGB plot".into());
    }
    let image_aspect = figure.columns as f32 / figure.rows.max(1) as f32;
    let figure_rect = layout.aspect_fitted_rect(layout.available[1], image_aspect, *insets);
    let size = [figure_rect[2], figure_rect[3]];
    let axes = plot_axes(
        ui,
        &figure.axes,
        figure.rows,
        figure.columns,
        figure.viewport,
        settings,
        true,
        true,
    );
    let x_name = figure
        .axes
        .figure_axis_label(figure.axes.column_axis, settings);
    let y_name = figure
        .axes
        .figure_axis_label(figure.axes.row_axis, settings);
    let limits = figure.viewport.limits;
    let mut plot = None;
    let mut edge = None;
    ui.set_cursor_screen_pos([figure_rect[0], figure_rect[1]]);
    with_plot_axis_style(
        plot_ui,
        settings.palette.background,
        settings.palette.view_selected,
        || {
            plot_ui.with_plot_setup(
                "RGB composite##figure_consumer_rgb",
                size,
                |setup| {
                    axes.apply_setup(setup, &x_name, &y_name);
                    setup.setup_axes_limits(
                        limits[0],
                        limits[1],
                        limits[2],
                        limits[3],
                        PlotCond::Once,
                    );
                },
                |plot_ui| {
                    let (figure_min, figure_max) = plot_bounds(plot_ui, limits);
                    let project = |x, y| {
                        plot_ui.plot_to_pixels_axes(ImPlotPoint { x, y }, XAxis::X1, YAxis::Y1)
                    };
                    let [r0, r1, c0, c1] = figure.prepared.samples.bounds;
                    let (first, last, uv0, uv1) = if figure.viewport.y_inverted {
                        (
                            project(c0 as f64, r0 as f64),
                            project(c1 as f64, r1 as f64),
                            [0.0, 0.0],
                            [1.0, 1.0],
                        )
                    } else {
                        (
                            project(c0 as f64, r1 as f64),
                            project(c1 as f64, r0 as f64),
                            [0.0, 1.0],
                            [1.0, 0.0],
                        )
                    };
                    let draw = ui.get_window_draw_list();
                    let _clip = draw.push_clip_rect(figure_min, figure_max, true);
                    draw.add_image(texture.id(), first, last, uv0, uv1, [1.0; 4]);
                    plot = Some(pair_rect(figure_min, figure_max));
                    let extent = plot_ui.plot_size();
                    *insets = [
                        (size[0] - extent[0]).max(0.0),
                        (size[1] - extent[1]).max(0.0),
                    ];
                    edge = axes.edge_x_geometry(plot_ui, plot_ui.plot_pos(), plot_ui.plot_size());
                },
            );
        },
    );
    draw_edge_x_label(ui, edge, axes.edge_x_label(), settings.palette.text);
    Ok(FigureGeometry { plot, legend: None })
}

fn draw_value_comparison(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    settings: &Settings,
    figure: &PreparedValueComparisonFigure,
) -> Result<FigureGeometry, String> {
    let layout = ImageFigureLayout::for_ui(ui);
    if layout.plot_width < 180.0 || layout.available[1] < 150.0 {
        return Err("Figure canvas is too small to lay out a comparison plot".into());
    }
    let plot_height = layout.available[1].max(310.0);
    let presentation = figure.request.presentation;
    let viewport = presentation.viewport;
    let axes = plot_axes(
        ui,
        &figure.axes,
        figure.rows,
        figure.columns,
        viewport,
        settings,
        false,
        false,
    );
    let x_name = figure
        .axes
        .figure_axis_label(figure.axes.column_axis, settings);
    let y_name = figure
        .axes
        .figure_axis_label(figure.axes.row_axis, settings);
    let index_mode = figure.request.comparison.mode == h5jive_data::ComparisonMode::Index;
    let x_name = if index_mode {
        format!("Left axis (unverified): {x_name}")
    } else {
        x_name
    };
    let y_name = if index_mode {
        format!("Left axis (unverified): {y_name}")
    } else {
        y_name
    };
    let operation = figure.request.comparison.operation;
    let auto_range = comparison_auto_range(&figure.preview, operation, presentation.logarithmic);
    let mut colorbar = ColorbarState::from_mode(presentation.color_mode);
    let mut resolved = colorbar.resolve(
        settings,
        auto_range,
        figure.preview.quantiles,
        presentation.logarithmic,
    );
    let range = resolved.range.unwrap_or((0.0, 1.0));
    let mut logarithmic = presentation.logarithmic;
    let value_name = figure.left_label.value_name(settings).to_owned();
    let value_units = (!index_mode)
        .then(|| {
            comparison_result_unit(&figure.left_label, &figure.right_label, operation, settings)
        })
        .flatten()
        .map(str::to_owned);
    let colormap = registered_data_colormap(settings, plot_context);
    let mut plot = None;
    ui.set_cursor_screen_pos(layout.panel_origin);
    plot_ui.with_colormap(colormap, || {
        with_plot_axis_style(
            plot_ui,
            settings.palette.background,
            settings.palette.view_selected,
            || {
                plot_ui.with_plot_setup(
                    "##figure_consumer_comparison",
                    [layout.plot_width, plot_height],
                    |setup| {
                        axes.apply_setup(setup, &x_name, &y_name);
                        setup.setup_axes_limits(
                            viewport.limits[0],
                            viewport.limits[1],
                            viewport.limits[2],
                            viewport.limits[3],
                            PlotCond::Once,
                        );
                    },
                    |plot_ui| {
                        draw_heatmap_grid_plot(
                            ui,
                            plot_ui,
                            HeatmapGridPlot {
                                label: "comparison",
                                values: &figure.preview.values,
                                plotted: &figure.preview.plotted,
                                specials: &figure.preview.specials,
                                fill_value: None,
                                grid: figure.request.comparison.grid,
                                bounds: [0.0, 0.0, figure.columns as f64, figure.rows as f64],
                                range,
                                logarithmic,
                                visibility: presentation.visibility,
                                palette: &settings.palette,
                                clip_rect: plot_clip(plot_ui),
                                visible: None,
                            },
                        );
                        let (min, max) = plot_bounds(plot_ui, viewport.limits);
                        plot = Some(pair_rect(min, max));
                    },
                );
            },
        );
    });
    let legend = layout.legend_geometry(layout.available[1] - 2.0, 0.0, 0.0, true);
    let _ = draw_colorbar(
        ui,
        ColorbarDrawContext {
            id: "figure_consumer_comparison",
            origin: legend.origin,
            size: legend.size,
            value_units: value_units.as_deref(),
            state: &mut colorbar,
            resolved: &mut resolved,
            logarithmic: &mut logarithmic,
            pending: false,
            presentation: ColorbarPresentation::from_settings(settings, false),
        },
    );
    if let Some([min_x, min_y, max_x, max_y]) = plot {
        draw_value_badge(
            ui,
            &settings.palette,
            [min_x, min_y],
            [max_x, max_y],
            &value_name,
            value_units.as_deref(),
        );
    }
    Ok(FigureGeometry {
        plot,
        legend: Some(legend_rect(legend.origin, legend.size)),
    })
}

fn profile_pair_rect(rect: [f32; 4]) -> Option<[f32; 4]> {
    (rect[2] > 0.0 && rect[3] > 0.0)
        .then(|| [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]])
}

fn draw_profile1d(
    ui: &Ui,
    settings: &Settings,
    figure: &PreparedProfile1dFigure,
) -> Result<FigureGeometry, String> {
    let viewport = figure.request.viewport;
    let decimals = settings.display_decimals;
    let x_len = figure.data.x_len;
    let visible_start = (viewport.x[0] * x_len as f64).floor() as usize;
    let visible_end = (viewport.x[1] * x_len as f64).ceil().min(x_len as f64) as usize;
    let visible_count = visible_end.saturating_sub(visible_start).max(1);
    let mut x_labels = HashMap::new();
    for tick_count in 1..=6 {
        for index in axis_ticks(visible_count, tick_count)
            .into_iter()
            .map(|index| visible_start + index)
        {
            x_labels.entry(index).or_insert_with(|| {
                coordinate_tick_label(
                    index,
                    figure.x_coordinates.get(index).copied().flatten(),
                    decimals,
                )
            });
        }
    }
    let line_labels = figure
        .data
        .lines
        .iter()
        .map(|line| {
            figure.request.slice.y_axis.map_or_else(
                || "Value".to_owned(),
                |_| {
                    coordinate_tick_label(
                        line.index,
                        figure.y_coordinates.get(line.index).copied().flatten(),
                        decimals,
                    )
                },
            )
        })
        .collect::<Vec<_>>();
    let axis_names = (0..figure.request.shape.len())
        .map(|axis| figure_axis_label(&figure.axis_names, &figure.coordinate_axes, axis, settings))
        .collect::<Vec<_>>();
    let value_label = figure.label.value_label(settings);
    let domain = figure.domain.as_ref().unwrap_or(&figure.data);
    let mut navigation = ProfileNavigation::default();
    navigation.viewport = viewport;
    let mut visibility = ValueVisibility {
        encoding: figure.request.encoding,
        ..ValueVisibility::default()
    };
    let mut logarithmic = figure.request.logarithmic;
    let mut resolution = ResolutionState::default();
    let mut figure_rect = [0.0; 4];
    let mut figure_legend_rect = None;
    let _ = draw_profile_plot(
        ui,
        &figure.data,
        domain,
        &figure.request.slice,
        &axis_names,
        &value_label,
        &settings.palette,
        &x_labels,
        &line_labels,
        decimals,
        &mut navigation,
        figure.request.x_inverted,
        figure.request.invert_value_axis,
        &mut visibility,
        &mut logarithmic,
        settings,
        false,
        &mut resolution,
        true,
        &mut figure_rect,
        &mut figure_legend_rect,
    );
    let plot = profile_pair_rect(figure_rect)
        .ok_or("The profile could not be laid out on this figure canvas")?;
    let legend = figure_legend_rect.and_then(profile_pair_rect);
    Ok(FigureGeometry {
        plot: Some(plot),
        legend,
    })
}

#[derive(Clone, Copy, PartialEq)]
struct Spatial3dRasterSignature {
    size: [u32; 2],
    render_size: [u32; 2],
    center: [f32; 2],
    scale: [f32; 3],
    rotation: [f32; 4],
    opacity: f32,
    range: Option<(f64, f64)>,
    logarithmic: bool,
    visibility: ValueVisibility,
}

#[derive(Default)]
struct Spatial3dRasterCache {
    signature: Option<Spatial3dRasterSignature>,
    texture: Option<RegisteredTexture<ViewTexture>>,
}

fn spatial_axis_marks(
    ui: &Ui,
    settings: &Settings,
    figure: &PreparedSpatial3dFigure,
    bounds: [[f32; 2]; 3],
    center: [f32; 2],
    scale: [f32; 3],
) -> Vec<AxisMark> {
    let request = &figure.request;
    let mut marks = Vec::new();
    for element in volume_axis_elements(
        &request.slice,
        &request.shape,
        bounds,
        request.rotation,
        request.axis_corner,
        center,
        scale,
    ) {
        match element {
            VolumeAxisElement::Line {
                from,
                to,
                thickness,
            } => marks.push(AxisMark::Line {
                from,
                to,
                thickness,
            }),
            VolumeAxisElement::AxisName {
                point,
                outward,
                slot,
                axis,
            } => {
                let name = figure
                    .axis_names
                    .get(axis)
                    .cloned()
                    .unwrap_or_else(|| format!("Dimension {axis}"));
                marks.push(AxisMark::AxisName {
                    point,
                    outward,
                    label: format!("{}: {name}", ["X", "Y", "Z"][slot]),
                });
            }
            VolumeAxisElement::Tick {
                point,
                outward,
                slot,
                index,
            } => {
                let Some(axis) = request.slice.axes[slot] else {
                    continue;
                };
                marks.push(AxisMark::Tick { point, outward });
                let value = figure
                    .coordinate_values
                    .get(axis)
                    .and_then(|values| values.get(index))
                    .copied()
                    .flatten();
                let label = coordinate_tick_label(index, value, settings.display_decimals);
                marks.push(AxisMark::Text {
                    point,
                    outward,
                    label: AxisTickLabel::new(index, &label).centered(ui),
                });
            }
        }
    }
    marks
}

#[allow(clippy::too_many_arguments)]
fn draw_spatial3d(
    ui: &Ui,
    settings: &Settings,
    figure: &PreparedSpatial3dFigure,
    pixel_ratio: u32,
    cache: &mut Spatial3dRasterCache,
    gpu: &mut OffscreenGpu<'_>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<FigureGeometry, String> {
    let layout = ImageFigureLayout::for_ui(ui);
    let size = [layout.plot_width, (layout.available[1] - 2.0).max(1.0)];
    if layout.plot_width < 180.0 || layout.available[1] < 150.0 {
        return Err("Figure canvas is too small to lay out a 3D projection".into());
    }
    let origin = layout.panel_origin;
    let request = &figure.request;
    let shape = request.shape.as_slice();
    let base_scale = size[0].min(size[1]) * 0.53 * request.zoom;
    let scale = volume_axis_ratios(&request.slice, shape).map(|ratio| base_scale * ratio);
    let bounds = volume_visible_bounds(&request.slice, shape);
    let side = size[0].min(size[1]).max(1.0);
    let screen_center = [
        origin[0] + size[0] * 0.5 + request.pan[0] * side,
        origin[1] + size[1] * 0.5 + request.pan[1] * side,
    ];
    let center = volume_projection_center(
        screen_center,
        volume_visible_center(&request.slice, shape),
        scale,
        request.rotation,
    );
    let mut colorbar = ColorbarState::from_mode(request.color_mode);
    let auto_range = if request.logarithmic {
        figure.data.log_color_range
    } else {
        figure.data.color_range
    };
    let mut logarithmic = request.logarithmic;
    let mut resolved = colorbar.resolve(settings, auto_range, request.quantiles, logarithmic);
    let range = resolved.range;
    let logical_size = size.map(|value| value.ceil().max(1.0) as u32);
    let render_size = logical_size.map(|value| value.saturating_mul(pixel_ratio.max(1)));
    let relative_center = [center[0] - origin[0], center[1] - origin[1]];
    let signature = Spatial3dRasterSignature {
        size: logical_size,
        render_size,
        center: relative_center,
        scale,
        rotation: request.rotation.0,
        opacity: request.opacity,
        range,
        logarithmic,
        visibility: request.visibility,
    };
    if cache.signature != Some(signature) {
        check_figure_cancel(cancelled)?;
        let palette = &settings.palette;
        let render_request = VolumeRenderRequest {
            layers: vec![Arc::clone(&figure.data)],
            layer_slices: vec![request.slice.clone()],
            target_slice: request.slice.clone(),
            size: logical_size,
            render_size,
            center: relative_center,
            scale,
            rotation: request.rotation.0,
            opacity: request.opacity,
            back_brightness: settings.volume_back_brightness,
            range,
            logarithmic,
            visibility: request.visibility,
            colors: std::array::from_fn(|index| {
                continuous_color(index as f32 / 255.0, settings.data_colormap(), palette)
            }),
            special_colors: [
                palette.fill,
                palette.nan,
                palette.positive_inf,
                palette.negative_inf,
            ],
        };
        let rgba = render_exact_volume(&render_request, cancelled);
        check_figure_cancel(cancelled)?;
        let texture = upload_volume_raster(gpu, render_size, &rgba)
            .map_err(|_| "Could not upload the 3D volume raster".to_owned())?;
        cache.signature = Some(signature);
        cache.texture = Some(texture);
    }
    ui.set_cursor_screen_pos(origin);
    let draw = ui.get_window_draw_list();
    let clip = draw.push_clip_rect(origin, [origin[0] + size[0], origin[1] + size[1]], true);
    draw_volume_box(
        &draw,
        center,
        scale,
        request.rotation,
        bounds,
        &settings.palette,
        settings.volume_back_brightness,
    );
    if let Some(texture) = cache.texture.as_ref() {
        draw.add_image(
            texture.id(),
            origin,
            [origin[0] + size[0], origin[1] + size[1]],
            [0.0, 0.0],
            [1.0, 1.0],
            [1.0; 4],
        );
    }
    let axis_marks = spatial_axis_marks(ui, settings, figure, bounds, center, scale);
    let hull = projected_volume_hull(bounds, center, scale, request.rotation);
    let axis_positions = axis_label_positions(
        &axis_marks,
        center,
        scale,
        request.rotation,
        &hull,
        settings.volume_axis_label_gap,
        |text| ui.calc_text_size(text),
    );
    draw_axis_marks(
        &draw,
        &axis_marks,
        &axis_positions,
        center,
        scale,
        request.rotation,
        settings.palette.text,
        settings.volume_axis_tick_length,
    );
    drop(clip);
    drop(draw);
    let value_name = figure.label.value_name(settings).to_owned();
    let value_units = figure.label.display_units(settings).map(str::to_owned);
    draw_value_badge(
        ui,
        &settings.palette,
        origin,
        [origin[0] + size[0], origin[1] + size[1]],
        &value_name,
        value_units.as_deref(),
    );
    let legend = layout.legend_geometry(layout.available[1] - 2.0, 0.0, 0.0, true);
    let _ = draw_colorbar(
        ui,
        ColorbarDrawContext {
            id: "figure_consumer_spatial3d",
            origin: legend.origin,
            size: legend.size,
            value_units: value_units.as_deref(),
            state: &mut colorbar,
            resolved: &mut resolved,
            logarithmic: &mut logarithmic,
            pending: false,
            presentation: ColorbarPresentation::from_settings(settings, false),
        },
    );
    Ok(FigureGeometry {
        plot: Some([
            origin[0],
            origin[1],
            origin[0] + size[0],
            origin[1] + size[1],
        ]),
        legend: Some(legend_rect(legend.origin, legend.size)),
    })
}

#[derive(Default)]
struct GeoEarthTextureCache {
    texture: Option<RegisteredTexture<ViewTexture>>,
}

struct GeoFigureFooter<'a> {
    colorbar_id: &'a str,
    plot_rect: [f32; 4],
    value_name: &'a str,
    value_units: Option<&'a str>,
    colorbar: &'a mut ColorbarState,
    resolved: &'a mut ResolvedColorRange,
    logarithmic: &'a mut bool,
}

fn finish_geo_figure(
    ui: &Ui,
    settings: &Settings,
    request: &GeoFigureRequest,
    layout: ImageFigureLayout,
    footer: GeoFigureFooter<'_>,
) -> FigureGeometry {
    let plot_rect = footer.plot_rect;
    draw_value_badge(
        ui,
        &settings.palette,
        [plot_rect[0], plot_rect[1]],
        [plot_rect[2], plot_rect[3]],
        footer.value_name,
        footer.value_units,
    );
    let legend = layout.legend_geometry(layout.available[1] - 2.0, 0.0, 0.0, true);
    if !request.rgb {
        let _ = draw_colorbar(
            ui,
            ColorbarDrawContext {
                id: footer.colorbar_id,
                origin: legend.origin,
                size: legend.size,
                value_units: footer.value_units,
                state: footer.colorbar,
                resolved: footer.resolved,
                logarithmic: footer.logarithmic,
                pending: false,
                presentation: ColorbarPresentation::from_settings(settings, false),
            },
        );
    }
    FigureGeometry {
        plot: Some(plot_rect),
        legend: (!request.rgb).then(|| legend_rect(legend.origin, legend.size)),
    }
}

impl GeoEarthTextureCache {
    fn texture_id(
        &mut self,
        gpu: &mut OffscreenGpu<'_>,
    ) -> Result<dear_app::imgui::TextureId, String> {
        if self.texture.is_none() {
            let (width, height, rgba) = embedded_earth_rgba()?;
            let texture = upload_earth_rgba(gpu, width, height, &rgba, "Figure Earth background")
                .map_err(|error| match error {
                crate::rendering::textures::TextureUploadError::InvalidSize => {
                    "The Earth texture pixel buffer has an invalid size".to_owned()
                }
                crate::rendering::textures::TextureUploadError::Register => {
                    "The GPU could not register the Earth texture".to_owned()
                }
                crate::rendering::textures::TextureUploadError::Resolve => {
                    "The GPU could not resolve the Earth texture".to_owned()
                }
            })?;
            self.texture = Some(texture);
        }
        Ok(self.texture.as_ref().expect("Earth texture uploaded").id())
    }
}

fn draw_world_map(
    ui: &Ui,
    settings: &Settings,
    figure: &PreparedGeoFigure,
    earth_cache: &mut GeoEarthTextureCache,
    gpu: &mut OffscreenGpu<'_>,
) -> Result<FigureGeometry, String> {
    let ResolvedGeoView::Map(view) = figure.view else {
        return Err("World map figure resolved to a non-map view".into());
    };
    let layout = ImageFigureLayout::for_ui(ui);
    if layout.plot_width < 180.0 || layout.available[1] < 150.0 {
        return Err("Figure canvas is too small to lay out a geographic map".into());
    }
    let area = [layout.plot_width, (layout.available[1] - 2.0).max(1.0)];
    let cursor = layout.panel_origin;
    let map_width = area[0].min(area[1] * 2.0);
    let map_size = [map_width, map_width * 0.5];
    let origin = [
        cursor[0] + (area[0] - map_width) * 0.5,
        cursor[1] + (area[1] - map_size[1]) * 0.5,
    ];
    let (frame_min, frame_max) = visible_map_rect(origin, map_size, cursor, area, view);
    let frame_size = [
        (frame_max[0] - frame_min[0]).max(1.0),
        (frame_max[1] - frame_min[1]).max(1.0),
    ];
    let request = &figure.request;
    let palette = &settings.palette;
    let earth_texture = earth_cache.texture_id(gpu)?;
    let mut colorbar = ColorbarState::from_mode(request.color_mode);
    let auto_range = figure.data.ranges.select(request.logarithmic);
    let mut resolved =
        colorbar.resolve(settings, auto_range, request.quantiles, request.logarithmic);
    let range = resolved.range;
    let mut logarithmic = request.logarithmic;
    let value_name = figure.label.value_name(settings).to_owned();
    let value_units = figure.label.display_units(settings).map(str::to_owned);

    let draw = ui.get_window_draw_list();
    let ocean = palette.panel;
    draw.add_rect(frame_min, frame_max, ocean)
        .filled(true)
        .build();
    let clip = draw.push_clip_rect(frame_min, frame_max, true);
    draw.add_image(
        earth_texture,
        view.project(origin, map_size, -180.0, 90.0),
        view.project(origin, map_size, 180.0, -90.0),
        [0.0, 0.0],
        [1.0, 1.0],
        [1.0; 4],
    );
    let grid = mix_color(palette.border, palette.muted, 0.35);
    let grid_step = if view.zoom >= 32.0 {
        1
    } else if view.zoom >= 8.0 {
        5
    } else if view.zoom >= 3.0 {
        10
    } else {
        30
    };
    for lon in (-180..=180).step_by(grid_step) {
        let x = view.project(origin, map_size, lon as f32, 0.0)[0];
        draw.add_line([x, frame_min[1]], [x, frame_min[1] + frame_size[1]], grid)
            .build();
    }
    for lat in (-90..=90).step_by(grid_step) {
        let y = view.project(origin, map_size, 0.0, lat as f32)[1];
        draw.add_line([frame_min[0], y], [frame_min[0] + frame_size[0], y], grid)
            .build();
    }
    let shore = mix_color(palette.text, palette.muted, 0.45);
    for path in coastlines() {
        for segment in path.windows(2) {
            if (segment[0][0] - segment[1][0]).abs() > 180.0 {
                continue;
            }
            draw.add_line(
                view.project(origin, map_size, segment[0][0], segment[0][1]),
                view.project(origin, map_size, segment[1][0], segment[1][1]),
                shore,
            )
            .thickness(1.1)
            .build();
        }
    }
    draw.add_rect(frame_min, frame_max, palette.border).build();

    let filled_footprints = request.pixel_style == 2;
    let stride = geo_render_stride(
        figure.data.points.len(),
        request.max_points,
        request.pixel_style,
        figure.data.has_footprints,
    );
    let dense = figure.data.points.len().div_ceil(stride) > DENSE_GEO_POINT_THRESHOLD;
    let draw_points = || {
        for special_pass in [false, true] {
            for point in figure.data.points.iter().step_by(stride) {
                if !request.scan_filter.allows(point.scan_direction) {
                    continue;
                }
                if point.special.is_some() != special_pass {
                    continue;
                }
                if !request.visibility.allows_class(point.value, point.special) {
                    continue;
                }
                let p = view.project(origin, map_size, point.longitude, point.latitude);
                let center_visible = p[0] >= frame_min[0] - 4.0
                    && p[0] <= frame_min[0] + frame_size[0] + 4.0
                    && p[1] >= frame_min[1] - 4.0
                    && p[1] <= frame_min[1] + frame_size[1] + 4.0;
                let polygon = if matches!(request.pixel_style, 1 | 2) {
                    point.footprint.map(|footprint| {
                        footprint.map(|corner| {
                            view.project(
                                origin,
                                map_size,
                                longitude_near(corner[0], point.longitude),
                                corner[1],
                            )
                        })
                    })
                } else {
                    None
                };
                if let Some(polygon) = polygon.as_ref() {
                    let left = polygon.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
                    let right = polygon
                        .iter()
                        .map(|p| p[0])
                        .fold(f32::NEG_INFINITY, f32::max);
                    let top = polygon.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                    let bottom = polygon
                        .iter()
                        .map(|p| p[1])
                        .fold(f32::NEG_INFINITY, f32::max);
                    let outside = right < frame_min[0]
                        || left > frame_min[0] + frame_size[0]
                        || bottom < frame_min[1]
                        || top > frame_min[1] + frame_size[1];
                    if outside {
                        continue;
                    }
                } else if !center_visible {
                    continue;
                }
                let mut color =
                    observation_color(point, range, settings, palette, request.logarithmic);
                color[3] *= request.opacity;
                match request.pixel_style {
                    1 | 2 if polygon.is_some() => {
                        let polygon = polygon.unwrap();
                        if request.pixel_style == 2 {
                            draw.add_quad_filled(
                                polygon[0], polygon[1], polygon[2], polygon[3], color,
                            );
                        } else {
                            draw.add_quad(
                                polygon[0],
                                polygon[1],
                                polygon[2],
                                polygon[3],
                                color,
                                1.0,
                                dear_app::imgui::DrawFlags::NONE,
                            );
                        }
                    }
                    _ if filled_footprints && !dense => {
                        draw.with_draw_flags(dear_app::imgui::DrawFlags::AA_FILL, true, || {
                            draw_geo_point(&draw, p, settings.map_point_radius, color, false);
                        });
                    }
                    _ => draw_geo_point(&draw, p, settings.map_point_radius, color, dense),
                }
            }
        }
    };
    with_seamless_footprint_fills(&draw, filled_footprints, draw_points);
    if request.grid_labels {
        draw_world_grid_labels(
            ui, &draw, frame_min, frame_size, origin, map_size, view, grid_step, palette,
        );
    }
    drop(clip);
    drop(draw);
    if request.show_pics {
        draw_map_pics_overlay(
            ui,
            origin,
            map_size,
            frame_min,
            frame_size,
            view,
            &settings.pics_sites,
            None,
            0,
            palette,
            false,
        );
    }
    Ok(finish_geo_figure(
        ui,
        settings,
        request,
        layout,
        GeoFigureFooter {
            colorbar_id: "figure_consumer_world_map",
            plot_rect: [frame_min[0], frame_min[1], frame_max[0], frame_max[1]],
            value_name: &value_name,
            value_units: value_units.as_deref(),
            colorbar: &mut colorbar,
            resolved: &mut resolved,
            logarithmic: &mut logarithmic,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn draw_globe(
    ui: &Ui,
    settings: &Settings,
    figure: &PreparedGeoFigure,
    earth_cache: &mut GeoEarthTextureCache,
    gpu: &mut OffscreenGpu<'_>,
    pixel_ratio: u32,
) -> Result<FigureGeometry, String> {
    let ResolvedGeoView::Globe { yaw, pitch, zoom } = figure.view else {
        return Err("Globe figure resolved to a non-globe view".into());
    };
    let layout = ImageFigureLayout::for_ui(ui);
    if layout.plot_width < 180.0 || layout.available[1] < 150.0 {
        return Err("Figure canvas is too small to lay out a globe".into());
    }
    let area = [layout.plot_width, (layout.available[1] - 2.0).max(1.0)];
    let cursor = layout.panel_origin;
    let center = [cursor[0] + area[0] * 0.5, cursor[1] + area[1] * 0.5];
    let radius = (area[0].min(area[1]) * 0.43 * zoom).max(10.0);
    let request = &figure.request;
    let palette = &settings.palette;
    let ocean = palette.panel;
    let earth_texture = earth_cache.texture_id(gpu)?;
    let mut colorbar = ColorbarState::from_mode(request.color_mode);
    let auto_range = figure.data.ranges.select(request.logarithmic);
    let mut resolved =
        colorbar.resolve(settings, auto_range, request.quantiles, request.logarithmic);
    let range = resolved.range;
    let mut logarithmic = request.logarithmic;
    let value_name = figure.label.value_name(settings).to_owned();
    let value_units = figure.label.display_units(settings).map(str::to_owned);

    let projection = GlobeProjection {
        center,
        radius,
        yaw,
        pitch,
    };
    let visible = globe_visible_bounds(radius, area, yaw, pitch);
    let texture_error = settings.globe_texture_error / (pixel_ratio.max(1) as f32);
    let (longitudes, latitudes) = earth_texture_axes(None, visible, radius, texture_error);

    let draw = ui.get_window_draw_list();
    let clip = draw.push_clip_rect(cursor, [cursor[0] + area[0], cursor[1] + area[1]], true);
    draw.add_circle(center, radius, ocean).filled(true).build();
    draw.add_circle(center, radius, palette.border).build();
    for latitude in latitudes.windows(2) {
        let [south, north] = [latitude[0], latitude[1]];
        for longitude in longitudes.windows(2) {
            let [west, east] = [longitude[0], longitude[1]];
            let u0 = (west as f32 + 180.0) / 360.0;
            let u1 = (east as f32 + 180.0) / 360.0;
            let v0 = (90.0 - north as f32) / 180.0;
            let v1 = (90.0 - south as f32) / 180.0;
            let corners = [
                projection.project_f64(west, north),
                projection.project_f64(east, north),
                projection.project_f64(east, south),
                projection.project_f64(west, south),
            ];
            draw_visible_texture_patch(
                &draw,
                earth_texture,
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
    let graticule = mix_color(palette.border, ocean, 0.25);
    for lon in (-150..=180).step_by(30) {
        let mut last = None;
        for lat in (-90..=90).step_by(2) {
            let p = projection.project(lon as f32, lat as f32);
            if p.depth >= 0.0 {
                if let Some(prev) = last {
                    draw.add_line(prev, p.point, graticule).build();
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
            let p = projection.project(lon as f32, lat as f32);
            if p.depth >= 0.0 {
                if let Some(prev) = last {
                    draw.add_line(prev, p.point, graticule).build();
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
            let a = projection.project(seg[0][0], seg[0][1]);
            let b = projection.project(seg[1][0], seg[1][1]);
            if a.depth >= 0.0 && b.depth >= 0.0 {
                draw.add_line(a.point, b.point, shore)
                    .thickness(1.15)
                    .build();
            }
        }
    }

    let filled_footprints = request.pixel_style == 2;
    let stride = geo_render_stride(
        figure.data.points.len(),
        request.max_points,
        request.pixel_style,
        figure.data.has_footprints,
    );
    let dense = figure.data.points.len().div_ceil(stride) > DENSE_GEO_POINT_THRESHOLD;
    let draw_points = || {
        for point in figure.data.points.iter().step_by(stride) {
            if !request.scan_filter.allows(point.scan_direction) {
                continue;
            }
            if !request.visibility.allows_class(point.value, point.special) {
                continue;
            }
            let p = projection.project(point.longitude, point.latitude);
            if p.depth < 0.0
                || (p.point[0] < cursor[0] - 32.0
                    || p.point[0] > cursor[0] + area[0] + 32.0
                    || p.point[1] < cursor[1] - 32.0
                    || p.point[1] > cursor[1] + area[1] + 32.0)
            {
                continue;
            }
            let mut col = observation_color(point, range, settings, palette, request.logarithmic);
            let brightness = 0.48 + 0.52 * p.depth.clamp(0.0, 1.0);
            for channel in &mut col[..3] {
                *channel *= brightness;
            }
            col[3] *= request.opacity;
            let polygon = if request.pixel_style == 0 {
                None
            } else {
                point.footprint.and_then(|corners| {
                    let projected = corners.map(|corner| projection.project(corner[0], corner[1]));
                    projected
                        .iter()
                        .all(|corner| corner.depth >= 0.0)
                        .then(|| projected.map(|corner| corner.point))
                })
            };
            if request.pixel_style == 0 || point.footprint.is_none() {
                if filled_footprints && !dense {
                    draw.with_draw_flags(dear_app::imgui::DrawFlags::AA_FILL, true, || {
                        draw_geo_point(&draw, p.point, settings.map_point_radius, col, false);
                    });
                } else {
                    draw_geo_point(&draw, p.point, settings.map_point_radius, col, dense);
                }
            } else if let Some(corners) = polygon {
                if request.pixel_style == 2 {
                    draw.add_quad_filled(corners[0], corners[1], corners[2], corners[3], col);
                } else {
                    draw.add_quad(
                        corners[0],
                        corners[1],
                        corners[2],
                        corners[3],
                        col,
                        1.0,
                        dear_app::imgui::DrawFlags::NONE,
                    );
                }
            } else {
                continue;
            }
        }
    };
    with_seamless_footprint_fills(&draw, filled_footprints, draw_points);

    if request.show_pics {
        for site in &settings.pics_sites {
            let p = projection.project(site.center[0], site.center[1]);
            if p.depth < 0.0 {
                continue;
            }
            for region in &site.regions {
                let [w, s, e, n] = region.bounds;
                let corners = [[w, s], [e, s], [e, n], [w, n]]
                    .map(|corner| projection.project(corner[0], corner[1]));
                if corners.iter().all(|corner| corner.depth >= 0.0) {
                    let mut fill = palette.pics_region;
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
                        palette.pics_region,
                        1.4,
                        dear_app::imgui::DrawFlags::NONE,
                    );
                }
            }
            draw.add_circle(p.point, 3.5, palette.accent)
                .filled(true)
                .build();
        }
    }
    if request.grid_labels {
        draw_globe_grid_labels(ui, &draw, cursor, area, center, radius, yaw, pitch, palette);
    }
    drop(clip);
    drop(draw);
    Ok(finish_geo_figure(
        ui,
        settings,
        request,
        layout,
        GeoFigureFooter {
            colorbar_id: "figure_consumer_globe",
            plot_rect: [
                cursor[0],
                cursor[1],
                cursor[0] + area[0],
                cursor[1] + area[1],
            ],
            value_name: &value_name,
            value_units: value_units.as_deref(),
            colorbar: &mut colorbar,
            resolved: &mut resolved,
            logarithmic: &mut logarithmic,
        },
    ))
}

fn render_rgb_pixels(
    figure: &PreparedRgbFigure,
    settings: &Settings,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let fill = if settings.rgb.show_missing {
        settings.data_colors().fill
    } else {
        [0.0; 4]
    };
    render_rgb_with_limits(
        &figure.prepared.samples,
        figure.prepared.display,
        figure.prepared.limits,
        fill,
        cancelled,
    )
}

#[cfg(test)]
pub(crate) fn render_figure(
    prepared: &PreparedFigure,
    settings: &Settings,
    canvas: FigureCanvas,
) -> Result<RenderedFigure, String> {
    render_figure_with_deadline(prepared, settings, canvas, &|| false, None)
}

pub(crate) fn render_figure_with_deadline(
    prepared: &PreparedFigure,
    settings: &Settings,
    canvas: FigureCanvas,
    cancelled: &(dyn Fn() -> bool + Sync),
    deadline: Option<Instant>,
) -> Result<RenderedFigure, String> {
    check_figure_cancel(cancelled)?;
    check_figure_deadline(deadline, "Figure rendering timed out")?;
    let rgb_raster = match prepared {
        PreparedFigure::Rgb(figure) => Some(render_rgb_pixels(figure, settings, cancelled)?),
        PreparedFigure::Scalar2d(_)
        | PreparedFigure::ValueComparison(_)
        | PreparedFigure::Profile1d(_)
        | PreparedFigure::Plot1d(_, _)
        | PreparedFigure::Spatial3d(_)
        | PreparedFigure::WorldMap(_)
        | PreparedFigure::Globe(_) => None,
    };
    let mut texture = None;
    let mut insets = [0.0; 2];
    let mut spatial_cache = Spatial3dRasterCache::default();
    let mut geo_earth_cache = GeoEarthTextureCache::default();
    render_canvas(
        settings,
        canvas,
        cancelled,
        deadline,
        |ui, plot_ui, plot_context, gpu| {
            let geometry = match prepared {
                PreparedFigure::Scalar2d(figure) => {
                    draw_scalar2d(ui, plot_ui, plot_context, settings, figure)?
                }
                PreparedFigure::ValueComparison(figure) => {
                    draw_value_comparison(ui, plot_ui, plot_context, settings, figure)?
                }
                PreparedFigure::Profile1d(figure) => draw_profile1d(ui, settings, figure)?,
                PreparedFigure::Plot1d(request, data) => {
                    let (plot, legend) = draw_xy_plot_recipe_figure(
                        ui,
                        plot_ui,
                        plot_context,
                        settings,
                        data,
                        &request.spec,
                    );
                    FigureGeometry { plot, legend }
                }
                PreparedFigure::Spatial3d(figure) => draw_spatial3d(
                    ui,
                    settings,
                    figure,
                    canvas.pixel_ratio,
                    &mut spatial_cache,
                    gpu,
                    cancelled,
                )?,
                PreparedFigure::WorldMap(figure) => {
                    draw_world_map(ui, settings, figure, &mut geo_earth_cache, gpu)?
                }
                PreparedFigure::Globe(figure) => draw_globe(
                    ui,
                    settings,
                    figure,
                    &mut geo_earth_cache,
                    gpu,
                    canvas.pixel_ratio,
                )?,
                PreparedFigure::Rgb(figure) => {
                    if texture.is_none() {
                        texture = Some(
                            upload_rgba_texture(
                                gpu,
                                RgbaTextureUpload {
                                    label: "Figure RGB",
                                    width: figure.prepared.samples.grid[1] as u32,
                                    height: figure.prepared.samples.grid[0] as u32,
                                    rgba: rgb_raster.as_ref().expect("RGB pixels were prepared"),
                                    format: wgpu::TextureFormat::Rgba8Unorm,
                                },
                            )
                            .map_err(|error| format!("Could not upload RGB texture: {error:?}"))?,
                        );
                    }
                    let before = insets;
                    let geometry = draw_rgb(
                        ui,
                        plot_ui,
                        settings,
                        figure,
                        texture.as_ref().unwrap(),
                        &mut insets,
                    )?;
                    let ready = before.iter().zip(insets).all(|(a, b)| (a - b).abs() < 0.01);
                    return Ok((geometry, ready));
                }
            };
            Ok((geometry, true))
        },
    )
}

fn check_figure_cancel(cancelled: &(dyn Fn() -> bool + Sync)) -> Result<(), String> {
    if cancelled() {
        Err("Figure rendering cancelled".into())
    } else {
        Ok(())
    }
}

fn check_figure_deadline(deadline: Option<Instant>, message: &str) -> Result<(), String> {
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        Err(message.to_owned())
    } else {
        Ok(())
    }
}

fn remaining_readback_timeout(deadline: Option<Instant>) -> Result<Duration, String> {
    let Some(deadline) = deadline else {
        return Ok(Duration::from_secs(30));
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        Err("Figure rendering timed out".into())
    } else {
        Ok(remaining
            .min(Duration::from_secs(30))
            .max(Duration::from_millis(1)))
    }
}

/// Shared graphics harness; a frame is captured only when resources and measured
/// layout have settled. The cap detects a failure to converge, not readiness.
fn render_canvas(
    settings: &Settings,
    canvas: FigureCanvas,
    cancelled: &(dyn Fn() -> bool + Sync),
    deadline: Option<Instant>,
    mut draw: impl FnMut(
        &Ui,
        &PlotUi<'_>,
        &PlotContext,
        &mut OffscreenGpu<'_>,
    ) -> Result<(FigureGeometry, bool), String>,
) -> Result<RenderedFigure, String> {
    if canvas.width == 0 || canvas.height == 0 || canvas.pixel_ratio == 0 {
        return Err("Figure canvas dimensions must be nonzero".into());
    }
    check_figure_cancel(cancelled)?;
    check_figure_deadline(deadline, "Figure rendering timed out")?;
    let logical_size = canvas.logical_size();
    let framebuffer_scale = canvas.pixel_ratio as f32;
    let backends = settings
        .graphics_backend
        .unwrap_or(wgpu::Backends::PRIMARY)
        .with_env();
    let super::offscreen::OffscreenDevice {
        device,
        queue,
        adapter_info: _,
    } = super::offscreen::create_device(backends)?;
    check_figure_cancel(cancelled)?;
    check_figure_deadline(deadline, "Figure rendering timed out")?;
    let mut context = Context::create();
    context
        .set_ini_filename(None::<String>)
        .map_err(|error| error.to_string())?;
    let preset = match settings.profiles[settings.active_profile].base {
        Theme::Dark => ThemePreset::Dark,
        Theme::Light => ThemePreset::Light,
        Theme::Classic => ThemePreset::Classic,
    };
    dear_app::imgui::Theme {
        preset,
        ..Default::default()
    }
    .apply_to_context(&mut context);
    context
        .font_atlas()
        .add_font(&[FontSource::default_vector_with_size(13.0)
            .with_config(FontConfig::new().rasterizer_density(framebuffer_scale))]);
    context.io_mut().set_display_size(logical_size);
    context
        .io_mut()
        .set_display_framebuffer_scale([framebuffer_scale; 2]);
    context
        .io_mut()
        .set_config_flags(ConfigFlags::NO_MOUSE | ConfigFlags::NO_KEYBOARD);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = WgpuRenderer::new(
        WgpuInitInfo::new(device.clone(), queue.clone(), format),
        &mut context,
    )
    .map_err(|error| error.to_string())?;
    renderer.set_gamma_mode(GammaMode::Auto);
    let plot_context = PlotContext::create(&context);
    let target = super::offscreen::create_target(
        &device,
        canvas.width,
        canvas.height,
        "H5Jive figure consumer",
    )?;
    let target_view = target.create_view(&Default::default());
    let result = (|| -> Result<RenderedFigure, String> {
        let mut previous_geometry = None;
        for _ in 0..32 {
            check_figure_cancel(cancelled)?;
            check_figure_deadline(deadline, "Figure rendering timed out")?;
            context.io_mut().set_delta_time(1.0 / 60.0);
            let token = context.begin_frame();
            let mut geometry = FigureGeometry::default();
            let mut frame_error = None;
            let mut ready = false;
            {
                let ui = token.ui();
                let plot_ui = ui.implot(&plot_context);
                let _style = apply_gui_style(ui, settings);
                ui.window("##h5jive_figure_consumer")
                    .position([0.0, 0.0], Condition::Always)
                    .size(logical_size, Condition::Always)
                    .flags(
                        WindowFlags::NO_DECORATION
                            | WindowFlags::NO_MOVE
                            | WindowFlags::NO_RESIZE
                            | WindowFlags::NO_COLLAPSE
                            | WindowFlags::NO_SAVED_SETTINGS
                            | WindowFlags::NO_SCROLLBAR
                            | WindowFlags::NO_SCROLL_WITH_MOUSE,
                    )
                    .build(|| {
                        let mut gpu = OffscreenGpu {
                            device: &device,
                            queue: &queue,
                            renderer: &mut renderer,
                        };
                        match draw(ui, &plot_ui, &plot_context, &mut gpu) {
                            Ok((value, frame_ready)) => {
                                geometry = value;
                                ready = frame_ready;
                            }
                            Err(error) => frame_error = Some(error),
                        }
                    });
            }
            let pending = token.render(
                renderer
                    .renderer_consumer()
                    .map_err(|error| error.to_string())?,
            );
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("H5Jive figure consumer pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                renderer
                    .render(
                        pending,
                        &mut pass,
                        FramebufferExtent::new(canvas.width, canvas.height),
                    )
                    .map_err(|error| error.to_string())?;
            }
            queue.submit([encoder.finish()]);
            if let Some(error) = frame_error {
                return Err(error);
            }
            if ready
                && previous_geometry.is_some_and(|previous| geometry.settled_with(previous))
                && geometry.plot.is_some()
            {
                check_figure_cancel(cancelled)?;
                let timeout = remaining_readback_timeout(deadline)?;
                let image =
                    super::offscreen::readback_gui_with_timeout(&device, &queue, &target, timeout)?;
                return Ok(RenderedFigure { image, geometry });
            }
            previous_geometry = ready.then_some(geometry);
        }
        Err("Figure data or layout did not settle".into())
    })();
    renderer
        .shutdown(&mut context)
        .map_err(|error| error.to_string())?;
    result
}

/// Reuse the native renderer for interactive annotation regressions.
#[cfg(test)]
pub(crate) fn render_annotation_test(
    settings: &Settings,
    width: u32,
    height: u32,
    mut draw: impl FnMut(&Ui),
) -> Result<RgbaImage, String> {
    render_plot_overlay_test(settings, width, height, |ui, _| draw(ui))
}

/// Shared native plot and overlay renderer for interactive-view regressions.
#[cfg(test)]
pub(crate) fn render_plot_overlay_test(
    settings: &Settings,
    width: u32,
    height: u32,
    mut draw: impl FnMut(&Ui, &PlotUi<'_>),
) -> Result<RgbaImage, String> {
    render_canvas(
        settings,
        FigureCanvas::from_logical(width, height, 1)?,
        &|| false,
        None,
        |ui, plot_ui, _, _| {
            draw(ui, plot_ui);
            Ok((
                FigureGeometry {
                    plot: Some([0., 0., width as f32, height as f32]),
                    legend: None,
                },
                true,
            ))
        },
    )
    .map(|rendered| rendered.image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::{DerivedRecipe, TempWorkspace, ValueEncoding};
    use hdf5_metno::{types::VarLenUnicode, File as Hdf5File};
    use std::{collections::HashSet, str::FromStr};

    struct ConsumerFixture {
        _workspace: TempWorkspace,
        files: Vec<File>,
        paths: Vec<PathBuf>,
        rgb_geo: Vec<String>,
    }

    impl ConsumerFixture {
        fn new() -> Self {
            let workspace = TempWorkspace::new("figure-consumer-tests").unwrap();
            let mut paths = Vec::new();
            for (slot, right_offset) in [0.0_f64, 1.0].into_iter().enumerate() {
                let path = workspace.path().join(format!("fixture-{slot}.h5"));
                {
                    let file = Hdf5File::create(&path).unwrap();
                    for (name, values, units) in [
                        ("scanline", [100.0, 200.0].as_slice(), "m"),
                        ("pixel", [2.0, 1.0, 0.0].as_slice(), "1"),
                        ("lat", [50.0, 52.0].as_slice(), "degrees_north"),
                        ("lon", [10.0, 12.0, 14.0].as_slice(), "degrees_east"),
                    ] {
                        let coordinate = file
                            .new_dataset::<f64>()
                            .shape([values.len()])
                            .create(name)
                            .unwrap();
                        coordinate.write_raw(values).unwrap();
                        coordinate
                            .new_attr::<VarLenUnicode>()
                            .create("units")
                            .unwrap()
                            .write_scalar(&VarLenUnicode::from_str(units).unwrap())
                            .unwrap();
                    }
                    let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0 + right_offset];
                    let dataset = file
                        .new_dataset::<f64>()
                        .shape([2, 3])
                        .create("temperature")
                        .unwrap();
                    dataset.write_raw(&values).unwrap();
                    for (name, text) in [
                        ("long_name", "Temperature"),
                        ("units", "K"),
                        ("dimensions", "scanline pixel"),
                    ] {
                        dataset
                            .new_attr::<VarLenUnicode>()
                            .create(name)
                            .unwrap()
                            .write_scalar(&VarLenUnicode::from_str(text).unwrap())
                            .unwrap();
                    }
                    let geo = file
                        .new_dataset::<f64>()
                        .shape([2, 3])
                        .create("geo")
                        .unwrap();
                    geo.write_raw(&values).unwrap();
                    for (name, text) in [
                        ("coordinates", "lat lon"),
                        ("long_name", "Geographic temperature"),
                        ("units", "K"),
                    ] {
                        geo.new_attr::<VarLenUnicode>()
                            .create(name)
                            .unwrap()
                            .write_scalar(&VarLenUnicode::from_str(text).unwrap())
                            .unwrap();
                    }
                    let specials = file
                        .new_dataset::<f64>()
                        .shape([2, 3])
                        .create("specials")
                        .unwrap();
                    specials
                        .write_raw(&[
                            -999.0,
                            f64::NAN,
                            f64::INFINITY,
                            f64::NEG_INFINITY,
                            5.0,
                            6.0 + right_offset,
                        ])
                        .unwrap();
                    specials
                        .new_attr::<f64>()
                        .create("_FillValue")
                        .unwrap()
                        .write_scalar(&-999.0)
                        .unwrap();
                    for (name, text) in [
                        ("dimensions", "scanline pixel"),
                        ("long_name", "Temperature"),
                        ("units", "K"),
                    ] {
                        specials
                            .new_attr::<VarLenUnicode>()
                            .create(name)
                            .unwrap()
                            .write_scalar(&VarLenUnicode::from_str(text).unwrap())
                            .unwrap();
                    }
                    let cube = file
                        .new_dataset::<f32>()
                        .shape([3, 2, 3])
                        .create("cube")
                        .unwrap();
                    let cube_values = (1..=18)
                        .map(|value| value as f32 / 18.0)
                        .collect::<Vec<_>>();
                    cube.write_raw(&cube_values).unwrap();
                    cube.new_attr::<VarLenUnicode>()
                        .create("dimensions")
                        .unwrap()
                        .write_scalar(&VarLenUnicode::from_str("band scanline pixel").unwrap())
                        .unwrap();
                    cube.new_attr::<VarLenUnicode>()
                        .create("coordinates")
                        .unwrap()
                        .write_scalar(&VarLenUnicode::from_str("lat lon").unwrap())
                        .unwrap();
                }
                paths.push(path);
            }
            let mut files = Vec::new();
            let mut rgb_geo = Vec::new();
            for path in &paths {
                let mut file = File::open(path).unwrap();
                rgb_geo.push(
                    file.add_derived_view(DerivedRecipe::rgb("/cube", [0, 1, 2]))
                        .unwrap(),
                );
                files.push(file);
            }
            Self {
                _workspace: workspace,
                files,
                paths,
                rgb_geo,
            }
        }

        fn presentation(&self, limits: [f64; 4]) -> HeatmapFigurePresentation {
            let settings = Settings::for_screenshot("").unwrap();
            HeatmapFigurePresentation::capture(
                FigureViewport {
                    limits,
                    x_inverted: true,
                    y_inverted: settings.heatmap_invert_row_axis,
                },
                &ColorbarState::default(),
                false,
                ValueVisibility::default(),
                &settings,
            )
        }

        fn scalar_request(&self) -> Scalar2dFigureRequest {
            let shape = vec![2, 3];
            let slice = TableSlice::new(&shape, PinnedDefault::Start);
            Scalar2dFigureRequest {
                slice: Slice2dRequest::new(
                    Selection {
                        file: 0,
                        path: "/temperature".into(),
                    },
                    &shape,
                    &slice,
                    ValueEncoding::Physical,
                ),
                grid: [2, 3],
                presentation: self.presentation([0.0, 3.0, 0.0, 2.0]),
                range_source: ScalarRangeSource::FullPlane,
                quantiles: QuantileRanges::default(),
            }
        }

        fn rgb_request(&self) -> RgbFigureRequest {
            RgbFigureRequest {
                viewport: self.presentation([0.0, 3.0, 0.0, 2.0]).viewport,
                rgb: RgbRequest {
                    selection: Selection {
                        file: 0,
                        path: "/cube".into(),
                    },
                    version: DatasetVersion::default(),
                    bounds: [0, 2, 0, 3],
                    grid: [2, 3],
                    max_cells: 64,
                    display: RgbDisplayPreference {
                        stretch: RgbStretchPreference::Fixed,
                        lower_percentile: 2.0,
                        upper_percentile: 98.0,
                        fixed_lower: 0.0,
                        fixed_upper: 1.0,
                        transfer: RgbTransfer::Srgb,
                        gamma: 2.2,
                    },
                    stretch_sample_budget: 64,
                },
            }
        }

        fn comparison_request(&self) -> ValueComparisonFigureRequest {
            let shape = vec![2, 3];
            let left = DatasetChoice {
                file: 0,
                path: "/temperature".into(),
                shape: shape.clone(),
            };
            let right = DatasetChoice {
                file: 1,
                path: "/temperature".into(),
                shape: shape.clone(),
            };
            let slice = TableSlice::new(&shape, PinnedDefault::Start);
            ValueComparisonFigureRequest {
                comparison: ValueComparisonRequest {
                    mode: h5jive_data::ComparisonMode::Index,
                    left,
                    right,
                    slice: slice.clone(),
                    operation: ValueComparisonOperation::Difference,
                    grid: comparison_grid(&shape, &slice, 100),
                    encoding: ValueEncoding::Physical,
                },
                presentation: self.presentation([0.0, 3.0, 0.0, 2.0]),
            }
        }

        fn profile_request(&self) -> Profile1dFigureRequest {
            Profile1dFigureRequest {
                selection: Selection {
                    file: 0,
                    path: "/temperature".into(),
                },
                shape: vec![2, 3],
                slice: ProfileSlice {
                    x_axis: 1,
                    y_axis: Some(0),
                    pinned: vec![0, 0],
                    y_indexes: "0, 1".to_owned(),
                },
                encoding: ValueEncoding::Physical,
                resolution: ProfileResolution::adaptive(64),
                viewport: ProfileViewport {
                    x: [0.0, 1.0],
                    y: [0.0, 1.0],
                },
                x_inverted: false,
                invert_value_axis: false,
                logarithmic: false,
            }
        }

        fn spatial_request(&self) -> Spatial3dFigureRequest {
            Spatial3dFigureRequest {
                selection: Selection {
                    file: 0,
                    path: "/temperature".into(),
                },
                shape: vec![2, 3],
                slice: VolumeSlice {
                    axes: [Some(0), Some(1), None],
                    hidden: None,
                    pinned: 0,
                    ranges: vec![[0, 1], [0, 2]],
                },
                encoding: ValueEncoding::Physical,
                resolution: VolumeResolution::adaptive(64),
                opacity: 1.0,
                rotation: VolumeRotation::from_angles(0.65, 0.45),
                axis_corner: [0.5; 3],
                zoom: 1.0,
                pan: [0.0, 0.0],
                color_mode: ColorRangeMode::Auto,
                quantiles: QuantileRanges::default(),
                logarithmic: false,
                visibility: ValueVisibility::default(),
            }
        }

        fn geo_request_for(
            &self,
            selection: Selection,
            rgb: bool,
            view: GeoFigureView,
        ) -> GeoFigureRequest {
            let mut geolocation = self.files[0].geolocation(&selection.path).unwrap().unwrap();
            geolocation.deduce_bounds = true;
            GeoFigureRequest {
                selection,
                shape: vec![2, 3],
                geolocation,
                rgb,
                time: None,
                pinned: 0,
                pixel_style: 2,
                scan_filter: ScanFilter::Both,
                opacity: 0.8,
                show_pics: true,
                grid_labels: true,
                max_points: 64,
                encoding: ValueEncoding::Physical,
                color_mode: ColorRangeMode::Auto,
                quantiles: QuantileRanges::default(),
                logarithmic: false,
                visibility: ValueVisibility::default(),
                rgb_display: RgbDisplayPreference {
                    stretch: RgbStretchPreference::Fixed,
                    lower_percentile: 2.0,
                    upper_percentile: 98.0,
                    fixed_lower: 0.0,
                    fixed_upper: 1.0,
                    transfer: RgbTransfer::Srgb,
                    gamma: 2.2,
                },
                rgb_stretch_sample_budget: 64,
                rgb_show_missing: true,
                rgb_fill: [0.0; 4],
                view,
            }
        }

        fn map_request(&self) -> GeoFigureRequest {
            self.geo_request_for(
                Selection {
                    file: 0,
                    path: "/geo".into(),
                },
                false,
                GeoFigureView::Map {
                    auto_fit: false,
                    center: [12.0, 51.0],
                    zoom: 3.0,
                    max_zoom: 4096.0,
                },
            )
        }

        fn globe_request(&self) -> GeoFigureRequest {
            self.geo_request_for(
                Selection {
                    file: 0,
                    path: "/geo".into(),
                },
                false,
                GeoFigureView::Globe {
                    auto_fit: false,
                    yaw: 0.5,
                    pitch: 0.2,
                    zoom: 1.5,
                    zoom_min: 0.55,
                    zoom_max: 1024.0,
                },
            )
        }

        fn rgb_map_request(&self) -> GeoFigureRequest {
            self.geo_request_for(
                Selection {
                    file: 0,
                    path: self.rgb_geo[0].clone(),
                },
                true,
                GeoFigureView::Map {
                    auto_fit: false,
                    center: [12.0, 51.0],
                    zoom: 3.0,
                    max_zoom: 4096.0,
                },
            )
        }
    }

    #[test]
    fn prepared_consumer_requests_match_core_values_and_metadata() {
        let fixture = ConsumerFixture::new();
        let scalar = prepare_figure(
            &FigureConsumerRequest::Scalar2d(fixture.scalar_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::Scalar2d(scalar) = scalar else {
            panic!("expected a scalar figure");
        };
        assert_eq!(scalar.image.grid, [2, 3]);
        assert_eq!(scalar.image.values, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(scalar.axes.axis_names, ["scanline", "pixel"]);
        assert_eq!(scalar.axes.coordinate(0, 0), Some(100.0));
        assert_eq!(scalar.axes.coordinate(0, 1), Some(200.0));
        assert_eq!(scalar.axes.coordinate(1, 2), Some(0.0));
        assert_eq!(scalar.label.long_name.as_deref(), Some("Temperature"));
        assert_eq!(scalar.label.units.as_deref(), Some("K"));

        let rgb = prepare_figure(
            &FigureConsumerRequest::Rgb(fixture.rgb_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::Rgb(rgb) = rgb else {
            panic!("expected an RGB figure");
        };
        assert_eq!(rgb.prepared.samples.grid, [2, 3]);
        assert_eq!(rgb.prepared.samples.values.len(), 6);
        assert!((rgb.prepared.samples.values[0][0] - 1.0 / 18.0).abs() < 1e-6);
        assert!((rgb.prepared.samples.values[5][0] - 6.0 / 18.0).abs() < 1e-6);
        assert!((rgb.prepared.samples.values[5][2] - 1.0).abs() < 1e-6);
        assert_eq!(rgb.axes.coordinate(1, 1), Some(200.0));
        assert_eq!(rgb.axes.coordinate(2, 2), Some(0.0));

        let comparison = prepare_figure(
            &FigureConsumerRequest::ValueComparison(fixture.comparison_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::ValueComparison(comparison) = comparison else {
            panic!("expected a comparison figure");
        };
        assert_eq!(comparison.preview.values, [0.0, 0.0, 0.0, 0.0, 0.0, -1.0]);
        assert_eq!(comparison.axes.coordinate(0, 1), Some(200.0));
        assert_eq!(
            comparison_result_unit(
                &comparison.left_label,
                &comparison.right_label,
                ValueComparisonOperation::Difference,
                &Settings::for_screenshot("").unwrap()
            ),
            Some("K")
        );

        let profile = prepare_figure(
            &FigureConsumerRequest::Profile1d(fixture.profile_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::Profile1d(profile) = profile else {
            panic!("expected a profile figure");
        };
        assert_eq!(profile.data.lines.len(), 2);
        assert_eq!(profile.data.lines[0].index, 0);
        assert_eq!(profile.data.lines[1].index, 1);
        assert_eq!(profile.data.min, 1.0);
        assert_eq!(profile.data.max, 6.0);
        assert_eq!(profile.axis_names, ["scanline", "pixel"]);
        assert_eq!(profile.x_coordinates, [Some(2.0), Some(1.0), Some(0.0)]);
        assert_eq!(profile.y_coordinates, [Some(100.0), Some(200.0)]);
        assert_eq!(profile.label.long_name.as_deref(), Some("Temperature"));

        let spatial = prepare_figure(
            &FigureConsumerRequest::Spatial3d(fixture.spatial_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::Spatial3d(spatial) = spatial else {
            panic!("expected a 3D figure");
        };
        assert_eq!(spatial.data.dimensions, [2, 3, 1]);
        assert_eq!(spatial.data.color_range, Some((1.0, 6.0)));
        assert_eq!(spatial.axis_names, ["scanline", "pixel"]);
        assert_eq!(spatial.coordinate_values.len(), 2);
        assert_eq!(spatial.coordinate_values[0], [Some(100.0), Some(200.0)]);
        assert_eq!(
            spatial.coordinate_values[1],
            [Some(2.0), Some(1.0), Some(0.0)]
        );
        assert_eq!(spatial.label.long_name.as_deref(), Some("Temperature"));

        let map = prepare_figure(
            &FigureConsumerRequest::WorldMap(fixture.map_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::WorldMap(map) = map else {
            panic!("expected a world map figure");
        };
        assert_eq!(map.data.points.len(), 6);
        assert!(map
            .data
            .points
            .iter()
            .all(|point| point.footprint.is_some()));
        assert!(map.data.points.iter().any(|point| point.value == 1.0));
        assert!(map.data.points.iter().any(|point| point.value == 6.0));
        assert_eq!(
            map.view,
            ResolvedGeoView::Map(MapViewport {
                center: [12.0, 51.0],
                zoom: 3.0,
            })
        );
        assert_eq!(
            map.label.long_name.as_deref(),
            Some("Geographic temperature")
        );
        assert_eq!(map.label.units.as_deref(), Some("K"));

        let mut auto_map = fixture.map_request();
        auto_map.view = GeoFigureView::Map {
            auto_fit: true,
            center: [0.0, 0.0],
            zoom: 1.0,
            max_zoom: 4096.0,
        };
        let auto_map = prepare_figure(
            &FigureConsumerRequest::WorldMap(auto_map),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::WorldMap(auto_map) = auto_map else {
            panic!("expected an auto-fit world map figure");
        };
        let ResolvedGeoView::Map(viewport) = auto_map.view else {
            panic!("expected a resolved map viewport");
        };
        assert!(viewport.zoom > 1.0);
        assert!((viewport.center[0] - 12.0).abs() < 1.0);
        assert!((viewport.center[1] - 51.0).abs() < 1.0);

        let globe = prepare_figure(
            &FigureConsumerRequest::Globe(fixture.globe_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::Globe(globe) = globe else {
            panic!("expected a globe figure");
        };
        assert_eq!(globe.data.points.len(), 6);
        assert_eq!(
            globe.view,
            ResolvedGeoView::Globe {
                yaw: 0.5,
                pitch: 0.2,
                zoom: 1.5,
            }
        );
        assert_eq!(
            globe.label.long_name.as_deref(),
            Some("Geographic temperature")
        );

        let mut auto_globe = fixture.globe_request();
        auto_globe.view = GeoFigureView::Globe {
            auto_fit: true,
            yaw: 0.0,
            pitch: 0.0,
            zoom: 1.0,
            zoom_min: 0.55,
            zoom_max: 1024.0,
        };
        let auto_globe = prepare_figure(
            &FigureConsumerRequest::Globe(auto_globe),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::Globe(auto_globe) = auto_globe else {
            panic!("expected an auto-fit globe figure");
        };
        let ResolvedGeoView::Globe { yaw, pitch, zoom } = auto_globe.view else {
            panic!("expected a resolved globe view");
        };
        assert!(yaw < 0.0);
        assert!(pitch > 0.0);
        assert!(zoom > 1.0);

        let rgb_map = prepare_figure(
            &FigureConsumerRequest::WorldMap(fixture.rgb_map_request()),
            &fixture.files,
            &|| false,
        )
        .unwrap();
        let PreparedFigure::WorldMap(rgb_map) = rgb_map else {
            panic!("expected an RGB world map figure");
        };
        assert!(rgb_map.request.rgb);
        assert_eq!(rgb_map.data.points.len(), 6);
        assert!(rgb_map.data.points.iter().all(|point| point.rgb.is_some()));
    }

    #[test]
    fn cancelled_preparation_does_not_read_a_figure() {
        let fixture = ConsumerFixture::new();
        let request = FigureConsumerRequest::Scalar2d(fixture.scalar_request());
        assert!(prepare_figure(&request, &fixture.files, &|| true).is_err());
    }

    #[test]
    fn offscreen_consumer_renders_all_figure_kinds_without_a_desktop_window() {
        let fixture = ConsumerFixture::new();
        let settings = Settings::for_screenshot("").unwrap();
        if !graphics_available(&settings) {
            return;
        }
        let canvas = FigureCanvas {
            width: 640,
            height: 420,
            pixel_ratio: 1,
        };
        let cases = [
            (
                FigureConsumerRequest::Scalar2d(fixture.scalar_request()),
                true,
            ),
            (FigureConsumerRequest::Rgb(fixture.rgb_request()), false),
            (
                FigureConsumerRequest::ValueComparison(fixture.comparison_request()),
                true,
            ),
            (
                FigureConsumerRequest::Profile1d(fixture.profile_request()),
                true,
            ),
            (
                FigureConsumerRequest::Spatial3d(fixture.spatial_request()),
                true,
            ),
            (FigureConsumerRequest::WorldMap(fixture.map_request()), true),
            (FigureConsumerRequest::Globe(fixture.globe_request()), true),
            (
                FigureConsumerRequest::WorldMap(fixture.rgb_map_request()),
                false,
            ),
        ];
        for (request, has_legend) in cases {
            let prepared = prepare_figure(&request, &fixture.files, &|| false).unwrap();
            let rendered = render_figure(&prepared, &settings, canvas).unwrap();
            assert_eq!(rendered.image.dimensions(), (canvas.width, canvas.height));
            let plot = rendered.geometry.plot.expect("plot bounds were recorded");
            assert!(plot[2] > plot[0] && plot[3] > plot[1]);
            assert!(plot[0] >= 0.0 && plot[1] >= 0.0);
            assert!(plot[2] <= canvas.width as f32 && plot[3] <= canvas.height as f32);
            if has_legend {
                let legend = rendered
                    .geometry
                    .legend
                    .expect("legend bounds were recorded");
                assert!(legend[2] > legend[0] && legend[3] > legend[1]);
                assert!(legend[0] > plot[2]);
                assert!(legend[2] <= canvas.width as f32);
                assert!(legend[3] <= canvas.height as f32);
            } else {
                assert!(rendered.geometry.legend.is_none());
            }
            let colors = plot_interior_colors(&rendered);
            assert!(
                colors > 1,
                "the offscreen plot did not draw distinct data colors"
            );
        }
    }

    impl ConsumerFixture {
        fn app(&self, template: &Settings, selection: Selection) -> App {
            let mut settings = Settings::for_screenshot("").unwrap();
            settings.value_encoding = template.value_encoding;
            settings.heatmap_invert_row_axis = template.heatmap_invert_row_axis;
            settings.rgb = template.rgb.clone();
            let inputs = self
                .paths
                .iter()
                .map(|p| (p.clone(), None))
                .collect::<Vec<_>>();
            let mut app = App {
                session: SessionState::new(
                    self.paths.iter().map(|p| File::open(p).unwrap()).collect(),
                    &inputs,
                    Some(selection.clone()),
                ),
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
            app.refresh_dataset_labels(Some(selection.clone()));
            // Mirror completed coordinate jobs, so labels cannot change mid-capture.
            let axes = app.session.files[selection.file]
                .coordinate_axes(&selection.path)
                .unwrap();
            for (axis, coordinate) in axes.iter().enumerate() {
                for index in 0..coordinate.length {
                    let value = load_coordinate_value(
                        &app.session.files[selection.file],
                        Some(coordinate),
                        index,
                    );
                    app.pane.coordinate_value_cache.insert(
                        (axis, index),
                        value.map(|v| format_value(v, app.settings.display_decimals)),
                    );
                }
            }
            app.session.pending_export = Some(PendingExport::for_figure_test(
                self._workspace.path().join("unused.png"),
            ));
            app
        }
    }

    fn graphics_available(settings: &Settings) -> bool {
        let backend = settings
            .graphics_backend
            .unwrap_or(wgpu::Backends::PRIMARY)
            .with_env();
        match super::offscreen::create_device(backend) {
            Ok(_) => true,
            Err(error) if error.starts_with("No offscreen graphics adapter is available: ") => {
                assert!(
                    std::env::var_os("H5JIVE_REQUIRE_FIGURE_GPU").is_none(),
                    "{error}"
                );
                eprintln!("Skipping graphics comparison: {error}");
                false
            }
            Err(error) => panic!("{error}"),
        }
    }

    fn compare_plots(gui: &RenderedFigure, consumer: &RenderedFigure) {
        let a = gui.geometry.plot.unwrap();
        let b = consumer.geometry.plot.unwrap();
        for (a, b) in a.into_iter().zip(b) {
            assert!(
                (a - b).abs() <= 1.0,
                "GUI/consumer geometry differs: {:?} / {:?}",
                gui.geometry,
                consumer.geometry
            );
        }
        // Sample away from cell boundaries, axes, and the top-left value badge.
        // Same backend and font: data interiors allow just one 8-bit rounding step.
        for fy in [0.27, 0.39, 0.63, 0.79] {
            for fx in [0.12, 0.27, 0.43, 0.61, 0.82] {
                let sample = |image: &RgbaImage, r: [f32; 4]| {
                    image
                        .get_pixel(
                            (r[0] + (r[2] - r[0]) * fx) as u32,
                            (r[1] + (r[3] - r[1]) * fy) as u32,
                        )
                        .0
                };
                let left = sample(&gui.image, a);
                let right = sample(&consumer.image, b);
                assert!(
                    left.into_iter().zip(right).all(|(a, b)| a.abs_diff(b) <= 1),
                    "data pixel mismatch at {fx}, {fy}: {left:?} / {right:?}"
                );
            }
        }
    }

    #[test]
    fn scalar_range_policy_preserves_full_plane_extrema_and_applied_mode() {
        let fixture = ConsumerFixture::new();
        let mut request = fixture.scalar_request();
        request.grid = [1, 1];
        let prepare = |request| match prepare_figure(
            &FigureConsumerRequest::Scalar2d(request),
            &fixture.files,
            &|| false,
        )
        .unwrap()
        {
            PreparedFigure::Scalar2d(figure) => figure,
            _ => unreachable!(),
        };
        let full = prepare(request.clone());
        assert_eq!(full.image.ranges.linear, Some((5.0, 5.0)));
        assert_eq!(full.ranges.linear, Some((1.0, 6.0)));
        request.range_source = ScalarRangeSource::Overview;
        assert_eq!(prepare(request.clone()).ranges.linear, Some((5.0, 5.0)));
        let settings = Settings::for_screenshot("").unwrap();
        let mut state = ColorbarState::default();
        state.force_fixed_range(2.0, 8.0);
        request.presentation = HeatmapFigurePresentation::capture(
            request.presentation.viewport,
            &state,
            true,
            ValueVisibility::default(),
            &settings,
        );
        let restored = ColorbarState::from_mode(request.presentation.color_mode);
        assert_eq!(
            restored
                .resolve(
                    &settings,
                    full.ranges.linear,
                    QuantileRanges::default(),
                    true
                )
                .range,
            Some((2.0, 8.0))
        );
    }

    #[test]
    fn scalar_offscreen_matches_settled_gui_limits_zoom_inversion_and_specials() {
        let fixture = ConsumerFixture::new();
        let mut settings = Settings::for_screenshot("").unwrap();
        settings.value_encoding = ValueEncoding::Physical;
        if !graphics_available(&settings) {
            return;
        }
        let canvas = FigureCanvas {
            width: 800,
            height: 600,
            pixel_ratio: 1,
        };
        for (path, limits, inverted, hidden, logarithmic) in [
            ("/temperature", [0.0, 3.0, 0.0, 2.0], true, false, false),
            ("/temperature", [0.2, 2.8, 0.2, 1.8], false, false, true),
            ("/specials", [0.0, 3.0, 0.0, 2.0], true, false, false),
            ("/specials", [0.2, 2.8, 0.2, 1.8], false, true, false),
        ] {
            settings.heatmap_invert_row_axis = inverted;
            let mut request = fixture.scalar_request();
            request.slice.selection.path = path.into();
            let selection = request.slice.selection.clone();
            let mut app = fixture.app(&settings, selection.clone());
            app.pane.heatmap.applied_slice = Some(request.slice.slice.clone());
            app.pane.heatmap.colorbar.force_fixed_range(2.0, 8.0);
            app.pane.heatmap.log_scale = logarithmic;
            let visibility = ValueVisibility {
                nan: !hidden,
                fill: !hidden,
                positive_inf: !hidden,
                negative_inf: !hidden,
                ..ValueVisibility::default()
            };
            app.pane.value_visibility = visibility;
            request.presentation = HeatmapFigurePresentation::capture(
                FigureViewport {
                    limits,
                    x_inverted: true,
                    y_inverted: inverted,
                },
                &app.pane.heatmap.colorbar,
                logarithmic,
                visibility,
                &settings,
            );
            let key = HeatmapRangeKey {
                version: app.dataset_version(0),
                file: 0,
                path: path.into(),
                slice: request.slice.slice.clone(),
            };
            let file = &app.session.files[0];
            let ranges = request.slice.scan_ranges(file, &|| false).unwrap();
            let image = request
                .slice
                .load_tile(file, [0, 2, 0, 3], 2.0, &|| false)
                .unwrap();
            let expected_specials = image.specials.clone();
            app.pane.heatmap.range_cache = Some((key.clone(), Ok(ranges)));
            app.pane.heatmap.cache = Some((
                HeatmapKey {
                    version: key.version,
                    file: 0,
                    path: path.into(),
                    slice: key.slice.clone(),
                    bounds: [0, 2, 0, 3],
                },
                Ok(Arc::new(image)),
            ));
            let prepared = prepare_figure(
                &FigureConsumerRequest::Scalar2d(request),
                &fixture.files,
                &|| false,
            )
            .unwrap();
            let PreparedFigure::Scalar2d(ref scalar) = prepared else {
                unreachable!()
            };
            assert_eq!(scalar.image.specials, expected_specials);
            let gui = render_canvas(
                &settings,
                canvas,
                &|| false,
                None,
                |ui, plot_ui, plot_context, _| {
                    app.pane.heatmap.tick_view = Some((key.clone(), limits));
                    app.pane.heatmap.nav_override = Some((key.clone(), limits));
                    let bounds = app.draw_heatmap(ui, plot_ui, plot_context, &selection, &[2, 3]);
                    let legend = app
                        .pane
                        .figure_legend_rect
                        .map(|r| [r[0], r[1], r[0] + r[2], r[1] + r[3]]);
                    Ok((
                        FigureGeometry {
                            plot: bounds.map(|(a, b)| pair_rect(a, b)),
                            legend,
                        },
                        !app.pane.heatmap.tile_job.is_busy()
                            && !app.pane.heatmap.range_job.is_busy(),
                    ))
                },
            )
            .unwrap();
            let consumer = render_figure(&prepared, &settings, canvas).unwrap();
            compare_plots(&gui, &consumer);
            assert_eq!(gui.geometry.legend, consumer.geometry.legend);
        }
    }

    #[test]
    fn rgb_offscreen_matches_settled_gui_pixel_aspect_and_zoom() {
        let fixture = ConsumerFixture::new();
        let mut settings = Settings::for_screenshot("").unwrap();
        settings.rgb.display.stretch = fixture.rgb_request().rgb.display.stretch;
        settings.rgb.display.fixed_lower = 0.0;
        settings.rgb.display.fixed_upper = 1.0;
        if !graphics_available(&settings) {
            return;
        }
        for (width, height, limits) in [
            (800, 600, [0.0, 3.0, 0.0, 2.0]),
            (1000, 420, [0.2, 2.8, 0.2, 1.8]),
        ] {
            let canvas = FigureCanvas {
                width,
                height,
                pixel_ratio: 1,
            };
            let mut request = fixture.rgb_request();
            request.viewport.limits = limits;
            request.rgb.display = settings.rgb.rgb_display();
            let selection = request.rgb.selection.clone();
            let mut app = fixture.app(&settings, selection.clone());
            request.rgb.version = app.dataset_version(0);
            let prepared = prepare_figure(
                &FigureConsumerRequest::Rgb(request.clone()),
                &fixture.files,
                &|| false,
            )
            .unwrap();
            let PreparedFigure::Rgb(ref rgb) = prepared else {
                unreachable!()
            };
            let rgba = render_rgb_pixels(rgb, &settings, &|| false).unwrap();
            app.pane.rgb.set_prepared_figure_for_test(
                &request.rgb,
                rgb.prepared.samples.clone(),
                rgba,
                [0.0; 4],
            );
            let gui = render_canvas(&settings, canvas, &|| false, None, |ui, plot_ui, _, gpu| {
                app.pane.rgb.set_viewport_for_test(limits);
                app.poll_rgb_raster(gpu);
                let bounds = app.draw_rgb_view(ui, plot_ui, &selection, &[3, 2, 3]);
                Ok((
                    FigureGeometry {
                        plot: bounds.map(|(a, b)| pair_rect(a, b)),
                        legend: None,
                    },
                    !app.pane.rgb.job.is_busy(),
                ))
            })
            .unwrap();
            let consumer = render_figure(&prepared, &settings, canvas).unwrap();
            compare_plots(&gui, &consumer);
            let r = consumer.geometry.plot.unwrap();
            let aspect = (r[2] - r[0]) / (r[3] - r[1]);
            assert!(
                (aspect - 1.5).abs() < 0.02,
                "RGB native aspect was distorted: {aspect}"
            );
        }
    }

    #[test]
    fn comparison_offscreen_matches_settled_plugin_limits_zoom_and_specials() {
        let fixture = ConsumerFixture::new();
        let mut settings = Settings::for_screenshot("").unwrap();
        settings.heatmap_invert_row_axis = false;
        if !graphics_available(&settings) {
            return;
        }
        let canvas = FigureCanvas {
            width: 800,
            height: 600,
            pixel_ratio: 1,
        };
        for path in ["/temperature", "/specials"] {
            let mut request = fixture.comparison_request();
            request.comparison.left.path = path.into();
            request.comparison.right.path = path.into();
            let limits = [0.2, 2.8, 0.2, 1.8];
            let mut colorbar = ColorbarState::default();
            colorbar.force_fixed_range(-2.0, 2.0);
            let mut visibility = ValueVisibility {
                nan: true,
                fill: true,
                positive_inf: true,
                negative_inf: true,
                ..ValueVisibility::default()
            };
            let mut logarithmic = false;
            request.presentation = HeatmapFigurePresentation::capture(
                FigureViewport {
                    limits,
                    x_inverted: true,
                    y_inverted: false,
                },
                &colorbar,
                logarithmic,
                visibility,
                &settings,
            );
            let mut plugin = super::plugins::value_comparison::ComparisonFigureTest::new(
                &fixture.paths,
                request.comparison.clone(),
                limits,
            );
            let prepared = prepare_figure(
                &FigureConsumerRequest::ValueComparison(request),
                &fixture.files,
                &|| false,
            )
            .unwrap();
            let gui = render_canvas(
                &settings,
                canvas,
                &|| false,
                None,
                |ui, plot_ui, plot_context, _| {
                    let bounds = plugin.draw(
                        ui,
                        plot_ui,
                        plot_context,
                        &settings,
                        &mut colorbar,
                        &mut visibility,
                        &mut logarithmic,
                        limits,
                    );
                    Ok((
                        FigureGeometry {
                            plot: bounds.map(|(a, b)| pair_rect(a, b)),
                            legend: None,
                        },
                        true,
                    ))
                },
            )
            .unwrap();
            let consumer = render_figure(&prepared, &settings, canvas).unwrap();
            compare_plots(&gui, &consumer);
        }
    }

    fn plot_interior_colors(rendered: &RenderedFigure) -> usize {
        let [x0, y0, x1, y1] = rendered.geometry.plot.unwrap();
        let width = rendered.image.width();
        let height = rendered.image.height();
        let left = (x0.ceil() as u32 + 8).min(width.saturating_sub(1));
        let right = (x1.floor() as u32)
            .saturating_sub(8)
            .max(left + 1)
            .min(width);
        let top = (y0.ceil() as u32 + 8).min(height.saturating_sub(1));
        let bottom = (y1.floor() as u32)
            .saturating_sub(8)
            .max(top + 1)
            .min(height);
        let mut colors = HashSet::new();
        for y in (top..bottom).step_by(3) {
            for x in (left..right).step_by(3) {
                colors.insert(rendered.image.get_pixel(x, y).0);
                if colors.len() > 8 {
                    return colors.len();
                }
            }
        }
        colors.len()
    }
}
