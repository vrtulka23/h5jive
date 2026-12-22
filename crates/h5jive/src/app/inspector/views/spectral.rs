use super::super::*;
use super::slice2d::heatmap_view_resolution;
use crate::app::view_gpu::{ViewGpu, ViewTexture};
use crate::rendering::{
    rgb::render_rgb_with_limits,
    textures::{upload_rgba_texture, RegisteredTexture, RgbaTextureUpload},
};
use dear_app::imgui::MouseButton;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct RgbKey {
    selection: Selection,
    version: DatasetVersion,
    bounds: [usize; 4],
    grid: [usize; 2],
    display: RgbDisplayPreference,
    fill: [u32; 4],
}
pub(in crate::app) struct RgbImage {
    samples: RgbSamples,
    rgba: Vec<u8>,
}
pub(in crate::app) struct SpectralState {
    pub(in crate::app) job: BackgroundJob<RgbKey, RgbImage>,
    cache: Option<(RgbKey, Result<RgbImage, String>)>,
    texture: Option<(RgbKey, RegisteredTexture<ViewTexture>)>,
    bounds: Option<[usize; 4]>,
    view_limits: Option<[f64; 4]>,
    nav_override: Option<[f64; 4]>,
    navigation_at: Option<Instant>,
    plot_insets: Option<[f32; 2]>,
    image_rect: [f32; 4],
    zoom_nav_rect: Option<[f32; 4]>,
    dimension_limit: usize,
}
impl SpectralState {
    pub(in crate::app) fn new(_settings: &Settings) -> Self {
        Self {
            job: BackgroundJob::default(),
            cache: None,
            texture: None,
            bounds: None,
            view_limits: None,
            nav_override: None,
            navigation_at: None,
            plot_insets: None,
            image_rect: [0.0; 4],
            zoom_nav_rect: None,
            dimension_limit: 8192,
        }
    }
    pub(in crate::app) fn invalidate(&mut self) {
        self.job.reset();
        self.cache = None;
        self.texture = None;
        self.bounds = None;
        self.reset_navigation();
        self.plot_insets = None;
        self.image_rect = [0.0; 4];
        self.zoom_nav_rect = None;
    }
    pub(in crate::app) fn note_navigation(&mut self) {
        self.navigation_at = Some(Instant::now());
        self.job.reset();
    }
    pub(in crate::app) fn reset_navigation(&mut self) {
        self.view_limits = None;
        self.nav_override = None;
        self.navigation_at = None;
    }
    pub(in crate::app) fn navigation_at(&self) -> Option<Instant> {
        self.navigation_at
    }

    pub(in crate::app) fn has_ready_image(&self) -> bool {
        self.cache.as_ref().is_some_and(|(_, image)| image.is_ok())
    }

    #[cfg(test)]
    pub(in crate::app) fn set_ready_image_for_test(&mut self, ready: bool) {
        self.cache = ready.then(|| {
            (
                RgbKey {
                    selection: Selection {
                        file: 0,
                        path: String::new(),
                    },
                    version: DatasetVersion::default(),
                    bounds: [0, 1, 0, 1],
                    grid: [1, 1],
                    display: RgbDisplayPreference {
                        stretch: RgbStretchPreference::SharedPercentile,
                        lower_percentile: 2.0,
                        upper_percentile: 98.0,
                        fixed_lower: 0.0,
                        fixed_upper: 1.0,
                        transfer: RgbTransfer::Srgb,
                        gamma: 2.2,
                    },
                    fill: [0; 4],
                },
                Ok(RgbImage {
                    samples: crate::core::RgbSamples {
                        bounds: [0, 1, 0, 1],
                        grid: [1, 1],
                        values: vec![[0.0; 3]],
                        missing: vec![false],
                    },
                    rgba: vec![0, 0, 0, 255],
                }),
            )
        });
    }
}
impl App {
    pub(in crate::app) fn poll_rgb_raster(&mut self, gpu: &mut impl ViewGpu) {
        self.pane.spectral.dimension_limit =
            gpu.device().limits().max_texture_dimension_2d as usize;
        if let Some((key, result)) = self
            .pane
            .spectral
            .job
            .poll("RGB worker stopped unexpectedly")
        {
            if let Err(error) = &result {
                self.show_notice(NoticeKind::Error, format!("Could not render RGB: {error}"));
            }
            self.pane.spectral.cache = Some((key, result));
        }
        let needs_upload = self
            .pane
            .spectral
            .cache
            .as_ref()
            .is_some_and(|(key, value)| {
                value.is_ok()
                    && self
                        .pane
                        .spectral
                        .texture
                        .as_ref()
                        .is_none_or(|(cached, t)| {
                            cached != key || t.generation() != gpu.generation()
                        })
            });
        if needs_upload {
            let (key, result) = self.pane.spectral.cache.as_ref().unwrap();
            let image = result.as_ref().unwrap();
            let uploaded = upload_rgba_texture(
                gpu,
                RgbaTextureUpload {
                    label: "Virtual RGB",
                    width: image.samples.grid[1] as u32,
                    height: image.samples.grid[0] as u32,
                    rgba: &image.rgba,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                },
            );
            match uploaded {
                Ok(texture) => self.pane.spectral.texture = Some((key.clone(), texture)),
                Err(error) => {
                    let key = key.clone();
                    let message = format!("Could not upload RGB texture: {error:?}");
                    self.pane.spectral.cache = Some((key, Err(message.clone())));
                    self.show_notice(NoticeKind::Error, message);
                }
            }
        }
    }

    pub(in crate::app) fn draw_rgb_view(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        selection: &Selection,
        shape: &[usize],
    ) {
        let (rows, columns) = (shape[1], shape[2]);
        let slice_ceiling = self.settings.slice_max_cells_limit;
        let adaptive_budget = self.settings.heatmap_max_cells.min(slice_ceiling);
        let resolution_mode = self.pane.heatmap.resolution.mode;
        let preferred_percent = self.pane.heatmap.resolution.percent;
        let captured = resolution_captures_pointer(ui, &self.pane.heatmap.resolution)
            || self.pane.spectrum.captures_pointer(ui);
        let available = ui.content_region_avail();
        let legend_width = plot_value_panel_width(ui);
        let plot_width = (available[0] - legend_width - PANEL_GAP).max(1.0);
        if plot_width < 180.0 || available[1] < 150.0 {
            self.pane.hover_tip.reset();
            self.pane.spectral.zoom_nav_rect = None;
            empty_state(
                ui,
                &self.settings.palette,
                "Enlarge the plot panel to show the RGB composite.",
            );
            return;
        }
        let image_aspect = columns as f32 / rows.max(1) as f32;
        let origin = ui.cursor_screen_pos();
        let figure_panel_bounds = [
            origin[0],
            origin[1],
            origin[0] + plot_width,
            origin[1] + available[1],
        ];
        let spectrum_rail =
            super::spectrum::SpectrumRailLayout::beside(origin, plot_width, legend_width, true);
        let spectrum_badge = spectrum_rail.badge_rect();
        let figure_rect = aspect_fitted_plot_rect(
            origin,
            [plot_width, available[1]],
            image_aspect,
            self.pane.spectral.plot_insets.unwrap_or([0.0; 2]),
        );
        let size = [figure_rect[2], figure_rect[3]];
        ui.set_cursor_screen_pos([figure_rect[0], figure_rect[1]]);
        self.pane.figure_rect = figure_rect;
        let reset = self.pane.spectral.bounds.is_none();
        let nav_override = self.pane.spectral.nav_override.take();
        let full_limits = [0.0, columns as f64, 0.0, rows as f64];
        let mut visible = self.pane.spectral.bounds.unwrap_or([0, rows, 0, columns]);
        let requested_bounds = visible;
        let idle_plot_bg = self.settings.palette.background;
        let axis_hover = self.settings.palette.view_selected;
        let x_name = axis_name(&self.pane.axis_names, 2);
        let y_name = axis_name(&self.pane.axis_names, 1);
        let x_inverted = self
            .coordinate_axes_for(selection)
            .is_some_and(|axes| coordinate_is_descending(axes.get(2)));
        let x_indices = heatmap_axis_ticks(visible[2], visible[3], 6);
        let y_indices = heatmap_axis_ticks(visible[0], visible[1], 6);
        let x_positions = x_indices
            .iter()
            .map(|&index| index as f64 + 0.5)
            .collect::<Vec<_>>();
        let y_positions = y_indices
            .iter()
            .map(|&index| index as f64 + 0.5)
            .collect::<Vec<_>>();
        let x_labels = x_indices
            .iter()
            .map(|&index| {
                let label = self.coordinate_label(selection, 2, index);
                AxisTickLabel::new(index, &label).centered(ui)
            })
            .collect::<Vec<_>>();
        let y_labels = y_indices
            .iter()
            .map(|&index| {
                let label = self.coordinate_label(selection, 1, index);
                AxisTickLabel::new(index, &label).centered(ui)
            })
            .collect::<Vec<_>>();
        let x_edge_slot = edge_x_tick_slot(x_labels.len(), x_inverted);
        let x_edge_label = x_edge_slot.map(|slot| x_labels[slot].clone());
        let mut x_label_refs = x_labels.iter().map(String::as_str).collect::<Vec<_>>();
        if let Some(slot) = x_edge_slot {
            x_label_refs[slot] = " ";
        }
        let y_label_refs = y_labels.iter().map(String::as_str).collect::<Vec<_>>();
        let mut hover = None;
        let mut hovered = false;
        let mut reset_requested = false;
        let mut figure_bounds: Option<([f32; 2], [f32; 2])> = None;
        let mut plot_extent: Option<[f32; 2]> = None;
        let mut plot_limits: Option<[f64; 4]> = None;
        let mut edge_x_geometry: Option<(f32, f32, f32, f32)> = None;
        let x_flags = plot_axis_flags(x_inverted, captured);
        let y_flags = plot_axis_flags(self.settings.heatmap_invert_row_axis, captured);
        let _ = with_plot_axis_style(plot_ui, idle_plot_bg, axis_hover, || {
            plot_ui.with_plot_setup(
                "RGB composite##virtual_rgb",
                size,
                |setup| {
                    setup.setup_axes(Some(&x_name), Some(&y_name), x_flags, y_flags);
                    setup.setup_axis_limits_constraints(Axis::X1, 0.0, columns as f64);
                    setup.setup_axis_limits_constraints(Axis::Y1, 0.0, rows as f64);
                    setup.setup_axis_zoom_constraints(Axis::X1, 1.0, columns as f64);
                    setup.setup_axis_zoom_constraints(Axis::Y1, 1.0, rows as f64);
                    setup.setup_x_axis_ticks_positions(
                        XAxis::X1,
                        &x_positions,
                        Some(&x_label_refs),
                        false,
                    );
                    setup.setup_y_axis_ticks_positions(
                        YAxis::Y1,
                        &y_positions,
                        Some(&y_label_refs),
                        false,
                    );
                    if let Some(limits) = nav_override {
                        setup.setup_axes_limits(
                            limits[0],
                            limits[1],
                            limits[2],
                            limits[3],
                            PlotCond::Always,
                        );
                    } else if reset {
                        setup.setup_axes_limits(
                            requested_bounds[2] as f64,
                            requested_bounds[3] as f64,
                            requested_bounds[0] as f64,
                            requested_bounds[1] as f64,
                            PlotCond::Always,
                        );
                    }
                },
                |plot| {
                    hovered = !captured && plot.is_plot_hovered();
                    reset_requested = hovered && ui.is_mouse_double_clicked(MouseButton::Left);
                    let limits = plot.plot_limits_axes(XAxis::X1, YAxis::Y1);
                    let raw_limits = [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max];
                    let navigated = self.pane.spectral.view_limits.is_some_and(|previous| {
                        previous
                            .iter()
                            .zip(raw_limits)
                            .any(|(&old, new)| (old - new).abs() > 1e-6)
                    });
                    if navigated {
                        self.pane.spectral.note_navigation();
                    }
                    let current_limits = heatmap_zoom_limits(raw_limits, full_limits, 1.0);
                    if current_limits
                        .iter()
                        .zip(raw_limits)
                        .any(|(&clamped, raw)| (clamped - raw).abs() > 1e-6)
                    {
                        self.pane.spectral.nav_override = Some(current_limits);
                    }
                    self.pane.spectral.view_limits = Some(current_limits);
                    plot_limits = Some(current_limits);
                    visible = heatmap_visible_bounds(rows, columns, current_limits);
                    let project =
                        |x, y| plot.plot_to_pixels_axes(ImPlotPoint { x, y }, XAxis::X1, YAxis::Y1);
                    let a = project(current_limits[0], current_limits[2]);
                    let b = project(current_limits[1], current_limits[3]);
                    let figure_min = [a[0].min(b[0]), a[1].min(b[1])];
                    let figure_max = [a[0].max(b[0]), a[1].max(b[1])];
                    figure_bounds = Some((figure_min, figure_max));
                    let x0 = project(current_limits[0], current_limits[2]);
                    let x1 = project(current_limits[1], current_limits[2]);
                    let y1 = project(current_limits[0], current_limits[3]);
                    let x_axis = super::spectrum::SpectrumImageAxis::new(
                        current_limits[0],
                        x0[0],
                        current_limits[1],
                        x1[0],
                    );
                    let y_axis = super::spectrum::SpectrumImageAxis::new(
                        current_limits[2],
                        x0[1],
                        current_limits[3],
                        y1[1],
                    );
                    if let (Some(x), Some(y)) = (x_axis, y_axis) {
                        self.pane.spectrum.canvas = Some(super::spectrum::SpectrumCanvas::image(
                            [figure_min[0], figure_min[1], figure_max[0], figure_max[1]],
                            figure_panel_bounds,
                            spectrum_badge,
                            x,
                            y,
                            1,
                            [rows, columns],
                        ));
                    }
                    self.pane.spectral.image_rect = [
                        figure_min[0],
                        figure_min[1],
                        figure_max[0] - figure_min[0],
                        figure_max[1] - figure_min[1],
                    ];
                    let plot_pos = plot.plot_pos();
                    let plot_size = plot.plot_size();
                    plot_extent = Some(plot_size);
                    self.pane.spectral.plot_insets = Some([
                        (size[0] - plot_size[0]).max(0.0),
                        (size[1] - plot_size[1]).max(0.0),
                    ]);
                    edge_x_geometry = x_edge_slot.map(|slot| {
                        let tick_x = project(x_positions[slot], 0.0)[0];
                        (
                            tick_x,
                            plot_pos[0],
                            plot_pos[0] + plot_size[0],
                            plot_pos[1] + plot_size[1],
                        )
                    });
                    let draw = ui.get_window_draw_list();
                    let _clip = draw.push_clip_rect(
                        [a[0].min(b[0]), a[1].min(b[1])],
                        [a[0].max(b[0]), a[1].max(b[1])],
                        true,
                    );
                    if let Some((key, texture)) = &self.pane.spectral.texture {
                        if key.selection == *selection
                            && key.version == self.dataset_version(selection.file)
                        {
                            let [r0, r1, c0, c1] = key.bounds;
                            let (first, last, uv0, uv1) = if self.settings.heatmap_invert_row_axis {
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
                            draw.add_image(texture.id(), first, last, uv0, uv1, [1.0; 4]);
                        }
                    }
                    if hovered {
                        if let Some((key, Ok(image))) = &self.pane.spectral.cache {
                            if key.selection == *selection
                                && key.version == self.dataset_version(selection.file)
                            {
                                let mouse = plot.plot_mouse_position_axes(XAxis::X1, YAxis::Y1);
                                let samples = &image.samples;
                                let [r0, r1, c0, c1] = samples.bounds;
                                if mouse.x >= c0 as f64
                                    && mouse.x < c1 as f64
                                    && mouse.y >= r0 as f64
                                    && mouse.y < r1 as f64
                                {
                                    let row = (((mouse.y - r0 as f64) / (r1 - r0) as f64)
                                        * samples.grid[0] as f64)
                                        as usize;
                                    let col = (((mouse.x - c0 as f64) / (c1 - c0) as f64)
                                        * samples.grid[1] as f64)
                                        as usize;
                                    let i = row.min(samples.grid[0] - 1) * samples.grid[1]
                                        + col.min(samples.grid[1] - 1);
                                    let values = samples.values[i];
                                    let special = samples.missing[i].then(|| {
                                        SpecialValue::from_value(values[0], None)
                                            .unwrap_or(SpecialValue::Fill)
                                    });
                                    let text = special.map_or_else(
                                        || {
                                            format!(
                                                "R {}, G {}, B {}",
                                                format_value(
                                                    values[0],
                                                    self.settings.display_decimals
                                                ),
                                                format_value(
                                                    values[1],
                                                    self.settings.display_decimals
                                                ),
                                                format_value(
                                                    values[2],
                                                    self.settings.display_decimals
                                                )
                                            )
                                        },
                                        |special| special.label().to_owned(),
                                    );
                                    hover = Some(
                                        HoverValueTooltip::new(
                                            "Sampled RGB pixel",
                                            &text,
                                            special,
                                            self.value_units().as_deref(),
                                        )
                                        .position(
                                            "Line",
                                            &(r0 + overview_sample_index(
                                                row,
                                                r1 - r0,
                                                samples.grid[0],
                                            ))
                                            .to_string(),
                                        )
                                        .position(
                                            "Sample",
                                            &(c0 + overview_sample_index(
                                                col,
                                                c1 - c0,
                                                samples.grid[1],
                                            ))
                                            .to_string(),
                                        )
                                        .render(),
                                    );
                                }
                            }
                        }
                    }
                },
            )
        });
        if let (Some((tick_x, plot_left, plot_right, plot_bottom)), Some(label)) =
            (edge_x_geometry, x_edge_label.as_ref())
        {
            if tick_x >= plot_left - 1.0 && tick_x <= plot_right + 1.0 {
                let label_width = ui.calc_text_size(label)[0];
                let x = clamped_tick_label_x(tick_x, label_width, plot_left, plot_right);
                ui.get_window_draw_list().add_text(
                    [x, plot_bottom + 5.0],
                    self.settings.palette.text,
                    label,
                );
            }
        }
        show_hover_tip(
            &mut self.pane.hover_tip,
            ui,
            hovered,
            hover.as_deref(),
            self.settings.hover_tooltip_delay,
        );
        let exporting = self.session.pending_export.is_some();
        let nav_origin = spectrum_rail.navigation_origin();
        self.pane.spectral.zoom_nav_rect = None;
        if let Some(limits) = plot_limits.or(self.pane.spectral.view_limits) {
            let zoom = if !exporting {
                let x_span = (limits[1] - limits[0]).max(1.0);
                let y_span = (limits[3] - limits[2]).max(1.0);
                ((columns as f64 / x_span) * (rows as f64 / y_span)).sqrt() as f32
            } else {
                1.0
            };
            if !exporting {
                let nav = draw_plot_navigation(
                    ui,
                    "rgb",
                    nav_origin,
                    legend_width,
                    zoom,
                    self.settings.tutorial_tips,
                    None,
                );
                self.pane.spectral.zoom_nav_rect = Some([
                    nav_origin[0],
                    nav_origin[1],
                    legend_width,
                    2.0 * PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP,
                ]);
                let next = match nav {
                    PlotNavAction::Reset => Some(full_limits),
                    PlotNavAction::ZoomOut => Some(heatmap_zoom_limits(limits, full_limits, 0.8)),
                    PlotNavAction::ZoomIn => Some(heatmap_zoom_limits(limits, full_limits, 1.25)),
                    PlotNavAction::None | PlotNavAction::Center => None,
                };
                if let Some(next) = next {
                    self.pane.spectral.nav_override = Some(next);
                }
            }
        }
        self.pane.spectral.bounds = if reset_requested { None } else { Some(visible) };
        if visible[0] >= visible[1] || visible[2] >= visible[3] {
            return;
        }
        let visible_count = (visible[1] - visible[0]).saturating_mul(visible[3] - visible[2]);
        let (resolution_limit, view_budget) = heatmap_view_resolution(
            resolution_mode,
            visible_count,
            adaptive_budget,
            preferred_percent,
            slice_ceiling,
        );
        let plot_size =
            plot_extent.unwrap_or([(size[0] - 75.0).max(1.0), (size[1] - 55.0).max(1.0)]);
        let grid = heatmap_sample_grid(
            resolution_mode,
            visible[1] - visible[0],
            visible[3] - visible[2],
            plot_size,
            self.settings.heatmap_cell_size,
            view_budget,
        )
        .map(|d| d.min(self.pane.spectral.dimension_limit));
        let fill = if self.settings.spectral.show_missing {
            self.settings.data_colors().fill
        } else {
            [0.0; 4]
        };
        let key = RgbKey {
            selection: selection.clone(),
            version: self.dataset_version(selection.file),
            bounds: visible,
            grid,
            display: self.settings.spectral.rgb_display(),
            fill: fill.map(f32::to_bits),
        };
        let (status, detail) = match self.pane.spectral.cache.as_ref() {
            Some((cached, Ok(image))) if cached == &key => {
                if image.samples.grid == [visible[1] - visible[0], visible[3] - visible[2]] {
                    (
                        "Native",
                        format!(
                            "{} × {} cells",
                            visible[3] - visible[2],
                            visible[1] - visible[0]
                        ),
                    )
                } else {
                    (
                        "Overview",
                        format!(
                            "{} × {} samples",
                            image.samples.grid[1], image.samples.grid[0]
                        ),
                    )
                }
            }
            Some((cached, Err(_))) if cached == &key => ("Failed", "RGB samples".to_owned()),
            _ if grid[0] == 0 || grid[1] == 0 => ("Loading", "RGB samples".to_owned()),
            _ => ("Loading", format!("{} × {} samples", grid[1], grid[0])),
        };
        if let Some((figure_min, figure_max)) = figure_bounds {
            draw_resolution_control(
                ui,
                &ui.get_window_draw_list(),
                &self.settings.palette,
                figure_min,
                figure_max,
                status,
                &detail,
                resolution_limit,
                &mut self.pane.heatmap.resolution,
                self.settings.tutorial_tips,
                "rgb",
                exporting,
            );
            ui.dummy([0.0, 0.0]);
        }
        if self
            .pane
            .spectral
            .cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
            || self.pane.spectral.job.key() == Some(&key)
            || self.pane.spectral.job.is_cancelled_for(&key)
        {
            return;
        }
        if !Self::refinement_settled(self.pane.spectral.navigation_at()) {
            return;
        }
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let preference = self.settings.spectral.rgb_display();
        let stretch_budget = self.settings.spectral.stretch_sample_values;
        let stretch_key = RgbStretchSampleKey {
            file: selection.file,
            version: self.dataset_version(selection.file),
            path: path.clone(),
            max_cells: stretch_budget,
        };
        let stretch_cache = self.dataset.rgb_stretch_cache.clone();
        self.pane.spectral.job.start(key, move |cancelled| {
            if cancelled() {
                return Err("RGB loading cancelled".into());
            }
            let file = open_dataset_reader(&file_path)?;
            let display = resolve_rgb_display(&file, &path, preference);
            let samples = load_rgb_samples(&file, &path, visible, grid, view_budget, cancelled)?;
            if display.stretch != RgbStretch::Fixed
                && visible == [0, rows, 0, columns]
                && grid == fixed_sample_grid(rows, columns, stretch_budget)
            {
                stretch_cache.insert(stretch_key.clone(), Arc::new(samples.clone()));
            }
            let limits =
                rgb_stretch_limits(&file, display, stretch_key, &stretch_cache, cancelled)?;
            let rgba = render_rgb_with_limits(&samples, display, limits, fill, cancelled)?;
            Ok(RgbImage { samples, rgba })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::DerivedSemantics;

    #[test]
    fn virtual_rgb_tree_selection_loads_bounded_pixels_and_hides_missing_by_default() {
        let dir = std::env::temp_dir().join(format!("h5jive-rgb-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scene.bsq");
        std::fs::write(dir.join("scene.hdr"),"ENVI\nsamples = 2\nlines = 2\nbands = 5\ndata type = 4\ndata ignore value = 3\nwavelength = {479, 569, 658, 700, 847}\nwavelength units = nm\n").unwrap();
        std::fs::write(
            &path,
            (0..20)
                .map(|value| if value == 0 { f32::NAN } else { value as f32 })
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let mut settings = Settings::for_screenshot("").unwrap();
        assert_eq!(
            settings
                .spectral
                .rgb_presets
                .iter()
                .map(h5jive_data::RgbPreset::label)
                .collect::<Vec<_>>(),
            [
                "True Color",
                "False Color Vegetation",
                "Agriculture",
                "SWIR Geology",
                "Moisture False Color"
            ]
        );
        assert_eq!(
            (settings.spectral.lower, settings.spectral.upper),
            (2.0, 98.0)
        );
        settings.heatmap_max_cells = 2;
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.spectral.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.label() == "True Color [2, 1, 0]")
            .unwrap();
        assert_eq!(rgb.operation_id(), "rgb_named");
        assert_eq!(
            rgb.arguments()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["True Color", "2", "1", "0"]
        );
        assert_eq!(rgb.semantics(), Some(DerivedSemantics::Rgb));
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(
                vec![file],
                &[(path.clone(), None)],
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
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_context = PlotContext::create(&context);
        for _ in 0..200 {
            let ui = context.frame();
            let plot = plot_context.get_plot_ui(ui);
            ui.window("Virtual RGB test")
                .size([1100.0, 800.0], Condition::Always)
                .build(|| app.draw_data_view(ui, &plot, &plot_context));
            context.end_frame();
            if let Some((key, result)) = app.pane.spectral.job.poll("RGB test worker stopped") {
                app.pane.spectral.cache = Some((key, result));
            }
            if app.pane.spectral.cache.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let (_, result) = app
            .pane
            .spectral
            .cache
            .as_ref()
            .expect("RGB worker completed");
        let image = result.as_ref().unwrap();
        assert!(image.samples.values.len() <= 2);
        assert_eq!(image.rgba.len(), image.samples.values.len() * 4);
        assert!(!app.settings.spectral.show_missing);
        app.settings.heatmap_max_cells = 4;
        app.pane.spectral.invalidate();
        let mut hidden_pixels = None;
        let mut previous_key = None;
        for show_missing in [false, true, false] {
            app.settings.spectral.show_missing = show_missing;
            let fill = if show_missing {
                app.settings.data_colors().fill
            } else {
                [0.0; 4]
            };
            let fill_bytes = fill.map(|v| (v * 255.0).round() as u8);
            let mut completed = false;
            for _ in 0..200 {
                draw_rgb_test_frame(&mut app, &mut context, &plot_context);
                if let Some((key, result)) =
                    app.pane.spectral.job.poll("RGB fill test worker stopped")
                {
                    app.pane.spectral.cache = Some((key, result));
                }
                if app.pane.spectral.cache.as_ref().is_some_and(|(key, _)| {
                    key.grid == [2, 2] && key.fill == fill.map(f32::to_bits)
                }) {
                    completed = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(
                completed,
                "RGB missing-pixel visibility update completed: cached {:?}, running {:?}",
                app.pane.spectral.cache.as_ref().map(|(key, _)| key),
                app.pane.spectral.job.key(),
            );
            let (key, result) = app.pane.spectral.cache.as_ref().unwrap();
            if let Some(previous_key) = previous_key.replace(key.clone()) {
                assert_ne!(
                    previous_key, *key,
                    "Fill changes must invalidate the raster cache"
                );
            }
            let image = result.as_ref().unwrap();
            assert_eq!(image.samples.missing, [true, false, false, true]);
            assert_eq!(
                &image.rgba[..4],
                &fill_bytes,
                "NaN pixels follow visibility"
            );
            assert_eq!(&image.rgba[12..16], &fill_bytes);
            if let Some(hidden) = &hidden_pixels {
                assert_eq!(
                    &image.rgba[4..12],
                    hidden,
                    "Fill visibility must preserve valid RGB pixels"
                );
            } else {
                hidden_pixels = Some(image.rgba[4..12].to_vec());
            }
        }
        let key = app.pane.spectral.cache.as_ref().unwrap().0.clone();
        app.pane
            .spectral
            .job
            .start(key, |_| Err("cancelled test job".into()));
        app.switch_view(ViewMode::Data);
        assert!(!app.pane.spectral.job.is_busy());
        app.clear_selected_dataset_views();
        assert!(app.pane.spectral.cache.is_none());
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn draw_rgb_test_frame(
        app: &mut App,
        context: &mut dear_app::imgui::Context,
        plot_context: &PlotContext,
    ) -> (bool, f32) {
        let ui = context.frame();
        let plot = plot_context.get_plot_ui(ui);
        let mut captured = false;
        let mut scroll_max_y = 0.0;
        ui.window("Virtual RGB resolution test")
            .size([1100.0, 800.0], Condition::Always)
            .build(|| {
                captured = resolution_captures_pointer(ui, &app.pane.heatmap.resolution);
                app.draw_data_view(ui, &plot, plot_context);
                scroll_max_y = ui.scroll_max_y();
            });
        context.end_frame();
        (captured, scroll_max_y)
    }

    #[test]
    fn virtual_rgb_zoom_coalesces_navigation_and_reloads_after_settling() {
        let dir = std::env::temp_dir().join(format!(
            "h5jive-rgb-zoom-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scene.bsq");
        let (rows, columns, bands) = (40, 100, 5);
        std::fs::write(
            dir.join("scene.hdr"),
            "ENVI\nsamples = 100\nlines = 40\nbands = 5\ndata type = 1\nwavelength = {479, 569, 658, 700, 847}\nwavelength units = nm\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            (0..rows * columns * bands)
                .map(|index| (index % 251) as u8)
                .collect::<Vec<_>>(),
        )
        .unwrap();

        let mut settings = Settings::for_screenshot("").unwrap();
        settings.heatmap_max_cells = 65_536;
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.spectral.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.label() == "True Color [2, 1, 0]")
            .unwrap();
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(
                vec![file],
                &[(path.clone(), None)],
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
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_context = PlotContext::create(&context);

        let mut initial_key = None;
        for _ in 0..500 {
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
            if let Some((key, result)) = app.pane.spectral.job.poll("RGB zoom test worker stopped")
            {
                app.pane.spectral.cache = Some((key.clone(), result));
                if key.grid == [rows, columns] {
                    initial_key = Some(key);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let initial_key = initial_key.expect("initial RGB load did not complete");
        assert_eq!(initial_key.bounds, [0, rows, 0, columns]);

        let [image_x, image_y, image_width, image_height] = app.pane.spectral.image_rect;
        let center = [image_x + image_width * 0.5, image_y + image_height * 0.5];
        context.io_mut().add_mouse_pos_event(center);
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);

        for _ in 0..4 {
            context.io_mut().add_mouse_pos_event(center);
            context.io_mut().add_mouse_wheel_event([0.0, -4.0]);
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        }
        assert_eq!(
            app.pane
                .spectral
                .view_limits
                .expect("initial RGB view limits are captured"),
            [0.0, columns as f64, 0.0, rows as f64],
            "RGB wheel zoom-out must clamp to the full dataset extent"
        );

        let nav = app
            .pane
            .spectral
            .zoom_nav_rect
            .expect("RGB zoom navigation rect is recorded");
        assert!(
            nav[0] > image_x + image_width,
            "zoom buttons should sit to the right of the RGB figure"
        );
        let button_y = nav[1] + PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP + PLOT_BUTTON_HEIGHT * 0.5;
        let zoom_in = [nav[0] + nav[2] - 8.0, button_y];
        let zoom_out = [nav[0] + 8.0, button_y];
        let click = |app: &mut App, context: &mut dear_app::imgui::Context, point: [f32; 2]| {
            context.io_mut().add_mouse_pos_event(point);
            draw_rgb_test_frame(app, context, &plot_context);
            context
                .io_mut()
                .add_mouse_button_event(MouseButton::Left, true);
            draw_rgb_test_frame(app, context, &plot_context);
            context
                .io_mut()
                .add_mouse_button_event(MouseButton::Left, false);
            draw_rgb_test_frame(app, context, &plot_context);
            draw_rgb_test_frame(app, context, &plot_context);
        };
        click(&mut app, &mut context, zoom_in);
        let zoomed_limits = app
            .pane
            .spectral
            .view_limits
            .expect("RGB view limits after the zoom-in button");
        assert!(
            zoomed_limits[1] - zoomed_limits[0] < columns as f64,
            "the RGB zoom-in button should narrow the visible extent"
        );
        click(&mut app, &mut context, zoom_out);
        click(&mut app, &mut context, zoom_out);
        assert_eq!(
            app.pane
                .spectral
                .view_limits
                .expect("RGB view limits after the zoom-out buttons"),
            [0.0, columns as f64, 0.0, rows as f64],
            "RGB zoom-out buttons must stop at the full dataset extent"
        );

        for wheel in [2.0, 2.0, -1.0, 2.0, 2.0, -1.0, 2.0, 2.0] {
            context.io_mut().add_mouse_pos_event(center);
            context.io_mut().add_mouse_wheel_event([0.0, wheel]);
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        }
        let zoomed_bounds = app
            .pane
            .spectral
            .bounds
            .expect("zoomed RGB bounds are retained");
        assert_ne!(zoomed_bounds, initial_key.bounds);

        for _ in 0..12 {
            context.io_mut().add_mouse_pos_event(center);
            context.io_mut().add_mouse_wheel_event([0.0, -4.0]);
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        }
        assert_eq!(
            app.pane
                .spectral
                .view_limits
                .expect("RGB view limits are captured"),
            [0.0, columns as f64, 0.0, rows as f64],
            "RGB wheel zoom-out must stop at the full dataset extent"
        );
        for wheel in [2.0, 2.0] {
            context.io_mut().add_mouse_pos_event(center);
            context.io_mut().add_mouse_wheel_event([0.0, wheel]);
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        }
        let zoomed_bounds = app
            .pane
            .spectral
            .bounds
            .expect("zoomed RGB bounds are retained after further zooming");
        assert_ne!(zoomed_bounds, initial_key.bounds);
        assert!(
            app.pane.spectral.navigation_at().is_some(),
            "zooming should arm the RGB navigation deadline"
        );
        assert!(
            app.pane.spectral.job.key().is_none(),
            "RGB reload must wait until navigation settles"
        );

        std::thread::sleep(REFINEMENT_IDLE + Duration::from_millis(30));
        context.io_mut().add_mouse_wheel_event([0.0, 0.0]);
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        let reload_key = app
            .pane
            .spectral
            .job
            .key()
            .expect("settled zoom starts one RGB reload")
            .clone();
        assert_eq!(reload_key.bounds, zoomed_bounds);
        assert_ne!(reload_key.bounds, initial_key.bounds);

        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn virtual_rgb_zoom_keeps_whole_dataset_stretch_limits() {
        let dir = std::env::temp_dir().join(format!(
            "h5jive-rgb-stable-stretch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scene.bsq");
        let (rows, columns, bands) = (20, 40, 3);
        std::fs::write(
            dir.join("scene.hdr"),
            "ENVI\nsamples = 40\nlines = 20\nbands = 3\ndata type = 4\nwavelength = {665, 560, 490}\nwavelength units = nm\n",
        )
        .unwrap();
        let mut values = Vec::with_capacity(rows * columns * bands);
        for _band in 0..bands {
            for _row in 0..rows {
                for column in 0..columns {
                    values.push(if column < columns / 2 {
                        10.0_f32
                    } else {
                        200.0_f32
                    });
                }
            }
        }
        std::fs::write(
            &path,
            values
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();

        let mut settings = Settings::for_screenshot("").unwrap();
        settings.heatmap_max_cells = 65_536;
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.spectral.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.label().starts_with("True Color"))
            .unwrap();
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(
                vec![file],
                &[(path.clone(), None)],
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
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_context = PlotContext::create(&context);

        let mut initial_key = None;
        for _ in 0..500 {
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
            if let Some((key, result)) = app
                .pane
                .spectral
                .job
                .poll("RGB stable stretch worker stopped")
            {
                app.pane.spectral.cache = Some((key.clone(), result));
                if key.bounds == [0, rows, 0, columns] {
                    initial_key = Some(key);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let initial_key = initial_key.expect("initial RGB load did not complete");
        assert_eq!(initial_key.bounds, [0, rows, 0, columns]);
        let (_, Ok(initial)) = app.pane.spectral.cache.as_ref().unwrap() else {
            panic!("initial RGB image failed");
        };
        assert_eq!(initial.samples.grid, [rows, columns]);
        assert_eq!(
            &initial.rgba[..4],
            &[0, 0, 0, 255],
            "dark half maps to black"
        );
        let bright_index = 5 * columns + columns / 2 + 10;
        assert_eq!(
            &initial.rgba[bright_index * 4..bright_index * 4 + 4],
            &[255, 255, 255, 255],
            "bright half maps to white"
        );
        assert_eq!(app.dataset.rgb_stretch_cache.len(), 1);

        app.pane.spectral.nav_override = Some([0.0, columns as f64 / 2.0, 0.0, rows as f64]);
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        std::thread::sleep(REFINEMENT_IDLE + Duration::from_millis(30));
        context.io_mut().add_mouse_wheel_event([0.0, 0.0]);
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        let zoom_key = app
            .pane
            .spectral
            .job
            .key()
            .expect("settled zoom starts one RGB reload")
            .clone();
        assert_eq!(zoom_key.bounds, [0, rows, 0, columns / 2]);

        let mut zoomed_key = None;
        for _ in 0..500 {
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
            if let Some((key, result)) = app
                .pane
                .spectral
                .job
                .poll("RGB stable stretch worker stopped")
            {
                app.pane.spectral.cache = Some((key.clone(), result));
                if key.bounds == [0, rows, 0, columns / 2] {
                    zoomed_key = Some(key);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let zoomed_key = zoomed_key.expect("zoomed RGB load did not complete");
        let (cached_key, Ok(zoomed)) = app.pane.spectral.cache.as_ref().unwrap() else {
            panic!("zoomed RGB image failed");
        };
        assert_eq!(cached_key, &zoomed_key);
        assert_eq!(zoomed.samples.grid, [rows, columns / 2]);
        assert!(
            zoomed
                .rgba
                .chunks_exact(4)
                .all(|pixel| pixel == [0, 0, 0, 255]),
            "zooming into the dark half must keep the whole-dataset stretch instead of brightening it"
        );
        assert_eq!(app.dataset.rgb_stretch_cache.len(), 1);

        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn virtual_rgb_aspect_fit_centers_inside_available_panel() {
        let dir = std::env::temp_dir().join(format!(
            "h5jive-rgb-center-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scene.bsq");
        let (rows, columns, bands) = (10, 25, 5);
        std::fs::write(
            dir.join("scene.hdr"),
            "ENVI\nsamples = 25\nlines = 10\nbands = 5\ndata type = 1\nwavelength = {479, 569, 658, 700, 847}\nwavelength units = nm\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            (0..rows * columns * bands)
                .map(|index| (index % 251) as u8)
                .collect::<Vec<_>>(),
        )
        .unwrap();

        let mut settings = Settings::for_screenshot("").unwrap();
        settings.heatmap_max_cells = 65_536;
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.spectral.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.label() == "True Color [2, 1, 0]")
            .unwrap();
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(
                vec![file],
                &[(path.clone(), None)],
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
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1700.0, 1000.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_context = PlotContext::create(&context);
        let mut draw = |size: [f32; 2]| {
            let mut available = [0.0; 2];
            let mut origin = [0.0; 2];
            let ui = context.frame();
            let plot = plot_context.get_plot_ui(ui);
            ui.window("RGB centering test")
                .position([20.0, 30.0], Condition::Always)
                .size(size, Condition::Always)
                .build(|| {
                    origin = ui.cursor_screen_pos();
                    available = ui.content_region_avail();
                    app.draw_rgb_view(ui, &plot, &selection, &[3, rows, columns]);
                });
            context.end_frame();
            (
                origin,
                available,
                app.pane.figure_rect,
                app.pane.spectral.zoom_nav_rect,
            )
        };

        let (origin, available, figure, nav) = draw([900.0, 700.0]);
        let nav = nav.expect("RGB zoom navigation is drawn beside the figure");
        let plot_width = available[0] - nav[2] - PANEL_GAP;
        assert!(
            figure[3] < available[1] - 20.0,
            "wide image should leave vertical space"
        );
        assert!((figure[0] - (origin[0] + (plot_width - figure[2]) * 0.5)).abs() < 0.5);
        assert!((figure[1] - (origin[1] + (available[1] - figure[3]) * 0.5)).abs() < 0.5);
        assert!(figure[0] + figure[2] <= nav[0]);

        let (origin, available, figure, nav) = draw([1500.0, 500.0]);
        let nav = nav.expect("RGB zoom navigation is drawn beside the figure");
        let plot_width = available[0] - nav[2] - PANEL_GAP;
        assert!(
            figure[2] < plot_width - 20.0,
            "tall layout should leave horizontal space"
        );
        assert!((figure[0] - (origin[0] + (plot_width - figure[2]) * 0.5)).abs() < 0.5);
        assert!((figure[1] - (origin[1] + (available[1] - figure[3]) * 0.5)).abs() < 0.5);
        assert!(figure[0] + figure[2] <= nav[0]);

        for _ in 0..1000 {
            if !app.pane.spectral.job.is_busy() {
                break;
            }
            if app
                .pane
                .spectral
                .job
                .poll("RGB centering test worker stopped")
                .is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn virtual_rgb_resolution_modes_change_the_grid_and_capture_hover() {
        let dir = std::env::temp_dir().join(format!(
            "h5jive-rgb-resolution-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scene.bsq");
        let (rows, columns, bands) = (40, 100, 5);
        std::fs::write(
            dir.join("scene.hdr"),
            "ENVI\nsamples = 100\nlines = 40\nbands = 5\ndata type = 1\nwavelength = {479, 569, 658, 700, 847}\nwavelength units = nm\n",
        )
        .unwrap();
        let pixels = (0..rows * columns * bands)
            .map(|index| (index % 251) as u8)
            .collect::<Vec<_>>();
        std::fs::write(&path, pixels).unwrap();

        let mut settings = Settings::for_screenshot("").unwrap();
        settings.heatmap_max_cells = 65_536;
        settings.hover_tooltip_delay = Duration::from_secs(3600);
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.spectral.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.label() == "True Color [2, 1, 0]")
            .unwrap();
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(
                vec![file],
                &[(path.clone(), None)],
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
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_context = PlotContext::create(&context);

        let _ = draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        let (_, scroll_max_y) = draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        assert_eq!(
            scroll_max_y, 0.0,
            "the RGB view should not introduce an outer scrollbar"
        );
        let [image_x, image_y, image_width, image_height] = app.pane.spectral.image_rect;
        assert!(image_width > 0.0 && image_height > 0.0);
        let rendered_aspect = image_width / image_height;
        let expected_aspect = columns as f32 / rows as f32;
        assert!(
            (rendered_aspect - expected_aspect).abs() < 0.01,
            "RGB pixels should keep their native aspect: rendered {rendered_aspect}, expected {expected_aspect}"
        );
        let badge_rect = app
            .pane
            .heatmap
            .resolution
            .badge_rect
            .expect("resolution badge is drawn for RGB");
        let [figure_x, figure_y, figure_width, figure_height] = app.pane.figure_rect;
        assert!(image_x >= figure_x && image_y >= figure_y);
        assert!(image_x + image_width <= figure_x + figure_width);
        assert!(image_y + image_height <= figure_y + figure_height);
        assert!(badge_rect[0] >= figure_x && badge_rect[1] >= figure_y);
        assert!(badge_rect[2] <= figure_x + figure_width);
        assert!(badge_rect[3] <= figure_y + figure_height);

        let mut adaptive_key = None;
        for _ in 0..500 {
            if let Some((key, result)) = app
                .pane
                .spectral
                .job
                .poll("RGB resolution test worker stopped")
            {
                app.pane.spectral.cache = Some((key, result));
            }
            if let Some((key, result)) = app.pane.spectral.cache.as_ref() {
                assert!(
                    result.is_ok(),
                    "adaptive RGB load failed: {:?}",
                    result.as_ref().err()
                );
                adaptive_key = Some(key.clone());
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        }
        let adaptive_key = adaptive_key.expect("adaptive RGB load completed");
        assert_eq!(adaptive_key.grid, [rows, columns]);

        let [figure_x, figure_y, figure_width, figure_height] = app.pane.figure_rect;
        context.io_mut().add_mouse_pos_event([
            figure_x + figure_width * 0.5,
            figure_y + figure_height * 0.5,
        ]);
        let mut hover_armed = false;
        for _ in 0..4 {
            draw_rgb_test_frame(&mut app, &mut context, &plot_context);
            if app
                .pane
                .hover_tip
                .deadline(Duration::from_secs(3600))
                .is_some()
            {
                hover_armed = true;
                break;
            }
        }
        assert!(hover_armed, "RGB plot should arm the hover tooltip");

        context.io_mut().add_mouse_pos_event([
            (badge_rect[0] + badge_rect[2]) * 0.5,
            (badge_rect[1] + badge_rect[3]) * 0.5,
        ]);
        assert!(
            draw_rgb_test_frame(&mut app, &mut context, &plot_context).0,
            "the resolution badge should capture the pointer"
        );
        assert!(app.pane.heatmap.resolution.expanded);
        let panel_rect = app
            .pane
            .heatmap
            .resolution
            .panel_rect
            .expect("expanded resolution panel has bounds");
        assert!(
            app.pane
                .hover_tip
                .deadline(Duration::from_secs(3600))
                .is_none(),
            "pointer capture should suppress the figure hover tooltip"
        );

        context.io_mut().add_mouse_pos_event([
            (panel_rect[0] + panel_rect[2]) * 0.5,
            (panel_rect[1] + panel_rect[3]) * 0.5,
        ]);
        assert!(
            draw_rgb_test_frame(&mut app, &mut context, &plot_context).0,
            "the expanded resolution panel should capture the pointer"
        );
        assert!(app
            .pane
            .hover_tip
            .deadline(Duration::from_secs(3600))
            .is_none());

        app.pane.heatmap.resolution.mode = ResolutionMode::Fixed;
        app.pane.heatmap.resolution.percent = 10;
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        let fixed_key = app
            .pane
            .spectral
            .job
            .key()
            .expect("fixed mode starts a new RGB load")
            .clone();
        assert_ne!(fixed_key.grid, adaptive_key.grid);
        assert!(fixed_key.grid.iter().product::<usize>() <= 1000);

        for _ in 0..500 {
            if let Some((key, result)) = app
                .pane
                .spectral
                .job
                .poll("RGB resolution test worker stopped")
            {
                app.pane.spectral.cache = Some((key, result));
            }
            if app
                .pane
                .spectral
                .cache
                .as_ref()
                .is_some_and(|(key, result)| key == &fixed_key && result.is_ok())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app
            .pane
            .spectral
            .cache
            .as_ref()
            .is_some_and(|(key, result)| key == &fixed_key && result.is_ok()));

        app.pane.spectral.nav_override = Some([0.0, 50.0, 0.0, 20.0]);
        app.pane.heatmap.resolution.percent = 100;
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        std::thread::sleep(REFINEMENT_IDLE + Duration::from_millis(30));
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        let native_view_key = app
            .pane
            .spectral
            .job
            .key()
            .expect("fixed 100% starts a visible-window RGB load")
            .clone();
        assert_eq!(native_view_key.bounds, [0, 20, 0, 50]);
        assert_eq!(native_view_key.grid, [20, 50]);

        app.pane.heatmap.resolution.percent = 36;
        draw_rgb_test_frame(&mut app, &mut context, &plot_context);
        let partial_view_key = app
            .pane
            .spectral
            .job
            .key()
            .expect("fixed 36% starts a sampled visible-window RGB load")
            .clone();
        assert_eq!(partial_view_key.bounds, [0, 20, 0, 50]);
        assert_ne!(partial_view_key.grid, [20, 50]);
        assert!(partial_view_key.grid.iter().product::<usize>() <= 360);

        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
