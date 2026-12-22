use super::super::*;

mod layout;

pub(crate) use layout::*;

pub(crate) fn with_plot_axis_style<R>(
    plot_ui: &PlotUi<'_>,
    idle_plot_bg: [f32; 4],
    axis_hover: [f32; 4],
    draw: impl FnOnce() -> R,
) -> R {
    plot_ui.with_style_color(PlotColorElement::FrameBg, idle_plot_bg, || {
        plot_ui.with_style_color(PlotColorElement::AxisBg, [0.0; 4], || {
            plot_ui.with_style_color(PlotColorElement::AxisBgHovered, axis_hover, || {
                plot_ui.with_style_color(PlotColorElement::AxisBgActive, axis_hover, draw)
            })
        })
    })
}

fn overview_for_visible<'a>(
    view: &'a Option<(HeatmapOverviewKey, Result<HeatmapImage, String>)>,
    full: &'a Option<(HeatmapOverviewKey, Result<HeatmapImage, String>)>,
    selection: &Selection,
    version: DatasetVersion,
    slice: &TableSlice,
    visible: [usize; 4],
) -> Option<&'a HeatmapImage> {
    let matches = |key: &HeatmapOverviewKey| {
        key.version == version
            && key.file == selection.file
            && key.path == selection.path
            && key.slice == *slice
            && key.bounds[0] <= visible[0]
            && key.bounds[1] >= visible[1]
            && key.bounds[2] <= visible[2]
            && key.bounds[3] >= visible[3]
    };
    view.as_ref()
        .filter(|(key, _)| matches(key))
        .and_then(|(_, result)| result.as_ref().ok())
        .or_else(|| {
            full.as_ref()
                .filter(|(key, _)| matches(key))
                .and_then(|(_, result)| result.as_ref().ok())
        })
}

fn overview_plot_bounds(image: &HeatmapImage) -> [f64; 4] {
    let [r0, r1, c0, c1] = image.bounds;
    [c0 as f64, r0 as f64, c1 as f64, r1 as f64]
}

/// Pixel bounds of the visible plot area, independent of axis inversion.
fn plot_rect_corners(plot_ui: &PlotScope<'_>, limits: [f64; 4]) -> ([f32; 2], [f32; 2]) {
    let first = plot_ui.plot_to_pixels_axes(
        ImPlotPoint {
            x: limits[0],
            y: limits[3],
        },
        XAxis::X1,
        YAxis::Y1,
    );
    let second = plot_ui.plot_to_pixels_axes(
        ImPlotPoint {
            x: limits[1],
            y: limits[2],
        },
        XAxis::X1,
        YAxis::Y1,
    );
    (
        [first[0].min(second[0]), first[1].min(second[1])],
        [first[0].max(second[0]), first[1].max(second[1])],
    )
}

fn draw_native_heatmap_tile(
    ui: &Ui,
    plot_ui: &PlotScope<'_>,
    image: &HeatmapImage,
    visible: [usize; 4],
    limits: [f64; 4],
    range: (f64, f64),
    logarithmic: bool,
    visibility: ValueVisibility,
    palette: &Palette,
) {
    if !visibility.any_enabled() {
        return;
    }
    let [r0, r1, c0, c1] = image.bounds;
    let (min, max) = range;
    let label = format!("native tile {r0} {r1} {c0} {c1}");
    plot_heatmap_grid(
        plot_ui,
        &label,
        &image.plotted,
        [r1 - r0, c1 - c0],
        (min, max),
        [c0 as f64, r0 as f64, c1 as f64, r1 as f64],
        logarithmic,
    );
    let draw = ui.get_window_draw_list();
    let (clip_min, clip_max) = plot_rect_corners(plot_ui, limits);
    let _clip = draw.push_clip_rect(clip_min, clip_max, true);
    for row in r0.max(visible[0])..r1.min(visible[1]) {
        for column in c0.max(visible[2])..c1.min(visible[3]) {
            let value = image.values[(row - r0) * (c1 - c0) + column - c0];
            let special = image.special_at((row - r0) * (c1 - c0) + column - c0);
            if visibility.allows_class(value, special) && special.is_none() {
                continue;
            }
            let first = plot_ui.plot_to_pixels_axes(
                ImPlotPoint {
                    x: column as f64,
                    y: (row + 1) as f64,
                },
                XAxis::X1,
                YAxis::Y1,
            );
            let last = plot_ui.plot_to_pixels_axes(
                ImPlotPoint {
                    x: (column + 1) as f64,
                    y: row as f64,
                },
                XAxis::X1,
                YAxis::Y1,
            );
            let color = if visibility.allows_class(value, special) {
                special.unwrap().color(palette)
            } else {
                palette.background
            };
            cover_heatmap_cell(&draw, first, last, color);
        }
    }
}

impl App {
    fn heatmap_hover_tooltip(
        &mut self,
        selection: &Selection,
        slice: &TableSlice,
        heading: &str,
        row: usize,
        column: usize,
        value: f64,
        special: Option<SpecialValue>,
    ) -> Option<String> {
        let row_axis = slice.row_axis?;
        let tooltip = self.hover_value_tooltip(heading, value, special);
        let tooltip = self.hover_coordinate(tooltip, selection, "X", slice.column_axis, column);
        let tooltip = self.hover_coordinate(tooltip, selection, "Y", row_axis, row);
        Some(tooltip.render())
    }

    fn draw_cached_heatmap_tiles(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotScope<'_>,
        selection: &Selection,
        slice: &TableSlice,
        rows: usize,
        visible: [usize; 4],
        limits: [f64; 4],
        range: (f64, f64),
        logarithmic: bool,
        captured: bool,
    ) -> Option<String> {
        for (key, image) in &self.pane.heatmap.tiles {
            let [r0, r1, c0, c1] = key.bounds;
            if key.version == self.dataset_version(selection.file)
                && key.file == selection.file
                && key.path == selection.path
                && &key.slice == slice
                && r0 < visible[1]
                && visible[0] < r1
                && c0 < visible[3]
                && visible[2] < c1
            {
                draw_native_heatmap_tile(
                    ui,
                    plot_ui,
                    image,
                    visible,
                    limits,
                    range,
                    logarithmic,
                    self.pane.value_visibility,
                    &self.settings.palette,
                );
            }
        }
        let mut hovered = None;
        if !captured && plot_ui.is_plot_hovered() {
            let mouse = plot_ui.plot_mouse_position_axes(XAxis::X1, YAxis::Y1);
            if mouse.x >= 0.0 && mouse.y >= 0.0 && mouse.y < rows as f64 {
                let column = mouse.x.floor() as usize;
                let row = mouse.y.floor() as usize;
                if let Some((key, image)) = self.pane.heatmap.tiles.iter().rev().find(|(key, _)| {
                    key.version == self.dataset_version(selection.file)
                        && key.file == selection.file
                        && key.path == selection.path
                        && &key.slice == slice
                        && row >= key.bounds[0]
                        && row < key.bounds[1]
                        && column >= key.bounds[2]
                        && column < key.bounds[3]
                }) {
                    let [r0, _, c0, c1] = key.bounds;
                    let value = image.values[(row - r0) * (c1 - c0) + column - c0];
                    let special = image.special_at((row - r0) * (c1 - c0) + column - c0);
                    if self.pane.value_visibility.allows_class(value, special) {
                        hovered = Some((row, column, value, special));
                    }
                }
            }
        }
        hovered.and_then(|(row, column, value, special)| {
            self.heatmap_hover_tooltip(selection, slice, "Pixel", row, column, value, special)
        })
    }

    pub(crate) fn draw_heatmap(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        plot_ctx: &PlotContext,
        selection: &Selection,
        shape: &[usize],
    ) {
        let Some(slice) = self.pane.heatmap.applied_slice.clone() else {
            self.pane.hover_tip.reset();
            return;
        };
        let Some(row_axis) = slice.row_axis else {
            self.pane.hover_tip.reset();
            empty_state(
                ui,
                &self.settings.palette,
                "Select two axes for the heatmap.",
            );
            return;
        };
        if shape.iter().any(|&size| size == 0) {
            self.pane.hover_tip.reset();
            empty_state(ui, &self.settings.palette, "Empty dataset");
            return;
        }
        let rows = slice.rows(shape);
        let columns = slice.columns(shape);
        let native_cells = rows.saturating_mul(columns);
        let slice_ceiling = self.settings.slice_max_cells_limit;
        let adaptive_budget = self.settings.heatmap_max_cells.min(slice_ceiling);
        let resolution_mode = self.pane.heatmap.resolution.mode;
        let preferred_percent = self.pane.heatmap.resolution.percent;
        let resolution_policy = (
            resolution_mode,
            match resolution_mode {
                ResolutionMode::Adaptive => adaptive_budget,
                ResolutionMode::Fixed => preferred_percent,
            },
        );
        let (mut resolution_limit, full_budget) = heatmap_view_resolution(
            resolution_mode,
            native_cells,
            adaptive_budget,
            preferred_percent,
            slice_ceiling,
        );
        if self.pane.heatmap.resolution_applied != Some(resolution_policy) {
            if self.pane.heatmap.resolution_applied.is_some() {
                self.pane.heatmap.cache = None;
                self.pane.heatmap.tiles.clear();
                self.pane.heatmap.tile_job.cancel();
                self.pane.heatmap.overview_cache = None;
                self.pane.heatmap.overview_job.cancel();
                self.pane.heatmap.view_overview_cache = None;
                self.pane.heatmap.view_overview_job.cancel();
                self.pane.heatmap.range_cache = None;
                self.pane.heatmap.range_job.cancel();
                self.pane.heatmap.nav_override = None;
                self.pane
                    .heatmap
                    .refine_generation
                    .fetch_add(1, Ordering::Relaxed);
            }
            self.pane.heatmap.resolution_applied = Some(resolution_policy);
        }
        let captured = resolution_captures_pointer(ui, &self.pane.heatmap.resolution)
            || (spectrum_spatial_slice(&slice, shape) && self.pane.spectrum.captures_pointer(ui));
        let large_plane = native_cells > full_budget;
        let log_scale = self.pane.heatmap.log_scale;
        let wants_quartiles = self.pane.heatmap.colorbar.wants_quartiles(&self.settings);
        let quantile_ranges = if wants_quartiles {
            self.poll_statistics_quantile_ranges(selection)
        } else {
            QuantileRanges::default()
        };
        let automatic =
            self.pane
                .heatmap
                .colorbar
                .needs_auto_range(&self.settings, quantile_ranges, log_scale);
        if large_plane {
            self.pane.heatmap.range_job.cancel();
        } else {
            self.poll_heatmap_range(selection, shape, &slice, automatic);
        }
        let range_key = HeatmapRangeKey {
            version: self.dataset_version(selection.file),
            file: selection.file,
            path: selection.path.clone(),
            slice: slice.clone(),
        };
        let auto_range = if large_plane {
            self.pane
                .heatmap
                .overview_cache
                .as_ref()
                .and_then(|(key, result)| {
                    if key.version != range_key.version
                        || key.file != range_key.file
                        || key.path != range_key.path
                        || key.slice != range_key.slice
                    {
                        return None;
                    }
                    result
                        .as_ref()
                        .ok()
                        .and_then(|image| image.ranges.select(log_scale))
                })
        } else {
            self.pane
                .heatmap
                .range_cache
                .as_ref()
                .filter(|(key, _)| key == &range_key)
                .and_then(|(_, result)| result.as_ref().ok())
                .and_then(|ranges| ranges.select(log_scale))
        };
        let mut resolved = self.pane.heatmap.colorbar.resolve(
            &self.settings,
            auto_range,
            quantile_ranges,
            log_scale,
        );
        let mut display_range = resolved.range;
        let idle_plot_bg = self.settings.palette.background;
        let axis_hover = self.settings.palette.view_selected;
        let range_provisional = !resolved.fixed && display_range.is_none();
        let available = ui.content_region_avail();
        let legend_width = plot_value_panel_width(ui);
        let value_name = self.value_name();
        let value_units = self.value_units();
        let plot_width = (available[0] - legend_width - PANEL_GAP).max(1.0);
        let panel_origin = ui.cursor_screen_pos();
        let encoding_supported = self.pane.numeric_packing.is_some();
        let spectrum_slot = spectrum_spatial_slice(&slice, shape);
        let spectrum_rail = super::spectrum::SpectrumRailLayout::beside(
            panel_origin,
            plot_width,
            legend_width,
            spectrum_slot,
        );
        let figure_bounds = [
            panel_origin[0],
            panel_origin[1],
            panel_origin[0] + plot_width,
            panel_origin[1] + (available[1] - 2.0).max(1.0),
        ];
        let spectrum_badge = spectrum_rail.badge_rect();
        if plot_width < 180.0 || available[1] < 150.0 {
            self.pane.hover_tip.reset();
            empty_state(
                ui,
                &self.settings.palette,
                "Enlarge the plot panel to show the heatmap.",
            );
            return;
        }
        let colormap = registered_data_colormap(&self.settings, plot_ctx);
        if native_cells > full_budget {
            let grid = heatmap_sample_grid(
                resolution_mode,
                rows,
                columns,
                [plot_width - 75.0, available[1] - 55.0],
                self.settings.heatmap_cell_size,
                full_budget,
            );
            self.poll_heatmap_overview(selection, shape, &slice, grid);
        }
        let x_name = axis_name(&self.pane.axis_names, slice.column_axis);
        let y_name = axis_name(&self.pane.axis_names, row_axis);
        let x_inverted = self
            .coordinate_axes_for(selection)
            .is_some_and(|axes| coordinate_is_descending(axes.get(slice.column_axis)));
        let x_flags = plot_axis_flags(x_inverted, captured);
        let y_flags = plot_axis_flags(self.settings.heatmap_invert_row_axis, captured);
        let tick_key = HeatmapRangeKey {
            version: self.dataset_version(selection.file),
            file: selection.file,
            path: selection.path.clone(),
            slice: slice.clone(),
        };
        let tick_bounds = self
            .pane
            .heatmap
            .tick_view
            .as_ref()
            .filter(|(key, _)| key == &tick_key)
            .map(|(_, limits)| heatmap_visible_bounds(rows, columns, *limits))
            .unwrap_or([0, rows, 0, columns]);
        let x_indices = heatmap_axis_ticks(tick_bounds[2], tick_bounds[3], 6);
        let y_indices = heatmap_axis_ticks(tick_bounds[0], tick_bounds[1], 6);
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
                let label = self.coordinate_label(selection, slice.column_axis, index);
                AxisTickLabel::new(index, &label).centered(ui)
            })
            .collect::<Vec<_>>();
        let y_labels = y_indices
            .iter()
            .map(|&index| {
                let label = self.coordinate_label(selection, row_axis, index);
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
        let title = format!("##heatmap-{}-{}-{slice:?}", selection.file, selection.path);
        let full_limits = [0.0, columns as f64, 0.0, rows as f64];
        let nav_limits = self
            .pane
            .heatmap
            .nav_override
            .as_ref()
            .filter(|(key, _)| key == &tick_key)
            .map(|(_, limits)| *limits);
        let mut plot_frame_bottom = None;
        let mut plot_bounds: Option<([f32; 2], [f32; 2])> = None;
        let mut render_badge: Option<(&'static str, String, [f32; 2], [f32; 2])> = None;
        let mut plot_hovered = false;
        let mut hover_text: Option<String> = None;
        let mut edge_x_geometry: Option<(f32, f32, f32, f32)> = None;
        let draw_plot = || {
            plot_ui.with_plot_setup(
                &title,
                [plot_width, available[1] - 2.0],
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
                    if let Some(nav_limits) = nav_limits {
                        setup.setup_axes_limits(
                            nav_limits[0],
                            nav_limits[1],
                            nav_limits[2],
                            nav_limits[3],
                            PlotCond::Always,
                        );
                    } else {
                        setup.setup_axes_limits(
                            0.0,
                            columns as f64,
                            0.0,
                            rows as f64,
                            PlotCond::Once,
                        );
                    }
                },
                |plot_ui| {
                    self.pane.heatmap.nav_override.take();
                    plot_hovered = !captured && plot_ui.is_plot_hovered();

                    let limits = plot_ui.plot_limits_axes(XAxis::X1, YAxis::Y1);
                    let current_limits = [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max];
                    if self.pane.heatmap.tick_view.as_ref().is_some_and(
                        |(previous_key, previous)| {
                            previous_key == &tick_key
                                && previous
                                    .iter()
                                    .zip(current_limits)
                                    .any(|(&old, new)| (old - new).abs() > 1e-6)
                        },
                    ) {
                        self.note_heatmap_navigation();
                    }
                    self.pane.heatmap.tick_view = Some((tick_key.clone(), current_limits));
                    let visible = heatmap_visible_bounds(
                        rows,
                        columns,
                        [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                    );
                    let visible_count =
                        (visible[1] - visible[0]).saturating_mul(visible[3] - visible[2]);
                    let (view_limit, view_budget) = heatmap_view_resolution(
                        resolution_mode,
                        visible_count,
                        adaptive_budget,
                        preferred_percent,
                        slice_ceiling,
                    );
                    resolution_limit = view_limit;
                    let view_large = visible_count > view_budget;
                    if view_large
                        && visible != [0, rows, 0, columns]
                        && self.pane.heatmap.overview_cache.is_some()
                    {
                        let grid = heatmap_sample_grid(
                            resolution_mode,
                            visible[1] - visible[0],
                            visible[3] - visible[2],
                            [plot_width - 75.0, available[1] - 55.0],
                            self.settings.heatmap_cell_size,
                            view_budget,
                        );
                        self.poll_heatmap_view_overview(
                            selection,
                            shape,
                            &slice,
                            visible,
                            grid,
                            Self::refinement_settled(self.pane.heatmap.navigation_at),
                        );
                    }
                    if display_range.is_none() && range_provisional {
                        display_range =
                            self.pane
                                .heatmap
                                .tiles
                                .iter()
                                .rev()
                                .find_map(|(cached, image)| {
                                    let [r0, r1, c0, c1] = cached.bounds;
                                    (cached.version == self.dataset_version(selection.file)
                                        && cached.file == selection.file
                                        && cached.path == selection.path
                                        && cached.slice == slice
                                        && r0 < visible[1]
                                        && visible[0] < r1
                                        && c0 < visible[3]
                                        && visible[2] < c1)
                                        .then(|| image.ranges.select(log_scale))
                                        .flatten()
                                });
                    }
                    if visible_count > 0 && !view_large {
                        let bounds = heatmap_tile_bounds(rows, columns, visible, view_budget);
                        let key = HeatmapKey {
                            version: self.dataset_version(selection.file),
                            file: selection.file,
                            path: selection.path.clone(),
                            slice: slice.clone(),
                            bounds,
                        };
                        self.poll_heatmap_tile(
                            key.clone(),
                            shape,
                            display_range.map_or(0.0, |(min, _)| min),
                            Self::refinement_settled(self.pane.heatmap.navigation_at),
                        );
                        let tile = self
                            .pane
                            .heatmap
                            .cache
                            .as_ref()
                            .filter(|(cached, _)| cached == &key)
                            .map(|(_, result)| result.clone());
                        if let Some(Ok(image)) = tile.as_ref() {
                            let [r0, r1, c0, c1] = image.bounds;
                            if display_range.is_none() && range_provisional {
                                display_range = image.ranges.select(log_scale);
                            }
                            draw_native_heatmap_tile(
                                ui,
                                plot_ui,
                                image,
                                visible,
                                [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                                display_range.unwrap_or((0.0, 1.0)),
                                log_scale,
                                self.pane.value_visibility,
                                &self.settings.palette,
                            );
                            if !captured && plot_ui.is_plot_hovered() {
                                let mouse = plot_ui.plot_mouse_position_axes(XAxis::X1, YAxis::Y1);
                                if mouse.x >= 0.0
                                    && mouse.x < columns as f64
                                    && mouse.y >= 0.0
                                    && mouse.y < rows as f64
                                {
                                    let column = mouse.x.floor() as usize;
                                    let row = mouse.y.floor() as usize;
                                    if row >= r0 && row < r1 && column >= c0 && column < c1 {
                                        let value =
                                            image.values[(row - r0) * (c1 - c0) + column - c0];
                                        let special =
                                            image.special_at((row - r0) * (c1 - c0) + column - c0);
                                        if self.pane.value_visibility.allows_class(value, special) {
                                            if let Some(text) = self.heatmap_hover_tooltip(
                                                selection, &slice, "Pixel", row, column, value,
                                                special,
                                            ) {
                                                hover_text = Some(text);
                                            }
                                        }
                                    }
                                }
                            }
                        } else {
                            if let Some(image) = overview_for_visible(
                                &self.pane.heatmap.view_overview_cache,
                                &self.pane.heatmap.overview_cache,
                                selection,
                                self.dataset_version(selection.file),
                                &slice,
                                visible,
                            ) {
                                let (min, max) = display_range.unwrap_or((0.0, 1.0));
                                if self.pane.value_visibility.any_enabled() {
                                    plot_heatmap_grid(
                                        plot_ui,
                                        "overview while loading",
                                        &image.plotted,
                                        image.grid,
                                        (min, max),
                                        overview_plot_bounds(image),
                                        log_scale,
                                    );
                                }
                            }
                            if let Some(text) = self.draw_cached_heatmap_tiles(
                                ui,
                                plot_ui,
                                selection,
                                &slice,
                                rows,
                                visible,
                                [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                                display_range.unwrap_or((0.0, 1.0)),
                                log_scale,
                                captured,
                            ) {
                                if hover_text.is_none() {
                                    hover_text = Some(text);
                                }
                            }
                            if let Some(Err(error)) = tile.as_ref() {
                                let (text_pos, _) = plot_rect_corners(
                                    plot_ui,
                                    [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                                );
                                ui.get_window_draw_list().add_text(
                                    [text_pos[0] + 10.0, text_pos[1] + 10.0],
                                    self.settings.palette.text,
                                    error,
                                );
                            }
                        }
                    } else if view_large {
                        match overview_for_visible(
                            &self.pane.heatmap.view_overview_cache,
                            &self.pane.heatmap.overview_cache,
                            selection,
                            self.dataset_version(selection.file),
                            &slice,
                            visible,
                        )
                        .map(Ok)
                        .or_else(|| {
                            self.pane
                                .heatmap
                                .overview_cache
                                .as_ref()
                                .map(|(_, result)| result.as_ref())
                        }) {
                            Some(Ok(image)) => {
                                if display_range.is_none() && range_provisional {
                                    display_range = image.ranges.select(log_scale);
                                }
                                let (min, max) = display_range.unwrap_or((0.0, 1.0));
                                if self.pane.value_visibility.any_enabled() {
                                    plot_heatmap_grid(
                                        plot_ui,
                                        "overview",
                                        &image.plotted,
                                        image.grid,
                                        (min, max),
                                        overview_plot_bounds(image),
                                        log_scale,
                                    );
                                }
                                let [r0, r1, c0, c1] = image.bounds;
                                if self.pane.value_visibility.any_enabled() {
                                    let draw = ui.get_window_draw_list();
                                    let (clip_min, clip_max) = plot_rect_corners(
                                        plot_ui,
                                        [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                                    );
                                    let _clip = draw.push_clip_rect(clip_min, clip_max, true);
                                    for row_bin in 0..image.grid[0] {
                                        for column_bin in 0..image.grid[1] {
                                            let value =
                                                image.values[row_bin * image.grid[1] + column_bin];
                                            let special = image
                                                .special_at(row_bin * image.grid[1] + column_bin);
                                            if self
                                                .pane
                                                .value_visibility
                                                .allows_class(value, special)
                                                && special.is_none()
                                            {
                                                continue;
                                            }
                                            let x0 = c0 as f64
                                                + column_bin as f64 * (c1 - c0) as f64
                                                    / image.grid[1] as f64;
                                            let x1 = c0 as f64
                                                + (column_bin + 1) as f64 * (c1 - c0) as f64
                                                    / image.grid[1] as f64;
                                            let y0 = r0 as f64
                                                + (row_bin + 1) as f64 * (r1 - r0) as f64
                                                    / image.grid[0] as f64;
                                            let y1 = r0 as f64
                                                + row_bin as f64 * (r1 - r0) as f64
                                                    / image.grid[0] as f64;
                                            let first = plot_ui.plot_to_pixels_axes(
                                                ImPlotPoint { x: x0, y: y0 },
                                                XAxis::X1,
                                                YAxis::Y1,
                                            );
                                            let last = plot_ui.plot_to_pixels_axes(
                                                ImPlotPoint { x: x1, y: y1 },
                                                XAxis::X1,
                                                YAxis::Y1,
                                            );
                                            let color = if self
                                                .pane
                                                .value_visibility
                                                .allows_class(value, special)
                                            {
                                                special.unwrap().color(&self.settings.palette)
                                            } else {
                                                self.settings.palette.background
                                            };
                                            cover_heatmap_cell(&draw, first, last, color);
                                        }
                                    }
                                }
                                if !captured && plot_ui.is_plot_hovered() {
                                    let mouse =
                                        plot_ui.plot_mouse_position_axes(XAxis::X1, YAxis::Y1);
                                    if mouse.x >= c0 as f64
                                        && mouse.x < c1 as f64
                                        && mouse.y >= r0 as f64
                                        && mouse.y < r1 as f64
                                    {
                                        let column_bin = (((mouse.x - c0 as f64) / (c1 - c0) as f64
                                            * image.grid[1] as f64)
                                            .floor()
                                            as usize)
                                            .min(image.grid[1] - 1);
                                        let row_bin = (((mouse.y - r0 as f64) / (r1 - r0) as f64
                                            * image.grid[0] as f64)
                                            .floor()
                                            as usize)
                                            .min(image.grid[0] - 1);
                                        let row = r0
                                            + overview_sample_index(
                                                row_bin,
                                                r1 - r0,
                                                image.grid[0],
                                            );
                                        let column = c0
                                            + overview_sample_index(
                                                column_bin,
                                                c1 - c0,
                                                image.grid[1],
                                            );
                                        let value =
                                            image.values[row_bin * image.grid[1] + column_bin];
                                        let special =
                                            image.special_at(row_bin * image.grid[1] + column_bin);
                                        if self.pane.value_visibility.allows_class(value, special) {
                                            if let Some(text) = self.heatmap_hover_tooltip(
                                                selection,
                                                &slice,
                                                "Sampled pixel",
                                                row,
                                                column,
                                                value,
                                                special,
                                            ) {
                                                hover_text = Some(text);
                                            }
                                        }
                                    }
                                }
                            }
                            Some(Err(error)) => {
                                let (text_pos, _) = plot_rect_corners(
                                    plot_ui,
                                    [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                                );
                                ui.get_window_draw_list().add_text(
                                    [text_pos[0] + 10.0, text_pos[1] + 10.0],
                                    self.settings.palette.text,
                                    error,
                                );
                            }
                            None => {}
                        }
                        if let Some(text) = self.draw_cached_heatmap_tiles(
                            ui,
                            plot_ui,
                            selection,
                            &slice,
                            rows,
                            visible,
                            [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                            display_range.unwrap_or((0.0, 1.0)),
                            log_scale,
                            captured,
                        ) {
                            if hover_text.is_none() {
                                hover_text = Some(text);
                            }
                        }
                    }
                    let (figure_min, figure_max) = plot_rect_corners(
                        plot_ui,
                        [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                    );
                    plot_bounds = Some((figure_min, figure_max));
                    if spectrum_spatial_slice(&slice, shape) {
                        let project = |x, y| {
                            plot_ui.plot_to_pixels_axes(ImPlotPoint { x, y }, XAxis::X1, YAxis::Y1)
                        };
                        let x0 = project(current_limits[0], current_limits[2]);
                        let x1 = project(current_limits[1], current_limits[2]);
                        let y0 = x0;
                        let y1 = project(current_limits[0], current_limits[3]);
                        let x_axis = super::spectrum::SpectrumImageAxis::new(
                            current_limits[0],
                            x0[0],
                            current_limits[1],
                            x1[0],
                        );
                        let y_axis = super::spectrum::SpectrumImageAxis::new(
                            current_limits[2],
                            y0[1],
                            current_limits[3],
                            y1[1],
                        );
                        if let (Some(x), Some(y)) = (x_axis, y_axis) {
                            self.pane.spectrum.canvas =
                                Some(super::spectrum::SpectrumCanvas::image(
                                    [figure_min[0], figure_min[1], figure_max[0], figure_max[1]],
                                    figure_bounds,
                                    spectrum_badge,
                                    x,
                                    y,
                                    slice.row_axis.unwrap(),
                                    [shape[1], shape[2]],
                                ));
                        }
                    }
                    if visible_count > 0 && self.session.pending_export.is_none() {
                        let overview = overview_for_visible(
                            &self.pane.heatmap.view_overview_cache,
                            &self.pane.heatmap.overview_cache,
                            selection,
                            self.dataset_version(selection.file),
                            &slice,
                            visible,
                        );
                        let native_ready = !view_large && {
                            let bounds = heatmap_tile_bounds(rows, columns, visible, view_budget);
                            self.pane
                                .heatmap
                                .cache
                                .as_ref()
                                .is_some_and(|(cached, result)| {
                                    cached.version == self.dataset_version(selection.file)
                                        && cached.file == selection.file
                                        && cached.path == selection.path
                                        && cached.slice == slice
                                        && cached.bounds == bounds
                                        && result.is_ok()
                                })
                        };
                        let (status, detail) = heatmap_resolution_status(
                            view_large,
                            visible,
                            overview.map(|image| image.grid),
                            native_ready,
                        );
                        render_badge = Some((status, detail, figure_min, figure_max));
                    }

                    self.pane.figure_rect = [
                        panel_origin[0],
                        panel_origin[1],
                        plot_width,
                        available[1] - 2.0,
                    ];
                    plot_frame_bottom = Some(plot_ui.plot_pos()[1] + plot_ui.plot_size()[1]);
                    edge_x_geometry = x_edge_slot.map(|slot| {
                        let tick_x = plot_ui.plot_to_pixels_axes(
                            ImPlotPoint {
                                x: x_positions[slot],
                                y: 0.0,
                            },
                            XAxis::X1,
                            YAxis::Y1,
                        )[0];
                        let pos = plot_ui.plot_pos();
                        let size = plot_ui.plot_size();
                        (tick_x, pos[0], pos[0] + size[0], pos[1] + size[1])
                    });
                    limits
                },
            )
        };
        let Some(limits) = plot_ui.with_colormap(colormap, || {
            with_plot_axis_style(plot_ui, idle_plot_bg, axis_hover, draw_plot)
        }) else {
            self.pane.hover_tip.reset();
            return;
        };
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
        let hover_delay = self.settings.hover_tooltip_delay;
        show_hover_tip(
            &mut self.pane.hover_tip,
            ui,
            plot_hovered,
            hover_text.as_deref(),
            hover_delay,
        );
        ui.set_cursor_screen_pos([
            panel_origin[0] + available[0] - legend_width,
            panel_origin[1],
        ]);
        let origin = ui.cursor_screen_pos();
        let nav_origin = spectrum_rail.navigation_origin();
        if !resolved.fixed && resolved.range.is_none() {
            let provisional = sanitize_color_range(display_range, log_scale);
            resolved.auto_range = provisional;
            resolved.range = provisional;
        }
        let exporting = self.session.pending_export.is_some();
        if let Some((figure_min, figure_max)) = plot_bounds {
            draw_value_badge(
                ui,
                &self.settings.palette,
                figure_min,
                figure_max,
                &value_name,
                value_units.as_deref(),
            );
        }
        if let Some((status, detail, figure_min, figure_max)) = render_badge {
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
                "heatmap",
                exporting,
            );
        }
        let legend = FigureLegendGeometry::beside(
            origin,
            origin[0],
            legend_width,
            (available[1] - 2.0).max(1.0),
            plot_frame_bottom.unwrap_or(panel_origin[1] + available[1]),
            plot_nav_height(encoding_supported, false) + spectrum_rail.offset(),
            exporting,
        );
        self.pane.figure_legend_rect = Some(legend.export_rect);
        let interaction = draw_colorbar(
            ui,
            ColorbarDrawContext {
                id: "heatmap",
                origin: legend.origin,
                size: legend.size,
                value_units: value_units.as_deref(),
                state: &mut self.pane.heatmap.colorbar,
                resolved: &mut resolved,
                logarithmic: &mut self.pane.heatmap.log_scale,
                pending: range_provisional,
                presentation: ColorbarPresentation::from_settings(&self.settings, !exporting),
            },
        );
        self.handle_colorbar_interaction(interaction);
        ui.dummy([legend_width, available[1] - 2.0]);
        let x_span = (limits.X.Max - limits.X.Min).max(1.0);
        let y_span = (limits.Y.Max - limits.Y.Min).max(1.0);
        let zoom = ((columns as f64 / x_span) * (rows as f64 / y_span)).sqrt() as f32;
        let (nav, visibility_changed) = if exporting {
            (PlotNavAction::None, ValueVisibilityChange::default())
        } else {
            draw_visibility_navigation(
                ui,
                "heatmap",
                nav_origin,
                legend_width,
                zoom,
                &mut self.pane.value_visibility,
                &self.settings.palette,
                self.settings.tutorial_tips,
                None,
                encoding_supported,
            )
        };
        if visibility_changed.encoding_changed {
            self.invalidate_value_encoding_caches();
        }
        if visibility_changed.changed {
            self.pane.profile.cache = None;
        }
        let current = [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max];
        let next = match nav {
            PlotNavAction::Reset => Some(full_limits),
            PlotNavAction::ZoomOut => Some(heatmap_zoom_limits(current, full_limits, 0.8)),
            PlotNavAction::ZoomIn => Some(heatmap_zoom_limits(current, full_limits, 1.25)),
            PlotNavAction::None | PlotNavAction::Center => None,
        };
        if let Some(next) = next {
            self.pane.heatmap.nav_override = Some((tick_key, next));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed_rgba(color: [f32; 4]) -> u32 {
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0) as u32;
        channel(color[0])
            | (channel(color[1]) << 8)
            | (channel(color[2]) << 16)
            | (channel(color[3]) << 24)
    }

    fn imgui_rgba(color: [f32; 4]) -> u32 {
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        channel(color[0])
            | (channel(color[1]) << 8)
            | (channel(color[2]) << 16)
            | (channel(color[3]) << 24)
    }

    #[test]
    fn plot_axis_style_replaces_the_implot_frame_gray_with_the_palette_background() {
        let settings = Settings::load().unwrap();
        let background = settings.palette.background;
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_ctx = PlotContext::create(&context);
        let frame = context.begin_frame();
        let ui = frame.ui();
        let plot_ui = plot_ctx.get_plot_ui(ui);
        let mut default_frame = [0.0; 4];
        ui.window("axis style")
            .size([600.0, 450.0], Condition::Always)
            .build(|| {
                default_frame = ui.style_color(StyleColor::FrameBg);
                with_plot_axis_style(&plot_ui, background, background, || {
                    plot_ui
                        .with_plot_setup(
                            "styled frame",
                            [500.0, 350.0],
                            |setup| {
                                setup.setup_axes_limits(0.0, 1.0, 0.0, 1.0, PlotCond::Always);
                            },
                            |_| {},
                        )
                        .unwrap();
                });
            });
        let rendered = frame.render_legacy();
        let colors = rendered
            .draw_data()
            .draw_lists()
            .flat_map(|list| list.vtx_buffer())
            .map(|vertex| vertex.col)
            .collect::<Vec<_>>();
        let background_color = imgui_rgba(background);
        let default_frame_color = imgui_rgba(default_frame);
        assert_ne!(background_color, default_frame_color);
        assert!(
            colors.contains(&background_color),
            "styled plot frame did not draw the palette background"
        );
        assert!(
            !colors.contains(&default_frame_color),
            "styled plot frame still drew the default ImPlot frame gray"
        );
    }

    #[test]
    fn native_tile_marks_fill_cells_with_an_inverted_y_axis() {
        let settings = Settings::load().unwrap();
        let palette = settings.palette;
        let fill_color = packed_rgba(palette.fill);
        let image = HeatmapImage {
            specials: Vec::new(),
            bounds: [0, 2, 0, 2],
            grid: [2, 2],
            values: vec![1.0, 2.0, 32767.0, 3.0],
            plotted: vec![1.0, 2.0, 0.0, 3.0],
            fill_value: Some(32767.0),
            ranges: ColorRanges {
                linear: Some((1.0, 3.0)),
                logarithmic: Some((1.0, 3.0)),
            },
        };
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_ctx = PlotContext::create(&context);
        let frame = context.begin_frame();
        let ui = frame.ui();
        let plot_ui = plot_ctx.get_plot_ui(ui);
        let mut expected_fill = None;
        ui.window("native tile fill")
            .size([600.0, 450.0], Condition::Always)
            .build(|| {
                plot_ui
                    .with_plot_setup(
                        "native tile",
                        [500.0, 350.0],
                        |setup| {
                            setup.setup_y_axis(YAxis::Y1, None, AxisFlags::INVERT);
                            setup.setup_axes_limits(0.0, 2.0, 0.0, 2.0, PlotCond::Always);
                        },
                        |plot| {
                            draw_native_heatmap_tile(
                                ui,
                                plot,
                                &image,
                                [0, 2, 0, 2],
                                [0.0, 2.0, 0.0, 2.0],
                                (1.0, 3.0),
                                false,
                                ValueVisibility::default(),
                                &palette,
                            );
                            let first = plot.plot_to_pixels_axes(
                                ImPlotPoint { x: 0.0, y: 2.0 },
                                XAxis::X1,
                                YAxis::Y1,
                            );
                            let last = plot.plot_to_pixels_axes(
                                ImPlotPoint { x: 1.0, y: 1.0 },
                                XAxis::X1,
                                YAxis::Y1,
                            );
                            expected_fill = Some((
                                [first[0].min(last[0]), first[1].min(last[1])],
                                [first[0].max(last[0]), first[1].max(last[1])],
                            ));
                        },
                    )
                    .unwrap();
            });
        let rendered = frame.render_legacy();
        let fill_vertices = rendered
            .draw_data()
            .draw_lists()
            .flat_map(|list| list.vtx_buffer())
            .filter(|vertex| vertex.col == fill_color)
            .map(|vertex| vertex.pos)
            .collect::<Vec<_>>();
        assert!(
            !fill_vertices.is_empty(),
            "fill overlay produced no draw vertices"
        );
        let (expected_min, expected_max) = expected_fill.unwrap();
        let actual_min = [
            fill_vertices
                .iter()
                .map(|position| position[0])
                .fold(f32::INFINITY, f32::min),
            fill_vertices
                .iter()
                .map(|position| position[1])
                .fold(f32::INFINITY, f32::min),
        ];
        let actual_max = [
            fill_vertices
                .iter()
                .map(|position| position[0])
                .fold(f32::NEG_INFINITY, f32::max),
            fill_vertices
                .iter()
                .map(|position| position[1])
                .fold(f32::NEG_INFINITY, f32::max),
        ];
        for (actual, expected) in [
            (actual_min[0], expected_min[0]),
            (actual_min[1], expected_min[1]),
            (actual_max[0], expected_max[0]),
            (actual_max[1], expected_max[1]),
        ] {
            assert!((actual - expected).abs() <= 1.5);
        }
    }

    #[test]
    fn heatmap_plot_scopes_preserve_navigation_and_colormaps() {
        let path =
            std::env::temp_dir().join(format!("h5jive_heatmap_scopes_{}.h5", std::process::id()));
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<f64>()
            .shape([2, 3])
            .create("values")
            .unwrap();
        drop(file);
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Fixed;
        let selection = Selection {
            file: 0,
            path: "/values".into(),
        };
        let slice = TableSlice::new(&[2, 3], PinnedDefault::Start);
        let range_key = HeatmapRangeKey {
            version: DatasetVersion {
                revision: 0,
                encoding: settings.value_encoding,
            },
            file: 0,
            path: selection.path.clone(),
            slice: slice.clone(),
        };
        let mut app = App {
            session: SessionState::new(
                vec![File::open(&path).unwrap()],
                &[(path.clone(), None)],
                Some(selection.clone()),
            ),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, settings.default_view),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        };
        app.pane.heatmap.applied_slice = Some(slice.clone());
        app.pane.heatmap.cache = Some((
            HeatmapKey {
                version: app.dataset_version(0),
                file: 0,
                path: selection.path.clone(),
                slice,
                bounds: [0, 2, 0, 3],
            },
            Ok(Arc::new(HeatmapImage {
                specials: Vec::new(),
                bounds: [0, 2, 0, 3],
                grid: [2, 3],
                values: vec![-1.0, 0.0, 1.0, 2.0, f64::NAN, -999.0],
                plotted: vec![-1.0, 0.0, 1.0, 2.0, 0.0, 0.0],
                fill_value: Some(-999.0),
                ranges: ColorRanges {
                    linear: Some((-1.0, 2.0)),
                    logarithmic: Some((1.0, 2.0)),
                },
            })),
        ));
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_ctx = PlotContext::create(&context);
        let requested = [0.2, 2.8, 0.1, 1.9];
        for preset in [
            ColormapPreset::Viridis,
            ColormapPreset::Plasma,
            ColormapPreset::Cividis,
            ColormapPreset::RdBu,
            ColormapPreset::Spectral,
            ColormapPreset::Greys,
        ] {
            app.settings.data_color_profiles[app.settings.active_data_colors].colormap = preset;
            app.pane.heatmap.nav_override = Some((range_key.clone(), requested));
            let ui = context.frame();
            let plot_ui = plot_ctx.get_plot_ui(ui);
            ui.window("Heatmap scope smoke")
                .size([1100.0, 850.0], Condition::Always)
                .build(|| app.draw_heatmap(ui, &plot_ui, &plot_ctx, &selection, &[2, 3]));
            context.end_frame();
            let (key, actual) = app.pane.heatmap.tick_view.as_ref().unwrap();
            assert_eq!(key, &range_key);
            for (actual, requested) in actual.iter().zip(requested) {
                assert!((actual - requested).abs() < 1e-6);
            }
            assert!(app.pane.heatmap.nav_override.is_none());
        }
        drop(app);
        std::fs::remove_file(path).unwrap();
    }
}
