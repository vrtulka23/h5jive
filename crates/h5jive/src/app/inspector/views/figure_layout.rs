use super::super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct SpectrumRailLayout {
    badge: [f32; 4],
    offset: f32,
}

impl SpectrumRailLayout {
    pub(in crate::app) fn beside(
        figure_origin: [f32; 2],
        figure_width: f32,
        legend_width: f32,
        reserved: bool,
    ) -> Self {
        let rail_x = figure_origin[0] + figure_width + PANEL_GAP;
        Self {
            badge: [
                rail_x,
                figure_origin[1],
                rail_x + legend_width,
                figure_origin[1] + PLOT_BUTTON_HEIGHT,
            ],
            offset: if reserved {
                PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP
            } else {
                0.0
            },
        }
    }

    pub(in crate::app) fn badge_rect(&self) -> [f32; 4] {
        self.badge
    }

    pub(in crate::app) fn offset(&self) -> f32 {
        self.offset
    }

    pub(in crate::app) fn navigation_origin(&self) -> [f32; 2] {
        [self.badge[0], self.badge[1] + self.offset]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct ImageFigureLayout {
    pub(in crate::app) available: [f32; 2],
    pub(in crate::app) legend_width: f32,
    pub(in crate::app) plot_width: f32,
    pub(in crate::app) panel_origin: [f32; 2],
    pub(in crate::app) spectrum_rail: SpectrumRailLayout,
}

impl ImageFigureLayout {
    pub(in crate::app) fn for_ui(ui: &Ui, spectrum_reserved: bool) -> Self {
        let available = ui.content_region_avail();
        let legend_width = plot_value_panel_width(ui);
        let plot_width = (available[0] - legend_width - PANEL_GAP).max(1.0);
        let panel_origin = ui.cursor_screen_pos();
        Self::new(
            available,
            legend_width,
            plot_width,
            panel_origin,
            spectrum_reserved,
        )
    }

    pub(in crate::app) fn new(
        available: [f32; 2],
        legend_width: f32,
        plot_width: f32,
        panel_origin: [f32; 2],
        spectrum_reserved: bool,
    ) -> Self {
        Self {
            available,
            legend_width,
            plot_width,
            panel_origin,
            spectrum_rail: SpectrumRailLayout::beside(
                panel_origin,
                plot_width,
                legend_width,
                spectrum_reserved,
            ),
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
        self.spectrum_rail.navigation_origin()
    }

    pub(in crate::app) fn spectrum_badge_rect(&self) -> [f32; 4] {
        self.spectrum_rail.badge_rect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FigureLegendGeometry {
    pub(crate) origin: [f32; 2],
    pub(crate) size: [f32; 2],
    pub(crate) export_rect: [f32; 4],
}

impl FigureLegendGeometry {
    pub(super) fn beside(
        panel_origin: [f32; 2],
        legend_x: f32,
        legend_width: f32,
        panel_height: f32,
        live_bottom: f32,
        nav_height: f32,
        exporting: bool,
    ) -> Self {
        let panel_height = panel_height.max(1.0);
        let legend_top = panel_origin[1] + nav_height;
        let (origin, size) = if exporting {
            ([legend_x, panel_origin[1]], [legend_width, panel_height])
        } else {
            (
                [legend_x, legend_top],
                [legend_width, (live_bottom - legend_top).max(1.0)],
            )
        };
        Self {
            origin,
            size,
            export_rect: [legend_x, panel_origin[1], legend_width, panel_height],
        }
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
