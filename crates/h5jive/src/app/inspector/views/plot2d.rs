//! Shared 2D plot framing and tick geometry for inspector and plugin views.
use super::super::*;
use dear_implot::{Axis, AxisFlags, PlotScope, PlotSetup, XAxis, YAxis};

pub(in crate::app) struct Plot2dAxesRequest {
    pub(in crate::app) rows: usize,
    pub(in crate::app) columns: usize,
    pub(in crate::app) tick_limits: [f64; 4],
    pub(in crate::app) row_axis: usize,
    pub(in crate::app) column_axis: usize,
    pub(in crate::app) x_inverted: bool,
    pub(in crate::app) y_inverted: bool,
    pub(in crate::app) locked: bool,
    pub(in crate::app) hide_axis_controls: bool,
    pub(in crate::app) edge_x_label: bool,
}

pub(in crate::app) struct Plot2dAxes {
    pub(in crate::app) full_limits: [f64; 4],
    pub(in crate::app) x_positions: Vec<f64>,
    pub(in crate::app) y_positions: Vec<f64>,
    pub(in crate::app) x_labels: Vec<String>,
    pub(in crate::app) y_labels: Vec<String>,
    x_edge_label: Option<String>,
    x_edge_slot: Option<usize>,
    x_flags: AxisFlags,
    y_flags: AxisFlags,
}

impl Plot2dAxes {
    pub(in crate::app) fn new(
        request: Plot2dAxesRequest,
        mut coordinate_label: impl FnMut(usize, usize) -> String,
    ) -> Self {
        let full_limits = [0.0, request.columns as f64, 0.0, request.rows as f64];
        let tick_bounds =
            heatmap_visible_bounds(request.rows, request.columns, request.tick_limits);
        let x_indices = heatmap_axis_ticks(tick_bounds[2], tick_bounds[3], 6);
        let y_indices = heatmap_axis_ticks(tick_bounds[0], tick_bounds[1], 6);
        let x_positions = x_indices
            .iter()
            .map(|&index| index as f64 + 0.5)
            .collect::<Vec<_>>();
        let y_positions = y_indices
            .iter()
            .map(|&index| index as f64 + 0.5)
            .collect::<Vec<_>>();
        let x_labels = x_indices
            .iter()
            .map(|&index| coordinate_label(request.column_axis, index))
            .collect::<Vec<_>>();
        let y_labels = y_indices
            .iter()
            .map(|&index| coordinate_label(request.row_axis, index))
            .collect::<Vec<_>>();
        let x_edge_slot = request
            .edge_x_label
            .then(|| edge_x_tick_slot(x_labels.len(), request.x_inverted))
            .flatten();
        let x_edge_label = x_edge_slot.map(|slot| x_labels[slot].clone());
        let (x_flags, y_flags) = if request.hide_axis_controls {
            (
                plot_axis_flags(request.x_inverted, request.locked),
                plot_axis_flags(request.y_inverted, request.locked),
            )
        } else {
            (
                if request.x_inverted {
                    AxisFlags::INVERT
                } else {
                    AxisFlags::NONE
                },
                if request.y_inverted {
                    AxisFlags::INVERT
                } else {
                    AxisFlags::NONE
                },
            )
        };
        Self {
            full_limits,
            x_positions,
            y_positions,
            x_labels,
            y_labels,
            x_edge_label,
            x_edge_slot,
            x_flags,
            y_flags,
        }
    }

    pub(in crate::app) fn edge_x_label(&self) -> Option<&str> {
        self.x_edge_label.as_deref()
    }

    fn x_label_refs(&self) -> Vec<&str> {
        let mut labels = self.x_labels.iter().map(String::as_str).collect::<Vec<_>>();
        if let Some(slot) = self.x_edge_slot {
            labels[slot] = " ";
        }
        labels
    }

    fn y_label_refs(&self) -> Vec<&str> {
        self.y_labels.iter().map(String::as_str).collect()
    }

    pub(in crate::app) fn apply_setup(&self, setup: &PlotSetup<'_>, x_name: &str, y_name: &str) {
        setup.setup_axes(Some(x_name), Some(y_name), self.x_flags, self.y_flags);
        setup.setup_axis_limits_constraints(Axis::X1, 0.0, self.full_limits[1]);
        setup.setup_axis_limits_constraints(Axis::Y1, 0.0, self.full_limits[3]);
        setup.setup_axis_zoom_constraints(Axis::X1, 1.0, self.full_limits[1]);
        setup.setup_axis_zoom_constraints(Axis::Y1, 1.0, self.full_limits[3]);
        let x_labels = self.x_label_refs();
        let y_labels = self.y_label_refs();
        setup.setup_x_axis_ticks_positions(XAxis::X1, &self.x_positions, Some(&x_labels), false);
        setup.setup_y_axis_ticks_positions(YAxis::Y1, &self.y_positions, Some(&y_labels), false);
    }

    pub(in crate::app) fn edge_x_geometry(
        &self,
        plot_ui: &PlotScope<'_>,
        plot_pos: [f32; 2],
        plot_size: [f32; 2],
    ) -> Option<(f32, f32, f32, f32)> {
        let slot = self.x_edge_slot?;
        let tick_x = plot_ui.plot_to_pixels_axes(
            ImPlotPoint {
                x: self.x_positions[slot],
                y: 0.0,
            },
            XAxis::X1,
            YAxis::Y1,
        )[0];
        Some((
            tick_x,
            plot_pos[0],
            plot_pos[0] + plot_size[0],
            plot_pos[1] + plot_size[1],
        ))
    }
}

pub(in crate::app) fn plot_bounds(
    plot_ui: &PlotScope<'_>,
    limits: [f64; 4],
) -> ([f32; 2], [f32; 2]) {
    let first = plot_ui.plot_to_pixels_axes(
        ImPlotPoint {
            x: limits[0],
            y: limits[3],
        },
        XAxis::X1,
        YAxis::Y1,
    );
    let second = plot_ui.plot_to_pixels_axes(
        ImPlotPoint {
            x: limits[1],
            y: limits[2],
        },
        XAxis::X1,
        YAxis::Y1,
    );
    (
        [first[0].min(second[0]), first[1].min(second[1])],
        [first[0].max(second[0]), first[1].max(second[1])],
    )
}

pub(in crate::app) fn draw_edge_x_label(
    ui: &Ui,
    geometry: Option<(f32, f32, f32, f32)>,
    label: Option<&str>,
    color: [f32; 4],
) {
    let (Some((tick_x, plot_left, plot_right, plot_bottom)), Some(label)) = (geometry, label)
    else {
        return;
    };
    if tick_x >= plot_left - 1.0 && tick_x <= plot_right + 1.0 {
        let label_width = ui.calc_text_size(label)[0];
        let x = clamped_tick_label_x(tick_x, label_width, plot_left, plot_right);
        ui.get_window_draw_list()
            .add_text([x, plot_bottom + 5.0], color, label);
    }
}

pub(in crate::app) fn comparison_result_unit<'a>(
    left: &'a DatasetLabelMetadata,
    right: &'a DatasetLabelMetadata,
    operation: ValueComparisonOperation,
    settings: &Settings,
) -> Option<&'a str> {
    match operation {
        ValueComparisonOperation::Difference => {
            let left = left.display_units(settings);
            let right = right.display_units(settings);
            (left == right).then_some(left).flatten()
        }
        ValueComparisonOperation::Ratio => None,
    }
}

pub(in crate::app) fn figure_axis_label(
    axis_names: &[String],
    axes: &[CoordinateAxis],
    axis: usize,
    settings: &Settings,
) -> String {
    let name = axis_name(axis_names, axis);
    if settings.show_axis_units {
        label_with_units(&name, axes.get(axis).and_then(|axis| axis.units.as_deref()))
    } else {
        name
    }
}

pub(in crate::app) fn coordinate_tick_label(
    index: usize,
    value: Option<f64>,
    decimals: usize,
) -> String {
    match value.filter(|value| value.is_finite()) {
        Some(value) => index_with_coordinate(index, Some(&format_value(value, decimals))),
        None => index.to_string(),
    }
}

pub(in crate::app) fn load_coordinate_values(
    file: &File,
    axis: Option<&CoordinateAxis>,
) -> Vec<Option<f64>> {
    let Some(axis) = axis else {
        return Vec::new();
    };
    let Some(variable) = axis.variable.as_deref() else {
        return Vec::new();
    };
    if axis.length == 0 {
        return Vec::new();
    }
    let Ok(info) = file.dataset_info(variable) else {
        return Vec::new();
    };
    let (start, count) = if info.shape.len() == 2 {
        (vec![0, 0], vec![1, axis.length])
    } else {
        (vec![0], vec![axis.length])
    };
    let Ok(region) = file.masked_region(variable, &start, &count) else {
        return Vec::new();
    };
    (0..axis.length)
        .map(|index| {
            (!region.is_missing(index))
                .then(|| region.data.get(index).copied())
                .flatten()
        })
        .collect()
}
