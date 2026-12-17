use super::super::*;
use super::{draw_geo_controls, observation_color, pixel_hover_distance};
use std::sync::OnceLock;

#[cfg(test)]
mod data;
mod pics;
use pics::draw_pics_overlay;

pub(crate) struct GeoSource {
    pub(super) selection: Selection,
    pub(super) shape: Vec<usize>,
    pub(super) geolocation: Geolocation,
    pub(super) has_pixel_bounds: bool,
    pub(super) slice_axis_name: String,
    pub(super) pinned_axis_name: String,
    pub(super) slice_axis_tip: String,
    pub(super) pinned_axis_tip: String,
}

fn regular_grid_axes(file: &File, shape: &[usize], geolocation: &Geolocation) -> bool {
    if shape.len() < 2 {
        return false;
    }
    let rows = shape[shape.len() - 2];
    let columns = shape[shape.len() - 1];
    file.dataset_info(&geolocation.latitude)
        .ok()
        .is_some_and(|info| info.numeric && info.shape == [rows])
        && file
            .dataset_info(&geolocation.longitude)
            .ok()
            .is_some_and(|info| info.numeric && info.shape == [columns])
}

pub(crate) fn coastlines() -> &'static Vec<Vec<[f32; 2]>> {
    static LINES: OnceLock<Vec<Vec<[f32; 2]>>> = OnceLock::new();
    LINES.get_or_init(|| {
        let mut paths = Vec::new();
        let mut path = Vec::new();
        for line in include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/coastline_110m.txt"
        ))
        .lines()
        {
            if line.is_empty() {
                if path.len() > 1 {
                    paths.push(std::mem::take(&mut path));
                }
            } else if !line.starts_with('#') {
                let mut parts = line.split_whitespace();
                if let (Some(lon), Some(lat)) = (parts.next(), parts.next()) {
                    if let (Ok(lon), Ok(lat)) = (lon.parse(), lat.parse()) {
                        path.push([lon, lat]);
                    }
                }
            }
        }
        if path.len() > 1 {
            paths.push(path);
        }
        paths
    })
}

fn project(origin: [f32; 2], size: [f32; 2], view: MapViewport, lon: f32, lat: f32) -> [f32; 2] {
    view.project(origin, size, lon, lat)
}

fn visible_map_rect(
    origin: [f32; 2],
    size: [f32; 2],
    canvas: [f32; 2],
    canvas_size: [f32; 2],
    view: MapViewport,
) -> ([f32; 2], [f32; 2]) {
    let top_left = project(origin, size, view, -180.0, 90.0);
    let bottom_right = project(origin, size, view, 180.0, -90.0);
    (
        [top_left[0].max(canvas[0]), top_left[1].max(canvas[1])],
        [
            bottom_right[0].min(canvas[0] + canvas_size[0]),
            bottom_right[1].min(canvas[1] + canvas_size[1]),
        ],
    )
}

#[cfg(test)]
mod badge_position_tests {
    use super::*;

    #[test]
    fn badge_follows_visible_map_edges_and_returns_on_reset() {
        let origin = [100.0, 200.0];
        let size = [400.0, 200.0];
        let canvas = [80.0, 100.0];
        let canvas_size = [440.0, 400.0];
        let initial = visible_map_rect(origin, size, canvas, canvas_size, MapViewport::default());
        assert_eq!(initial, ([100.0, 200.0], [500.0, 400.0]));

        let zoomed = MapViewport {
            center: [0.0, 0.0],
            zoom: 2.0,
        };
        assert_eq!(
            visible_map_rect(origin, size, canvas, canvas_size, zoomed),
            ([80.0, 100.0], [520.0, 500.0])
        );
        let panned = MapViewport {
            center: [90.0, 0.0],
            zoom: 2.0,
        };
        assert_eq!(
            visible_map_rect(origin, size, canvas, canvas_size, panned),
            ([80.0, 100.0], [500.0, 500.0])
        );
        assert_eq!(
            visible_map_rect(origin, size, canvas, canvas_size, MapViewport::default()),
            initial
        );
    }

    #[test]
    fn grid_labels_use_cardinal_directions() {
        assert_eq!(format_longitude(-120), "120°W");
        assert_eq!(format_longitude(0), "0°");
        assert_eq!(format_longitude(45), "45°E");
        assert_eq!(format_latitude(-30), "30°S");
        assert_eq!(format_latitude(0), "0°");
        assert_eq!(format_latitude(60), "60°N");
    }

    #[test]
    fn longitude_near_keeps_nearby_values_exact_and_unwraps_across_the_date_line() {
        assert_eq!(longitude_near(-87.0, -120.0), -87.0);
        assert_eq!(longitude_near(179.5, -179.5), -180.5);
        assert_eq!(longitude_near(-179.5, 179.5), 180.5);
    }

    #[test]
    fn filled_footprints_disable_antialiased_fringe_for_seamless_tiles() {
        use dear_app::imgui::{Condition, Context};
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([160.0, 120.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        {
            let ui = context.frame();
            ui.window("Footprint seams")
                .position([0.0, 0.0], Condition::Always)
                .size([160.0, 120.0], Condition::Always)
                .build(|| {
                    let draw = ui.get_window_draw_list();
                    for (index, filled_footprints) in [false, true].into_iter().enumerate() {
                        let offset = index as f32 * 40.0;
                        with_seamless_footprint_fills(&draw, filled_footprints, || {
                            draw.add_quad_filled(
                                [20.0 + offset, 40.0],
                                [30.0 + offset, 40.0],
                                [30.0 + offset, 50.0],
                                [20.0 + offset, 50.0],
                                [1.0, 1.0, 1.0, 1.0],
                            );
                        });
                    }
                });
        }
        let frame = context.render_legacy();
        let vertices = frame
            .draw_data()
            .draw_lists()
            .flat_map(|list| list.vtx_buffer().iter().copied())
            .collect::<Vec<_>>();
        let in_tiles = |vertex: &&dear_app::imgui::DrawVert| {
            (19.0..=71.0).contains(&vertex.pos[0]) && (39.0..=51.0).contains(&vertex.pos[1])
        };
        let tile_vertices = vertices.iter().filter(in_tiles).collect::<Vec<_>>();
        let white = tile_vertices
            .iter()
            .filter(|vertex| vertex.rgba() == [255, 255, 255, 255])
            .count();
        let transparent = tile_vertices
            .iter()
            .filter(|vertex| vertex.rgba()[3] == 0)
            .count();
        assert_eq!(tile_vertices.len(), 12);
        assert_eq!(white, 8);
        assert_eq!(
            transparent, 4,
            "only the anti-aliased quad should emit transparent fringe vertices"
        );
    }
}

fn longitude_near(longitude: f32, reference: f32) -> f32 {
    if (longitude - reference).abs() <= 180.0 {
        longitude
    } else {
        reference + (longitude - reference + 180.0).rem_euclid(360.0) - 180.0
    }
}

pub(super) fn with_seamless_footprint_fills<R>(
    draw: &dear_app::imgui::DrawListMut<'_>,
    filled_footprints: bool,
    f: impl FnOnce() -> R,
) -> R {
    if filled_footprints {
        draw.with_draw_flags(dear_app::imgui::DrawFlags::AA_FILL, false, f)
    } else {
        f()
    }
}

pub(super) const GRID_LABEL_FONT_SIZE: f32 = 11.0;
pub(super) const LONGITUDE_LABEL_GAP: f32 = 46.0;
pub(super) const LATITUDE_LABEL_GAP: f32 = 24.0;

pub(super) fn format_longitude(longitude: i32) -> String {
    match longitude {
        0 => "0°".to_owned(),
        value if value > 0 => format!("{value}°E"),
        value => format!("{}°W", value.unsigned_abs()),
    }
}

pub(super) fn format_latitude(latitude: i32) -> String {
    match latitude {
        0 => "0°".to_owned(),
        value if value > 0 => format!("{value}°N"),
        value => format!("{}°S", value.unsigned_abs()),
    }
}

pub(super) fn grid_label_colors(palette: &Palette) -> ([f32; 4], [f32; 4]) {
    let text = mix_color(palette.muted, palette.text, 0.35);
    let mut background = palette.background;
    background[3] = 0.78;
    (text, background)
}

pub(super) fn draw_grid_label(
    draw: &dear_app::imgui::DrawListMut<'_>,
    position: [f32; 2],
    text_size: [f32; 2],
    label: &str,
    text_color: [f32; 4],
    background: [f32; 4],
) {
    draw.add_rect(
        [position[0] - 3.0, position[1] - 1.0],
        [
            position[0] + text_size[0] + 3.0,
            position[1] + text_size[1] + 1.0,
        ],
        background,
    )
    .filled(true)
    .build();
    draw.add_text(position, text_color, label);
}

#[allow(clippy::too_many_arguments)]
fn draw_world_grid_labels(
    ui: &Ui,
    draw: &dear_app::imgui::DrawListMut<'_>,
    frame_min: [f32; 2],
    frame_size: [f32; 2],
    origin: [f32; 2],
    map_size: [f32; 2],
    view: MapViewport,
    grid_step: usize,
    palette: &Palette,
) {
    let right = frame_min[0] + frame_size[0];
    let bottom = frame_min[1] + frame_size[1];
    let (text_color, background) = grid_label_colors(palette);
    ui.with_font_and_size(Some(ui.current_font()), GRID_LABEL_FONT_SIZE, || {
        let mut last_x = f32::NEG_INFINITY;
        for longitude in (-180_i32..=180).step_by(grid_step) {
            if longitude.abs() == 180 {
                continue;
            }
            let x = project(origin, map_size, view, longitude as f32, 0.0)[0];
            if x < frame_min[0] || x > right || x - last_x < LONGITUDE_LABEL_GAP {
                continue;
            }
            last_x = x;
            let label = format_longitude(longitude);
            let text_size = ui.calc_text_size(&label);
            let position = [
                (x - text_size[0] * 0.5).clamp(frame_min[0] + 4.0, right - text_size[0] - 4.0),
                bottom - text_size[1] - 4.0,
            ];
            draw_grid_label(draw, position, text_size, &label, text_color, background);
        }

        let mut last_y = f32::INFINITY;
        for latitude in (-90_i32..=90).step_by(grid_step) {
            if latitude.abs() == 90 {
                continue;
            }
            let y = project(origin, map_size, view, 0.0, latitude as f32)[1];
            if y < frame_min[1] || y > bottom || last_y - y < LATITUDE_LABEL_GAP {
                continue;
            }
            last_y = y;
            let label = format_latitude(latitude);
            let text_size = ui.calc_text_size(&label);
            let position = [
                frame_min[0] + 4.0,
                (y - text_size[1] * 0.5).clamp(frame_min[1] + 2.0, bottom - text_size[1] - 2.0),
            ];
            draw_grid_label(draw, position, text_size, &label, text_color, background);
        }
    });
}

pub(super) fn geospatial_point_budget(
    base: usize,
    zoom_factor: f32,
    zoom: f32,
    total: usize,
    limit: usize,
) -> usize {
    let level = zoom.log2().floor().max(0.0) as i32;
    ((base as f64 * (zoom_factor as f64).powi(level)) as usize)
        .min(total)
        .min(limit)
}

pub(super) fn geospatial_source_points(shape: &[usize], time: Option<usize>) -> usize {
    let plane = match shape {
        [rows, columns] => rows.saturating_mul(*columns),
        [_, rows, columns] | [_, rows, columns, _] => rows.saturating_mul(*columns),
        _ => return 0,
    };
    let slices = if shape.len() >= 3 && time.is_none() {
        shape[0]
    } else {
        1
    };
    plane.saturating_mul(slices)
}

impl App {
    pub(super) fn geo_point_budget(&mut self, native_points: Option<usize>, zoom: f32) -> usize {
        let Some(native_points) = native_points else {
            return self
                .settings
                .map_max_points
                .min(self.settings.map_render_max_points);
        };
        let policy = (
            self.geo.resolution.mode,
            if self.geo.resolution.mode == ResolutionMode::Fixed {
                self.geo.resolution.percent
            } else {
                0
            },
        );
        if self.geo.resolution_policy != Some(policy) {
            if self.geo.resolution_policy.is_some() {
                self.geo.map_cache = None;
                self.geo.map_job.cancel();
                self.geo.map_load_generation.fetch_add(1, Ordering::Relaxed);
            }
            self.geo.resolution_policy = Some(policy);
        }
        match self.geo.resolution.mode {
            ResolutionMode::Adaptive => geospatial_point_budget(
                self.settings.map_max_points,
                self.settings.map_zoom_detail_factor,
                zoom,
                native_points,
                self.settings.map_render_max_points,
            ),
            ResolutionMode::Fixed => fixed_sample_budget(
                native_points,
                self.geo.resolution.percent,
                self.settings.map_render_max_points,
            ),
        }
    }

    pub(super) fn visible_geo_data(
        &self,
        key: Option<&MapKey>,
    ) -> Option<&Result<MapData, String>> {
        let key = key?;
        let (cached, result) = self.geo.map_cache.as_ref()?;
        if cached == key {
            return Some(result);
        }
        let request_suspended =
            self.geo.map_job.is_busy() || self.geo.map_job.is_cancelled_for(key);
        let loading_same_source = cached.version == key.version
            && cached.file == key.file
            && cached.path == key.path
            && result.is_ok()
            && request_suspended;
        loading_same_source.then_some(result)
    }

    pub(crate) fn selected_geo_source(&mut self) -> Option<GeoSource> {
        let selection = self.session.selection.clone()?;
        let entry = find_entry(&self.session.files[selection.file].tree, &selection.path)?;
        let shape = match &entry.kind {
            Kind::Dataset {
                shape,
                numeric: true,
            } if matches!(shape.len(), 2..=4) && shape.iter().all(|&size| size > 0) => {
                shape.clone()
            }
            _ => return None,
        };
        let cache_key = (selection.file, selection.path.clone());
        if !self.dataset.tree_geolocation_cache.contains_key(&cache_key) {
            let result = self.session.files[selection.file]
                .geolocation_with_rules(&selection.path, &self.settings.dataset_rules);
            if let Err(error) = &result {
                self.show_notice(
                    NoticeKind::Error,
                    format!("Could not read dataset geolocation: {error}"),
                );
            }
            self.dataset
                .tree_geolocation_cache
                .insert(cache_key.clone(), result.ok().flatten());
        }
        let geolocation = self
            .dataset
            .tree_geolocation_cache
            .get(&cache_key)
            .cloned()
            .flatten()?;
        let has_pixel_bounds = geolocation.projected.as_ref().is_some_and(|projected| {
            (projected.x_bounds.is_some() && projected.y_bounds.is_some())
                || geolocation.deduce_bounds
        }) || (geolocation.latitude_bounds.is_some()
            && geolocation.longitude_bounds.is_some())
            || (geolocation.deduce_bounds
                && regular_grid_axes(&self.session.files[selection.file], &shape, &geolocation));
        Some(GeoSource {
            selection,
            shape,
            geolocation,
            has_pixel_bounds,
            slice_axis_name: control_axis_name(&self.dataset.coordinate_controls, 0),
            slice_axis_tip: control_axis_tip(&self.dataset.coordinate_controls, 0).to_owned(),
            pinned_axis_name: control_axis_name(&self.dataset.coordinate_controls, 3),
            pinned_axis_tip: control_axis_tip(&self.dataset.coordinate_controls, 3).to_owned(),
        })
    }

    fn try_fit_map_dataset(&mut self, key: Option<&MapKey>, scan_filter: ScanFilter) {
        if !self.geo.map_auto_fit_pending {
            return;
        }
        let (Some(key), Some((cached, result))) = (key, self.geo.map_cache.as_ref()) else {
            return;
        };
        if cached != key {
            return;
        }
        let extent = result
            .as_ref()
            .ok()
            .and_then(|data| geospatial_extent(&data.points, scan_filter));
        self.geo.map_auto_fit_pending = false;
        if let Some(extent) = extent {
            self.geo.map_viewport = MapViewport::fit(
                extent.center,
                extent.longitude_span,
                extent.latitude_span,
                self.settings.map_max_zoom,
            );
        }
    }

    pub(super) fn ensure_geo_data(
        &mut self,
        source: Option<&GeoSource>,
        options: GeoViewOptions,
        max_points: usize,
    ) -> Option<MapKey> {
        let source = source?;
        let key = MapKey {
            version: self.dataset_version(source.selection.file),
            file: source.selection.file,
            path: source.selection.path.clone(),
            time: options.time,
            spectral: options.pinned,
            max_points,
        };
        let mut completed = false;
        while let Some((running, event)) = self.geo.map_job.poll("Map worker stopped unexpectedly")
        {
            match event {
                JobEvent::Progress(data) => {
                    self.geo.map_cache = Some((running, Ok(data)));
                }
                JobEvent::Finished(result) => {
                    match result {
                        Ok((data, plane)) => {
                            if let Some(plane) = plane {
                                self.geo.map_plane = Some((
                                    MapPlaneKey {
                                        version: running.version,
                                        file: running.file,
                                        path: running.path.clone(),
                                        time: running.time.unwrap_or(0),
                                        spectral: running.spectral,
                                    },
                                    plane,
                                ));
                            }
                            self.geo.map_cache = Some((running, Ok(data)));
                        }
                        Err(error) => {
                            self.session
                                .notices
                                .error(format!("Could not load map data: {error}"));
                            self.geo.map_cache = Some((running, Err(error)));
                        }
                    }
                    completed = true;
                }
            }
        }
        if !completed && self.geo.map_job.is_busy() {
            return Some(key);
        }
        if self
            .geo
            .map_cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
        {
            return Some(key);
        }
        if self.geo.map_job.is_cancelled_for(&key) {
            return Some(key);
        }
        let file_path = self.session.file_paths[source.selection.file].clone();
        let path = source.selection.path.clone();
        let shape = source.shape.clone();
        let geolocation = source.geolocation.clone();
        let time = options.time;
        let spectral = options.pinned.min(shape[shape.len() - 1] - 1);
        let preview_points = match self.geo.resolution.mode {
            ResolutionMode::Adaptive => max_points.min(self.settings.map_max_points),
            ResolutionMode::Fixed => max_points,
        };
        let plane_key = MapPlaneKey {
            version: key.version,
            file: key.file,
            path: key.path.clone(),
            time: time.unwrap_or(0),
            spectral: key.spectral,
        };
        let cached_plane = self
            .geo
            .map_plane
            .as_ref()
            .filter(|(cached, _)| cached == &plane_key)
            .map(|(_, plane)| Arc::clone(plane));
        let generation = Arc::clone(&self.geo.map_load_generation);
        let expected_generation = generation.load(Ordering::Relaxed);
        let encoding = key.version.encoding;
        self.geo
            .map_job
            .start(key.clone(), move |job_cancelled, progress| {
                (|| {
                    let cancelled = || {
                        job_cancelled() || generation.load(Ordering::Relaxed) != expected_generation
                    };
                    if cancelled() {
                        return Err("Map request cancelled".into());
                    }
                    let file = open_dataset_reader(&file_path)?;
                    let (rows, columns) = if shape.len() >= 3 {
                        (shape[1], shape[2])
                    } else {
                        (shape[0], shape[1])
                    };
                    let single_time = shape.len() == 2 || shape[0] == 1 || time.is_some();
                    let cacheable = single_time
                        && rows
                            .checked_mul(columns)
                            .is_some_and(|count| count <= MAX_PLANE_CELLS);
                    let mut plane = cached_plane;
                    if cacheable {
                        let disk_key = MapPlaneCacheKey {
                            source: &file_path,
                            dataset: &path,
                            time: time.unwrap_or(0),
                            spectral,
                            rows,
                            columns,
                            encoding,
                        };
                        if plane.is_none() {
                            plane = load_map_plane(&disk_key).map(Arc::new);
                        }
                    }
                    if plane.is_none() && single_time && rows.saturating_mul(columns) > 100_000 {
                        if let Ok(preview) = load_map_preview_with_encoding(
                            &file,
                            &path,
                            &shape,
                            &geolocation,
                            time,
                            spectral,
                            preview_points,
                            encoding,
                        ) {
                            if !progress(preview) {
                                return Err("Map request cancelled".into());
                            }
                        }
                    }
                    if cacheable && plane.is_none() {
                        let disk_key = MapPlaneCacheKey {
                            source: &file_path,
                            dataset: &path,
                            time: time.unwrap_or(0),
                            spectral,
                            rows,
                            columns,
                            encoding,
                        };
                        let decoded = read_map_radiance_plane_with_cancel(
                            &file, &path, &shape, time, spectral, encoding, &cancelled,
                        )?;
                        if cancelled() {
                            return Err("Map request cancelled".into());
                        }
                        store_map_plane(&disk_key, &decoded);
                        plane = Some(Arc::new(decoded));
                    }
                    if cancelled() {
                        return Err("Map request cancelled".into());
                    }
                    let data = if let Some(decoded) = plane.as_deref() {
                        load_map_data_with_radiance_and_encoding(
                            &file,
                            &path,
                            &shape,
                            &geolocation,
                            time,
                            spectral,
                            max_points,
                            decoded,
                            encoding,
                        )?
                    } else {
                        load_map_data_with_encoding(
                            &file,
                            &path,
                            &shape,
                            &geolocation,
                            time,
                            spectral,
                            max_points,
                            encoding,
                        )?
                    };
                    Ok((data, plane))
                })()
            });
        Some(key)
    }

    pub(crate) fn draw_world_map_view(&mut self, ui: &Ui) {
        let exporting = self.session.pending_export.is_some();
        self.geo.visibility.encoding = self.workspace.value_visibility.encoding;
        let source = self.selected_geo_source();
        let source_id = source
            .as_ref()
            .map(|source| (source.selection.file, source.selection.path.clone()));
        if self.geo.map_auto_fit_source != source_id {
            self.geo.map_auto_fit_source = source_id;
            self.geo.map_auto_fit_pending =
                self.geo.map_auto_fit_source.is_some() && self.settings.map_auto_fit;
        }
        let encoding_supported = source.as_ref().is_some_and(|source| {
            self.session.files[source.selection.file]
                .numeric_packing(&source.selection.path)
                .ok()
                .flatten()
                .is_some()
        });
        self.geo.map_controls.sync_source(
            source
                .as_ref()
                .map(|source| (&source.selection, source.shape.as_slice())),
            self.settings.map_pinned_default,
            source
                .as_ref()
                .and_then(|source| source.geolocation.scan_direction.as_ref())
                .map_or(ScanFilter::Both, |scan| scan.default_filter),
            source
                .as_ref()
                .map_or(0, |source| source.geolocation.default_time),
        );
        let options = self.geo.map_controls.applied;
        let has_pixel_bounds = source
            .as_ref()
            .is_some_and(|source| source.has_pixel_bounds);
        let native_points = source
            .as_ref()
            .map(|source| geospatial_source_points(&source.shape, options.time));
        let max_points = self.geo_point_budget(native_points, self.geo.map_viewport.zoom);
        let key = self.ensure_geo_data(source.as_ref(), options, max_points);
        self.try_fit_map_dataset(key.as_ref(), options.scan_filter);
        let available = ui.content_region_avail();
        let legend_width = plot_value_panel_width(ui);
        let value_label = self.value_label();
        if available[0] <= legend_width + PANEL_GAP {
            empty_state(
                ui,
                &self.settings.palette,
                "Enlarge this panel to see the map and its controls.",
            );
            return;
        }
        let legend_gap = PANEL_GAP;
        let controls_height = if self.geo.map_footer_height > 0.0 {
            self.geo.map_footer_height
        } else {
            geo_controls_height(
                ui,
                &self.settings,
                source.as_ref().map_or(0, |source| source.shape.len()),
                source
                    .as_ref()
                    .is_some_and(|source| source.geolocation.scan_direction.is_some()),
            )
        };
        let content_start_y = ui.cursor_pos_y();
        let map_area = [
            (available[0] - legend_width - legend_gap).max(1.0),
            (available[1] - controls_height).max(1.0),
        ];
        let map_width = map_area[0].min(map_area[1] * 2.0);
        let map_size = [map_width, map_width * 0.5];
        let cursor = ui.cursor_screen_pos();
        self.session.view_rect = [cursor[0], cursor[1], available[0], map_area[1]];
        let origin = [
            cursor[0] + (map_area[0] - map_width) * 0.5,
            cursor[1] + (map_area[1] - map_size[1]) * 0.5,
        ];
        let captured = resolution_captures_pointer(ui, &self.geo.resolution);
        ui.set_next_item_allow_overlap();
        ui.invisible_button("##map_canvas", map_area);
        let controls_cursor = ui.cursor_screen_pos();
        let mouse = ui.io().mouse_pos();
        let inside = mouse[0] >= cursor[0]
            && mouse[0] <= cursor[0] + map_area[0]
            && mouse[1] >= cursor[1]
            && mouse[1] <= cursor[1] + map_area[1];
        let hovered = ui.is_item_hovered() && inside && !captured;
        if !captured && hovered && ui.io().mouse_wheel() != 0.0 {
            self.geo.map_auto_fit_pending = false;
            let factor = self.settings.map_zoom_factor.powf(ui.io().mouse_wheel());
            self.geo.map_viewport.zoom_at(
                origin,
                map_size,
                mouse,
                factor,
                self.settings.map_max_zoom,
            );
        }
        if !captured
            && ui.is_item_active()
            && ui.is_mouse_dragging(dear_app::imgui::MouseButton::Left)
        {
            self.geo.map_auto_fit_pending = false;
            self.geo.map_viewport.pan(map_size, ui.io().mouse_delta());
        }
        let view = self.geo.map_viewport;
        let (frame_min, frame_max) = visible_map_rect(origin, map_size, cursor, map_area, view);
        let frame_size = [
            (frame_max[0] - frame_min[0]).max(1.0),
            (frame_max[1] - frame_min[1]).max(1.0),
        ];
        let detail_enabled = view.zoom >= self.settings.earth_background_map_zoom;
        if detail_enabled {
            let visible = map_earth_detail_bounds(view, origin, map_size, frame_min, frame_max);
            let pixels_per_degree = map_detail_pixels_per_degree(
                map_size,
                view.zoom,
                ui.io().display_framebuffer_scale(),
            );
            self.ensure_earth_detail(
                visible,
                pixels_per_degree,
                self.settings.earth_background_detail_buffer,
            );
        }
        self.session.figure_rect = [frame_min[0], frame_min[1], frame_size[0], frame_size[1]];
        let draw = ui.get_window_draw_list();
        let palette = &self.settings.palette;
        let ocean = palette.panel;
        draw.add_rect(
            frame_min,
            [frame_min[0] + frame_size[0], frame_min[1] + frame_size[1]],
            ocean,
        )
        .filled(true)
        .build();
        let _clip = draw.push_clip_rect(
            frame_min,
            [frame_min[0] + frame_size[0], frame_min[1] + frame_size[1]],
            true,
        );
        if let Some(textures) = self.earth_render_textures(detail_enabled) {
            // Transform the whole image with the map; the snug frame clips the
            // zoomed image before it can reach the controls or blank margins.
            draw.add_image(
                textures.base,
                project(origin, map_size, view, -180.0, 90.0),
                project(origin, map_size, view, 180.0, -90.0),
                [0.0, 0.0],
                [1.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
            );
            if let Some((detail, bounds)) = textures.detail {
                draw.add_image(
                    detail,
                    project(
                        origin,
                        map_size,
                        view,
                        bounds.west as f32,
                        bounds.north as f32,
                    ),
                    project(
                        origin,
                        map_size,
                        view,
                        bounds.east as f32,
                        bounds.south as f32,
                    ),
                    [0.0, 0.0],
                    [1.0, 1.0],
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
        }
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
            let x = project(origin, map_size, view, lon as f32, 0.0)[0];
            draw.add_line([x, frame_min[1]], [x, frame_min[1] + frame_size[1]], grid)
                .build();
        }
        for lat in (-90..=90).step_by(grid_step) {
            let y = project(origin, map_size, view, 0.0, lat as f32)[1];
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
                    project(origin, map_size, view, segment[0][0], segment[0][1]),
                    project(origin, map_size, view, segment[1][0], segment[1][1]),
                    shore,
                )
                .thickness(1.1)
                .build();
            }
        }
        draw.add_rect(
            frame_min,
            [frame_min[0] + frame_size[0], frame_min[1] + frame_size[1]],
            palette.border,
        )
        .build();
        let mut nearest: Option<(&MapPoint, f32)> = None;
        let map_data = self.visible_geo_data(key.as_ref());
        let mut log_scale = self.geo.map_log_scale;
        let map_auto_range = map_data
            .and_then(|result| result.as_ref().ok())
            .and_then(|data| data.ranges.select(log_scale));
        let mut resolved = self
            .geo
            .map_colorbar
            .resolve(&self.settings, map_auto_range, log_scale);
        let range = resolved.range;
        let aggregated = map_data
            .and_then(|result| result.as_ref().ok())
            .is_some_and(|data| data.aggregated);
        let map_ok = matches!(map_data, Some(Ok(_)));
        let map_error = map_data.and_then(|result| result.as_ref().err()).cloned();
        let mut export_legend_rect = None;
        if let Some(Ok(data)) = map_data {
            let stride = geo_point_stride(data.points.len(), max_points);
            let dense = data.points.len().div_ceil(stride) > DENSE_GEO_POINT_THRESHOLD;
            let filled_footprints = options.pixel_style == 2;
            let draw_points = || {
                for special_pass in [false, true] {
                    for point in data.points.iter().step_by(stride) {
                        if !options.scan_filter.allows(point.scan_direction) {
                            continue;
                        }
                        if point.special.is_some() != special_pass {
                            continue;
                        }
                        if !self.geo.visibility.allows_class(point.value, point.special) {
                            continue;
                        }
                        let p = project(origin, map_size, view, point.longitude, point.latitude);
                        let center_visible = p[0] >= frame_min[0] - 4.0
                            && p[0] <= frame_min[0] + frame_size[0] + 4.0
                            && p[1] >= frame_min[1] - 4.0
                            && p[1] <= frame_min[1] + frame_size[1] + 4.0;
                        let polygon = if matches!(options.pixel_style, 1 | 2) {
                            point.footprint.map(|footprint| {
                                footprint.map(|corner| {
                                    project(
                                        origin,
                                        map_size,
                                        view,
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
                            observation_color(point, range, &self.settings, palette, log_scale);
                        color[3] *= options.opacity;
                        match options.pixel_style {
                            1 | 2 if polygon.is_some() => {
                                let polygon = polygon.unwrap();
                                if options.pixel_style == 2 {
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
                                    )
                                }
                            }
                            _ if filled_footprints && !dense => {
                                draw.with_draw_flags(
                                    dear_app::imgui::DrawFlags::AA_FILL,
                                    true,
                                    || {
                                        draw_geo_point(
                                            &draw,
                                            p,
                                            self.settings.map_point_radius,
                                            color,
                                            false,
                                        );
                                    },
                                );
                            }
                            _ => draw_geo_point(
                                &draw,
                                p,
                                self.settings.map_point_radius,
                                color,
                                dense,
                            ),
                        }
                        if hovered {
                            if let Some(distance) = pixel_hover_distance(
                                mouse,
                                p,
                                polygon.as_ref(),
                                options.pixel_style,
                            ) {
                                if nearest.is_none_or(|(_, previous)| distance <= previous) {
                                    nearest = Some((point, distance));
                                }
                            }
                        }
                    }
                }
            };
            with_seamless_footprint_fills(&draw, filled_footprints, draw_points);
        }
        let mut render_badge: Option<(&'static str, String)> = None;
        if self.session.pending_export.is_none() {
            if let Some(Ok(data)) = map_data {
                let current = self
                    .geo
                    .map_cache
                    .as_ref()
                    .is_some_and(|(cached, _)| key.as_ref() == Some(cached));
                let (status, mut detail) = geo_render_badge(data, current);
                if self.geo.resolution.mode == ResolutionMode::Fixed {
                    if let Some(native) = native_points.filter(|&native| native > 0) {
                        let effective = effective_fixed_percent(
                            fixed_sample_budget(
                                native,
                                self.geo.resolution.percent,
                                self.settings.map_render_max_points,
                            ),
                            native,
                        );
                        if effective < self.geo.resolution.percent {
                            detail.push_str(&format!(" · {effective}% effective"));
                        }
                    }
                }
                render_badge = Some((status, detail));
            }
        }
        let nearest =
            nearest.map(|(point, _)| (point.latitude, point.longitude, point.value, point.special));
        if self.settings.map_grid_labels {
            draw_world_grid_labels(
                ui, &draw, frame_min, frame_size, origin, map_size, view, grid_step, palette,
            );
        }
        drop(_clip);
        drop(draw);
        let hovered_pics = if options.show_pics {
            draw_pics_overlay(
                ui,
                origin,
                map_size,
                frame_min,
                frame_size,
                view,
                &self.settings.pics_sites,
                self.geo.selected_site_group.as_deref(),
                self.geo.selected_pics,
                palette,
                !captured,
            )
        } else {
            false
        };
        if let Some((status, detail)) = render_badge {
            draw_resolution_control(
                ui,
                &ui.get_window_draw_list(),
                palette,
                frame_min,
                frame_max,
                status,
                &detail,
                &mut self.geo.resolution,
                self.settings.tutorial_tips,
                "map",
                exporting,
            );
        }
        if map_ok {
            let legend_x = cursor[0] + map_area[0] + legend_gap;
            let legend_origin = if exporting {
                [legend_x, cursor[1]]
            } else {
                [
                    legend_x,
                    cursor[1] + plot_nav_height(encoding_supported, true),
                ]
            };
            let legend_size = if exporting {
                [legend_width, map_area[1]]
            } else {
                [
                    legend_width,
                    (map_area[1] - plot_nav_height(encoding_supported, true)).max(1.0),
                ]
            };
            export_legend_rect = Some([legend_x, cursor[1], legend_width, map_area[1]]);
            draw_heatmap_legend(
                ui,
                "world",
                legend_origin,
                legend_size,
                &value_label,
                self.dataset
                    .label_metadata
                    .units
                    .as_deref()
                    .filter(|_| self.settings.show_value_units),
                &mut self.geo.map_colorbar,
                &mut resolved,
                &mut log_scale,
                false,
                self.settings.data_colormap(),
                palette,
                self.settings.display_decimals,
                self.settings.tutorial_tips,
                !exporting,
                self.settings.colorbar_range_drag,
            );
            if let Some((latitude, longitude, value, special)) = nearest.filter(|_| !hovered_pics) {
                show_plain_tip(
                    ui,
                    &format!(
                        "Lat {:.3}°, Lon {:.3}°\n{}: {}",
                        latitude,
                        longitude,
                        if aggregated { "Mean value" } else { "Value" },
                        self.dataset.label_metadata.value_tooltip(
                            &format_value(value, self.settings.display_decimals),
                            special,
                            &self.settings
                        )
                    ),
                );
            }
        }
        if let Some(error) = map_error {
            inline_error(
                ui,
                &self.settings.palette,
                format!("Map unavailable: {error}"),
            );
        } else if !map_ok && source.is_none() {
            empty_state(
                ui,
                &self.settings.palette,
                "Select a geolocated dataset to show observations.",
            );
        }
        self.session.figure_legend_rect = export_legend_rect;
        self.geo.map_log_scale = log_scale;
        let nav_width = legend_width;
        let (nav, visibility_changed) = if exporting {
            (PlotNavAction::None, ValueVisibilityChange::default())
        } else {
            draw_visibility_navigation(
                ui,
                "world",
                [cursor[0] + available[0] - nav_width, cursor[1]],
                nav_width,
                self.geo.map_viewport.zoom,
                &mut self.geo.visibility,
                palette,
                self.settings.tutorial_tips,
                Some(source.is_some()),
                encoding_supported,
            )
        };
        if visibility_changed.encoding_changed {
            self.workspace.value_visibility.encoding = self.geo.visibility.encoding;
            self.invalidate_value_encoding_caches();
        }
        if visibility_changed.changed {
            self.profile.cache = None;
        }
        match nav {
            PlotNavAction::Reset => {
                self.geo.map_auto_fit_pending = false;
                self.geo.map_viewport = MapViewport::default();
            }
            PlotNavAction::Center => {
                self.geo.map_auto_fit_pending = true;
                self.try_fit_map_dataset(key.as_ref(), options.scan_filter);
            }
            PlotNavAction::ZoomOut | PlotNavAction::ZoomIn => {
                self.geo.map_auto_fit_pending = false;
                let step = if nav == PlotNavAction::ZoomIn { 1 } else { -1 };
                let center = [origin[0] + map_size[0] * 0.5, origin[1] + map_size[1] * 0.5];
                self.geo.map_viewport.zoom_at(
                    origin,
                    map_size,
                    center,
                    self.settings.map_zoom_factor.powi(step),
                    self.settings.map_max_zoom,
                );
            }
            PlotNavAction::None => {}
        }
        ui.set_cursor_screen_pos(controls_cursor);
        let slice_axis_name = source
            .as_ref()
            .map_or("axis 0", |source| source.slice_axis_name.as_str());
        let pinned_axis_name = source
            .as_ref()
            .map_or("axis 3", |source| source.pinned_axis_name.as_str());
        let changes = draw_geo_controls(
            ui,
            "map",
            &mut self.geo.map_controls,
            source.as_ref().map(|source| source.shape.as_slice()),
            slice_axis_name,
            pinned_axis_name,
            source.as_ref().map_or(["", ""], |source| {
                [
                    source.slice_axis_tip.as_str(),
                    source.pinned_axis_tip.as_str(),
                ]
            }),
            has_pixel_bounds,
            source
                .as_ref()
                .is_some_and(|source| source.geolocation.scan_direction.is_some()),
            &mut self.geo.selected_pics,
            &mut self.geo.selected_site_group,
            &self.settings,
        );
        if changes.site_changed {
            self.geo.map_auto_fit_pending = false;
            if let Some(site) = self
                .geo
                .selected_pics
                .checked_sub(1)
                .and_then(|index| self.settings.pics_sites.get(index))
            {
                self.geo.map_viewport.center = site.center;
                self.geo.map_viewport.zoom = self.settings.map_site_zoom;
                self.geo.map_viewport.clamp();
            } else {
                self.geo.map_viewport = MapViewport::default();
            }
        }
        if changes.refresh_data {
            self.geo.map_job.cancel();
            self.geo.map_load_generation.fetch_add(1, Ordering::Relaxed);
        }
        // Use the measured footer on the next frame so controls meet the bottom edge.
        self.geo.map_footer_height = (ui.cursor_pos_y() - content_start_y - map_area[1]).max(1.0);
    }
}
