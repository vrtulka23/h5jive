use super::super::*;

pub(crate) use crate::rendering::layout::FigureLegendGeometry;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct ImageFigureLayout {
    pub(in crate::app) available: [f32; 2],
    pub(in crate::app) legend_width: f32,
    pub(in crate::app) plot_width: f32,
    pub(in crate::app) panel_origin: [f32; 2],
}

impl ImageFigureLayout {
    pub(in crate::app) fn for_ui(ui: &Ui) -> Self {
        let available = ui.content_region_avail();
        let legend_width = plot_value_panel_width(ui);
        let plot_width = (available[0] - legend_width - PANEL_GAP).max(1.0);
        let panel_origin = ui.cursor_screen_pos();
        Self::new(available, legend_width, plot_width, panel_origin)
    }

    pub(in crate::app) fn new(
        available: [f32; 2],
        legend_width: f32,
        plot_width: f32,
        panel_origin: [f32; 2],
    ) -> Self {
        Self {
            available,
            legend_width,
            plot_width,
            panel_origin,
        }
    }

    pub(in crate::app) fn figure_bounds(&self, height: f32) -> [f32; 4] {
        [
            self.panel_origin[0],
            self.panel_origin[1],
            self.panel_origin[0] + self.plot_width,
            self.panel_origin[1] + height,
        ]
    }

    pub(in crate::app) fn aspect_fitted_rect(
        &self,
        height: f32,
        aspect: f32,
        insets: [f32; 2],
    ) -> [f32; 4] {
        aspect_fitted_plot_rect(self.panel_origin, [self.plot_width, height], aspect, insets)
    }

    pub(in crate::app) fn legend_x(&self) -> f32 {
        self.panel_origin[0] + self.available[0] - self.legend_width
    }

    pub(in crate::app) fn legend_geometry(
        &self,
        panel_height: f32,
        live_bottom: f32,
        nav_height: f32,
        exporting: bool,
    ) -> FigureLegendGeometry {
        FigureLegendGeometry::beside(
            self.panel_origin,
            self.legend_x(),
            self.legend_width,
            panel_height,
            live_bottom,
            nav_height,
            exporting,
        )
    }

    pub(in crate::app) fn navigation_origin(&self) -> [f32; 2] {
        [
            self.panel_origin[0] + self.plot_width + PANEL_GAP,
            self.panel_origin[1],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::FigureLegendGeometry;

    #[test]
    fn beside_reserves_navigation_only_on_screen() {
        let geometry =
            FigureLegendGeometry::beside([10.0, 20.0], 400.0, 120.0, 300.0, 320.0, 54.0, false);
        assert_eq!(geometry.origin, [400.0, 74.0]);
        assert_eq!(geometry.size, [120.0, 246.0]);
        assert_eq!(geometry.export_rect, [400.0, 20.0, 120.0, 300.0]);
    }

    #[test]
    fn exported_legend_starts_at_the_panel_top_and_keeps_full_height() {
        let geometry =
            FigureLegendGeometry::beside([10.0, 20.0], 400.0, 120.0, 300.0, 320.0, 54.0, true);
        assert_eq!(geometry.origin, [400.0, 20.0]);
        assert_eq!(geometry.size, [120.0, 300.0]);
        assert_eq!(geometry.export_rect, [400.0, 20.0, 120.0, 300.0]);
    }
}
