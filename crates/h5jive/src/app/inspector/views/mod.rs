mod color;
mod colorbar;
mod data;
mod data_edit;
mod figure_chrome;
mod figure_layout;
mod find_replace;
mod geo_figure;
mod geospatial;
mod globe;
mod heatmap;
mod metadata;
mod plot2d;
mod plots;
mod profiles;
#[cfg(test)]
pub(in crate::app) use plots::draw_xy_plot_canvas;
pub(in crate::app) use plots::{draw_xy_plot_recipe_figure, PlotState};
pub(in crate::app) mod rgb;
mod slice2d;
pub(in crate::app) mod spatial3d;
pub(in crate::app) mod spectrum;
mod world_map;

use crate::core::tick_coordinate;
use dear_app::imgui::Ui;

pub(in crate::app) use color::{continuous_color, registered_data_colormap};
pub(in crate::app) use colorbar::ColorRangeMode;
pub(in crate::app) use colorbar::{
    draw_colorbar, ColorbarDrawContext, ColorbarInteraction, ColorbarPresentation, ColorbarState,
    ResolvedColorRange,
};
pub(in crate::app) use figure_chrome::{
    draw_figure_badge_surface, draw_value_badge, figure_badge_rect, FigureBadgeCorner,
};
pub(in crate::app) use figure_layout::{FigureLegendGeometry, ImageFigureLayout};
pub(in crate::app) use geospatial::{
    draw_geo_controls, draw_geo_point, geo_controls_height, geo_render_stride, observation_color,
    pixel_hover_distance, DENSE_GEO_POINT_THRESHOLD,
};
pub(in crate::app) use globe::{
    draw_globe_grid_labels, draw_visible_texture_patch, earth_texture_axes, globe_fit_zoom,
    TextureVertex,
};
pub(in crate::app) use heatmap::{draw_heatmap_grid_plot, HeatmapGridPlot};
pub(crate) use world_map::coastlines;
pub(in crate::app) use world_map::{
    draw_pics_overlay as draw_map_pics_overlay, draw_world_grid_labels, longitude_near,
    visible_map_rect, with_seamless_footprint_fills,
};

pub(in crate::app) use plot2d::{
    comparison_result_unit, coordinate_tick_label, draw_edge_x_label, figure_axis_label,
    load_coordinate_values, plot_bounds, Plot2dAxes, Plot2dAxesRequest,
};
pub(in crate::app) use profiles::draw_profile_plot;
pub(in crate::app) use profiles::ProfileNavigation;
pub(in crate::app) use slice2d::{
    aspect_fitted_plot_rect, clamped_tick_label_x, edge_x_tick_slot, heatmap_axis_ticks,
    heatmap_sample_grid, heatmap_zoom_limits, plot_axis_flags, with_plot_axis_style,
};
pub(in crate::app) use spatial3d::rendering::{
    axis_label_positions, draw_axis_marks, draw_volume_box, projected_volume_hull,
    volume_axis_elements, volume_projection_center, VolumeAxisElement,
};
pub(in crate::app) use spatial3d::AxisMark;
pub(in crate::app) struct AxisTickLabel<'a> {
    index: String,
    coordinate: Option<&'a str>,
}

impl<'a> AxisTickLabel<'a> {
    pub(in crate::app) fn new(index: usize, label: &'a str) -> Self {
        Self {
            index: index.to_string(),
            coordinate: tick_coordinate(index, label),
        }
    }

    pub(in crate::app) fn index(&self) -> &str {
        &self.index
    }

    pub(in crate::app) fn coordinate(&self) -> Option<&'a str> {
        self.coordinate
    }

    pub(in crate::app) fn width(&self, ui: &Ui) -> f32 {
        let index_width = ui.calc_text_size(&self.index)[0];
        let coordinate_width = self
            .coordinate
            .map_or(0.0, |coordinate| ui.calc_text_size(coordinate)[0]);
        index_width.max(coordinate_width)
    }

    pub(in crate::app) fn centered(&self, ui: &Ui) -> String {
        let Some(coordinate) = self.coordinate else {
            return self.index.clone();
        };
        let index_width = ui.calc_text_size(&self.index)[0];
        let coordinate_width = ui.calc_text_size(coordinate)[0];
        let space_width = ui.calc_text_size(" ")[0].max(1.0);
        let index_padding =
            (((coordinate_width - index_width).max(0.0) * 0.5) / space_width).round() as usize;
        let coordinate_padding =
            (((index_width - coordinate_width).max(0.0) * 0.5) / space_width).round() as usize;
        format!(
            "{}{}\n{}{coordinate}",
            " ".repeat(index_padding),
            self.index,
            " ".repeat(coordinate_padding)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_tick_labels_center_the_coordinate_below_the_index() {
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();

        let tick = AxisTickLabel::new(3, "3 (12.5)");
        assert_eq!(tick.index(), "3");
        assert_eq!(tick.coordinate(), Some("12.5"));
        let centered = tick.centered(&ui);
        let lines = centered.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].trim(), "3");
        assert_eq!(lines[1].trim(), "12.5");
        let first_width = ui.calc_text_size(lines[0])[0];
        let second_width = ui.calc_text_size(lines[1])[0];
        assert!((first_width - second_width).abs() <= ui.calc_text_size(" ")[0] + 0.5);

        let tick = AxisTickLabel::new(3, "3");
        assert_eq!(tick.coordinate(), None);
        assert_eq!(tick.centered(&ui), "3");
    }
}
