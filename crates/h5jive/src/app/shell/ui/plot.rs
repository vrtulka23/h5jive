use super::super::*;

fn plot_color_scale(range: (f64, f64), logarithmic: bool) -> (f64, f64) {
    let (min, max) = sanitize_color_range(Some(range), logarithmic).unwrap_or(if logarithmic {
        (1.0, 10.0)
    } else {
        (0.0, 1.0)
    });
    let (min, max) = if min == max {
        centered_constant_color_range(min, logarithmic).unwrap_or((min, max))
    } else {
        (min, max)
    };
    if logarithmic {
        (min.ln(), max.ln())
    } else {
        (min, max)
    }
}

/// Draw a sampled or native heatmap with the same ImPlot settings in core views and plugins.
pub(crate) fn plot_heatmap_grid(
    plot_ui: &PlotScope<'_>,
    label: &str,
    values: &[f64],
    grid: [usize; 2],
    range: (f64, f64),
    bounds: [f64; 4],
    logarithmic: bool,
) {
    let scale = plot_color_scale(range, logarithmic);
    let transformed = logarithmic.then(|| {
        values
            .iter()
            .map(|&value| {
                if value.is_finite() && value > 0.0 {
                    value.ln()
                } else {
                    scale.0
                }
            })
            .collect::<Vec<_>>()
    });
    let plotted = transformed.as_deref().unwrap_or(values);
    HeatmapPlot::new(label, plotted, grid[0], grid[1])
        .with_item_flags(ItemFlags::NO_LEGEND)
        .with_scale(scale.0, scale.1)
        .with_bounds(bounds[0], bounds[1], bounds[2], bounds[3])
        .without_value_labels()
        .plot(plot_ui);
}

/// Cover a filtered heatmap cell through its outer pixels so the underlying
/// ImPlot rectangle cannot leave a colored seam at fractional pixel edges.
pub(crate) fn heatmap_cell_rect(first: [f32; 2], last: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    (
        [first[0].min(last[0]).floor(), first[1].min(last[1]).floor()],
        [first[0].max(last[0]).ceil(), first[1].max(last[1]).ceil()],
    )
}

pub(crate) fn cover_heatmap_cell(
    draw: &DrawListMut<'_>,
    first: [f32; 2],
    last: [f32; 2],
    color: [f32; 4],
) {
    let (min, max) = heatmap_cell_rect(first, last);
    draw.add_rect(min, max, color).filled(true).build();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_color_scale_maps_constant_heatmaps_to_the_midpoint() {
        for (value, logarithmic) in [
            (0.0, false),
            (1.0, false),
            (100.0, false),
            (1.0, true),
            (10.0, true),
        ] {
            let (min, max) = plot_color_scale((value, value), logarithmic);
            let plotted = if logarithmic { value.ln() } else { value };
            assert!(min < max, "{value} log={logarithmic}: {min}..{max}");
            let fraction = (plotted - min) / (max - min);
            assert!(
                (fraction - 0.5).abs() < 1e-9,
                "{value} log={logarithmic}: {fraction}"
            );
        }
        assert_eq!(plot_color_scale((1.0, 3.0), false), (1.0, 3.0));
        let (min, max) = plot_color_scale((1.0, 100.0), true);
        assert!((min - 0.0).abs() < 1e-9);
        assert!((max - 100.0_f64.ln()).abs() < 1e-9);
    }
}
