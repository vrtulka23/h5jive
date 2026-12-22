use super::super::*;
use super::figure_layout::FigureLegendGeometry;

pub(crate) struct GeoSource {
    pub(crate) rgb: bool,
    pub(crate) selection: Selection,
    pub(crate) shape: Vec<usize>,
    pub(crate) geolocation: Geolocation,
    pub(crate) latitude_unit: Option<String>,
    pub(crate) longitude_unit: Option<String>,
    pub(crate) has_pixel_bounds: bool,
    pub(crate) slice_axis_name: String,
    pub(crate) pinned_axis_name: String,
    pub(crate) slice_axis_tip: String,
    pub(crate) pinned_axis_tip: String,
}

pub(super) fn regular_grid_axes(file: &File, shape: &[usize], geolocation: &Geolocation) -> bool {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GeoFigureKind {
    Map,
    Globe,
}

impl GeoFigureKind {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::Globe => "globe",
        }
    }

    fn enlarge_message(self) -> &'static str {
        match self {
            Self::Map => "Enlarge this panel to see the map and its controls.",
            Self::Globe => "Enlarge this panel to see the globe and its controls.",
        }
    }

    fn empty_selection_message(self) -> &'static str {
        match self {
            Self::Map => "Select a geolocated dataset to show observations.",
            Self::Globe => "Select a geolocated dataset to display it on the globe.",
        }
    }

    fn unavailable_prefix(self) -> &'static str {
        match self {
            Self::Map => "Map unavailable",
            Self::Globe => "Globe data unavailable",
        }
    }
}

pub(super) struct GeoFigureData {
    pub(super) source: Option<GeoSource>,
    pub(super) options: GeoViewOptions,
    pub(super) encoding_supported: bool,
    pub(super) resolution_limit: ResolutionLimit,
    pub(super) max_points: usize,
    pub(super) key: Option<MapKey>,
}

pub(super) struct GeoFigureLayout {
    pub(super) available: [f32; 2],
    pub(super) legend_width: f32,
    pub(super) content_start_y: f32,
    pub(super) area: [f32; 2],
    pub(super) cursor: [f32; 2],
}

impl GeoFigureLayout {
    pub(super) fn view_rect(&self) -> [f32; 4] {
        [
            self.cursor[0],
            self.cursor[1],
            self.available[0],
            self.area[1],
        ]
    }

    pub(super) fn legend_geometry(
        &self,
        encoding_supported: bool,
        exporting: bool,
    ) -> FigureLegendGeometry {
        FigureLegendGeometry::beside(
            self.cursor,
            self.cursor[0] + self.area[0] + PANEL_GAP,
            self.legend_width,
            self.area[1],
            self.cursor[1] + self.area[1],
            plot_nav_height(encoding_supported, true),
            exporting,
        )
    }

    pub(super) fn footer_height(&self, ui: &Ui) -> f32 {
        (ui.cursor_pos_y() - self.content_start_y - self.area[1]).max(1.0)
    }
}

pub(super) fn geo_figure_layout(
    ui: &Ui,
    settings: &Settings,
    source: Option<&GeoSource>,
    footer_height: f32,
    kind: GeoFigureKind,
) -> Option<GeoFigureLayout> {
    let available = ui.content_region_avail();
    let legend_width = plot_value_panel_width(ui);
    if available[0] <= legend_width + PANEL_GAP {
        empty_state(ui, &settings.palette, kind.enlarge_message());
        return None;
    }
    let controls_height = if footer_height > 0.0 {
        footer_height
    } else {
        geo_controls_height(
            ui,
            settings,
            source.map_or(0, |source| source.shape.len()),
            source.is_some_and(|source| source.geolocation.scan_direction.is_some()),
        )
    };
    let content_start_y = ui.cursor_pos_y();
    let area = [
        (available[0] - legend_width - PANEL_GAP).max(1.0),
        (available[1] - controls_height).max(1.0),
    ];
    let cursor = ui.cursor_screen_pos();
    Some(GeoFigureLayout {
        available,
        legend_width,
        content_start_y,
        area,
        cursor,
    })
}

impl App {
    pub(super) fn prepare_geo_figure(&mut self, kind: GeoFigureKind) -> GeoFigureData {
        let source = self.selected_geo_source();
        self.pane
            .geo
            .select_rgb_visibility(source.as_ref().is_some_and(|source| source.rgb));
        self.pane.geo.visibility.encoding = self.pane.value_visibility.encoding;
        let source_id = source
            .as_ref()
            .map(|source| (source.selection.file, source.selection.path.clone()));
        let encoding_supported = source.as_ref().is_some_and(|source| {
            self.session.files[source.selection.file]
                .numeric_packing(&source.selection.path)
                .ok()
                .flatten()
                .is_some()
        });
        match kind {
            GeoFigureKind::Map => {
                if self.pane.geo.map_auto_fit_source != source_id {
                    self.pane.geo.map_auto_fit_source = source_id.clone();
                    self.pane.geo.map_auto_fit_pending =
                        self.pane.geo.map_auto_fit_source.is_some() && self.settings.map_auto_fit;
                }
            }
            GeoFigureKind::Globe => {
                if self.pane.geo.globe_auto_center_source != source_id {
                    self.pane.geo.globe_auto_center_pending =
                        source_id.is_some() && self.settings.globe_auto_fit;
                    self.pane.geo.globe_auto_center_source = source_id;
                    self.pane.geo.globe_rotation = None;
                }
            }
        }

        let pinned_default = match kind {
            GeoFigureKind::Map => self.settings.map_pinned_default,
            GeoFigureKind::Globe => self.settings.globe_pinned_default,
        };
        let scan_default = source
            .as_ref()
            .and_then(|source| source.geolocation.scan_direction.as_ref())
            .map_or(ScanFilter::Both, |scan| scan.default_filter);
        let default_time = source
            .as_ref()
            .map_or(0, |source| source.geolocation.default_time);
        let controls = match kind {
            GeoFigureKind::Map => &mut self.pane.geo.map_controls,
            GeoFigureKind::Globe => &mut self.pane.geo.globe_controls,
        };
        controls.sync_source(
            source
                .as_ref()
                .map(|source| (&source.selection, source.shape.as_slice())),
            pinned_default,
            scan_default,
            default_time,
        );
        let options = controls.applied;
        let native_points = source
            .as_ref()
            .map(|source| geospatial_source_points(&source.shape, options.time));
        let resolution_limit = native_points.map_or_else(ResolutionLimit::unlimited, |native| {
            ResolutionLimit::fixed(
                native as u128,
                self.settings.map_render_max_points,
                "points",
                "map render",
            )
        });
        let zoom = match kind {
            GeoFigureKind::Map => self.pane.geo.map_viewport.zoom,
            GeoFigureKind::Globe => self.pane.geo.globe_zoom,
        };
        let max_points = self.geo_point_budget(native_points, zoom);
        let key = self.ensure_geo_data(source.as_ref(), options, max_points);
        GeoFigureData {
            source,
            options,
            encoding_supported,
            resolution_limit,
            max_points,
            key,
        }
    }

    pub(super) fn geo_point_budget(&mut self, native_points: Option<usize>, zoom: f32) -> usize {
        let Some(native_points) = native_points else {
            return self
                .settings
                .map_max_points
                .min(self.settings.map_render_max_points);
        };
        self.pane
            .geo
            .resolution
            .apply_fixed_limit(fixed_percent_limit(
                native_points as u128,
                self.settings.map_render_max_points,
            ));
        let policy = (
            self.pane.geo.resolution.mode,
            if self.pane.geo.resolution.mode == ResolutionMode::Fixed {
                self.pane.geo.resolution.percent
            } else {
                0
            },
        );
        if self.pane.geo.resolution_policy != Some(policy) {
            if self.pane.geo.resolution_policy.is_some() {
                self.pane.geo.map_cache = None;
                self.pane.geo.map_job.cancel();
                self.pane
                    .geo
                    .map_load_generation
                    .fetch_add(1, Ordering::Relaxed);
            }
            self.pane.geo.resolution_policy = Some(policy);
        }
        match self.pane.geo.resolution.mode {
            ResolutionMode::Adaptive => geospatial_point_budget(
                self.settings.map_max_points,
                self.settings.map_zoom_detail_factor,
                zoom,
                native_points,
                self.settings.map_render_max_points,
            ),
            ResolutionMode::Fixed => fixed_sample_budget(
                native_points,
                self.pane.geo.resolution.percent,
                self.settings.map_render_max_points,
            ),
        }
    }

    pub(super) fn visible_geo_data(
        &self,
        key: Option<&MapKey>,
    ) -> Option<&Result<MapData, String>> {
        let key = key?;
        let (cached, result) = self.pane.geo.map_cache.as_ref()?;
        if cached == key {
            return Some(result);
        }
        let request_suspended =
            self.pane.geo.map_job.is_busy() || self.pane.geo.map_job.is_cancelled_for(key);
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
        let mut shape = match &entry.kind {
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
        let mut geolocation = self
            .dataset
            .tree_geolocation_cache
            .get(&cache_key)
            .cloned()
            .flatten()?;
        let rgb = self.session.files[selection.file].derived_semantics(&selection.path)
            == Some(h5jive_data::DerivedSemantics::Rgb);
        if rgb {
            shape.remove(0);
            if let Some(projected) = geolocation.projected.as_mut() {
                projected.x_axis = projected.x_axis.checked_sub(1)?;
                projected.y_axis = projected.y_axis.checked_sub(1)?;
            }
        }
        let has_pixel_bounds = geolocation.projected.as_ref().is_some_and(|projected| {
            (projected.x_bounds.is_some() && projected.y_bounds.is_some())
                || geolocation.deduce_bounds
        }) || (geolocation.latitude_bounds.is_some()
            && geolocation.longitude_bounds.is_some())
            || (geolocation.deduce_bounds
                && regular_grid_axes(&self.session.files[selection.file], &shape, &geolocation));
        let latitude_unit = self
            .cached_dataset_metadata(selection.file, &geolocation.latitude)
            .and_then(|metadata| metadata.units);
        let latitude_unit = coordinate_display_unit(latitude_unit.as_deref());
        let longitude_unit = self
            .cached_dataset_metadata(selection.file, &geolocation.longitude)
            .and_then(|metadata| metadata.units);
        let longitude_unit = coordinate_display_unit(longitude_unit.as_deref());
        Some(GeoSource {
            rgb,
            selection,
            shape,
            geolocation,
            latitude_unit,
            longitude_unit,
            has_pixel_bounds,
            slice_axis_name: control_axis_name(&self.pane.coordinate_controls, 0),
            slice_axis_tip: control_axis_tip(&self.pane.coordinate_controls, 0).to_owned(),
            pinned_axis_name: control_axis_name(&self.pane.coordinate_controls, 3),
            pinned_axis_tip: control_axis_tip(&self.pane.coordinate_controls, 3).to_owned(),
        })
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
            rgb_display: source.rgb.then(|| self.settings.spectral.rgb_display()),
        };
        let mut completed = false;
        while let Some((running, event)) = self
            .pane
            .geo
            .map_job
            .poll("Map worker stopped unexpectedly")
        {
            match event {
                JobEvent::Progress(data) => {
                    self.pane.geo.map_cache = Some((running, Ok(data)));
                }
                JobEvent::Finished(result) => {
                    match result {
                        Ok((data, plane)) => {
                            if let Some(plane) = plane {
                                self.pane.geo.map_plane = Some((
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
                            self.pane.geo.map_cache = Some((running, Ok(data)));
                        }
                        Err(error) => {
                            self.session
                                .notices
                                .error(format!("Could not load map data: {error}"));
                            self.pane.geo.map_cache = Some((running, Err(error)));
                        }
                    }
                    completed = true;
                }
            }
        }
        if !completed && self.pane.geo.map_job.is_busy() {
            return Some(key);
        }
        if self
            .pane
            .geo
            .map_cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
        {
            return Some(key);
        }
        if self.pane.geo.map_job.is_cancelled_for(&key) {
            return Some(key);
        }
        let file_path = self.session.file_paths[source.selection.file].clone();
        let path = source.selection.path.clone();
        let shape = source.shape.clone();
        let geolocation = source.geolocation.clone();
        let time = options.time;
        let spectral = options.pinned.min(shape[shape.len() - 1] - 1);
        let preview_points = match self.pane.geo.resolution.mode {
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
            .pane
            .geo
            .map_plane
            .as_ref()
            .filter(|(cached, _)| cached == &plane_key)
            .map(|(_, plane)| Arc::clone(plane));
        let generation = GenerationToken::capture(&self.pane.geo.map_load_generation);
        let encoding = key.version.encoding;
        let rgb_preference = source.rgb.then(|| self.settings.spectral.rgb_display());
        let rgb_stretch = source.rgb.then(|| {
            (
                self.dataset.rgb_stretch_cache.clone(),
                RgbStretchSampleKey {
                    file: source.selection.file,
                    version: key.version,
                    path: path.clone(),
                    max_cells: self.settings.spectral.stretch_sample_values,
                },
            )
        });
        let rgb_fill = self.settings.data_colors().fill;
        self.pane
            .geo
            .map_job
            .start(key.clone(), move |job_cancelled, progress| {
                (|| {
                    let cancelled = || job_cancelled() || generation.is_stale();
                    if cancelled() {
                        return Err("Map request cancelled".into());
                    }
                    let file = open_dataset_reader(&file_path)?;
                    let rgb_render = match (rgb_preference, rgb_stretch) {
                        (Some(preference), Some((cache, stretch_key))) => {
                            let display = resolve_rgb_display(&file, &path, preference);
                            let limits = rgb_stretch_limits(
                                &file,
                                display,
                                stretch_key,
                                &cache,
                                &cancelled,
                            )?;
                            Some((display, limits))
                        }
                        _ => None,
                    };
                    let (rows, columns) = if shape.len() >= 3 {
                        (shape[1], shape[2])
                    } else {
                        (shape[0], shape[1])
                    };
                    let single_time = shape.len() == 2 || shape[0] == 1 || time.is_some();
                    let cacheable = file.derived_recipe(&path).is_none()
                        && single_time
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
                        let request =
                            MapLoadRequest::new(&path, &shape, &geolocation, preview_points)
                                .time(time)
                                .spectral(spectral)
                                .preview(true)
                                .encoding(encoding);
                        if let Ok(mut preview) =
                            load_map_data_with_cancel(&file, &request, &cancelled)
                        {
                            if let Some((display, limits)) = rgb_render {
                                crate::rendering::rgb::color_rgb_map(
                                    &mut preview,
                                    display,
                                    limits,
                                    rgb_fill,
                                    &cancelled,
                                )?;
                            }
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
                        let request = MapRadianceRequest::new(&path, &shape, time, spectral)
                            .encoding(encoding);
                        let decoded = read_map_radiance_plane(&file, &request, &cancelled)?;
                        if cancelled() {
                            return Err("Map request cancelled".into());
                        }
                        store_map_plane(&disk_key, &decoded);
                        plane = Some(Arc::new(decoded));
                    }
                    if cancelled() {
                        return Err("Map request cancelled".into());
                    }
                    let request = MapLoadRequest::new(&path, &shape, &geolocation, max_points)
                        .time(time)
                        .spectral(spectral)
                        .encoding(encoding);
                    let mut data = if let Some(decoded) = plane.as_deref() {
                        load_map_data_with_cancel(&file, &request.radiance(decoded), &cancelled)?
                    } else {
                        load_map_data_with_cancel(&file, &request, &cancelled)?
                    };
                    if let Some((display, limits)) = rgb_render {
                        crate::rendering::rgb::color_rgb_map(
                            &mut data, display, limits, rgb_fill, &cancelled,
                        )?;
                    }
                    Ok((data, plane))
                })()
            });
        Some(key)
    }

    pub(super) fn draw_geo_figure_controls(
        &mut self,
        ui: &Ui,
        kind: GeoFigureKind,
        source: Option<&GeoSource>,
    ) -> bool {
        let slice_axis_name = source.map_or("axis 0", |source| source.slice_axis_name.as_str());
        let pinned_axis_name = source.map_or("axis 3", |source| source.pinned_axis_name.as_str());
        let axis_tips = source.map_or(["", ""], |source| {
            [
                source.slice_axis_tip.as_str(),
                source.pinned_axis_tip.as_str(),
            ]
        });
        let settings = &self.settings;
        let geo = &mut self.pane.geo;
        let (controls, selected_pics, selected_site_group) = match kind {
            GeoFigureKind::Map => (
                &mut geo.map_controls,
                &mut geo.selected_pics,
                &mut geo.selected_site_group,
            ),
            GeoFigureKind::Globe => (
                &mut geo.globe_controls,
                &mut geo.selected_pics,
                &mut geo.selected_site_group,
            ),
        };
        let changes = draw_geo_controls(
            ui,
            kind.id(),
            controls,
            source.map(|source| source.shape.as_slice()),
            slice_axis_name,
            pinned_axis_name,
            axis_tips,
            source.is_some_and(|source| source.has_pixel_bounds),
            source.is_some_and(|source| source.geolocation.scan_direction.is_some()),
            selected_pics,
            selected_site_group,
            settings,
        );
        if changes.refresh_data {
            self.pane.geo.map_job.cancel();
            self.pane
                .geo
                .map_load_generation
                .fetch_add(1, Ordering::Relaxed);
        }
        changes.site_changed
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_geo_figure_navigation(
        &mut self,
        ui: &Ui,
        id: &str,
        origin: [f32; 2],
        width: f32,
        zoom: f32,
        exporting: bool,
        source_available: bool,
        encoding_supported: bool,
    ) -> PlotNavAction {
        let (nav, visibility_changed) = if exporting {
            (PlotNavAction::None, ValueVisibilityChange::default())
        } else {
            draw_visibility_navigation(
                ui,
                id,
                origin,
                width,
                zoom,
                &mut self.pane.geo.visibility,
                &self.settings.palette,
                self.settings.tutorial_tips,
                Some(source_available),
                encoding_supported,
            )
        };
        if visibility_changed.encoding_changed {
            self.pane.value_visibility.encoding = self.pane.geo.visibility.encoding;
            self.invalidate_value_encoding_caches();
        }
        if visibility_changed.changed {
            self.pane.profile.cache = None;
        }
        nav
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_geo_figure_legend(
    ui: &Ui,
    id: &str,
    geometry: FigureLegendGeometry,
    value_units: Option<&str>,
    state: &mut ColorbarState,
    resolved: &mut ResolvedColorRange,
    rgb: bool,
    logarithmic: &mut bool,
    exporting: bool,
    settings: &Settings,
) -> ColorbarInteraction {
    if rgb {
        return ColorbarInteraction::default();
    }
    draw_colorbar(
        ui,
        ColorbarDrawContext {
            id,
            origin: geometry.origin,
            size: geometry.size,
            value_units,
            state,
            resolved,
            logarithmic,
            pending: false,
            presentation: ColorbarPresentation::from_settings(settings, !exporting),
        },
    )
}

pub(super) fn geo_hover_heading(data: &MapData) -> &'static str {
    if data.preview {
        "Sampled map cell"
    } else if data.aggregated {
        "Mean map cell"
    } else if data.sampled {
        "Sampled map point"
    } else {
        "Map point"
    }
}

fn is_degree_unit(unit: &str) -> bool {
    matches!(
        unit.trim().to_ascii_lowercase().as_str(),
        "°" | "deg"
            | "degree"
            | "degrees"
            | "degree_n"
            | "degrees_n"
            | "degreen"
            | "degreesn"
            | "degree_north"
            | "degrees_north"
            | "degree_e"
            | "degrees_e"
            | "degreee"
            | "degreese"
            | "degree_east"
            | "degrees_east"
            | "degree_w"
            | "degrees_w"
            | "degree_west"
            | "degrees_west"
    )
}

fn coordinate_display_unit(units: Option<&str>) -> Option<String> {
    let unit = units.map(str::trim).filter(|unit| !unit.is_empty());
    match unit {
        None => Some("°".into()),
        Some("1") => None,
        Some(unit) if is_degree_unit(unit) => Some("°".into()),
        Some(unit) => Some(unit.to_owned()),
    }
}

fn format_geo_coordinate(value: f64, unit: Option<&str>) -> String {
    match unit {
        Some("°") => format!("{value:.3}°"),
        Some(unit) => format!("{value:.3} {unit}"),
        None => format!("{value:.3}"),
    }
}

fn geo_nearest_tooltip_text(
    nearest: Option<(f32, f32, f64, Option<SpecialValue>)>,
    rgb: Option<[f64; 3]>,
    heading: &str,
    source: Option<&GeoSource>,
    label_metadata: &DatasetLabelMetadata,
    settings: &Settings,
) -> Option<String> {
    let (latitude, longitude, value, special) = nearest?;
    let latitude_unit = source.and_then(|source| source.latitude_unit.as_deref());
    let longitude_unit = source.and_then(|source| source.longitude_unit.as_deref());
    let value_text = rgb.map_or_else(
        || format_value(value, settings.display_decimals),
        |values| {
            format!(
                "R {}, G {}, B {}",
                format_value(values[0], settings.display_decimals),
                format_value(values[1], settings.display_decimals),
                format_value(values[2], settings.display_decimals)
            )
        },
    );
    let tooltip = label_metadata
        .hover_value(heading, &value_text, special, settings)
        .position(
            "Longitude",
            &format_geo_coordinate(f64::from(longitude), longitude_unit),
        )
        .position(
            "Latitude",
            &format_geo_coordinate(f64::from(latitude), latitude_unit),
        );
    Some(tooltip.render())
}

pub(super) fn show_geo_nearest_tooltip(
    hover_tip: &mut HoverTooltipState,
    ui: &Ui,
    nearest: Option<(f32, f32, f64, Option<SpecialValue>)>,
    rgb: Option<[f64; 3]>,
    heading: &str,
    figure_hovered: bool,
    hovered_pics: bool,
    source: Option<&GeoSource>,
    label_metadata: &DatasetLabelMetadata,
    settings: &Settings,
) {
    let text = if hovered_pics {
        None
    } else {
        geo_nearest_tooltip_text(nearest, rgb, heading, source, label_metadata, settings)
    };
    show_hover_tip(
        hover_tip,
        ui,
        figure_hovered && !hovered_pics,
        text.as_deref(),
        settings.hover_tooltip_delay,
    );
}

pub(super) fn draw_geo_figure_status(
    ui: &Ui,
    kind: GeoFigureKind,
    palette: &Palette,
    map_ok: bool,
    error: Option<&str>,
    source_available: bool,
) {
    if let Some(error) = error {
        inline_error(
            ui,
            palette,
            format!("{}: {error}", kind.unavailable_prefix()),
        );
    } else if !map_ok && !source_available {
        empty_state(ui, palette, kind.empty_selection_message());
    }
}

pub(super) fn geo_figure_render_badge(
    map_data: Option<&Result<MapData, String>>,
    key: Option<&MapKey>,
    cache: &Option<(MapKey, Result<MapData, String>)>,
    exporting: bool,
) -> Option<(&'static str, String)> {
    if exporting {
        return None;
    }
    let Ok(data) = map_data? else {
        return None;
    };
    let current = cache
        .as_ref()
        .is_some_and(|(cached, _)| key.is_some_and(|key| cached == key));
    Some(geo_render_badge(data, current))
}

fn geo_render_badge(data: &MapData, current: bool) -> (&'static str, String) {
    let status = if !current {
        "Updating"
    } else if data.preview {
        "Preview"
    } else if data.aggregated {
        "Aggregated"
    } else if data.sampled {
        "Sampled"
    } else {
        "Native"
    };
    let unit = if data.aggregated { "cells" } else { "points" };
    (status, format!("{} {unit}", data.points.len()))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_geo_figure_resolution_badge(
    ui: &Ui,
    palette: &Palette,
    frame_min: [f32; 2],
    frame_max: [f32; 2],
    badge: Option<(&str, String)>,
    resolution_limit: ResolutionLimit,
    state: &mut ResolutionState,
    tutorial_tips: bool,
    id: &str,
    exporting: bool,
) {
    if let Some((status, detail)) = badge {
        draw_resolution_control(
            ui,
            &ui.get_window_draw_list(),
            palette,
            frame_min,
            frame_max,
            status,
            &detail,
            resolution_limit,
            state,
            tutorial_tips,
            id,
            exporting,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::Context;

    fn satellite_source() -> GeoSource {
        GeoSource {
            rgb: false,
            selection: Selection {
                file: 0,
                path: "/radiance".into(),
            },
            shape: vec![2, 2],
            geolocation: Geolocation {
                latitude: "lat".into(),
                longitude: "lon".into(),
                latitude_bounds: None,
                longitude_bounds: None,
                projected: None,
                scan_direction: None,
                satellite: Some(SatelliteGeometry {
                    pixel_latitude: "lat".into(),
                    pixel_longitude: "lon".into(),
                    delta_time: "delta_time".into(),
                    subsatellite_latitude: "sub_lat".into(),
                    subsatellite_longitude: "sub_lon".into(),
                    altitude: "altitude".into(),
                    scanner_angle: None,
                    solar_zenith_angle: None,
                    solar_azimuth_angle: None,
                    satellite_zenith_angle: None,
                    satellite_azimuth_angle: None,
                    angle_sample_index: 0,
                    time_reference_attribute: None,
                    coverage_start_attribute: None,
                    coverage_end_attribute: None,
                }),
                deduce_bounds: false,
                default_time: 0,
            },
            latitude_unit: Some("°".into()),
            longitude_unit: Some("°".into()),
            has_pixel_bounds: false,
            slice_axis_name: String::new(),
            pinned_axis_name: String::new(),
            slice_axis_tip: String::new(),
            pinned_axis_tip: String::new(),
        }
    }

    #[test]
    fn geo_nearest_tooltip_uses_the_shared_hover_layout() {
        let settings = Settings::load().unwrap();
        let metadata = DatasetLabelMetadata {
            long_name: None,
            units: Some("K".into()),
        };
        let text = geo_nearest_tooltip_text(
            Some((52.1, 13.2, 283.15, None)),
            None,
            "Mean map cell",
            Some(&satellite_source()),
            &metadata,
            &settings,
        )
        .unwrap();
        assert_eq!(
            text,
            "Mean map cell\nValue: 283.15\nUnit: K\nLongitude: 13.200°\nLatitude: 52.100°"
        );
        let special = geo_nearest_tooltip_text(
            Some((52.1, 13.2, f64::NAN, Some(SpecialValue::Nan))),
            None,
            "Map point",
            Some(&satellite_source()),
            &metadata,
            &settings,
        )
        .unwrap();
        assert_eq!(
            special,
            "Map point\nValue: NaN\nLongitude: 13.200°\nLatitude: 52.100°"
        );
    }

    #[test]
    fn geo_tooltip_respects_coordinate_units() {
        let settings = Settings::load().unwrap();
        let metadata = DatasetLabelMetadata::default();
        let mut source = satellite_source();
        source.latitude_unit = Some("m".into());
        source.longitude_unit = Some("km".into());
        let text = geo_nearest_tooltip_text(
            Some((52.1, 13.2, 1.0, None)),
            None,
            "Map point",
            Some(&source),
            &metadata,
            &settings,
        )
        .unwrap();
        assert!(text.ends_with("Longitude: 13.200 km\nLatitude: 52.100 m"));
        source.latitude_unit = None;
        source.longitude_unit = None;
        let text = geo_nearest_tooltip_text(
            Some((52.1, 13.2, 1.0, None)),
            None,
            "Map point",
            Some(&source),
            &metadata,
            &settings,
        )
        .unwrap();
        assert!(text.ends_with("Longitude: 13.200\nLatitude: 52.100"));
    }

    #[test]
    fn degree_aliases_and_unity_units_are_handled_for_geo_coordinates() {
        assert_eq!(coordinate_display_unit(None).as_deref(), Some("°"));
        assert_eq!(
            coordinate_display_unit(Some("degrees_north")).as_deref(),
            Some("°")
        );
        assert_eq!(
            coordinate_display_unit(Some("degree_east")).as_deref(),
            Some("°")
        );
        assert_eq!(coordinate_display_unit(Some("1")), None);
        assert_eq!(coordinate_display_unit(Some("")), Some("°".into()));
        assert_eq!(coordinate_display_unit(Some("m")).as_deref(), Some("m"));
    }

    #[test]
    fn geo_hover_heading_distinguishes_sampled_and_mean_cells() {
        let map_data = |aggregated, sampled, preview| MapData {
            rgb_samples: None,
            points: Vec::new(),
            ranges: ColorRanges::default(),
            aggregated,
            sampled,
            preview,
        };
        assert_eq!(
            geo_hover_heading(&map_data(true, true, false)),
            "Mean map cell"
        );
        assert_eq!(
            geo_hover_heading(&map_data(true, true, true)),
            "Sampled map cell"
        );
        assert_eq!(
            geo_hover_heading(&map_data(false, true, false)),
            "Sampled map point"
        );
        assert_eq!(
            geo_hover_heading(&map_data(false, false, false)),
            "Map point"
        );
    }

    #[test]
    fn satellite_mapping_does_not_reserve_a_globe_footer_row() {
        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([900.0, 650.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let source = satellite_source();
        let mut areas = None;
        {
            let ui = context.frame();
            let _style = apply_gui_style(&ui, &settings);
            ui.window("Geo layout")
                .position([0.0, 0.0], Condition::Always)
                .size([900.0, 650.0], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    let plain =
                        geo_figure_layout(&ui, &settings, None, 0.0, GeoFigureKind::Globe).unwrap();
                    let satellite =
                        geo_figure_layout(&ui, &settings, Some(&source), 0.0, GeoFigureKind::Globe)
                            .unwrap();
                    areas = Some((plain.area, satellite.area));
                });
        }
        context.end_frame();
        let (plain, satellite) = areas.expect("layout was evaluated");
        assert_eq!(plain, satellite);
    }
}
