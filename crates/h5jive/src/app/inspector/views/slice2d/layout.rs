use dear_implot::AxisFlags;

#[cfg(test)]
pub(crate) use crate::rendering::layout::aspect_fitted_plot_size;
pub(crate) use crate::rendering::layout::{
    aspect_fitted_plot_rect, clamped_tick_label_x, edge_x_tick_slot, heatmap_axis_ticks,
    heatmap_resolution_status, heatmap_sample_grid, heatmap_zoom_limits,
};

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

#[cfg(test)]
mod tests {
    use super::{
        aspect_fitted_plot_rect, aspect_fitted_plot_size, clamped_tick_label_x, edge_x_tick_slot,
        heatmap_resolution_status, heatmap_sample_grid, plot_axis_flags,
    };
    use crate::app::resolution::ResolutionState;
    use crate::core::{heatmap_view_resolution, ResolutionMode};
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
