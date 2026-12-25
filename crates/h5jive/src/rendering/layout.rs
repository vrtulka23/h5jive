//! Pure figure geometry shared by inspector views, figure recipes, and windowless plotting.
use crate::core::{axis_ticks, fixed_sample_grid, ResolutionMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureBadgeCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FigureLegendGeometry {
    pub(crate) origin: [f32; 2],
    pub(crate) size: [f32; 2],
    pub(crate) export_rect: [f32; 4],
}

impl FigureLegendGeometry {
    pub(crate) fn beside(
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

pub(crate) fn edge_x_tick_slot(count: usize, inverted: bool) -> Option<usize> {
    match count {
        0 => None,
        _ if inverted => Some(0),
        _ => Some(count - 1),
    }
}

pub(crate) fn clamped_tick_label_x(
    tick_x: f32,
    label_width: f32,
    plot_left: f32,
    plot_right: f32,
) -> f32 {
    let maximum = (plot_right - label_width).max(plot_left);
    (tick_x - label_width * 0.5).clamp(plot_left, maximum)
}

pub(crate) fn aspect_fitted_plot_size(
    available: [f32; 2],
    content_aspect: f32,
    insets: [f32; 2],
) -> [f32; 2] {
    let available = [available[0].max(1.0), available[1].max(1.0)];
    let content_aspect = if content_aspect.is_finite() && content_aspect > 0.0 {
        content_aspect
    } else {
        1.0
    };
    let insets = [
        insets[0].clamp(0.0, (available[0] - 1.0).max(0.0)),
        insets[1].clamp(0.0, (available[1] - 1.0).max(0.0)),
    ];
    let inner = [
        (available[0] - insets[0]).max(1.0),
        (available[1] - insets[1]).max(1.0),
    ];
    let size = if inner[0] / inner[1] > content_aspect {
        [inner[1] * content_aspect + insets[0], available[1]]
    } else {
        [available[0], inner[0] / content_aspect + insets[1]]
    };
    [
        size[0].clamp(1.0, available[0]),
        size[1].clamp(1.0, available[1]),
    ]
}

pub(crate) fn aspect_fitted_plot_rect(
    origin: [f32; 2],
    available: [f32; 2],
    content_aspect: f32,
    insets: [f32; 2],
) -> [f32; 4] {
    let size = aspect_fitted_plot_size(available, content_aspect, insets);
    [
        origin[0] + (available[0] - size[0]).max(0.0) * 0.5,
        origin[1] + (available[1] - size[1]).max(0.0) * 0.5,
        size[0],
        size[1],
    ]
}

pub(crate) fn heatmap_layout(
    rows: usize,
    columns: usize,
    available: [f32; 2],
    min_cell: f32,
    max_bins: usize,
) -> ([f32; 2], [usize; 2]) {
    let canvas = [(available[0] - 2.0).max(1.0), (available[1] - 2.0).max(1.0)];
    let mut bins = [
        columns.min(((canvas[0] / min_cell).floor() as usize).max(1)),
        rows.min(((canvas[1] / min_cell).floor() as usize).max(1)),
    ];
    if bins[0].saturating_mul(bins[1]) > max_bins {
        let factor = (max_bins as f64 / bins[0] as f64 / bins[1] as f64).sqrt();
        bins[0] = ((bins[0] as f64 * factor).floor() as usize).max(1);
        bins[1] = ((bins[1] as f64 * factor).floor() as usize).max(1);
    }
    (canvas, bins)
}

pub(crate) fn heatmap_sample_grid(
    mode: ResolutionMode,
    rows: usize,
    columns: usize,
    available: [f32; 2],
    min_cell: f32,
    max_cells: usize,
) -> [usize; 2] {
    match mode {
        ResolutionMode::Adaptive => {
            let (_, grid) = heatmap_layout(rows, columns, available, min_cell, max_cells);
            [grid[1], grid[0]]
        }
        ResolutionMode::Fixed => fixed_sample_grid(rows, columns, max_cells),
    }
}

pub(crate) fn heatmap_resolution_status(
    view_large: bool,
    visible: [usize; 4],
    overview_grid: Option<[usize; 2]>,
    native_ready: bool,
) -> (&'static str, String) {
    if view_large {
        overview_grid.map_or(("Loading", "2D overview".to_owned()), |grid| {
            ("Overview", format!("{} × {} samples", grid[1], grid[0]))
        })
    } else if native_ready {
        (
            "Native",
            format!(
                "{} × {} cells",
                visible[3] - visible[2],
                visible[1] - visible[0]
            ),
        )
    } else if let Some(grid) = overview_grid {
        ("Refining", format!("{} × {} samples", grid[1], grid[0]))
    } else {
        ("Loading", "native detail".to_owned())
    }
}

pub(crate) fn heatmap_axis_ticks(start: usize, end: usize, maximum: usize) -> Vec<usize> {
    if end <= start {
        return Vec::new();
    }
    axis_ticks(end - start, maximum)
        .into_iter()
        .map(|index| start + index)
        .collect()
}

pub(crate) fn heatmap_zoom_limits(current: [f64; 4], full: [f64; 4], factor: f64) -> [f64; 4] {
    let axis = |low: f64, high: f64, full_low: f64, full_high: f64| {
        let span = ((high - low) / factor).clamp(1.0, full_high - full_low);
        let center = ((low + high) * 0.5).clamp(full_low + span * 0.5, full_high - span * 0.5);
        [center - span * 0.5, center + span * 0.5]
    };
    let x = axis(current[0], current[1], full[0], full[1]);
    let y = axis(current[2], current[3], full[2], full[3]);
    [x[0], x[1], y[0], y[1]]
}

pub(crate) fn figure_badge_rect(
    figure_min: [f32; 2],
    figure_max: [f32; 2],
    badge_size: [f32; 2],
    corner: FigureBadgeCorner,
    inset: f32,
) -> Option<([f32; 2], [f32; 2])> {
    let figure_width = figure_max[0] - figure_min[0];
    let figure_height = figure_max[1] - figure_min[1];
    if figure_width < badge_size[0] + 2.0 * inset || figure_height < badge_size[1] + 2.0 * inset {
        return None;
    }
    let top = figure_min[1] + inset;
    let bottom = figure_max[1] - inset - badge_size[1];
    let min = match corner {
        FigureBadgeCorner::TopLeft => [figure_min[0] + inset, top],
        FigureBadgeCorner::TopRight => [figure_max[0] - inset - badge_size[0], top],
        FigureBadgeCorner::BottomLeft => [figure_min[0] + inset, bottom],
        FigureBadgeCorner::BottomRight => [figure_max[0] - inset - badge_size[0], bottom],
    };
    Some((min, [min[0] + badge_size[0], min[1] + badge_size[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figure_badge_rect_respects_explicit_inset_and_corner() {
        let (min, max) = figure_badge_rect(
            [10.0, 20.0],
            [410.0, 320.0],
            [120.0, 40.0],
            FigureBadgeCorner::TopLeft,
            12.0,
        )
        .unwrap();
        assert_eq!(min, [22.0, 32.0]);
        assert_eq!(max, [142.0, 72.0]);
        let (min, max) = figure_badge_rect(
            [10.0, 20.0],
            [410.0, 320.0],
            [96.0, 30.0],
            FigureBadgeCorner::BottomLeft,
            4.0,
        )
        .unwrap();
        assert_eq!(min, [14.0, 286.0]);
        assert_eq!(max, [110.0, 316.0]);
    }

    #[test]
    fn legend_geometry_reserves_navigation_only_on_screen() {
        let screen =
            FigureLegendGeometry::beside([10.0, 20.0], 400.0, 120.0, 300.0, 320.0, 54.0, false);
        assert_eq!(screen.origin, [400.0, 74.0]);
        assert_eq!(screen.size, [120.0, 246.0]);
        assert_eq!(screen.export_rect, [400.0, 20.0, 120.0, 300.0]);
        let exported =
            FigureLegendGeometry::beside([10.0, 20.0], 400.0, 120.0, 300.0, 320.0, 54.0, true);
        assert_eq!(exported.origin, [400.0, 20.0]);
        assert_eq!(exported.size, [120.0, 300.0]);
    }
}
