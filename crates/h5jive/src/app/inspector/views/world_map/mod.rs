use super::super::*;
use super::geo_figure::{
    draw_geo_figure_legend, draw_geo_figure_resolution_badge, draw_geo_figure_status,
    draw_geo_fragment, geo_figure_layout, geo_figure_render_badge, geo_hover_heading,
    projected_screen_area, show_geo_nearest_tooltip, GeoFigureData, GeoFigureKind,
};
use super::{observation_color, pixel_hover_distance};
use crate::rendering::earth::{map_detail_pixels_per_degree, map_earth_detail_bounds};
use std::sync::OnceLock;

mod pics;
pub(in crate::app) use pics::draw_pics_overlay;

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

pub(in crate::app) fn visible_map_rect(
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

pub(in crate::app) fn longitude_near(longitude: f32, reference: f32) -> f32 {
    if (longitude - reference).abs() <= 180.0 {
        longitude
    } else {
        reference + (longitude - reference + 180.0).rem_euclid(360.0) - 180.0
    }
}

pub(in crate::app) fn with_seamless_footprint_fills<R>(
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
pub(in crate::app) fn draw_world_grid_labels(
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

impl App {
    fn try_fit_map_dataset(&mut self, key: Option<&MapKey>, scan_filter: ScanFilter) {
        if !self.pane.geo.map_auto_fit_pending {
            return;
        }
        let (Some(key), Some((cached, result))) = (key, self.pane.geo.map_overview_cache.as_ref())
        else {
            return;
        };
        if cached != key {
            return;
        }
        let extent = result
            .as_ref()
            .ok()
            .and_then(|data| geospatial_extent(&data.points, scan_filter));
        self.pane.geo.map_auto_fit_pending = false;
        if let Some(extent) = extent {
            self.pane.geo.map_viewport = MapViewport::fit(
                extent.center,
                extent.longitude_span,
                extent.latitude_span,
                self.settings.map_max_zoom,
            );
        }
    }

    pub(crate) fn draw_world_map_view(&mut self, ui: &Ui) {
        let exporting = self.session.pending_export.is_some();
        let GeoFigureData {
            source,
            options,
            encoding_supported,
            overview_key,
        } = self.prepare_geo_figure(GeoFigureKind::Map);
        let quartile_selection = source.as_ref().map(|source| source.selection.clone());
        let quantile_ranges = if self.pane.geo.map_colorbar.wants_quartiles(&self.settings) {
            quartile_selection
                .as_ref()
                .map(|selection| self.poll_statistics_quantile_ranges(selection))
                .unwrap_or_default()
        } else {
            QuantileRanges::default()
        };
        self.try_fit_map_dataset(overview_key.as_ref(), options.scan_filter);
        let Some(layout) = geo_figure_layout(
            ui,
            &self.settings,
            source.as_ref(),
            self.pane.geo.map_footer_height,
            GeoFigureKind::Map,
        ) else {
            return;
        };
        self.pane.view_rect = layout.view_rect();
        let legend_width = layout.legend_width;
        let value_name = self.value_name();
        let value_units = self.value_units();
        let map_area = layout.area;
        let map_width = map_area[0].min(map_area[1] * 2.0);
        let map_size = [map_width, map_width * 0.5];
        let cursor = layout.cursor;
        let origin = [
            cursor[0] + (map_area[0] - map_width) * 0.5,
            cursor[1] + (map_area[1] - map_size[1]) * 0.5,
        ];
        let captured = resolution_captures_pointer(ui, &self.pane.geo.resolution)
            || self.pane.spectrum.captures_pointer(ui);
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
            self.pane.geo.map_auto_fit_pending = false;
            let factor = self.settings.map_zoom_factor.powf(ui.io().mouse_wheel());
            self.pane.geo.map_viewport.zoom_at(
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
            self.pane.geo.map_auto_fit_pending = false;
            self.pane
                .geo
                .map_viewport
                .pan(map_size, ui.io().mouse_delta());
        }
        let view = self.pane.geo.map_viewport;
        let (frame_min, frame_max) = visible_map_rect(origin, map_size, cursor, map_area, view);
        let frame_size = [
            (frame_max[0] - frame_min[0]).max(1.0),
            (frame_max[1] - frame_min[1]).max(1.0),
        ];
        let visible = map_earth_detail_bounds(view, origin, map_size, frame_min, frame_max);
        let screen_area = |overview: &MapData, window: MapSourceWindow| {
            projected_screen_area(
                overview,
                window,
                [frame_min[0], frame_min[1], frame_max[0], frame_max[1]],
                |point, corner| {
                    Some(project(
                        origin,
                        map_size,
                        view,
                        longitude_near(corner[0], point.longitude),
                        corner[1],
                    ))
                },
            )
        };
        let (resolution_limit, max_points, key) = self.resolve_geo_detail(
            source.as_ref(),
            options,
            overview_key.as_ref(),
            [visible.west, visible.south, visible.east, visible.north],
            view.zoom,
            screen_area,
        );
        let detail_enabled = view.zoom >= self.settings.earth_background_map_zoom;
        if detail_enabled {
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
        self.pane.figure_rect = [frame_min[0], frame_min[1], frame_size[0], frame_size[1]];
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
        if let Some(source) = &source {
            if source.spectrum_canvas_eligible() {
                self.pane.spectrum.canvas = Some(super::spectrum::SpectrumCanvas::geographic(
                    [frame_min[0], frame_min[1], frame_max[0], frame_max[1]],
                    source.geolocation.clone(),
                    SpectrumProjection::Map {
                        origin,
                        size: map_size,
                        view,
                    },
                ));
            }
        }
        let mut nearest_rgb = None;
        let visible = self.visible_geo_data(overview_key.as_ref(), key.as_ref());
        let mut log_scale = self.pane.geo.map_log_scale;
        let map_auto_range = self
            .geo_overview_data(overview_key.as_ref())
            .and_then(|data| data.ranges.select(log_scale));
        let mut resolved = self.pane.geo.map_colorbar.resolve(
            &self.settings,
            map_auto_range,
            quantile_ranges,
            log_scale,
        );
        let range = resolved.range;
        let mut hover_heading = "Map point";
        let map_ok = visible.top().is_some();
        let map_error = visible.error.map(str::to_owned);
        let mut export_legend_rect = None;
        let filled_footprints = options.pixel_style == 2;
        for (data, overlay) in visible.layers() {
            let Some(data) = data else {
                continue;
            };
            let stride = geo_render_stride(
                data.points.len(),
                max_points,
                options.pixel_style,
                data.has_footprints,
            );
            let dense = data.points.len().div_ceil(stride) > DENSE_GEO_POINT_THRESHOLD;
            let overlay_window = if overlay {
                key.as_ref().map(|key| key.window)
            } else {
                None
            };
            let layer_clip = visible.layer_clip(overlay, key.as_ref().map(|key| key.window));
            let draw_points = || {
                for special_pass in [false, true] {
                    for (point_index, point) in data.points.iter().enumerate().step_by(stride) {
                        if let (Some(window), Some(cells)) =
                            (overlay_window, data.source_cells.as_ref())
                        {
                            if cells
                                .get(point_index)
                                .is_some_and(|cell| !cell.intersects(window))
                            {
                                continue;
                            }
                        }
                        if !options.scan_filter.allows(point.scan_direction) {
                            continue;
                        }
                        if point.special.is_some() != special_pass {
                            continue;
                        }
                        if !self
                            .pane
                            .geo
                            .visibility
                            .allows_class(point.value, point.special)
                        {
                            continue;
                        }
                        let cell = data
                            .source_cells
                            .as_ref()
                            .and_then(|cells| cells.get(point_index))
                            .copied();
                        let p = project(origin, map_size, view, point.longitude, point.latitude);
                        let mut color =
                            observation_color(point, range, &self.settings, palette, log_scale);
                        color[3] *= options.opacity;
                        let mut hover_distance: Option<f32> = None;
                        if matches!(options.pixel_style, 1 | 2) && point.footprint.is_some() {
                            let fragments = layer_clip.fragments(point.footprint.unwrap(), cell);
                            if fragments.is_empty() {
                                continue;
                            }
                            for fragment in fragments.iter() {
                                let polygon = fragment.polygon.map(|corner| {
                                    project(
                                        origin,
                                        map_size,
                                        view,
                                        longitude_near(corner[0], point.longitude),
                                        corner[1],
                                    )
                                });
                                let left =
                                    polygon.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
                                let right = polygon
                                    .iter()
                                    .map(|p| p[0])
                                    .fold(f32::NEG_INFINITY, f32::max);
                                let top =
                                    polygon.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                                let bottom = polygon
                                    .iter()
                                    .map(|p| p[1])
                                    .fold(f32::NEG_INFINITY, f32::max);
                                if right < frame_min[0]
                                    || left > frame_max[0]
                                    || bottom < frame_min[1]
                                    || top > frame_max[1]
                                {
                                    continue;
                                }
                                draw_geo_fragment(
                                    &draw,
                                    polygon,
                                    fragment.edges,
                                    color,
                                    options.pixel_style,
                                );
                                if hovered {
                                    if let Some(distance) = pixel_hover_distance(
                                        mouse,
                                        p,
                                        Some(&polygon),
                                        options.pixel_style,
                                    ) {
                                        hover_distance = Some(
                                            hover_distance
                                                .map_or(distance, |old| old.min(distance)),
                                        );
                                    }
                                }
                            }
                        } else {
                            if !layer_clip.allows_marker(cell)
                                || p[0] < frame_min[0] - 4.
                                || p[0] > frame_max[0] + 4.
                                || p[1] < frame_min[1] - 4.
                                || p[1] > frame_max[1] + 4.
                            {
                                continue;
                            }
                            if filled_footprints && !dense {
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
                                        )
                                    },
                                );
                            } else {
                                draw_geo_point(
                                    &draw,
                                    p,
                                    self.settings.map_point_radius,
                                    color,
                                    dense,
                                );
                            }
                            if hovered {
                                hover_distance =
                                    pixel_hover_distance(mouse, p, None, options.pixel_style);
                            }
                        }
                        if let Some(distance) = hover_distance {
                            if nearest.is_none_or(|(_, old)| distance <= old) {
                                nearest = Some((point, distance));
                                hover_heading = geo_hover_heading(data);
                                nearest_rgb = data
                                    .rgb_samples
                                    .as_ref()
                                    .map(|samples| samples.values[point_index]);
                            }
                        }
                    }
                }
            };
            with_seamless_footprint_fills(&draw, filled_footprints, draw_points);
        }
        let render_badge = geo_figure_render_badge(visible.top(), visible.current, exporting);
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
                self.pane.geo.selected_site_group.as_deref(),
                self.pane.geo.selected_pics,
                palette,
                !captured,
            )
        } else {
            false
        };
        if map_ok {
            draw_value_badge(
                ui,
                palette,
                frame_min,
                frame_max,
                &value_name,
                value_units.as_deref(),
            );
        }
        draw_geo_figure_resolution_badge(
            ui,
            palette,
            frame_min,
            frame_max,
            render_badge,
            resolution_limit,
            &mut self.pane.geo.resolution,
            self.settings.tutorial_tips,
            "map",
            exporting,
        );
        if map_ok {
            let legend = layout.legend_geometry(encoding_supported, exporting);
            export_legend_rect = if source.as_ref().is_some_and(|source| source.rgb) {
                None
            } else {
                Some(legend.export_rect)
            };
            let interaction = draw_geo_figure_legend(
                ui,
                "world",
                legend,
                value_units.as_deref(),
                &mut self.pane.geo.map_colorbar,
                &mut resolved,
                source.as_ref().is_some_and(|source| source.rgb),
                &mut log_scale,
                exporting,
                &self.settings,
            );
            self.handle_colorbar_interaction(interaction);
            show_geo_nearest_tooltip(
                &mut self.pane.hover_tip,
                ui,
                nearest,
                nearest_rgb,
                hover_heading,
                hovered && !exporting,
                hovered_pics,
                source.as_ref(),
                &self.pane.label_metadata,
                &self.settings,
            );
        }
        draw_geo_figure_status(
            ui,
            GeoFigureKind::Map,
            &self.settings.palette,
            map_ok,
            map_error.as_deref(),
            source.is_some(),
        );
        self.pane.figure_legend_rect = export_legend_rect;
        self.pane.geo.map_log_scale = log_scale;
        let nav = self.draw_geo_figure_navigation(
            ui,
            "world",
            layout.navigation_origin(),
            legend_width,
            self.pane.geo.map_viewport.zoom,
            exporting,
            source.is_some(),
            encoding_supported,
        );
        match nav {
            PlotNavAction::Reset => {
                self.pane.geo.map_auto_fit_pending = false;
                self.pane.geo.map_viewport = MapViewport::default();
            }
            PlotNavAction::Center => {
                self.pane.geo.map_auto_fit_pending = true;
                self.try_fit_map_dataset(overview_key.as_ref(), options.scan_filter);
            }
            PlotNavAction::ZoomOut | PlotNavAction::ZoomIn => {
                self.pane.geo.map_auto_fit_pending = false;
                let step = if nav == PlotNavAction::ZoomIn { 1 } else { -1 };
                let center = [origin[0] + map_size[0] * 0.5, origin[1] + map_size[1] * 0.5];
                self.pane.geo.map_viewport.zoom_at(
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
        if self.draw_geo_figure_controls(ui, GeoFigureKind::Map, source.as_ref()) {
            self.pane.geo.map_auto_fit_pending = false;
            if let Some(site) = self
                .pane
                .geo
                .selected_pics
                .checked_sub(1)
                .and_then(|index| self.settings.pics_sites.get(index))
            {
                self.pane.geo.map_viewport.center = site.center;
                self.pane.geo.map_viewport.zoom = self.settings.map_site_zoom;
                self.pane.geo.map_viewport.clamp();
            } else {
                self.pane.geo.map_viewport = MapViewport::default();
            }
        }
        // Use the measured footer on the next frame so controls meet the bottom edge.
        self.pane.geo.map_footer_height = layout.footer_height(ui);
    }
}

#[cfg(test)]
mod tests;
