use super::super::*;

const PROPERTY_COLUMN_WIDTH: f32 = 96.0;
const MIN_AXIS_COLUMN_WIDTH: f32 = 136.0;
const PROPERTY_ROWS: usize = 7;

#[derive(Debug, PartialEq)]
struct CoordinateTableLayout {
    outer_size: [f32; 2],
    scroll_x: bool,
    scroll_y: bool,
    axis_width: f32,
}

fn coordinate_table_layout(
    available: [f32; 2],
    axis_count: usize,
    header_height: f32,
    row_height: f32,
    scrollbar: f32,
) -> CoordinateTableLayout {
    let available = [available[0].max(1.0), available[1].max(1.0)];
    let content_width = PROPERTY_COLUMN_WIDTH + axis_count as f32 * MIN_AXIS_COLUMN_WIDTH;
    let content_height = header_height + PROPERTY_ROWS as f32 * row_height;
    let mut scroll_x = false;
    let mut scroll_y = false;
    for _ in 0..3 {
        let usable_width = available[0] - if scroll_y { scrollbar } else { 0.0 };
        let usable_height = available[1] - if scroll_x { scrollbar } else { 0.0 };
        let next_x = content_width > usable_width + 0.5;
        let next_y = content_height > usable_height + 0.5;
        if next_x == scroll_x && next_y == scroll_y {
            break;
        }
        scroll_x = next_x;
        scroll_y = next_y;
    }
    let column_area = available[0] - if scroll_y { scrollbar } else { 0.0 };
    let axis_width = if scroll_x {
        MIN_AXIS_COLUMN_WIDTH
    } else {
        ((column_area - PROPERTY_COLUMN_WIDTH) / axis_count.max(1) as f32).max(1.0)
    };
    CoordinateTableLayout {
        outer_size: [available[0], if scroll_y { available[1] } else { 0.0 }],
        scroll_x,
        scroll_y,
        axis_width,
    }
}

impl App {
    pub(crate) fn draw_coordinates_tab(&mut self, ui: &Ui) {
        let Some(selection) = self.session.selection.clone() else {
            empty_state(
                ui,
                &self.settings.palette,
                "Select a dataset to see its coordinates.",
            );
            return;
        };
        let Some(entry) = find_entry(&self.session.files[selection.file].tree, &selection.path)
        else {
            return;
        };
        if !matches!(entry.kind, Kind::Dataset { .. }) {
            empty_state(
                ui,
                &self.settings.palette,
                "Select a dataset to see its coordinates.",
            );
            return;
        }
        self.ensure_coordinates_loaded(&selection);
        match self.pane.coordinates_cache.as_ref().unwrap() {
            Ok(axes) if axes.is_empty() => ui.text("Scalar dataset: no dimensions"),
            Ok(axes) => {
                let style = ui.clone_style();
                let cell_padding = style.cell_padding();
                let row_height = ui.text_line_height() + 2.0 * cell_padding[1];
                let layout = coordinate_table_layout(
                    ui.content_region_avail(),
                    axes.len(),
                    ui.frame_height() + 2.0 * cell_padding[1],
                    row_height,
                    style.scrollbar_size(),
                );
                let mut flags = TableFlags::BORDERS | TableFlags::ROW_BG | TableFlags::RESIZABLE;
                if layout.scroll_x {
                    flags |= TableFlags::SCROLL_X;
                }
                if layout.scroll_y {
                    flags |= TableFlags::SCROLL_Y;
                }
                if let Some(_table) = ui.begin_table_with_sizing(
                    "coordinate_dimensions",
                    axes.len() + 1,
                    TableOptions::new()
                        .flags(flags)
                        .sizing_policy(TableSizingPolicy::FixedFit),
                    layout.outer_size,
                    0.0,
                ) {
                    ui.table_setup_column_fixed_width(
                        "Property",
                        TableColumnFlags::NONE,
                        PROPERTY_COLUMN_WIDTH,
                    );
                    for (index, _) in axes.iter().enumerate() {
                        let label = format!("Axis {index}");
                        if layout.scroll_x {
                            ui.table_setup_column_fixed_width(
                                label,
                                TableColumnFlags::NONE,
                                layout.axis_width,
                            );
                        } else {
                            ui.table_setup_column_stretch_weight(
                                label,
                                TableColumnFlags::NONE,
                                1.0,
                            );
                        }
                    }
                    if layout.scroll_x || layout.scroll_y {
                        ui.table_setup_scroll_freeze(1, 1);
                    }
                    ui.table_headers_row();
                    for property in 0..PROPERTY_ROWS {
                        ui.table_next_row();
                        ui.table_next_column();
                        ui.text(
                            [
                                "Axis",
                                "Dimension",
                                "Length",
                                "Variable",
                                "Units",
                                "First",
                                "Last",
                            ][property],
                        );
                        for (index, axis) in axes.iter().enumerate() {
                            let value = match property {
                                0 => index.to_string(),
                                1 => axis.name.clone(),
                                2 => axis.length.to_string(),
                                3 => axis
                                    .variable
                                    .as_deref()
                                    .and_then(|path| path.rsplit('/').next())
                                    .unwrap_or("-")
                                    .to_owned(),
                                4 => physical_units(axis.units.as_deref())
                                    .unwrap_or("-")
                                    .to_owned(),
                                5 => axis
                                    .first
                                    .map(|value| {
                                        format_value(value, self.settings.display_decimals)
                                    })
                                    .unwrap_or_else(|| "-".into()),
                                _ => axis
                                    .last
                                    .map(|value| {
                                        format_value(value, self.settings.display_decimals)
                                    })
                                    .unwrap_or_else(|| "-".into()),
                            };
                            ui.table_next_column();
                            ui.text(value);
                        }
                    }
                }
            }
            Err(err) => inline_error(
                ui,
                &self.settings.palette,
                format!("Coordinates unavailable: {err}"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_axes_stretch_to_fill_the_panel() {
        let layout = coordinate_table_layout([500.0, 400.0], 2, 24.0, 20.0, 14.0);
        assert!(!layout.scroll_x);
        assert!(!layout.scroll_y);
        assert_eq!(layout.outer_size, [500.0, 0.0]);
        let total = PROPERTY_COLUMN_WIDTH + 2.0 * layout.axis_width;
        assert!((total - 500.0).abs() < 0.01);
    }

    #[test]
    fn narrow_panels_enable_horizontal_scrolling_at_minimum_axis_width() {
        let layout = coordinate_table_layout([300.0, 400.0], 2, 24.0, 20.0, 14.0);
        assert!(layout.scroll_x);
        assert_eq!(layout.axis_width, MIN_AXIS_COLUMN_WIDTH);
        assert_eq!(layout.outer_size[0], 300.0);
    }

    #[test]
    fn vertical_scrollbar_space_can_trigger_horizontal_scrolling() {
        let layout = coordinate_table_layout([365.0, 100.0], 2, 24.0, 20.0, 14.0);
        assert!(layout.scroll_y);
        assert!(layout.scroll_x);
    }

    #[test]
    fn content_that_fits_without_a_scrollbar_does_not_reserve_scrollbar_width() {
        let layout = coordinate_table_layout([368.0, 400.0], 2, 24.0, 20.0, 14.0);
        assert!(!layout.scroll_x);
        assert!(!layout.scroll_y);
    }
}
