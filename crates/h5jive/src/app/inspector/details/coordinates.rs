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
    allow_scroll_y: bool,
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
        let next_y = allow_scroll_y && content_height > usable_height + 0.5;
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

#[derive(Debug, PartialEq)]
struct AuxiliaryCoordinateRow {
    name: String,
    source: String,
    role: String,
    shape: String,
    units: String,
    bounds: String,
    crs: String,
}

fn path_basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn auxiliary_coordinate_row(coordinate: &AuxiliaryCoordinate) -> AuxiliaryCoordinateRow {
    AuxiliaryCoordinateRow {
        name: coordinate.name.clone(),
        source: if coordinate.is_derived {
            "Derived".into()
        } else {
            "Native".into()
        },
        role: coordinate.role.clone(),
        shape: format!("{:?}", coordinate.shape),
        units: physical_units(coordinate.units.as_deref())
            .unwrap_or("-")
            .to_owned(),
        bounds: coordinate
            .bounds
            .as_deref()
            .map(path_basename)
            .unwrap_or("-")
            .to_owned(),
        crs: coordinate.crs.clone().unwrap_or_else(|| "-".into()),
    }
}

fn draw_auxiliary_coordinates_table(ui: &Ui, coordinates: &[AuxiliaryCoordinate]) {
    const COLUMNS: [(&str, f32); 7] = [
        ("Name", 96.0),
        ("Source", 64.0),
        ("Role", 96.0),
        ("Shape", 72.0),
        ("Units", 68.0),
        ("Bounds", 120.0),
        ("CRS", 140.0),
    ];
    ui.text("Auxiliary coordinates");
    let flags =
        TableFlags::BORDERS | TableFlags::ROW_BG | TableFlags::RESIZABLE | TableFlags::SCROLL_X;
    if let Some(_table) = ui.begin_table_with_sizing(
        "coordinate_auxiliary",
        COLUMNS.len(),
        TableOptions::new()
            .flags(flags)
            .sizing_policy(TableSizingPolicy::FixedFit),
        [0.0, 0.0],
        0.0,
    ) {
        for (label, width) in COLUMNS {
            ui.table_setup_column_fixed_width(label, TableColumnFlags::NONE, width);
        }
        ui.table_headers_row();
        for coordinate in coordinates {
            let row = auxiliary_coordinate_row(coordinate);
            ui.table_next_row();
            for value in [
                row.name, row.source, row.role, row.shape, row.units, row.bounds, row.crs,
            ] {
                ui.table_next_column();
                ui.text(value);
            }
        }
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
        self.ensure_auxiliary_coordinates_loaded(&selection);
        let coordinates_result = self.pane.coordinates_cache.as_ref().unwrap().clone();
        let auxiliary_result = self
            .pane
            .auxiliary_coordinates_cache
            .as_ref()
            .unwrap()
            .clone();
        let has_auxiliary = matches!(&auxiliary_result, Ok(coordinates) if !coordinates.is_empty());
        match coordinates_result {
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
                    !has_auxiliary,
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
        match auxiliary_result {
            Ok(coordinates) if !coordinates.is_empty() => {
                ui.dummy([1.0, PANEL_GAP]);
                draw_auxiliary_coordinates_table(ui, &coordinates);
            }
            Ok(_) => {}
            Err(err) => inline_error(
                ui,
                &self.settings.palette,
                format!("Auxiliary coordinates unavailable: {err}"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_axes_stretch_to_fill_the_panel() {
        let layout = coordinate_table_layout([500.0, 400.0], 2, 24.0, 20.0, 14.0, true);
        assert!(!layout.scroll_x);
        assert!(!layout.scroll_y);
        assert_eq!(layout.outer_size, [500.0, 0.0]);
        let total = PROPERTY_COLUMN_WIDTH + 2.0 * layout.axis_width;
        assert!((total - 500.0).abs() < 0.01);
    }

    #[test]
    fn narrow_panels_enable_horizontal_scrolling_at_minimum_axis_width() {
        let layout = coordinate_table_layout([300.0, 400.0], 2, 24.0, 20.0, 14.0, true);
        assert!(layout.scroll_x);
        assert_eq!(layout.axis_width, MIN_AXIS_COLUMN_WIDTH);
        assert_eq!(layout.outer_size[0], 300.0);
    }

    #[test]
    fn vertical_scrollbar_space_can_trigger_horizontal_scrolling() {
        let layout = coordinate_table_layout([365.0, 100.0], 2, 24.0, 20.0, 14.0, true);
        assert!(layout.scroll_y);
        assert!(layout.scroll_x);
    }

    #[test]
    fn content_that_fits_without_a_scrollbar_does_not_reserve_scrollbar_width() {
        let layout = coordinate_table_layout([368.0, 400.0], 2, 24.0, 20.0, 14.0, true);
        assert!(!layout.scroll_x);
        assert!(!layout.scroll_y);
    }

    #[test]
    fn auxiliary_tables_leave_vertical_scrolling_to_the_parent_panel() {
        let layout = coordinate_table_layout([365.0, 100.0], 2, 24.0, 20.0, 14.0, false);
        assert!(!layout.scroll_y);
        assert_eq!(layout.outer_size, [365.0, 0.0]);
    }

    #[test]
    fn auxiliary_coordinate_rows_use_backend_provenance_and_omit_unity_units() {
        let derived = AuxiliaryCoordinate {
            name: "latitude".into(),
            path: "/scene/derived/latitude".into(),
            is_derived: true,
            role: "latitude".into(),
            shape: vec![2, 3],
            units: Some("degrees_north".into()),
            standard_name: Some("latitude".into()),
            long_name: None,
            bounds: Some("/scene/derived/latitude_bounds".into()),
            crs: None,
        };
        let row = auxiliary_coordinate_row(&derived);
        assert_eq!(row.source, "Derived");
        assert_eq!(row.units, "degrees_north");
        assert_eq!(row.bounds, "latitude_bounds");

        let native = AuxiliaryCoordinate {
            name: "quality".into(),
            path: "/scene/derived/quality".into(),
            is_derived: false,
            role: "grid_mapping".into(),
            shape: vec![],
            units: Some("1".into()),
            standard_name: None,
            long_name: None,
            bounds: None,
            crs: Some("WGS 84 / UTM zone 32N".into()),
        };
        let row = auxiliary_coordinate_row(&native);
        assert_eq!(row.source, "Native");
        assert_eq!(row.units, "-");
        assert_eq!(row.bounds, "-");
        assert_eq!(row.crs, "WGS 84 / UTM zone 32N");
    }
}
