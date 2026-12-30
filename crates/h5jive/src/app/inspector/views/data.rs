use super::super::table_reads::{table_block_range, TABLE_REGION_ROWS};
use super::super::view_state::UpdateStatus;
use super::super::*;

impl App {
    pub(crate) fn draw_data_view(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_ctx: &PlotContext) {
        let Some(selection) = self.session.selection.clone() else {
            if self.dataset.cell_edit_job.is_some() || self.dataset.bulk_replace_job.is_some() {
                return;
            }
            if self.session.files.is_empty() {
                self.draw_inspector_welcome(ui);
            } else {
                empty_state(
                    ui,
                    &self.settings.palette,
                    "Select a dataset from the tree.",
                );
            }
            if !self.dataset.pending_cell_edits.is_empty() {
                ui.text(format!(
                    "{} staged changes remain in memory.",
                    self.dataset.pending_cell_edits.len()
                ));
                if ui.button("Discard all staged changes") {
                    self.dataset.pending_cell_edits.clear();
                    self.dataset.cell_editor = None;
                }
            }
            return;
        };
        let file = &self.session.files[selection.file];
        let Some(entry) = find_entry(&file.tree, &selection.path) else {
            return;
        };
        let (shape, numeric) = match &entry.kind {
            Kind::Dataset { shape, numeric } => (shape.clone(), *numeric),
            Kind::Group => {
                ui.text(format!("Group: {} children", entry.children.len()));
                return;
            }
            Kind::Other => {
                ui.text("Other HDF5 object");
                return;
            }
        };
        if numeric && self.pane.view == ViewMode::Slice2d {
            if self.selected_rgb_composite() {
                let display = self.display_selection().unwrap();
                let rgb_shape = find_entry(&self.session.files[display.file].tree, &display.path)
                    .and_then(|entry| match &entry.kind {
                        Kind::Dataset {
                            shape,
                            numeric: true,
                        } => Some(shape.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                if rgb_shape.len() != 3 || rgb_shape[0] != 3 {
                    empty_state(
                        ui,
                        &self.settings.palette,
                        "The RGB presentation is unavailable.",
                    );
                    return;
                }
                // The spectrum overlay restores the cursor after this child;
                // reserve the child's trailing gap so that cursor still fits.
                let height = (ui.content_region_avail()[1] - ui.clone_style().item_spacing()[1])
                    .max(self.settings.panel_min_height);
                ui.child_window("rgb_panel")
                    .size([0.0, height])
                    .flags(WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE)
                    .build(ui, || self.draw_rgb_view(ui, plot_ui, &display, &rgb_shape));
                return;
            }
        }
        if shape.is_empty() {
            if self.pane.view == ViewMode::Data {
                self.draw_scalar_value(ui, &selection, numeric);
                self.draw_cell_edit_footer(ui, &selection, false);
            } else {
                empty_state(
                    ui,
                    &self.settings.palette,
                    "Select the Table view to inspect a scalar dataset.",
                );
            }
            return;
        }
        if !numeric {
            if self.pane.view == ViewMode::Data {
                self.draw_text_table_with_footer(ui, &selection, &shape);
            } else {
                empty_state(
                    ui,
                    &self.settings.palette,
                    "Select the Table view to inspect a textual dataset.",
                );
            }
            return;
        }
        if !(1..=4).contains(&shape.len()) || self.pane.view == ViewMode::Slice2d && shape.len() < 2
        {
            empty_state(
                ui,
                &self.settings.palette,
                if self.pane.view == ViewMode::Slice2d {
                    "Select a 2D, 3D, or 4D numeric dataset for the heatmap."
                } else {
                    "The data table supports 1D to 4D datasets."
                },
            );
            return;
        }
        let footer_height = if self.pane.view == ViewMode::Slice2d {
            self.pane.heatmap.slice_footer_height
        } else {
            self.pane.table_footer_height
        };
        // Ending the plot child advances the parent cursor by ItemSpacing.y.
        // The measured footer starts after that gap, so reserve it separately.
        let height =
            (ui.content_region_avail()[1] - footer_height - ui.clone_style().item_spacing()[1])
                .max(self.settings.panel_min_height);
        let origin = ui.cursor_screen_pos();
        self.pane.view_rect = [origin[0], origin[1], ui.content_region_avail()[0], height];
        if self.pane.view == ViewMode::Data {
            self.pane.figure_rect = self.pane.view_rect;
        }
        let panel_id = if self.pane.view == ViewMode::Slice2d {
            "heatmap_panel"
        } else {
            "data_table_panel"
        };
        let panel_flags = if self.pane.view == ViewMode::Slice2d {
            WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE
        } else {
            WindowFlags::empty()
        };
        ui.child_window(panel_id)
            .size([0.0, height])
            .flags(panel_flags)
            .build(ui, || {
                if self.pane.view == ViewMode::Slice2d {
                    self.draw_heatmap(ui, plot_ui, plot_ctx, &selection, &shape);
                } else {
                    self.draw_value_table(ui, &selection, &shape);
                }
            });
        let footer_start = ui.cursor_pos_y();
        if self.pane.view == ViewMode::Data {
            self.draw_cell_edit_footer(ui, &selection, true);
        }
        self.draw_region_controls(ui, &selection, &shape);
        if self.pane.view == ViewMode::Data {
            self.draw_find_replace_dialog(ui, &selection, &shape);
        }
        let measured = (ui.cursor_pos_y() - footer_start).max(1.0);
        if self.pane.view == ViewMode::Slice2d {
            self.pane.heatmap.slice_footer_height = measured;
        } else {
            self.pane.table_footer_height = measured;
        }
    }

    fn draw_inspector_welcome(&mut self, ui: &Ui) {
        self.draw_home_update_banner(ui);
        section_title(ui, &self.settings.palette, "Welcome to H5Jive");
        ui.spacing();
        ui.text_wrapped(
            "H5Jive inspects HDF5, NetCDF, ENVI, and GeoTIFF files. Start in three steps:",
        );
        ui.text_wrapped("1. Load file A from the Files menu, or drag a file onto the window.");
        ui.text_wrapped("2. Add file B for Plugin Lab or side-by-side comparisons.");
        ui.text_wrapped("3. Select a dataset in the file tree to inspect it.");
        ui.separator();
        section_title(ui, &self.settings.palette, "Bundled examples");
        ui.text_wrapped(
            "Single-file examples load into A and clear B. Comparison examples load both A and B.",
        );
        ui.spacing();

        let mut load_example = None;
        let mut load_pair = None;
        if let Some(_table) = ui.begin_table("inspector_examples", 3) {
            ui.table_setup_column_stretch_weight("Example", TableColumnFlags::NONE, 1.0);
            ui.table_setup_column_stretch_weight("Contents", TableColumnFlags::NONE, 2.0);
            ui.table_setup_column_fixed_width("Load", TableColumnFlags::NONE, 82.0);
            ui.table_headers_row();

            for (index, example) in self.settings.example_files.iter().enumerate() {
                ui.table_next_row();
                ui.table_next_column();
                ui.text_wrapped(example.label);
                ui.table_next_column();
                ui.text_wrapped(example.description);
                ui.table_next_column();
                if ui.button(format!("Load A##inspector_example_{index}")) {
                    load_example = Some(example.path.clone());
                }
                item_tip(
                    ui,
                    self.settings.tutorial_tips,
                    &display_path(&example.path),
                    "Load this example into file A.",
                );
            }

            for (index, pair) in self.settings.example_pairs.iter().enumerate() {
                ui.table_next_row();
                ui.table_next_column();
                ui.text_wrapped(pair.label);
                ui.table_next_column();
                ui.text_wrapped(pair.description);
                ui.table_next_column();
                if ui.button(format!("Load A+B##inspector_example_pair_{index}")) {
                    load_pair = Some(pair.paths.clone());
                }
                item_tip(
                    ui,
                    self.settings.tutorial_tips,
                    &format!(
                        "A: {}\nB: {}",
                        display_path(&pair.paths[0]),
                        display_path(&pair.paths[1])
                    ),
                    "Load both example files into files A and B.",
                );
            }
        }

        if let Some(path) = load_example {
            self.load_example_a_only(path);
        } else if let Some(pair) = load_pair {
            self.load_file_pair(pair[0].clone(), pair[1].clone());
            self.session.tree_tab_request = Some(0);
        }
    }

    fn draw_home_update_banner(&mut self, ui: &Ui) {
        let status = self.workspace.updater.status.clone();
        let release_url = self.workspace.updater.release_url.clone();
        let install = draw_home_update_banner_content(
            ui,
            &self.settings.palette,
            &status,
            release_url.as_deref(),
        );
        if let Some((tag, version)) = install {
            self.start_update_install(tag, version);
        }
    }

    fn draw_text_table_with_footer(&mut self, ui: &Ui, selection: &Selection, shape: &[usize]) {
        let footer_height = self.cell_edit_footer_height(ui);
        if footer_height > 0.0 {
            let height =
                (ui.content_region_avail()[1] - footer_height).max(self.settings.panel_min_height);
            ui.child_window("text_table_panel")
                .size([0.0, height])
                .flags(WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE)
                .build(ui, || self.draw_text_table(ui, selection, shape));
        } else {
            self.draw_text_table(ui, selection, shape);
        }
        self.draw_cell_edit_footer(ui, selection, false);
    }

    fn draw_scalar_value(&mut self, ui: &Ui, selection: &Selection, numeric: bool) {
        let width = (ui.content_region_avail()[0] - 2.0 * TABLE_CELL_PADDING[0])
            .max(self.settings.table_value_column_width);
        let decimals = self.settings.display_decimals;
        let key = CellKey {
            file: selection.file,
            path: selection.path.clone(),
            coordinates: Vec::new(),
        };
        let _padding = ui.push_style_var(StyleVar::CellPadding(TABLE_CELL_PADDING));
        if let Some(_table) = ui.begin_table(
            format!("scalar_value##{}:{}", selection.file, selection.path),
            1,
        ) {
            ui.table_setup_column_fixed_width("Value", TableColumnFlags::NONE, width);
            ui.table_headers_row();
            ui.table_next_row();
            ui.table_next_column();
            if numeric {
                let Some(values) = self.cached_region(&RegionKey {
                    version: self.dataset_version(selection.file),
                    file: selection.file,
                    path: selection.path.clone(),
                    start: Vec::new(),
                    count: Vec::new(),
                }) else {
                    return;
                };
                let values = match values.as_ref() {
                    Ok(values) => values,
                    Err(error) => {
                        inline_error(
                            ui,
                            &self.settings.palette,
                            format!("Could not read scalar value: {error}"),
                        );
                        return;
                    }
                };
                let Some(value) = values.data.first().copied() else {
                    ui.text("Scalar dataset has no value");
                    return;
                };
                let palette = self.settings.palette.clone();
                self.draw_editable_cell(
                    ui,
                    key,
                    EditableCellValue::Numeric {
                        value,
                        fill_value: values.fill_at(0),
                        special: SpecialValue::from_region(&values, 0),
                    },
                    decimals,
                    &palette,
                    width,
                );
            } else {
                let Some(values) = self.cached_text_values(selection, true) else {
                    return;
                };
                let value = match values.as_ref() {
                    Ok(values) => values.first().map_or("", String::as_str),
                    Err(error) => {
                        inline_error(
                            ui,
                            &self.settings.palette,
                            format!("Could not read scalar value: {error}"),
                        );
                        return;
                    }
                };
                let palette = self.settings.palette.clone();
                self.draw_editable_cell(
                    ui,
                    key,
                    EditableCellValue::Text(value),
                    decimals,
                    &palette,
                    width,
                );
            }
        }
    }

    fn draw_text_table(&mut self, ui: &Ui, selection: &Selection, shape: &[usize]) {
        if shape.iter().any(|&size| size == 0) {
            ui.text("Empty text dataset");
            return;
        }
        let Some(values) = self.cached_text_values(selection, false) else {
            return;
        };
        let values = match values.as_ref() {
            Ok(values) => values,
            Err(error) => {
                inline_error(
                    ui,
                    &self.settings.palette,
                    format!("Could not read text values: {error}"),
                );
                return;
            }
        };
        if values.is_empty() {
            ui.text("Empty text dataset");
            return;
        }
        let row_height = ui.frame_height() + 2.0 * TABLE_CELL_PADDING[1];
        let index_width = ui.calc_text_size(&(values.len() - 1).to_string())[0] + 24.0;
        let value_width = values
            .iter()
            .take(512)
            .map(|value| ui.calc_text_size(value)[0] + 24.0)
            .fold(self.settings.table_value_column_width, f32::max)
            .min(1600.0);
        let (outer_size, scroll) = table_extent_with_row_height(
            ui,
            index_width + value_width + 4.0 * TABLE_CELL_PADDING[0],
            values.len(),
            self.settings.table_scrollbar_padding,
            row_height,
        );
        let mut flags = TableFlags::BORDERS | TableFlags::ROW_BG;
        if scroll {
            flags |= TableFlags::SCROLL_X | TableFlags::SCROLL_Y;
        } else {
            flags |= TableFlags::NO_HOST_EXTEND_X;
        }
        if let Some(_table) = ui.begin_table_with_sizing(
            format!(
                "text_values##{}:{}:{shape:?}",
                selection.file, selection.path
            ),
            2,
            TableOptions::new()
                .flags(flags)
                .sizing_policy(TableSizingPolicy::FixedFit),
            outer_size,
            0.0,
        ) {
            ui.table_setup_column_fixed_width("Index", TableColumnFlags::NONE, index_width);
            ui.table_setup_column_fixed_width("Value", TableColumnFlags::NONE, value_width);
            if scroll {
                ui.table_setup_scroll_freeze(1, 1);
            }
            ui.table_headers_row();
            let palette = self.settings.palette.clone();
            let decimals = self.settings.display_decimals;
            let mut clipper = ListClipper::new(values.len()).begin(ui);
            while clipper.step() {
                for index in clipper.display_range() {
                    ui.table_next_row_with_flags(TableRowFlags::NONE, row_height);
                    ui.table_next_column();
                    ui.text(index.to_string());
                    ui.table_next_column();
                    self.draw_editable_cell(
                        ui,
                        CellKey {
                            file: selection.file,
                            path: selection.path.clone(),
                            coordinates: Self::flat_cell_coordinates(shape, index),
                        },
                        EditableCellValue::Text(&values[index]),
                        decimals,
                        &palette,
                        value_width,
                    );
                }
            }
        }
    }

    fn flat_cell_coordinates(shape: &[usize], mut index: usize) -> Vec<usize> {
        let mut coordinates = vec![0; shape.len()];
        for axis in (0..shape.len()).rev() {
            coordinates[axis] = index % shape[axis];
            index /= shape[axis];
        }
        coordinates
    }

    fn draw_region_controls(&mut self, ui: &Ui, selection: &Selection, shape: &[usize]) {
        let button_width = control_action_width(ui, &self.settings);
        let encoding_supported =
            self.pane.view == ViewMode::Data && self.pane.numeric_packing.is_some();
        let encoding_width = segmented_toggle_min_width(ui, VALUE_ENCODING_LABELS);
        const MIN_CONTROLS_WIDTH: f32 = 230.0;
        let controls = if encoding_supported {
            begin_control_columns_with_special(
                ui,
                "view_controls",
                encoding_width,
                button_width,
                MIN_CONTROLS_WIDTH,
            )
        } else {
            begin_control_columns(ui, "view_controls", button_width, MIN_CONTROLS_WIDTH)
        };
        if let Some(columns) = controls {
            self.draw_dimension_controls(ui, shape);
            if columns.stacked {
                ui.table_next_row();
            }
            ui.table_next_column();
            if encoding_supported {
                let encoding_changed = draw_value_encoding_toggle(
                    ui,
                    &mut self.pane.value_visibility.encoding,
                    encoding_width,
                    self.settings.tutorial_tips,
                    "value_encoding_table",
                );
                if encoding_changed {
                    self.invalidate_value_encoding_caches();
                }
                if columns.stacked {
                    ui.table_next_row();
                }
                ui.table_next_column();
            }
            {
                let pending = if self.pane.view == ViewMode::Slice2d {
                    DraftPair::new(
                        &self.pane.heatmap.draft_slice,
                        &mut self.pane.heatmap.applied_slice,
                    )
                    .pending()
                } else {
                    DraftPair::new(&self.pane.draft_table, &mut self.pane.applied_table).pending()
                };
                if draw_update_button(ui, &self.settings, pending) {
                    if self.pane.view == ViewMode::Slice2d {
                        DraftPair::new(
                            &self.pane.heatmap.draft_slice,
                            &mut self.pane.heatmap.applied_slice,
                        )
                        .apply();
                    } else {
                        DraftPair::new(&self.pane.draft_table, &mut self.pane.applied_table)
                            .apply();
                        self.dataset.cell_editor = None;
                    }
                    self.pane.region_cache.clear();
                    self.pane.table_reads.reset();
                    self.pane.heatmap.cache = None;
                    if self.pane.view == ViewMode::Slice2d {
                        self.pane.heatmap.tiles.clear();
                    }
                }
            }
            if self.pane.view == ViewMode::Data {
                ui.spacing();
                self.draw_find_replace_action(ui, selection, shape);
            }
        }
    }
    pub(crate) fn draw_dimension_controls(&mut self, ui: &Ui, shape: &[usize]) {
        let tutorial_tips = self.settings.tutorial_tips;
        let pinned = if self.pane.view == ViewMode::Slice2d {
            self.pane.heatmap.draft_slice.as_ref()
        } else {
            self.pane.draft_table.as_ref()
        }
        .map(|draft| draft.pinned.clone());
        let coordinate_labels = pinned
            .as_ref()
            .map(|pinned| self.pinned_coordinate_labels(pinned));
        let draft = if self.pane.view == ViewMode::Slice2d {
            &mut self.pane.heatmap.draft_slice
        } else {
            &mut self.pane.draft_table
        };
        let Some(slice) = draft.as_mut() else {
            return;
        };
        let labels = control_axis_options(&self.pane.coordinate_controls, shape);
        let available_width = ui.content_region_avail()[0].max(1.0);
        let column_label = if slice.row_axis.is_none() {
            "Column"
        } else {
            "Columns"
        };
        let column_label_width = ui.calc_text_size(column_label)[0];
        let pair_combo_width = ((available_width
            - ui.calc_text_size("Rows")[0]
            - column_label_width
            - 3.0 * PANEL_GAP)
            * 0.5)
            .max(1.0);
        let columns_side_by_side = slice.row_axis.is_some() && pair_combo_width >= 60.0;
        if let Some(mut row) = slice.row_axis {
            ui.text("Rows");
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            ui.set_next_item_width(if columns_side_by_side {
                pair_combo_width
            } else {
                (available_width - ui.calc_text_size("Rows")[0] - PANEL_GAP).max(1.0)
            });
            let changed = ui.combo_simple_string("##row_axis", &mut row, &labels);
            item_tip(
                ui,
                tutorial_tips,
                control_axis_tip(&self.pane.coordinate_controls, row),
                "Choose which dataset dimension runs down the table.",
            );
            if changed {
                slice.row_axis = Some(row);
                if row == slice.column_axis {
                    slice.column_axis = (0..shape.len()).find(|&axis| axis != row).unwrap();
                }
            }
            if columns_side_by_side {
                ui.same_line_with_spacing(0.0, PANEL_GAP);
            }
        }
        ui.text(column_label);
        ui.same_line_with_spacing(0.0, PANEL_GAP);
        ui.set_next_item_width(if columns_side_by_side {
            pair_combo_width
        } else {
            (available_width - column_label_width - PANEL_GAP).max(1.0)
        });
        let changed = ui.combo_simple_string("##column_axis", &mut slice.column_axis, &labels);
        item_tip(
            ui,
            tutorial_tips,
            control_axis_tip(&self.pane.coordinate_controls, slice.column_axis),
            "Choose which dimension runs across the table.",
        );
        if changed && slice.row_axis == Some(slice.column_axis) {
            slice.row_axis = (0..shape.len()).find(|&axis| axis != slice.column_axis);
        }
        for (axis, &size) in shape.iter().enumerate() {
            if slice.row_axis == Some(axis) || slice.column_axis == axis {
                continue;
            }
            let mut index = slice.pinned[axis] as i32;
            ui.set_next_item_width(
                (available_width * 0.65)
                    .max(60.0)
                    .min(available_width.max(1.0)),
            );
            let name = control_axis_name(&self.pane.coordinate_controls, axis);
            ui.slider(
                format!(
                    "{name} {}##pinned_axis_{axis}",
                    coordinate_labels
                        .as_ref()
                        .map_or("", |labels| labels[axis].as_str())
                ),
                0,
                size.saturating_sub(1).min(i32::MAX as usize) as i32,
                &mut index,
            );
            item_tip(
                ui,
                tutorial_tips,
                control_axis_tip(&self.pane.coordinate_controls, axis),
                "Pick the slice index for this other dimension, then click Update.",
            );
            slice.pinned[axis] = index as usize;
        }
    }
    pub(crate) fn draw_value_table(&mut self, ui: &Ui, selection: &Selection, shape: &[usize]) {
        let Some(slice) = self.pane.applied_table.clone() else {
            return;
        };
        if shape.iter().any(|&size| size == 0) {
            ui.text("Empty dataset");
            return;
        }
        let rows = slice.rows(shape);
        if rows >= i32::MAX as usize {
            empty_state(
                ui,
                &self.settings.palette,
                "This dimension is too long for the table scrollbar.",
            );
            return;
        }
        let columns = slice.columns(shape);
        let page_columns_limit = self.settings.table_columns_per_page;
        let pages = columns.div_ceil(page_columns_limit);
        if let Some(column) = self.pane.table_scroll_to_column {
            self.pane.table_column_page = column / page_columns_limit;
        }
        self.pane.table_column_page = self.pane.table_column_page.min(pages - 1);
        if pages > 1 {
            if ui.small_button("Previous columns") {
                self.pane.table_column_page = self.pane.table_column_page.saturating_sub(1);
                self.pane.region_cache.clear();
                self.pane.table_reads.reset();
            }
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "",
                "Show the previous group of table columns.",
            );
            ui.same_line();
            ui.text(format!(
                "Columns page {} / {}",
                self.pane.table_column_page + 1,
                pages
            ));
            ui.same_line();
            if ui.small_button("Next columns") {
                self.pane.table_column_page = (self.pane.table_column_page + 1).min(pages - 1);
                self.pane.region_cache.clear();
                self.pane.table_reads.reset();
            }
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "",
                "Show the next group of table columns.",
            );
        }
        let column_start = self.pane.table_column_page * page_columns_limit;
        let page_columns = (columns - column_start).min(page_columns_limit);
        let axes = self.coordinate_axes_for(selection);
        let row_axis = slice.row_axis.unwrap_or(slice.column_axis);
        let row_has_values = axes
            .as_ref()
            .and_then(|axes| axes.get(row_axis))
            .is_some_and(|axis| axis.variable.is_some());
        let column_has_values = slice.row_axis.is_some()
            && axes
                .as_ref()
                .and_then(|axes| axes.get(slice.column_axis))
                .is_some_and(|axis| axis.variable.is_some());
        let column_labels = if slice.row_axis.is_some() {
            self.coordinate_labels(selection, slice.column_axis, column_start, page_columns)
        } else {
            vec!["0".into()]
        };
        let row_width = if row_has_values {
            let first = self.coordinate_label(selection, row_axis, 0);
            let last = self.coordinate_label(selection, row_axis, rows - 1);
            (ui.calc_text_size(&first)[0].max(ui.calc_text_size(&last)[0]) + 24.0)
                .max(self.settings.table_row_header_width)
        } else {
            self.settings.table_row_header_width
        };
        let column_widths = column_labels
            .iter()
            .map(|label| {
                if column_has_values {
                    (ui.calc_text_size(label)[0] + 24.0).max(self.settings.table_value_column_width)
                } else {
                    self.settings.table_value_column_width
                }
            })
            .collect::<Vec<_>>();
        let row_height = ui.frame_height() + 2.0 * TABLE_CELL_PADDING[1];
        let (outer_size, scroll) = table_extent_with_row_height(
            ui,
            row_width
                + 2.0 * TABLE_CELL_PADDING[0]
                + column_widths.iter().sum::<f32>()
                + page_columns as f32 * 2.0 * TABLE_CELL_PADDING[0],
            rows,
            self.settings.table_scrollbar_padding,
            row_height,
        );
        let mut flags = TableFlags::BORDERS | TableFlags::ROW_BG;
        if scroll {
            flags |= TableFlags::SCROLL_X | TableFlags::SCROLL_Y;
        } else {
            flags |= TableFlags::NO_HOST_EXTEND_X;
        }
        if let Some(_table) = ui.begin_table_with_sizing(
            format!(
                "values##{}:{}:{}:{:?}:{}",
                selection.file, selection.path, slice.column_axis, slice.row_axis, column_start
            ),
            page_columns + 1,
            TableOptions::new()
                .flags(flags)
                .sizing_policy(TableSizingPolicy::FixedFit),
            outer_size,
            0.0,
        ) {
            if let Some(row) = self.pane.table_scroll_to_row.take() {
                ui.set_scroll_y(row as f32 * row_height);
            }
            if let Some(column) = self.pane.table_scroll_to_column.take() {
                let offset = column.saturating_sub(column_start).min(page_columns);
                let x = column_widths[..offset].iter().sum::<f32>()
                    + offset as f32 * 2.0 * ui.clone_style().cell_padding()[0];
                ui.set_scroll_x(x);
            }
            ui.table_setup_column_fixed_width("Row", TableColumnFlags::NONE, row_width);
            for (label, width) in column_labels.into_iter().zip(column_widths.iter().copied()) {
                ui.table_setup_column_fixed_width(label, TableColumnFlags::NONE, width);
            }
            if scroll {
                ui.table_setup_scroll_freeze(1, 1);
            }
            ui.table_headers_row();
            let visible: Vec<usize> = (0..page_columns)
                .filter(|&column| {
                    ui.table_get_column_flags(column + 1)
                        .contains(TableColumnStateFlags::IS_VISIBLE)
                })
                .collect();
            let first_column = visible.first().copied().unwrap_or(0) + column_start;
            let last_column = visible.last().copied().unwrap_or(0) + column_start + 1;
            let version = self.dataset_version(selection.file);
            let palette = self.settings.palette.clone();
            let decimals = self.settings.display_decimals;
            let block_key = |block: usize| {
                let (block_start, block_end) = table_block_range(block, rows);
                let (start, count) =
                    slice.region(shape, block_start, block_end, first_column, last_column);
                RegionKey {
                    version,
                    file: selection.file,
                    path: selection.path.clone(),
                    start,
                    count,
                }
            };
            let mut clipper = ListClipper::new(rows).items_height(row_height).begin(ui);
            let mut visible_blocks = Vec::new();
            let mut first_visible_row = None;
            let mut min_visible_block = None::<usize>;
            let mut max_visible_block = None::<usize>;
            while clipper.step() {
                let visible_rows = clipper.display_range();
                if visible_rows.is_empty() {
                    continue;
                }
                first_visible_row.get_or_insert(visible_rows.start);
                let start_block = visible_rows.start / TABLE_REGION_ROWS;
                let end_block = (visible_rows.end - 1) / TABLE_REGION_ROWS;
                min_visible_block =
                    Some(min_visible_block.map_or(start_block, |block| block.min(start_block)));
                max_visible_block =
                    Some(max_visible_block.map_or(end_block, |block| block.max(end_block)));
                let row_labels = self.coordinate_labels(
                    selection,
                    row_axis,
                    visible_rows.start,
                    visible_rows.end - visible_rows.start,
                );
                let blocks = (start_block..=end_block)
                    .map(|block| {
                        let key = block_key(block);
                        if !visible_blocks.contains(&key) {
                            visible_blocks.push(key.clone());
                        }
                        let region = self.cached_region(&key);
                        (key, region)
                    })
                    .collect::<Vec<_>>();
                for (offset, row) in visible_rows.enumerate() {
                    ui.table_next_row_with_flags(TableRowFlags::NONE, row_height);
                    ui.table_next_column();
                    ui.align_text_to_frame_padding();
                    ui.text(&row_labels[offset]);
                    let (key, region) = &blocks[row / TABLE_REGION_ROWS - start_block];
                    for column in 0..page_columns {
                        if ui.table_set_column_index(column + 1) {
                            let actual_column = column_start + column;
                            match region.as_ref().map(|value| value.as_ref()) {
                                Some(Ok(region)) => {
                                    let index = slice.region_offset(
                                        &region.shape,
                                        row,
                                        actual_column,
                                        &key.start,
                                    );
                                    if let Some(value) = region.data.get(index) {
                                        let coordinates =
                                            slice.cell_coordinates(row, actual_column);
                                        self.draw_editable_cell(
                                            ui,
                                            CellKey {
                                                file: selection.file,
                                                path: selection.path.clone(),
                                                coordinates,
                                            },
                                            EditableCellValue::Numeric {
                                                value: *value,
                                                fill_value: region.fill_at(index),
                                                special: SpecialValue::from_region(region, index),
                                            },
                                            decimals,
                                            &palette,
                                            column_widths[column],
                                        );
                                    }
                                }
                                Some(Err(err)) => ui.text(err),
                                None => ui.text_disabled("--"),
                            }
                        }
                    }
                }
            }
            self.protect_table_regions(visible_blocks);
            if let (Some(first_row), Some(min_block), Some(max_block)) =
                (first_visible_row, min_visible_block, max_visible_block)
            {
                let direction = self.pane.table_reads.scroll_direction(first_row);
                let prefetch_block = match direction {
                    -1 if min_block > 0 => Some(min_block - 1),
                    1 if table_block_range(max_block + 1, rows).0 < rows => Some(max_block + 1),
                    _ => None,
                };
                if let Some(block) = prefetch_block {
                    self.prefetch_region(&block_key(block));
                }
            }
        }
    }
}

fn draw_home_update_banner_content(
    ui: &Ui,
    palette: &Palette,
    status: &UpdateStatus,
    release_url: Option<&str>,
) -> Option<(String, String)> {
    let (title, detail, action) = match status {
        UpdateStatus::Available { tag, version } => (
            format!("H5Jive v{version} is available."),
            "A newer release was found in the configured repository. Install it and restart H5Jive to use it.",
            Some((tag.clone(), version.clone())),
        ),
        UpdateStatus::Installing { version } => (
            format!("Installing H5Jive v{version}..."),
            "The updater is downloading and installing the release.",
            None,
        ),
        UpdateStatus::Installed { version } => (
            format!("H5Jive v{version} is installed."),
            "Restart H5Jive to use the new version.",
            None,
        ),
        UpdateStatus::Deferred { version } => (
            format!("H5Jive v{version} is ready to install."),
            "Close H5Jive to let the updater finish, then reopen H5Jive.",
            None,
        ),
        _ => return None,
    };

    let background = mix_color(palette.panel, palette.accent, 0.12);
    let _background = ui.push_style_color(StyleColor::ChildBg, background);
    let _border = ui.push_style_color(StyleColor::Border, palette.accent);
    let _padding = dialog_padding(ui);
    let _rounding = ui.push_style_var(StyleVar::ChildRounding(4.0));
    let _border_size = ui.push_style_var(StyleVar::ChildBorderSize(1.0));
    let mut install = None;
    ui.child_window("home_update_banner")
        .size([0.0, 0.0])
        .child_flags(
            ChildFlags::BORDERS | ChildFlags::ALWAYS_USE_WINDOW_PADDING | ChildFlags::AUTO_RESIZE_Y,
        )
        .flags(WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE)
        .build(ui, || {
            {
                let _title = ui.push_style_color(StyleColor::Text, palette.accent);
                ui.text_wrapped(&title);
            }
            ui.text_wrapped(detail);
            if let Some(url) = release_url {
                help_link(ui, palette, "Release notes on GitHub", url);
            }
            if let Some((tag, version)) = action {
                if ui.button("Update now##home_update") {
                    install = Some((tag, version));
                }
            }
            let origin = ui.window_pos();
            let size = ui.window_size();
            screenshots::record_region(
                "update_banner",
                [
                    origin[0],
                    origin[1],
                    origin[0] + size[0],
                    origin[1] + size[1],
                ],
            );
        });
    ui.spacing();
    ui.separator();
    install
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::Context;

    fn context() -> Context {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        context
    }

    #[test]
    fn home_update_banner_grows_to_fit_wrapped_content() {
        let mut context = context();
        let settings = Settings::load().unwrap();
        let status = UpdateStatus::Available {
            tag: "v0.3.0".to_owned(),
            version: "0.3.0".to_owned(),
        };
        let release_url = "https://github.com/vrtulka23/h5jive/releases/tag/v0.3.0";
        let banner_height = |context: &mut Context, width: f32| {
            let mut height = 0.0;
            for _ in 0..4 {
                {
                    let ui = context.frame();
                    let _style = apply_gui_style(&ui, &settings);
                    ui.window(format!("Update banner test {width}"))
                        .position([0.0, 0.0], Condition::Always)
                        .size([width, 600.0], Condition::Always)
                        .build(|| {
                            let top = ui.cursor_pos_y();
                            let _ = draw_home_update_banner_content(
                                &ui,
                                &settings.palette,
                                &status,
                                Some(release_url),
                            );
                            height = ui.cursor_pos_y() - top;
                        });
                }
                context.end_frame();
            }
            height
        };

        let wide = banner_height(&mut context, 640.0);
        let narrow = banner_height(&mut context, 220.0);
        assert!(
            narrow > wide + 12.0,
            "expected wrapped banner to grow: wide={wide}, narrow={narrow}"
        );
    }
}
