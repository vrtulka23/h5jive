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
