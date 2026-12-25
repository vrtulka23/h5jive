use super::super::*;
use super::figure_layout::{FigureLegendGeometry, ImageFigureLayout};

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

impl GeoSource {
    pub(super) fn spectrum_canvas_eligible(&self) -> bool {
        self.rgb || self.shape.len() == 3
    }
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

fn clip_polygon_edge(
    points: Vec<[f32; 2]>,
    inside: impl Fn([f32; 2]) -> bool,
    intersect: impl Fn([f32; 2], [f32; 2]) -> [f32; 2],
) -> Vec<[f32; 2]> {
    let Some(&last) = points.last() else {
        return Vec::new();
    };
    let mut clipped = Vec::with_capacity(points.len() + 1);
    let mut previous = last;
    let mut previous_inside = inside(previous);
    for current in points {
        let current_inside = inside(current);
        if current_inside != previous_inside {
            clipped.push(intersect(previous, current));
        }
        if current_inside {
            clipped.push(current);
        }
        previous = current;
        previous_inside = current_inside;
    }
    clipped
}

fn clip_polygon_to_rect(points: Vec<[f32; 2]>, rect: [f32; 4]) -> Vec<[f32; 2]> {
    let [x0, y0, x1, y1] = rect;
    let intersect_x = |edge: f32| {
        move |a: [f32; 2], b: [f32; 2]| {
            let dx = b[0] - a[0];
            let t = if dx.abs() < 1e-12 {
                0.5
            } else {
                (edge - a[0]) / dx
            };
            [edge, a[1] + (b[1] - a[1]) * t]
        }
    };
    let intersect_y = |edge: f32| {
        move |a: [f32; 2], b: [f32; 2]| {
            let dy = b[1] - a[1];
            let t = if dy.abs() < 1e-12 {
                0.5
            } else {
                (edge - a[1]) / dy
            };
            [a[0] + (b[0] - a[0]) * t, edge]
        }
    };
    let points = clip_polygon_edge(points, |p| p[0] >= x0, intersect_x(x0));
    let points = clip_polygon_edge(points, |p| p[0] <= x1, intersect_x(x1));
    let points = clip_polygon_edge(points, |p| p[1] >= y0, intersect_y(y0));
    clip_polygon_edge(points, |p| p[1] <= y1, intersect_y(y1))
}

fn polygon_area(points: &[[f32; 2]]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for index in 0..points.len() {
        let next = (index + 1) % points.len();
        sum += f64::from(points[index][0]) * f64::from(points[next][1])
            - f64::from(points[next][0]) * f64::from(points[index][1]);
    }
    sum.abs() * 0.5
}

fn viewport_area(rect: [f32; 4]) -> f64 {
    f64::from((rect[2] - rect[0]).max(0.0)) * f64::from((rect[3] - rect[1]).max(0.0))
}

/// Estimate the screen area covered by the overview footprints intersecting a
/// source window. Area footprints tile the dataset, so summing their clipped
/// projected areas estimates how many pixels the visible data occupies.
pub(super) fn projected_screen_area(
    overview: &MapData,
    window: MapSourceWindow,
    viewport: [f32; 4],
    project: impl Fn(&MapPoint, [f32; 2]) -> Option<[f32; 2]>,
) -> f64 {
    let full = viewport_area(viewport);
    if !overview.has_footprints || overview.points.is_empty() || full <= 0.0 {
        return full;
    }
    const MAX_AREA_SAMPLES: usize = 4096;
    let stride = (overview.points.len() / MAX_AREA_SAMPLES).max(1);
    let cells = overview
        .source_cells
        .as_ref()
        .filter(|cells| cells.len() == overview.points.len());
    let mut sampled = 0usize;
    let mut area = 0.0_f64;
    for (index, point) in overview.points.iter().enumerate().step_by(stride) {
        if let Some(cells) = cells {
            if !cells[index].intersects(window) {
                continue;
            }
        }
        let Some(footprint) = point.footprint else {
            continue;
        };
        let mut polygon = Vec::with_capacity(4);
        let mut visible = true;
        for corner in footprint {
            if let Some(projected) = project(point, corner) {
                polygon.push(projected);
            } else {
                visible = false;
                break;
            }
        }
        if !visible {
            continue;
        }
        sampled += 1;
        let clipped = clip_polygon_to_rect(polygon, viewport);
        area += polygon_area(&clipped) * stride as f64;
    }
    if sampled == 0 {
        full
    } else {
        area.min(full)
    }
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
    pub(super) overview_key: Option<MapKey>,
}

pub(super) struct GeoFigureLayout {
    pub(super) available: [f32; 2],
    pub(super) legend_width: f32,
    pub(super) content_start_y: f32,
    pub(super) area: [f32; 2],
    pub(super) cursor: [f32; 2],
    figure: ImageFigureLayout,
}

/// Data selected for a map or globe frame.
///
/// `base` is the lower-priority overview or current preview. `overlay` keeps
/// the last focused detail layer visible while a new detail request loads so
/// that already focused cells do not fall back to the blurred overview.
pub(super) struct GeoVisibleData<'a> {
    pub(super) base: Option<&'a MapData>,
    pub(super) overlay: Option<&'a MapData>,
    pub(super) retained_window: Option<MapSourceWindow>,
    pub(super) error: Option<&'a str>,
    pub(super) current: bool,
}

pub(super) fn draw_geo_fragment(
    draw: &DrawListMut<'_>,
    polygon: [[f32; 2]; 4],
    edges: u8,
    color: [f32; 4],
    style: usize,
) {
    if style == 2 {
        draw.add_quad_filled(polygon[0], polygon[1], polygon[2], polygon[3], color);
    } else if edges == 15 {
        draw.add_quad(
            polygon[0],
            polygon[1],
            polygon[2],
            polygon[3],
            color,
            1.0,
            dear_app::imgui::DrawFlags::NONE,
        );
    } else {
        for i in 0..4 {
            if edges & (1 << i) != 0 {
                draw.add_line(polygon[i], polygon[(i + 1) % 4], color)
                    .thickness(1.0)
                    .build();
            }
        }
    }
}

impl<'a> GeoVisibleData<'a> {
    pub(super) fn top(&self) -> Option<&'a MapData> {
        self.overlay.or(self.base)
    }

    pub(super) fn layer_clip(
        &self,
        overlay: bool,
        current: Option<MapSourceWindow>,
    ) -> crate::rendering::geo_layers::GeoLayerClip {
        crate::rendering::geo_layers::GeoLayerClip::for_layer(
            self.retained_window,
            current,
            overlay,
        )
    }

    pub(super) fn layers(&self) -> [(Option<&'a MapData>, bool); 2] {
        [(self.base, false), (self.overlay, true)]
    }
}

fn same_geo_request(left: &MapKey, right: &MapKey) -> bool {
    left.version == right.version
        && left.file == right.file
        && left.path == right.path
        && left.time == right.time
        && left.spectral == right.spectral
        && left.rgb_display == right.rgb_display
}

fn retained_geo_detail<'a>(
    detail_key: Option<&MapKey>,
    detail_cache: &'a Option<(MapKey, Result<MapData, String>)>,
    request_suspended: bool,
) -> Option<(&'a MapKey, &'a MapData)> {
    let detail_key = detail_key?;
    if !request_suspended {
        return None;
    }
    let (cached_key, result) = detail_cache.as_ref()?;
    if cached_key == detail_key || !same_geo_request(cached_key, detail_key) {
        return None;
    }
    result.as_ref().ok().map(|data| (cached_key, data))
}

fn select_geo_render_data<'a>(
    overview_key: Option<&MapKey>,
    detail_key: Option<&MapKey>,
    detail_cache: &'a Option<(MapKey, Result<MapData, String>)>,
    preview_cache: &'a Option<(MapKey, Result<MapData, String>)>,
    overview_cache: &'a Option<(MapKey, Result<MapData, String>)>,
    request_suspended: bool,
) -> GeoVisibleData<'a> {
    if let Some((_, result)) =
        detail_key.and_then(|key| detail_cache.as_ref().filter(|(cached, _)| cached == key))
    {
        return match result {
            Ok(data) => GeoVisibleData {
                base: Some(data),
                overlay: None,
                retained_window: None,
                error: None,
                current: true,
            },
            Err(error) => GeoVisibleData {
                base: None,
                overlay: None,
                retained_window: None,
                error: Some(error),
                current: false,
            },
        };
    }
    let retained = retained_geo_detail(detail_key, detail_cache, request_suspended);
    let retained_covers_view = retained.is_some_and(|(cached, _)| {
        detail_key.is_some_and(|current| cached.window.contains(current.window))
    });
    if let Some((_, result)) =
        detail_key.and_then(|key| preview_cache.as_ref().filter(|(cached, _)| cached == key))
    {
        return match result {
            Ok(preview) => {
                let overlay = retained.map(|(_, data)| data);
                GeoVisibleData {
                    base: (!retained_covers_view).then_some(preview),
                    overlay,
                    retained_window: retained.map(|(key, _)| key.window),
                    error: None,
                    current: overlay.is_none(),
                }
            }
            Err(error) => GeoVisibleData {
                base: None,
                overlay: None,
                retained_window: None,
                error: Some(error),
                current: false,
            },
        };
    }
    if let Some((_, result)) =
        overview_key.and_then(|key| overview_cache.as_ref().filter(|(cached, _)| cached == key))
    {
        return match result {
            Ok(overview) => {
                let overlay = retained.map(|(_, data)| data);
                let current = overlay.is_none()
                    && detail_key.is_some_and(|detail_key| {
                        overview_key.is_some_and(|overview_key| detail_key == overview_key)
                    });
                GeoVisibleData {
                    base: (!retained_covers_view).then_some(overview),
                    overlay,
                    retained_window: retained.map(|(key, _)| key.window),
                    error: None,
                    current,
                }
            }
            Err(error) => GeoVisibleData {
                base: None,
                overlay: None,
                retained_window: None,
                error: Some(error),
                current: false,
            },
        };
    }
    GeoVisibleData {
        base: retained.map(|(_, data)| data),
        overlay: None,
        retained_window: None,
        error: None,
        current: false,
    }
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
        self.figure.legend_geometry(
            self.area[1],
            self.cursor[1] + self.area[1],
            plot_nav_height(encoding_supported, true),
            exporting,
        )
    }

    pub(super) fn navigation_origin(&self) -> [f32; 2] {
        self.figure.navigation_origin()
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
    let plot_width = (available[0] - legend_width - PANEL_GAP).max(1.0);
    let area = [plot_width, (available[1] - controls_height).max(1.0)];
    let cursor = ui.cursor_screen_pos();
    let figure = ImageFigureLayout::new(available, legend_width, plot_width, cursor);
    Some(GeoFigureLayout {
        available: figure.available,
        legend_width: figure.legend_width,
        content_start_y,
        area,
        cursor: figure.panel_origin,
        figure,
    })
}

impl App {
    pub(super) fn prepare_geo_figure(&mut self, kind: GeoFigureKind) -> GeoFigureData {
        self.poll_geo_jobs();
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
                        self.pane.geo.map_auto_fit_source.is_some()
                            && self.settings.map_auto_fit
                            && self.pane.geo.map_auto_fit;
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
        let overview_points = self
            .settings
            .map_max_points
            .min(self.settings.map_render_max_points)
            .max(1);
        let overview_key = self.ensure_geo_overview(source.as_ref(), options, overview_points);
        GeoFigureData {
            source,
            options,
            encoding_supported,
            overview_key,
        }
    }

    pub(super) fn geo_point_budget(
        &mut self,
        native_points: Option<usize>,
        zoom: f32,
        limit: ResolutionLimit,
    ) -> usize {
        let Some(native_points) = native_points else {
            return self
                .settings
                .map_max_points
                .min(self.settings.map_render_max_points);
        };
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
                self.pane.geo.map_preview_cache = None;
                if self.pane.geo.map_job.key().is_some_and(|job| !job.overview) {
                    self.pane.geo.map_job.reset();
                    self.pane
                        .geo
                        .map_load_generation
                        .fetch_add(1, Ordering::Relaxed);
                }
            }
            self.pane.geo.resolution_policy = Some(policy);
        }
        match self.pane.geo.resolution.mode {
            ResolutionMode::Adaptive => geospatial_point_budget(
                self.settings.map_max_points,
                self.settings.map_zoom_detail_factor,
                zoom,
                native_points,
                limit.cap(),
            ),
            ResolutionMode::Fixed => geospatial_fixed_point_budget(
                native_points,
                self.pane.geo.resolution.percent,
                limit,
            ),
        }
    }

    pub(super) fn visible_geo_data(
        &self,
        overview_key: Option<&MapKey>,
        detail_key: Option<&MapKey>,
    ) -> GeoVisibleData<'_> {
        let request_suspended = self.pane.geo.map_job.is_busy()
            || detail_key.is_some_and(|detail_key| {
                self.pane.geo.map_job.is_cancelled_for(&GeoMapJobKey {
                    key: detail_key.clone(),
                    overview: false,
                })
            });
        select_geo_render_data(
            overview_key,
            detail_key,
            &self.pane.geo.map_cache,
            &self.pane.geo.map_preview_cache,
            &self.pane.geo.map_overview_cache,
            request_suspended,
        )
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

    fn geo_map_key(
        &self,
        source: &GeoSource,
        options: GeoViewOptions,
        max_points: usize,
        window: MapSourceWindow,
    ) -> MapKey {
        MapKey {
            version: self.dataset_version(source.selection.file),
            file: source.selection.file,
            path: source.selection.path.clone(),
            time: options.time,
            spectral: options.pinned,
            max_points,
            rgb_display: source.rgb.then(|| self.settings.rgb.rgb_display()),
            window,
        }
    }

    fn poll_geo_jobs(&mut self) {
        while let Some((running, event)) = self
            .pane
            .geo
            .map_job
            .poll("Map worker stopped unexpectedly")
        {
            let GeoMapJobKey { key, overview } = running;
            match event {
                JobEvent::Progress(data) => {
                    if overview {
                        self.pane.geo.map_overview_cache = Some((key, Ok(data)));
                    } else {
                        self.pane.geo.map_preview_cache = Some((key, Ok(data)));
                    }
                }
                JobEvent::Finished(result) => match result {
                    Ok((data, plane)) => {
                        if let Some(plane) = plane {
                            self.pane.geo.map_plane = Some((
                                MapPlaneKey {
                                    version: key.version,
                                    file: key.file,
                                    path: key.path.clone(),
                                    time: key.time.unwrap_or(0),
                                    spectral: key.spectral,
                                },
                                plane,
                            ));
                        }
                        if overview {
                            self.pane.geo.map_overview_cache = Some((key, Ok(data)));
                        } else {
                            self.pane.geo.map_cache = Some((key, Ok(data)));
                            self.pane.geo.map_preview_cache = None;
                        }
                    }
                    Err(error) => {
                        self.session
                            .notices
                            .error(format!("Could not load map data: {error}"));
                        if overview {
                            self.pane.geo.map_overview_cache = Some((key, Err(error)));
                        } else {
                            self.pane.geo.map_cache = Some((key, Err(error)));
                            self.pane.geo.map_preview_cache = None;
                        }
                    }
                },
            }
        }
    }

    fn ensure_geo_overview(
        &mut self,
        source: Option<&GeoSource>,
        options: GeoViewOptions,
        max_points: usize,
    ) -> Option<MapKey> {
        let source = source?;
        let window = map_spatial_shape(&source.shape)
            .map(|(rows, columns)| MapSourceWindow::full(rows, columns))
            .unwrap_or(MapSourceWindow::full(0, 0));
        let key = self.geo_map_key(source, options, max_points, window);
        self.ensure_geo_job(source, options, key.clone(), true, 0);
        Some(key)
    }

    pub(super) fn geo_overview_data(&self, key: Option<&MapKey>) -> Option<&MapData> {
        let key = key?;
        let (cached, result) = self.pane.geo.map_overview_cache.as_ref()?;
        (cached == key)
            .then_some(result)
            .and_then(|result| result.as_ref().ok())
    }

    pub(super) fn resolve_geo_detail<F>(
        &mut self,
        source: Option<&GeoSource>,
        options: GeoViewOptions,
        overview_key: Option<&MapKey>,
        bounds: [f64; 4],
        zoom: f32,
        screen_area: F,
    ) -> (ResolutionLimit, usize, Option<MapKey>)
    where
        F: FnOnce(&MapData, MapSourceWindow) -> f64,
    {
        let Some(source) = source else {
            return (ResolutionLimit::unlimited(), 0, None);
        };
        let (rows, columns) = map_spatial_shape(&source.shape).unwrap_or((0, 0));
        let overview = overview_key.and_then(|key| {
            self.pane
                .geo
                .map_overview_cache
                .as_ref()
                .and_then(|(cached, result)| (cached == key).then_some(result))
                .and_then(|result| result.as_ref().ok())
        });
        let Some(overview) = overview else {
            let version = self.dataset_version(source.selection.file);
            let same_source = |key: &MapKey| {
                key.version == version
                    && key.file == source.selection.file
                    && key.path == source.selection.path
                    && key.time == options.time
                    && key.spectral == options.pinned
                    && key.rgb_display == source.rgb.then(|| self.settings.rgb.rgb_display())
            };
            let fallback_key = self
                .pane
                .geo
                .map_cache
                .as_ref()
                .filter(|(key, _)| same_source(key))
                .map(|(key, _)| key.clone());
            let full_native = geospatial_source_points(&source.shape, options.time);
            let limit = ResolutionLimit::viewport(
                full_native as u128,
                self.settings.map_render_max_points,
                self.settings.map_render_max_points,
                "points",
                "map render",
            );
            let max_points = fallback_key.as_ref().map_or_else(
                || {
                    self.settings
                        .map_max_points
                        .min(self.settings.map_render_max_points)
                },
                |key| key.max_points,
            );
            return (limit, max_points, fallback_key);
        };
        let window = map_visible_source_window(overview, &source.shape, bounds, 2)
            .unwrap_or_else(|| MapSourceWindow::full(rows, columns));
        let visible_native = geospatial_window_points(&source.shape, options.time, window);
        let screen_pixels = screen_area(overview, window).max(1.0);
        let screen_budget = screen_sample_budget(
            screen_pixels,
            self.settings.map_screen_samples,
            self.settings.map_render_max_points,
        );
        let limit = ResolutionLimit::viewport(
            visible_native as u128,
            self.settings.map_render_max_points,
            screen_budget,
            "points",
            "map render",
        );
        let max_points = self.geo_point_budget(Some(visible_native), zoom, limit);
        let key = self.geo_map_key(source, options, max_points, window);
        if overview_key.is_some_and(|overview_key| overview_key == &key) {
            return (limit, max_points, Some(key));
        }
        let preview_points = match self.pane.geo.resolution.mode {
            ResolutionMode::Adaptive => max_points.min(self.settings.map_max_points),
            ResolutionMode::Fixed => max_points,
        };
        self.ensure_geo_job(source, options, key.clone(), false, preview_points);
        (limit, max_points, Some(key))
    }

    fn ensure_geo_job(
        &mut self,
        source: &GeoSource,
        options: GeoViewOptions,
        key: MapKey,
        overview: bool,
        preview_points: usize,
    ) {
        let job_key = GeoMapJobKey {
            key: key.clone(),
            overview,
        };
        if self.pane.geo.map_job.key() == Some(&job_key) {
            return;
        }
        let cached = if overview {
            self.pane
                .geo
                .map_overview_cache
                .as_ref()
                .is_some_and(|(cached, _)| cached == &key)
        } else {
            self.pane
                .geo
                .map_cache
                .as_ref()
                .is_some_and(|(cached, _)| cached == &key)
        };
        if cached || self.pane.geo.map_job.is_cancelled_for(&job_key) {
            return;
        }
        let max_points = key.max_points;
        let file_path = self.session.file_paths[source.selection.file].clone();
        let path = source.selection.path.clone();
        let shape = source.shape.clone();
        let geolocation = source.geolocation.clone();
        let time = options.time;
        let spectral = options.pinned.min(shape[shape.len() - 1] - 1);
        let window = key.window;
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
        let rgb_preference = source.rgb.then(|| self.settings.rgb.rgb_display());
        let rgb_stretch_key = source.rgb.then(|| RgbStretchSampleKey {
            version: key.version,
            path: path.clone(),
            max_cells: self.settings.rgb.stretch_sample_values,
        });
        let rgb_fill = self.settings.data_colors().fill;
        self.pane
            .geo
            .map_job
            .start(job_key, move |job_cancelled, progress| {
                (|| {
                    let cancelled = || job_cancelled() || generation.is_stale();
                    if cancelled() {
                        return Err("Map request cancelled".into());
                    }
                    let file = open_dataset_reader(&file_path)?;
                    let rgb_render = match (rgb_preference, rgb_stretch_key) {
                        (Some(preference), Some(stretch_key)) => {
                            let display = resolve_rgb_display(&file, &path, preference);
                            let limits =
                                rgb_stretch_limits(&file, display, stretch_key, &cancelled)?;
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
                    if preview_points > 0
                        && plane.is_none()
                        && single_time
                        && window.cells() > 100_000
                    {
                        let request =
                            MapLoadRequest::new(&path, &shape, &geolocation, preview_points)
                                .time(time)
                                .spectral(spectral)
                                .window(window)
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
                        .window(window)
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
    map_data: Option<&MapData>,
    current: bool,
    exporting: bool,
) -> Option<(&'static str, String)> {
    if exporting {
        return None;
    }
    Some(geo_render_badge(map_data?, current))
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
            sampled_times: false,
            preview,
            has_footprints: false,
            source_cells: None,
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

    fn map_key(max_points: usize, window: MapSourceWindow) -> MapKey {
        MapKey {
            version: DatasetVersion::default(),
            file: 0,
            path: "/radiance".into(),
            time: None,
            spectral: 0,
            max_points,
            rgb_display: None,
            window,
        }
    }

    fn map_result(aggregated: bool, sampled: bool, preview: bool) -> Result<MapData, String> {
        Ok(MapData {
            rgb_samples: None,
            points: Vec::new(),
            ranges: ColorRanges::default(),
            aggregated,
            sampled,
            sampled_times: false,
            preview,
            has_footprints: false,
            source_cells: None,
        })
    }

    #[test]
    fn render_badge_reports_updating_until_detail_matches() {
        fn badge_for<'a>(
            overview_key: Option<&MapKey>,
            detail_key: Option<&MapKey>,
            detail_cache: &'a Option<(MapKey, Result<MapData, String>)>,
            preview_cache: &'a Option<(MapKey, Result<MapData, String>)>,
            overview_cache: &'a Option<(MapKey, Result<MapData, String>)>,
            request_suspended: bool,
        ) -> Option<(&'static str, String)> {
            let selection = select_geo_render_data(
                overview_key,
                detail_key,
                detail_cache,
                preview_cache,
                overview_cache,
                request_suspended,
            );
            geo_figure_render_badge(selection.top(), selection.current, false)
        }

        let overview_key = map_key(10_000, MapSourceWindow::full(10, 10));
        let detail_key = map_key(1_000, MapSourceWindow::full(5, 5));
        let overview_cache = Some((overview_key.clone(), map_result(false, false, false)));
        let badge = badge_for(
            Some(&overview_key),
            Some(&detail_key),
            &None,
            &None,
            &overview_cache,
            true,
        )
        .unwrap();
        assert_eq!(badge.0, "Updating");

        let detail_cache = Some((detail_key.clone(), map_result(false, false, false)));
        let badge = badge_for(
            Some(&overview_key),
            Some(&detail_key),
            &detail_cache,
            &None,
            &overview_cache,
            false,
        )
        .unwrap();
        assert_eq!(badge.0, "Native");

        let badge = badge_for(
            Some(&overview_key),
            Some(&overview_key),
            &None,
            &None,
            &overview_cache,
            false,
        )
        .unwrap();
        assert_eq!(badge.0, "Native");

        let sampled_cache = Some((detail_key.clone(), map_result(false, true, false)));
        let badge = badge_for(
            Some(&overview_key),
            Some(&detail_key),
            &sampled_cache,
            &None,
            &overview_cache,
            false,
        )
        .unwrap();
        assert_eq!(badge.0, "Sampled");

        let aggregated_cache = Some((detail_key.clone(), map_result(true, true, false)));
        let badge = badge_for(
            Some(&overview_key),
            Some(&detail_key),
            &aggregated_cache,
            &None,
            &overview_cache,
            false,
        )
        .unwrap();
        assert_eq!(badge.0, "Aggregated");

        let preview_cache = Some((detail_key.clone(), map_result(false, true, true)));
        let badge = badge_for(
            Some(&overview_key),
            Some(&detail_key),
            &None,
            &preview_cache,
            &overview_cache,
            true,
        )
        .unwrap();
        assert_eq!(badge.0, "Preview");
    }

    #[test]
    fn visible_geo_data_keeps_focused_detail_while_new_detail_loads() {
        let overview_key = map_key(10_000, MapSourceWindow::full(10, 10));
        let focused_window = MapSourceWindow {
            row_start: 2,
            row_end: 8,
            column_start: 2,
            column_end: 8,
        };
        let focused_key = map_key(5_000, focused_window);
        let overview_cache = Some((overview_key.clone(), map_result(false, false, false)));
        let detail_cache = Some((focused_key.clone(), map_result(true, true, false)));

        let zoomed_key = map_key(
            20_000,
            MapSourceWindow {
                row_start: 3,
                row_end: 7,
                column_start: 3,
                column_end: 7,
            },
        );
        let selection = select_geo_render_data(
            Some(&overview_key),
            Some(&zoomed_key),
            &detail_cache,
            &None,
            &overview_cache,
            true,
        );
        assert!(selection.base.is_none());
        assert!(selection.overlay.is_some());
        assert!(!selection.current);
        let badge = geo_figure_render_badge(selection.top(), selection.current, false).unwrap();
        assert_eq!(badge.0, "Updating");

        let panned_key = map_key(
            20_000,
            MapSourceWindow {
                row_start: 6,
                row_end: 10,
                column_start: 6,
                column_end: 10,
            },
        );
        let selection = select_geo_render_data(
            Some(&overview_key),
            Some(&panned_key),
            &detail_cache,
            &None,
            &overview_cache,
            true,
        );
        assert_eq!(selection.base.map(|data| data.aggregated), Some(false));
        assert_eq!(selection.overlay.map(|data| data.aggregated), Some(true));
        assert_eq!(selection.retained_window, Some(focused_window));
        assert!(!selection.current);

        let preview_cache = Some((panned_key.clone(), map_result(false, true, true)));
        let selection = select_geo_render_data(
            Some(&overview_key),
            Some(&panned_key),
            &detail_cache,
            &preview_cache,
            &overview_cache,
            true,
        );
        assert_eq!(selection.base.map(|data| data.preview), Some(true));
        assert_eq!(selection.overlay.map(|data| data.aggregated), Some(true));
        assert!(!selection.current);
    }

    #[test]
    fn retained_geo_layers_apply_opacity_once_in_native_map_and_globe_rendering() {
        use crate::rendering::geo_layers::{GeoFragment, GeoLayerClip};
        let settings = Settings::for_screenshot("").unwrap();
        let whole = MapSourceWindow::full(10, 10);
        let retained = MapSourceWindow {
            row_start: 3,
            row_end: 7,
            column_start: 3,
            column_end: 7,
        };
        let polygon = [[-10., 10.], [10., 10.], [10., -10.], [-10., -10.]];
        let fine_polygon = [[-4., 4.], [4., 4.], [4., -4.], [-4., -4.]];
        let image =
            crate::app::figure_consumer::render_plot_overlay_test(&settings, 800, 700, |ui, _| {
                let draw = ui.get_window_draw_list();
                draw.add_rect([0., 0.], [800., 700.], [0., 0., 0., 1.])
                    .filled(true)
                    .build();
                for globe in [false, true] {
                    for layered in [false, true] {
                        let center = [
                            if layered { 600. } else { 200. },
                            if globe { 500. } else { 180. },
                        ];
                        let project = |p: [f32; 2]| -> [f32; 2] {
                            if globe {
                                GlobeProjection {
                                    center,
                                    radius: 420.,
                                    yaw: 0.,
                                    pitch: 0.,
                                }
                                .project(p[0], p[1])
                                .point
                            } else {
                                [center[0] + p[0] * 9., center[1] - p[1] * 9.]
                            }
                        };
                        let color = [0.8, 0.2, 0.1, 0.5];
                        let draw_fragment = |fragment: &GeoFragment| {
                            draw_geo_fragment(
                                &draw,
                                fragment.polygon.map(project),
                                fragment.edges,
                                color,
                                2,
                            )
                        };
                        with_seamless_footprint_fills(&draw, true, || {
                            if layered {
                                for fragment in
                                    GeoLayerClip::for_layer(Some(retained), Some(whole), false)
                                        .fragments(polygon, Some(whole))
                                        .iter()
                                {
                                    draw_fragment(fragment);
                                }
                                for fragment in
                                    GeoLayerClip::for_layer(Some(retained), Some(whole), true)
                                        .fragments(fine_polygon, Some(retained))
                                        .iter()
                                {
                                    draw_fragment(fragment);
                                }
                            } else {
                                draw_fragment(&GeoFragment { polygon, edges: 15 });
                            }
                        });
                    }
                }
            });
        let image = match image {
            Ok(image) => image,
            Err(error) if error.starts_with("No offscreen graphics adapter is available: ") => {
                assert!(
                    std::env::var_os("H5JIVE_REQUIRE_FIGURE_GPU").is_none(),
                    "{error}"
                );
                eprintln!("Skipping graphics comparison: {error}");
                return;
            }
            Err(error) => panic!("{error}"),
        };
        for (reference, layered) in [
            ([200, 180], [600, 180]),
            ([128, 180], [528, 180]),
            ([200, 500], [600, 500]),
            ([141, 500], [541, 500]),
        ] {
            let a = image.get_pixel(reference[0], reference[1]);
            let b = image.get_pixel(layered[0], layered[1]);
            for channel in 0..3 {
                assert!(
                    a[channel].abs_diff(b[channel]) <= 2,
                    "alpha applied more than once at {layered:?}: {a:?} vs {b:?}"
                );
            }
        }
        assert!(
            image.get_pixel(200, 180)[0] > 40,
            "test did not draw the half-opacity cells"
        );
        if let Some(path) = std::env::var_os("H5JIVE_GEO_LAYER_TEST_IMAGE") {
            image.save(path).unwrap();
        }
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

    #[test]
    fn geographic_spectrum_overlay_keeps_navigation_and_legend_unshifted() {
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
        let mut source = satellite_source();
        source.shape = vec![3, 2, 2];
        let mut measured = None;
        {
            let ui = context.frame();
            let _style = apply_gui_style(&ui, &settings);
            ui.window("Geo layout")
                .position([0.0, 0.0], Condition::Always)
                .size([900.0, 650.0], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    let layout =
                        geo_figure_layout(&ui, &settings, Some(&source), 0.0, GeoFigureKind::Globe)
                            .unwrap();
                    measured = Some((
                        layout.cursor,
                        layout.area,
                        layout.legend_width,
                        layout.navigation_origin(),
                        layout.legend_geometry(true, false),
                    ));
                });
        }
        context.end_frame();
        let (cursor, area, _legend_width, nav, legend) = measured.expect("layout was evaluated");
        let area_right = cursor[0] + area[0];
        assert!((nav[0] - area_right - PANEL_GAP).abs() < 0.5);
        assert_eq!(
            nav[1], cursor[1],
            "spectrum overlay must not reserve navigation space"
        );
        assert!(
            legend.origin[1] >= nav[1],
            "legend must not overlap the navigation controls: nav={nav:?} legend={legend:?}"
        );

        let plain = satellite_source();
        let mut plain_rail = None;
        {
            let ui = context.frame();
            let _style = apply_gui_style(&ui, &settings);
            ui.window("Geo layout plain")
                .position([0.0, 0.0], Condition::Always)
                .size([900.0, 650.0], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    let layout =
                        geo_figure_layout(&ui, &settings, Some(&plain), 0.0, GeoFigureKind::Globe)
                            .unwrap();
                    plain_rail = Some((layout.cursor, layout.navigation_origin()));
                });
        }
        context.end_frame();
        let (cursor, nav) = plain_rail.expect("plain layout was evaluated");
        assert_eq!(nav[1], cursor[1]);
    }

    #[test]
    fn screen_budget_limits_adaptive_samples_to_visible_output_pixels() {
        let screen = screen_sample_budget(225.0, 4, 1_000_000);
        assert_eq!(screen, 1024);
        assert_eq!(
            geospatial_point_budget(30_000, 4.0, 8.0, 1_530_944, screen),
            1024
        );
        let limit = ResolutionLimit::viewport(1_530_944, 1_000_000, screen, "points", "map render");
        assert_eq!(limit.cap(), 1024);
        assert_eq!(limit.effective_percent(100), 0);
    }

    #[test]
    fn projected_screen_area_clips_footprints_to_the_viewport() {
        let point = MapPoint {
            rgb: None,
            latitude: 5.0,
            longitude: 5.0,
            value: 1.0,
            special: None,
            scan_direction: None,
            footprint: Some([[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
        };
        let data = MapData {
            rgb_samples: None,
            points: vec![point],
            ranges: ColorRanges::default(),
            aggregated: false,
            sampled: false,
            sampled_times: false,
            preview: false,
            has_footprints: true,
            source_cells: Some(vec![MapSourceWindow::full(1, 1)]),
        };
        let viewport = [5.0, 5.0, 20.0, 20.0];
        let area =
            projected_screen_area(&data, MapSourceWindow::full(1, 1), viewport, |_, corner| {
                Some(corner)
            });
        assert!((area - 25.0).abs() < 1e-6, "clipped area was {area}");

        let outside = projected_screen_area(
            &data,
            MapSourceWindow::full(1, 1),
            [20.0, 20.0, 30.0, 30.0],
            |_, corner| Some(corner),
        );
        assert_eq!(outside, 0.0);

        let mut points_only = data;
        points_only.has_footprints = false;
        assert_eq!(
            projected_screen_area(
                &points_only,
                MapSourceWindow::full(1, 1),
                viewport,
                |_, corner| Some(corner),
            ),
            225.0
        );
    }
}
