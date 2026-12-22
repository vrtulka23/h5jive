use super::super::super::axis_ticks;
use crate::app::resolution::ResolutionLimit;
use crate::core::{fixed_sample_budget, fixed_sample_grid, ResolutionMode};
use dear_implot::AxisFlags;

pub(crate) fn plot_axis_flags(invert: bool, locked: bool) -> AxisFlags {
    let direction = if invert {
        AxisFlags::INVERT
    } else {
        AxisFlags::NONE
    };
    let interaction = if locked {
        AxisFlags::LOCK
    } else {
        AxisFlags::NONE
    };
    direction
        | AxisFlags::NO_MENUS
        | AxisFlags::NO_HIGHLIGHT
        | AxisFlags::NO_SIDE_SWITCH
        | interaction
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

/// Resolve the resolution limit and sample budget for the visible 2D window.
///
/// Fixed mode is relative to the native cells in the visible row/column
/// window, matching map and globe behavior: the preferred percentage is kept,
/// while the compiled ceiling can temporarily cap the effective percentage
/// for a large visible window.
pub(crate) fn heatmap_view_resolution(
    mode: ResolutionMode,
    visible_cells: usize,
    adaptive_max_cells: usize,
    preferred_percent: usize,
    limit: usize,
) -> (ResolutionLimit, usize) {
    let resolution_limit =
        ResolutionLimit::viewport(visible_cells as u128, limit, limit, "cells", "2D slice");
    let budget = match mode {
        ResolutionMode::Adaptive => adaptive_max_cells.min(limit),
        ResolutionMode::Fixed => fixed_sample_budget(
            visible_cells,
            resolution_limit.effective_percent(preferred_percent),
            limit,
        ),
    };
    (resolution_limit, budget)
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

#[cfg(test)]
mod tests {
    use super::{
        aspect_fitted_plot_rect, aspect_fitted_plot_size, clamped_tick_label_x, edge_x_tick_slot,
        heatmap_resolution_status, heatmap_sample_grid, heatmap_view_resolution, plot_axis_flags,
    };
    use crate::app::resolution::ResolutionState;
    use crate::core::ResolutionMode;
    use dear_implot::AxisFlags;

    #[test]
    fn fixed_heatmap_grid_tracks_the_selected_budget_beyond_cell_size() {
        let canvas = [700.0, 500.0];
        let low = heatmap_sample_grid(ResolutionMode::Fixed, 2_000, 1_000, canvas, 2.0, 200_000);
        let high = heatmap_sample_grid(ResolutionMode::Fixed, 2_000, 1_000, canvas, 2.0, 800_000);
        assert!(low[0] * low[1] > 190_000);
        assert!(high[0] * high[1] > 790_000);
        assert!(high[0] * high[1] > low[0] * low[1]);
    }

    #[test]
    fn fixed_heatmap_view_budget_tracks_visible_cells_and_retains_preference() {
        let state = ResolutionState::new(ResolutionMode::Fixed, 100);
        let (full_limit, full_budget) =
            heatmap_view_resolution(ResolutionMode::Fixed, 2_724_309, 65_536, 100, 1_000_000);
        assert_eq!(full_limit.effective_percent(100), 36);
        assert_eq!(full_budget, 980_752);
        assert_eq!(state.summary(full_limit), "Fixed 36% (requested 100%)");
        assert!(2_724_309 > full_budget);
        assert_eq!(
            heatmap_resolution_status(true, [0, 1_563, 0, 1_743], Some([1_000, 1_116]), true,),
            ("Overview", "1116 × 1000 samples".to_owned())
        );

        let (native_limit, native_budget) =
            heatmap_view_resolution(ResolutionMode::Fixed, 200_000, 65_536, 100, 1_000_000);
        assert_eq!(native_limit.effective_percent(100), 100);
        assert_eq!(native_budget, 200_000);
        assert_eq!(state.summary(native_limit), "Fixed 100%");
        assert_eq!(
            heatmap_resolution_status(false, [0, 200, 0, 1_000], Some([120, 600]), true,),
            ("Native", "1000 × 200 cells".to_owned())
        );
        assert_eq!(
            heatmap_sample_grid(
                ResolutionMode::Fixed,
                1_000,
                200,
                [700.0, 500.0],
                2.0,
                native_budget
            ),
            [1_000, 200]
        );

        let (partial_limit, partial_budget) =
            heatmap_view_resolution(ResolutionMode::Fixed, 200_000, 65_536, 36, 1_000_000);
        assert_eq!(partial_limit.effective_percent(36), 36);
        assert_eq!(partial_budget, 72_000);
        assert_eq!(
            ResolutionState::new(ResolutionMode::Fixed, 36).summary(partial_limit),
            "Fixed 36%"
        );
        assert!(200_000 > partial_budget);
        assert_eq!(
            heatmap_resolution_status(true, [0, 200, 0, 1_000], Some([120, 600]), true,),
            ("Overview", "600 × 120 samples".to_owned())
        );
        assert!(
            heatmap_sample_grid(
                ResolutionMode::Fixed,
                1_000,
                200,
                [700.0, 500.0],
                2.0,
                partial_budget
            )
            .iter()
            .product::<usize>()
                <= 72_000
        );

        let (_, adaptive_budget) =
            heatmap_view_resolution(ResolutionMode::Adaptive, 10_000, 65_536, 100, 1_000_000);
        assert_eq!(adaptive_budget, 65_536);
    }

    #[test]
    fn data_plot_axes_disable_context_menus_highlighting_and_side_switching() {
        let flags = plot_axis_flags(false, false);
        assert!(flags.contains(AxisFlags::NO_MENUS));
        assert!(flags.contains(AxisFlags::NO_HIGHLIGHT));
        assert!(flags.contains(AxisFlags::NO_SIDE_SWITCH));
        assert!(!flags.contains(AxisFlags::INVERT));
        assert!(!flags.contains(AxisFlags::LOCK));

        let inverted_locked = plot_axis_flags(true, true);
        assert!(inverted_locked.contains(AxisFlags::INVERT));
        assert!(inverted_locked.contains(AxisFlags::LOCK));
        assert!(inverted_locked.contains(AxisFlags::NO_MENUS));
    }

    #[test]
    fn right_edge_tick_labels_align_inside_the_plot() {
        assert_eq!(edge_x_tick_slot(6, false), Some(5));
        assert_eq!(edge_x_tick_slot(6, true), Some(0));
        assert_eq!(edge_x_tick_slot(0, false), None);

        let plot_left = 40.0;
        let plot_right = 240.0;
        assert_eq!(
            clamped_tick_label_x(240.0, 32.0, plot_left, plot_right),
            208.0
        );
        assert_eq!(
            clamped_tick_label_x(41.0, 32.0, plot_left, plot_right),
            40.0
        );
        assert_eq!(
            clamped_tick_label_x(120.0, 32.0, plot_left, plot_right),
            104.0
        );
    }

    #[test]
    fn fitted_plot_size_preserves_the_pixel_aspect_after_axis_insets() {
        let wide = aspect_fitted_plot_size([1000.0, 800.0], 2.5, [70.0, 50.0]);
        assert_eq!(wide[0], 1000.0);
        let wide_inner = [wide[0] - 70.0, wide[1] - 50.0];
        assert!((wide_inner[0] / wide_inner[1] - 2.5).abs() < 1e-5);

        let tall = aspect_fitted_plot_size([800.0, 900.0], 0.5, [70.0, 50.0]);
        assert_eq!(tall[1], 900.0);
        let tall_inner = [tall[0] - 70.0, tall[1] - 50.0];
        assert!((tall_inner[0] / tall_inner[1] - 0.5).abs() < 1e-5);

        let tiny = aspect_fitted_plot_size([10.0, 10.0], 1.0, [100.0, 100.0]);
        assert_eq!(tiny, [10.0, 10.0]);
    }

    #[test]
    fn fitted_plot_rect_centers_on_the_unconstrained_axis() {
        let wide = aspect_fitted_plot_rect([10.0, 20.0], [1000.0, 800.0], 2.5, [70.0, 50.0]);
        assert_eq!(wide[0], 10.0);
        assert_eq!(wide[2], 1000.0);
        assert!((wide[1] - (20.0 + (800.0 - wide[3]) * 0.5)).abs() < 1e-4);

        let tall = aspect_fitted_plot_rect([10.0, 20.0], [800.0, 900.0], 0.5, [70.0, 50.0]);
        assert_eq!(tall[1], 20.0);
        assert_eq!(tall[3], 900.0);
        assert!((tall[0] - (10.0 + (800.0 - tall[2]) * 0.5)).abs() < 1e-4);

        let oversized = aspect_fitted_plot_rect([10.0, 20.0], [100.0, 100.0], 1.0, [0.0, 0.0]);
        assert_eq!(oversized, [10.0, 20.0, 100.0, 100.0]);
    }
}
