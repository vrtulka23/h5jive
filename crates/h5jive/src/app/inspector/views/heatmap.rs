//! Shared prepared-heatmap drawing for inspector views, plugins, and figures.
use super::super::*;

pub(in crate::app) struct HeatmapGridPlot<'a> {
    pub(in crate::app) label: &'a str,
    pub(in crate::app) values: &'a [f64],
    pub(in crate::app) plotted: &'a [f64],
    pub(in crate::app) specials: &'a [Option<SpecialValue>],
    /// Source fill marker used when `specials` does not cover every cell.
    pub(in crate::app) fill_value: Option<f64>,
    pub(in crate::app) grid: [usize; 2],
    /// Source-index bounds `[x0, y0, x1, y1]` covered by the grid.
    pub(in crate::app) bounds: [f64; 4],
    pub(in crate::app) range: (f64, f64),
    pub(in crate::app) logarithmic: bool,
    pub(in crate::app) visibility: ValueVisibility,
    pub(in crate::app) palette: &'a Palette,
    pub(in crate::app) clip_rect: ([f32; 2], [f32; 2]),
    /// Optional `[row0, row1, column0, column1]` native window filter.
    pub(in crate::app) visible: Option<[usize; 4]>,
}

/// Draw one bounded grid with its shared data colormap and special-value overlay.
pub(in crate::app) fn draw_heatmap_grid_plot(
    ui: &Ui,
    plot_ui: &PlotScope<'_>,
    plot: HeatmapGridPlot<'_>,
) {
    if !plot.visibility.any_enabled() {
        return;
    }
    plot_heatmap_grid(
        plot_ui,
        plot.label,
        plot.plotted,
        plot.grid,
        plot.range,
        plot.bounds,
        plot.logarithmic,
    );
    let [rows, columns] = plot.grid;
    let Some(total) = rows.checked_mul(columns) else {
        return;
    };
    if total == 0 || plot.values.len() < total || plot.plotted.len() < total {
        return;
    }
    let (row_start, row_end, column_start, column_end) =
        visible_grid_window(rows, columns, plot.bounds, plot.visible);
    let special_at = |index: usize| {
        plot.specials
            .get(index)
            .copied()
            .unwrap_or_else(|| SpecialValue::from_value(plot.values[index], plot.fill_value))
    };
    if plot.visibility.all_enabled() {
        let any_special = (row_start..row_end).any(|row| {
            (column_start..column_end).any(|column| special_at(row * columns + column).is_some())
        });
        if !any_special {
            return;
        }
    }
    let [x0, y0, x1, y1] = plot.bounds;
    let draw = ui.get_window_draw_list();
    let _clip = draw.push_clip_rect(plot.clip_rect.0, plot.clip_rect.1, true);
    for row in row_start..row_end {
        let y_low = grid_edge(y0, y1, rows, row);
        let y_high = grid_edge(y0, y1, rows, row + 1);
        if let Some([r0, r1, _, _]) = plot.visible {
            if y_high <= r0 as f64 || y_low >= r1 as f64 {
                continue;
            }
        }
        for column in column_start..column_end {
            let x_low = grid_edge(x0, x1, columns, column);
            let x_high = grid_edge(x0, x1, columns, column + 1);
            if let Some([_, _, c0, c1]) = plot.visible {
                if x_high <= c0 as f64 || x_low >= c1 as f64 {
                    continue;
                }
            }
            let index = row * columns + column;
            let value = plot.values[index];
            let special = special_at(index);
            if special.is_none() && plot.visibility.allows_class(value, None) {
                continue;
            }
            let color = match special {
                Some(special) if plot.visibility.allows_class(value, Some(special)) => {
                    special.color(plot.palette)
                }
                _ => plot.palette.background,
            };
            let first = plot_ui.plot_to_pixels_axes(
                ImPlotPoint {
                    x: x_low,
                    y: y_high,
                },
                XAxis::X1,
                YAxis::Y1,
            );
            let last = plot_ui.plot_to_pixels_axes(
                ImPlotPoint {
                    x: x_high,
                    y: y_low,
                },
                XAxis::X1,
                YAxis::Y1,
            );
            cover_heatmap_cell(&draw, first, last, color);
        }
    }
}

fn grid_edge(origin: f64, end: f64, cells: usize, index: usize) -> f64 {
    let span = end - origin;
    if span == cells as f64 {
        origin + index as f64
    } else {
        origin + index as f64 * span / cells as f64
    }
}

fn visible_grid_window(
    rows: usize,
    columns: usize,
    bounds: [f64; 4],
    visible: Option<[usize; 4]>,
) -> (usize, usize, usize, usize) {
    let Some([r0, r1, c0, c1]) = visible else {
        return (0, rows, 0, columns);
    };
    let axis = |cells: usize, origin: f64, end: f64, start: usize, stop: usize| {
        let span = end - origin;
        if cells == 0 || !span.is_finite() || span <= 0.0 {
            return (0, 0);
        }
        let first = (((start as f64 - origin) * cells as f64 / span).floor())
            .clamp(0.0, cells as f64) as usize;
        let last = (((stop as f64 - origin) * cells as f64 / span).ceil()).clamp(0.0, cells as f64)
            as usize;
        (first, last.max(first))
    };
    let [x0, y0, x1, y1] = bounds;
    let (row_start, row_end) = axis(rows, y0, y1, r0, r1);
    let (column_start, column_end) = axis(columns, x0, x1, c0, c1);
    (row_start, row_end, column_start, column_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_grid_window_bounds_native_and_overview_bins() {
        assert_eq!(
            visible_grid_window(5, 6, [0.0, 0.0, 6.0, 5.0], None),
            (0, 5, 0, 6)
        );
        assert_eq!(
            visible_grid_window(5, 6, [0.0, 0.0, 6.0, 5.0], Some([1, 3, 2, 4])),
            (1, 3, 2, 4)
        );
        assert_eq!(
            visible_grid_window(2, 4, [0.0, 0.0, 20.0, 10.0], Some([2, 8, 5, 17])),
            (0, 2, 1, 4)
        );
        assert_eq!(grid_edge(3.0, 8.0, 5, 2), 5.0);
        assert!((grid_edge(0.0, 1.0, 4, 1) - 0.25).abs() < 1e-12);
    }
}
