use super::super::*;
use dear_app::imgui::{InvisibleButtonMouseButtons, InvisibleButtonOptions, MouseButton};

mod controls;
mod rendering;
#[cfg(test)]
mod tests;

pub(crate) use rendering::*;

fn volume_keys_compatible(cached: &VolumeKey, selected: &VolumeKey) -> bool {
    cached.version == selected.version
        && cached.file == selected.file
        && cached.path == selected.path
        && cached.slice.axes == selected.slice.axes
        && cached.slice.hidden == selected.slice.hidden
        && cached.slice.pinned == selected.slice.pinned
        && cached.resolution == selected.resolution
}

fn volume_cell_size(data: &ExactVolumeData) -> f64 {
    (0..3)
        .map(|axis| {
            (data.bounds[axis][1] - data.bounds[axis][0]) as f64
                / data.dimensions[axis].max(1) as f64
        })
        .product()
}

fn volume_hover_is_idle(ui: &Ui, hovered: bool, exporting: bool) -> bool {
    hovered
        && !exporting
        && !ui.is_item_active()
        && ![MouseButton::Left, MouseButton::Right, MouseButton::Middle]
            .into_iter()
            .any(|button| ui.is_mouse_down(button))
        && ui.io().mouse_wheel() == 0.0
}

impl App {
    fn poll_volume(&mut self, key: &VolumeKey, shape: &[usize], allow_refine: bool) {
        let overview_key = VolumeKey {
            version: key.version,
            file: key.file,
            path: key.path.clone(),
            slice: self.pane.volume.applied_slice.as_ref().unwrap().clone(),
            resolution: key.resolution,
        };
        if let Some((working, data)) = self
            .pane
            .volume
            .job
            .poll("Could not load 3D volume: worker stopped unexpectedly.")
        {
            if let Err(error) = &data {
                self.session
                    .notices
                    .error(format!("Could not load 3D volume: {error}"));
            }
            if working == overview_key {
                self.pane.volume.overview_cache = Some((working.clone(), data.clone()));
            } else if let Ok(volume) = &data {
                self.pane
                    .volume
                    .refined_cache
                    .retain(|(cached, _)| cached != &working);
                self.pane
                    .volume
                    .refined_cache
                    .push((working.clone(), Arc::clone(volume)));
                if self.pane.volume.refined_cache.len() > 4 {
                    self.pane.volume.refined_cache.remove(0);
                }
            }
            if working == *key
                || !self
                    .pane
                    .volume
                    .cache
                    .as_ref()
                    .is_some_and(|(cached, _)| cached == key)
            {
                self.pane.volume.cache = Some((working, data));
            }
        }
        if self
            .pane
            .volume
            .cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &overview_key)
            && self.pane.volume.overview_cache.is_none()
        {
            self.pane.volume.overview_cache = self.pane.volume.cache.clone();
        }
        if self
            .pane
            .volume
            .cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == key)
        {
            return;
        }
        if let Some((_, data)) = self
            .pane
            .volume
            .refined_cache
            .iter()
            .find(|(cached, _)| cached == key)
        {
            self.pane.volume.cache = Some((key.clone(), Ok(Arc::clone(data))));
            return;
        }
        if self
            .pane
            .volume
            .overview_cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == key)
        {
            return;
        }
        if !self
            .pane
            .volume
            .cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == key)
            && !self.pane.volume.job.is_busy()
        {
            let load_key = if key != &overview_key
                && !self
                    .pane
                    .volume
                    .overview_cache
                    .as_ref()
                    .is_some_and(|(cached, _)| cached == &overview_key)
            {
                &overview_key
            } else {
                key
            };
            if self.pane.volume.job.is_cancelled_for(load_key) {
                return;
            }
            if load_key != &overview_key && !allow_refine {
                return;
            }
            let path = self.session.file_paths[load_key.file].clone();
            let dataset_path = load_key.path.clone();
            let shape = shape.to_vec();
            let slice = load_key.slice.clone();
            let resolution = load_key.resolution;
            let encoding = load_key.version.encoding;
            let generation = Arc::clone(&self.pane.view_load_generation);
            let expected = generation.load(Ordering::Relaxed);
            let refinement = Arc::clone(&self.pane.volume.refine_generation);
            let expected_refinement = refinement.load(Ordering::Relaxed);
            let is_overview = load_key == &overview_key;
            self.pane
                .volume
                .job
                .start(load_key.clone(), move |job_cancelled| {
                    let cancelled = || {
                        job_cancelled()
                            || generation.load(Ordering::Relaxed) != expected
                            || !is_overview
                                && refinement.load(Ordering::Relaxed) != expected_refinement
                    };
                    if cancelled() {
                        return Err("3D volume work was cancelled".into());
                    }
                    open_dataset_reader(&path).and_then(|file| {
                        load_volume_data_with_resolution_and_cancel(
                            &file,
                            &dataset_path,
                            &shape,
                            &slice,
                            resolution,
                            encoding,
                            &cancelled,
                        )
                        .map(Arc::new)
                    })
                });
        }
    }

    pub(crate) fn volume_voxel_tooltip_text(
        &mut self,
        selection: &Selection,
        hit: &VolumeVoxelHit,
    ) -> Option<String> {
        let region = self.cached_region(&RegionKey {
            version: self.dataset_version(selection.file),
            file: selection.file,
            path: selection.path.clone(),
            start: hit.coordinates.clone(),
            count: vec![1; hit.coordinates.len()],
        });
        let region = region.as_ref().as_ref().ok()?;
        let value = *region.data.first()?;
        let special = SpecialValue::from_region(region, 0);
        let mut lines = vec![if hit.sampled {
            "Outer preview voxel (sampled)"
        } else {
            "Outer voxel"
        }
        .to_owned()];
        for (axis, &index) in hit.coordinates.iter().enumerate() {
            lines.push(format!(
                "{}: {}",
                axis_name(&self.pane.axis_names, axis),
                self.coordinate_label(selection, axis, index)
            ));
        }
        lines.push(format!(
            "Value: {}",
            self.pane.label_metadata.value_tooltip(
                &format_value(value, self.settings.display_decimals),
                special,
                &self.settings
            )
        ));
        Some(lines.join("\n"))
    }

    fn draw_volume_canvas(
        &mut self,
        ui: &Ui,
        _plot_ui: &PlotUi<'_>,
        selection: &Selection,
        shape: &[usize],
    ) {
        let Some(slice) = self.pane.volume.applied_slice.clone() else {
            return;
        };
        let native_total = slice.axes.iter().flatten().fold(1u128, |total, &axis| {
            total.saturating_mul((slice.ranges[axis][1] - slice.ranges[axis][0] + 1) as u128)
        });
        let resolution_limit = ResolutionLimit::fixed(
            native_total,
            self.settings.volume_preview_max_voxels_limit,
            "voxels",
            "3D volume",
        );
        self.pane
            .volume
            .resolution
            .apply_fixed_limit(resolution_limit.max_percent);
        let policy = (
            self.pane.volume.resolution.mode,
            if self.pane.volume.resolution.mode == ResolutionMode::Fixed {
                self.pane.volume.resolution.percent
            } else {
                0
            },
        );
        if self.pane.volume.resolution_policy != Some(policy) {
            if self.pane.volume.resolution_policy.is_some() {
                self.pane.volume.cache = None;
                self.pane.volume.overview_cache = None;
                self.pane.volume.refined_cache.clear();
                self.pane.volume.job.reset();
                self.pane.volume.raster = None;
                self.pane.volume.overview_raster = None;
                self.cancel_volume_raster();
                self.pane
                    .volume
                    .refine_generation
                    .fetch_add(1, Ordering::Relaxed);
                self.pane
                    .volume
                    .raster_generation
                    .fetch_add(1, Ordering::Relaxed);
            }
            self.pane.volume.resolution_policy = Some(policy);
        }
        let previous_camera = (
            self.pane.volume.zoom,
            self.pane.volume.pan,
            self.pane.volume.rotation.0,
        );
        let available = ui.content_region_avail();
        let legend_width = plot_value_panel_width(ui);
        let value_name = self.value_name();
        let value_units = self.value_units();
        if available[0] < legend_width + PANEL_GAP + 180.0 || available[1] < 150.0 {
            empty_state(
                ui,
                &self.settings.palette,
                "Enlarge the preview panel to show the volume.",
            );
            return;
        }
        let size = [available[0] - legend_width - PANEL_GAP, available[1] - 2.0];
        let origin = ui.cursor_screen_pos();
        self.pane.figure_rect = [origin[0], origin[1], size[0], size[1]];
        let encoding_supported = self.pane.numeric_packing.is_some();
        self.pane.volume.visibility.encoding = self.pane.value_visibility.encoding;
        let captured = resolution_captures_pointer(ui, &self.pane.volume.resolution);
        ui.set_next_item_allow_overlap();
        ui.invisible_button_options(
            "##volume_orbit",
            size,
            InvisibleButtonOptions::new().mouse_buttons(
                InvisibleButtonMouseButtons::LEFT
                    | InvisibleButtonMouseButtons::RIGHT
                    | InvisibleButtonMouseButtons::MIDDLE,
            ),
        );
        let hovered = ui.is_item_hovered() && !captured;
        let hover_idle = self.settings.volume_hover_tooltip
            && volume_hover_is_idle(ui, hovered, self.session.pending_export.is_some());
        let base_center = [origin[0] + size[0] * 0.5, origin[1] + size[1] * 0.5];
        let panning = !captured
            && ui.is_item_active()
            && (ui.is_mouse_dragging(MouseButton::Right)
                || ui.is_mouse_dragging(MouseButton::Middle)
                || ui.io().key_shift() && ui.is_mouse_dragging(MouseButton::Left));
        if panning {
            let delta = ui.io().mouse_delta();
            self.pane.volume.pan[0] += delta[0];
            self.pane.volume.pan[1] += delta[1];
            ui.set_mouse_cursor(Some(MouseCursor::ResizeAll));
        }
        let screen_center = [
            base_center[0] + self.pane.volume.pan[0],
            base_center[1] + self.pane.volume.pan[1],
        ];
        if !captured && !panning && ui.is_item_active() && ui.is_mouse_dragging(MouseButton::Left) {
            let current = ui.mouse_pos();
            let delta = ui.io().mouse_delta();
            let previous = [current[0] - delta[0], current[1] - delta[1]];
            self.pane.volume.rotation = self.pane.volume.rotation.drag(
                previous,
                current,
                screen_center,
                size[0].min(size[1]) * 0.45,
            );
            self.pane.volume.projection = None;
        }
        if hovered {
            self.pane.volume.zoom = (self.pane.volume.zoom * (1.0 + ui.io().mouse_wheel() * 0.1))
                .clamp(0.35, self.settings.volume_max_zoom);
        }
        if previous_camera.0 != self.pane.volume.zoom {
            self.note_volume_zoom();
        } else if previous_camera.1 != self.pane.volume.pan
            || previous_camera.2 != self.pane.volume.rotation.0
        {
            self.pane.volume.navigation_at = Some(Instant::now());
        }
        let draw = ui.get_window_draw_list();
        let clip = draw.push_clip_rect(origin, [origin[0] + size[0], origin[1] + size[1]], true);
        let base_scale = size[0].min(size[1]) * 0.53 * self.pane.volume.zoom;
        let ratios = volume_axis_ratios(&slice, shape);
        let scale = ratios.map(|ratio| base_scale * ratio);
        let bounds = volume_visible_bounds(&slice, shape);
        let center = volume_projection_center(
            screen_center,
            volume_visible_center(&slice, shape),
            scale,
            self.pane.volume.rotation,
        );
        let source_voxels = slice
            .axes
            .iter()
            .flatten()
            .try_fold(1usize, |total, &axis| {
                total.checked_mul(slice.ranges[axis][1] - slice.ranges[axis][0] + 1)
            });
        let request_slice = if source_voxels.is_some_and(|total| total <= 64_000_000) {
            slice.clone()
        } else {
            visible_volume_slice(
                &slice,
                shape,
                size,
                [center[0] - origin[0], center[1] - origin[1]],
                scale,
                self.pane.volume.rotation,
            )
        };
        let resolution = match self.pane.volume.resolution.mode {
            ResolutionMode::Adaptive => {
                VolumeResolution::adaptive(self.settings.volume_preview_max_voxels)
            }
            ResolutionMode::Fixed => VolumeResolution::Fixed {
                budget: fixed_sample_budget_u128(
                    native_total,
                    self.pane.volume.resolution.percent,
                    self.settings.volume_preview_max_voxels_limit,
                ),
                native_total,
            },
        };
        let key = VolumeKey {
            version: self.dataset_version(selection.file),
            file: selection.file,
            path: selection.path.clone(),
            slice: request_slice,
            resolution,
        };
        self.poll_volume(
            &key,
            shape,
            Self::refinement_settled(self.pane.volume.navigation_at),
        );
        draw_volume_box(
            &draw,
            center,
            scale,
            self.pane.volume.rotation,
            bounds,
            &self.settings.palette,
            self.settings.volume_back_brightness,
        );
        let mut resolved =
            self.pane
                .volume
                .colorbar
                .resolve(&self.settings, None, self.pane.volume.log_scale);
        let mut render_status = None;
        let mut hover_hit = None;
        let mut layers = self
            .pane
            .volume
            .refined_cache
            .iter()
            .rev()
            .filter(|(cached, _)| volume_keys_compatible(cached, &key))
            .map(|(cached, data)| (cached.clone(), Arc::clone(data)))
            .collect::<Vec<_>>();
        for entry in [&self.pane.volume.cache, &self.pane.volume.overview_cache]
            .into_iter()
            .flatten()
        {
            if volume_keys_compatible(&entry.0, &key)
                && !layers.iter().any(|(cached, _)| cached == &entry.0)
            {
                if let Ok(data) = &entry.1 {
                    layers.push((entry.0.clone(), Arc::clone(data)));
                }
            }
        }
        layers.sort_by(|a, b| volume_cell_size(&a.1).total_cmp(&volume_cell_size(&b.1)));
        match layers.first().map(|(_, data)| Arc::clone(data)) {
            Some(data) => {
                let log_scale = self.pane.volume.log_scale;
                let overview = self
                    .pane
                    .volume
                    .overview_cache
                    .as_ref()
                    .and_then(|(_, result)| result.as_ref().ok())
                    .map(|overview| {
                        if log_scale {
                            overview.log_color_range
                        } else {
                            overview.color_range
                        }
                    })
                    .flatten();
                let auto_range = overview.or(if log_scale {
                    data.log_color_range
                } else {
                    data.color_range
                });
                resolved = self
                    .pane
                    .volume
                    .colorbar
                    .resolve(&self.settings, auto_range, log_scale);
                let range = resolved.range;
                let palette = &self.settings.palette;
                let canvas_size = [
                    size[0].ceil().max(1.0) as u32,
                    size[1].ceil().max(1.0) as u32,
                ];
                let raster_key = VolumeRasterKey {
                    volume: key.clone(),
                    layer_keys: layers.iter().map(|(cached, _)| cached.clone()).collect(),
                    size: canvas_size,
                    render_size: interactive_raster_size(
                        canvas_size,
                        !Self::refinement_settled(self.pane.volume.navigation_at),
                    ),
                    center: [center[0] - origin[0], center[1] - origin[1]],
                    scale,
                    rotation: self.pane.volume.rotation.0,
                    opacity: self.pane.volume.opacity,
                    back_brightness: self.settings.volume_back_brightness,
                    range,
                    logarithmic: log_scale,
                    visibility: self.pane.volume.visibility,
                    preset: self.settings.data_colormap(),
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
                let raster_is_current = self
                    .pane
                    .volume
                    .raster
                    .as_ref()
                    .is_some_and(|(cached, _)| cached == &raster_key);
                let preview = self.volume_raster_preview(&raster_key, &key);
                if !raster_is_current || hover_idle {
                    let colors = std::array::from_fn(|index| {
                        continuous_color(
                            index as f32 / 255.0,
                            self.settings.data_colormap(),
                            palette,
                        )
                    });
                    let request = VolumeRasterRequest {
                        key: raster_key,
                        layers: layers.into_iter().map(|(_, data)| data).collect(),
                        colors,
                    };
                    if hover_idle
                        && raster_is_current
                        && request.key.render_size == request.key.size
                    {
                        let mouse = ui.mouse_pos();
                        hover_hit = pick_volume_voxel(
                            &request,
                            [mouse[0] - origin[0], mouse[1] - origin[1]],
                            shape.len(),
                        );
                    }
                    if !raster_is_current {
                        self.request_volume_raster(request);
                    }
                }
                if let Some((displayed, texture, preview_min, preview_max)) = preview {
                    draw.add_image(
                        texture,
                        [origin[0] + preview_min[0], origin[1] + preview_min[1]],
                        [origin[0] + preview_max[0], origin[1] + preview_max[1]],
                        [0.0, 0.0],
                        [1.0, 1.0],
                        [1.0; 4],
                    );
                    let status = if displayed.render_size != displayed.size {
                        "Preview"
                    } else if raster_is_current {
                        "Settled"
                    } else {
                        "Updating"
                    };
                    render_status = Some((status, displayed.render_size, data.sampled));
                }
            }
            None if self
                .pane
                .volume
                .cache
                .as_ref()
                .is_some_and(|(_, result)| result.is_err()) =>
            {
                draw.add_text(
                    [origin[0] + 8.0, origin[1] + 8.0],
                    self.settings.palette.text,
                    self.pane
                        .volume
                        .cache
                        .as_ref()
                        .unwrap()
                        .1
                        .as_ref()
                        .err()
                        .unwrap(),
                )
            }
            None => {}
        }
        let axis_marks =
            self.volume_axis_marks(ui, selection, &slice, shape, bounds, center, scale);
        let hull = projected_volume_hull(bounds, center, scale, self.pane.volume.rotation);
        draw_axis_marks(
            ui,
            &draw,
            &axis_marks,
            center,
            scale,
            self.pane.volume.rotation,
            &hull,
            self.settings.palette.text,
            self.settings.volume_axis_label_gap,
            self.settings.volume_axis_tick_length,
        );
        drop(clip);
        // The legend toggle submits an ImGui widget that acquires its own draw list.
        drop(draw);
        draw_value_badge(
            ui,
            &self.settings.palette,
            origin,
            [origin[0] + size[0], origin[1] + size[1]],
            &value_name,
            value_units.as_deref(),
        );
        if self.session.pending_export.is_none() {
            if let Some((status, render_size, source_sampled)) = render_status {
                let source = if source_sampled {
                    "Sampled voxel detail"
                } else {
                    "Native voxel detail"
                };
                let detail = format!("{} × {} px\n{source}", render_size[0], render_size[1]);
                draw_resolution_control(
                    ui,
                    &ui.get_window_draw_list(),
                    &self.settings.palette,
                    origin,
                    [origin[0] + size[0], origin[1] + size[1]],
                    status,
                    &detail,
                    resolution_limit,
                    &mut self.pane.volume.resolution,
                    self.settings.tutorial_tips,
                    "volume",
                    false,
                );
            }
        }
        if let Some(hit) = hover_hit {
            if let Some(text) = self.volume_voxel_tooltip_text(selection, &hit) {
                show_plain_tip(ui, &text);
            }
        }
        let exporting = self.session.pending_export.is_some();
        let legend_x = origin[0] + size[0] + PANEL_GAP;
        let legend = FigureLegendGeometry::beside(
            origin,
            legend_x,
            legend_width,
            size[1],
            origin[1] + size[1],
            plot_nav_height(encoding_supported, false),
            exporting,
        );
        self.pane.figure_legend_rect = Some(legend.export_rect);
        let range_changed = draw_colorbar(
            ui,
            ColorbarDrawContext {
                id: "volume",
                origin: legend.origin,
                size: legend.size,
                bottom_reserve: 28.0,
                value_units: value_units.as_deref(),
                state: &mut self.pane.volume.colorbar,
                resolved: &mut resolved,
                logarithmic: &mut self.pane.volume.log_scale,
                pending: false,
                presentation: ColorbarPresentation::from_settings(&self.settings, !exporting),
            },
        );
        if range_changed || self.pane.volume.colorbar.is_dragging() {
            self.pane.volume.navigation_at = Some(Instant::now());
        }
        let (nav, visibility_changed) = if exporting {
            (PlotNavAction::None, ValueVisibilityChange::default())
        } else {
            draw_visibility_navigation(
                ui,
                "volume",
                [origin[0] + available[0] - legend_width, origin[1]],
                legend_width,
                self.pane.volume.zoom,
                &mut self.pane.volume.visibility,
                &self.settings.palette,
                self.settings.tutorial_tips,
                None,
                encoding_supported,
            )
        };
        if visibility_changed.encoding_changed {
            self.pane.value_visibility.encoding = self.pane.volume.visibility.encoding;
            self.invalidate_value_encoding_caches();
        }
        if visibility_changed.changed {
            self.pane.profile.cache = None;
        }
        match nav {
            PlotNavAction::Reset => {
                self.pane.volume.rotation = VolumeRotation::from_angles(0.65, 0.45);
                self.pane.volume.axis_corner = [0.5; 3];
                self.pane.volume.projection = Some(VolumeProjection::Isometric);
                self.pane.volume.zoom = 1.0;
                self.pane.volume.pan = [0.0, 0.0];
            }
            PlotNavAction::ZoomOut => {
                self.pane.volume.zoom =
                    (self.pane.volume.zoom / 1.1).clamp(0.35, self.settings.volume_max_zoom);
            }
            PlotNavAction::ZoomIn => {
                self.pane.volume.zoom =
                    (self.pane.volume.zoom * 1.1).clamp(0.35, self.settings.volume_max_zoom);
            }
            PlotNavAction::None | PlotNavAction::Center => {}
        }
        if previous_camera.0 != self.pane.volume.zoom {
            self.note_volume_zoom();
        } else if previous_camera.1 != self.pane.volume.pan
            || previous_camera.2 != self.pane.volume.rotation.0
        {
            self.pane.volume.navigation_at = Some(Instant::now());
        }
    }

    fn volume_axis_marks(
        &mut self,
        ui: &Ui,
        selection: &Selection,
        slice: &VolumeSlice,
        shape: &[usize],
        bounds: [[f32; 2]; 3],
        center: [f32; 2],
        scale: [f32; 3],
    ) -> Vec<AxisMark> {
        let mut marks = Vec::new();
        // Put the axes on the volume edges and offset only their ticks and labels.
        let origin = front_axis_corner(
            self.pane.volume.rotation,
            self.pane.volume.axis_corner,
            bounds,
        );
        for slot in 0..slice.visible_count() {
            let axis = slice.axes[slot].unwrap();
            let outward = (slot + 1) % 3;
            let mut end = origin;
            end[slot] = if origin[slot] == bounds[slot][0] {
                bounds[slot][1]
            } else {
                bounds[slot][0]
            };
            let from_screen = project_rotated(origin, center, scale, self.pane.volume.rotation).0;
            let to_screen = project_rotated(end, center, scale, self.pane.volume.rotation).0;
            let pixels = (to_screen[0] - from_screen[0]).hypot(to_screen[1] - from_screen[1]);
            let label_outward = axis_label_direction(from_screen, to_screen, center);
            // Short segments let each part of an axis take its own place in depth order.
            for segment in 0..16 {
                let mut from = origin;
                let mut to = origin;
                from[slot] = origin[slot] + (end[slot] - origin[slot]) * segment as f32 / 16.0;
                to[slot] = origin[slot] + (end[slot] - origin[slot]) * (segment + 1) as f32 / 16.0;
                marks.push(AxisMark::Line {
                    from,
                    to,
                    thickness: 1.5,
                });
            }
            let mut far = end;
            let offset = |axis: usize, pixels: f32| pixels / scale[axis].max(1.0);
            far[slot] += (end[slot] - origin[slot]).signum() * offset(slot, 9.0);
            let outward_direction = if origin[outward] == bounds[outward][1] {
                1.0
            } else {
                -1.0
            };
            far[outward] += outward_direction * offset(outward, 18.0);
            marks.push(AxisMark::AxisName {
                point: far,
                outward: label_outward,
                label: volume_axis_label(&self.pane.coordinate_controls, slot, axis),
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
                marks.push(AxisMark::Tick {
                    point,
                    outward: label_outward,
                });
                // Text keeps its exterior anchor, independently of the inward stroke.
                let mut label_point = point;
                label_point[outward] += outward_direction * offset(outward, 18.0);
                let label = self.coordinate_label(selection, axis, index);
                marks.push(AxisMark::Text {
                    point: label_point,
                    outward: label_outward,
                    label: super::AxisTickLabel::new(index, &label).centered(ui),
                });
            }
        }
        marks
    }
}

enum AxisMark {
    Tick {
        point: [f32; 3],
        outward: [f32; 2],
    },
    Line {
        from: [f32; 3],
        to: [f32; 3],
        thickness: f32,
    },
    Text {
        point: [f32; 3],
        outward: [f32; 2],
        label: String,
    },
    AxisName {
        point: [f32; 3],
        outward: [f32; 2],
        label: String,
    },
}
