//! Windowless figure consumer over the shared preparation and drawing seams for recipes, CLI plotting, and regressions.
use super::view_gpu::{OffscreenGpu, ViewTexture};
use super::*;
use crate::rendering::layout::heatmap_axis_ticks;
use crate::rendering::rgb::render_rgb_with_limits;
use crate::rendering::textures::{upload_rgba_texture, RegisteredTexture, RgbaTextureUpload};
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
pub(crate) enum FigureConsumerRequest {
    Scalar2d(Scalar2dFigureRequest),
    Rgb(RgbFigureRequest),
    ValueComparison(ValueComparisonFigureRequest),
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

pub(crate) enum PreparedFigure {
    Scalar2d(PreparedScalar2dFigure),
    Rgb(PreparedRgbFigure),
    ValueComparison(PreparedValueComparisonFigure),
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
    let layout = ImageFigureLayout::for_ui(ui, false);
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
    let layout = ImageFigureLayout::for_ui(ui, false);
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
    let layout = ImageFigureLayout::for_ui(ui, false);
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
    let value_units =
        comparison_result_unit(&figure.left_label, &figure.right_label, operation, settings)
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
    cancelled: &dyn Fn() -> bool,
    deadline: Option<Instant>,
) -> Result<RenderedFigure, String> {
    check_figure_cancel(cancelled)?;
    check_figure_deadline(deadline, "Figure rendering timed out")?;
    let rgb_raster = match prepared {
        PreparedFigure::Rgb(figure) => Some(render_rgb_pixels(figure, settings, cancelled)?),
        PreparedFigure::Scalar2d(_) | PreparedFigure::ValueComparison(_) => None,
    };
    let mut texture = None;
    let mut insets = [0.0; 2];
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

fn check_figure_cancel(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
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
    cancelled: &dyn Fn() -> bool,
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

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::{TempWorkspace, ValueEncoding};
    use hdf5_metno::{types::VarLenUnicode, File as Hdf5File};
    use std::{collections::HashSet, str::FromStr};

    struct ConsumerFixture {
        _workspace: TempWorkspace,
        files: Vec<File>,
        paths: Vec<PathBuf>,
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
                }
                paths.push(path);
            }
            Self {
                _workspace: workspace,
                files: paths.iter().map(|path| File::open(path).unwrap()).collect(),
                paths,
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
    }

    #[test]
    fn cancelled_preparation_does_not_read_a_figure() {
        let fixture = ConsumerFixture::new();
        let request = FigureConsumerRequest::Scalar2d(fixture.scalar_request());
        assert!(prepare_figure(&request, &fixture.files, &|| true).is_err());
    }

    #[test]
    fn offscreen_consumer_renders_scalar_rgb_and_comparison_without_a_desktop_window() {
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
        settings.rgb.stretch = fixture.rgb_request().rgb.display.stretch;
        settings.rgb.fixed_lower = 0.0;
        settings.rgb.fixed_upper = 1.0;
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
