use super::super::*;
use super::AxisTickLabel;

impl App {
    pub(crate) fn draw_profile_view(&mut self, ui: &Ui) {
        let Some(selection) = self.session.selection.clone() else {
            empty_state(
                ui,
                &self.settings.palette,
                "Select a numeric dataset from the tree.",
            );
            return;
        };
        let Some(entry) = find_entry(&self.session.files[selection.file].tree, &selection.path)
        else {
            return;
        };
        let shape = match &entry.kind {
            Kind::Dataset {
                shape,
                numeric: true,
            } if (1..=4).contains(&shape.len()) => shape.clone(),
            _ => {
                empty_state(
                    ui,
                    &self.settings.palette,
                    "Select a 1D to 4D numeric dataset for profiles.",
                );
                return;
            }
        };
        let height = (ui.content_region_avail()[1] - self.profile.footer_height)
            .max(self.settings.panel_min_height);
        let origin = ui.cursor_screen_pos();
        self.session.view_rect = [origin[0], origin[1], ui.content_region_avail()[0], height];
        ui.child_window("profile_plot_panel")
            .size([0.0, height])
            .build(ui, || {
                self.draw_profile_plot(ui, &selection, &shape);
            });
        let footer_start = ui.cursor_pos_y();
        let button_width = control_action_width(ui, &self.settings);
        if let Some(columns) = begin_control_columns(ui, "profile_controls", button_width, 240.0) {
            self.draw_profile_controls(ui, &shape);
            if columns.stacked {
                ui.table_next_row();
            }
            ui.table_next_column();
            let pending =
                DraftPair::new(&self.profile.draft_slice, &mut self.profile.applied_slice)
                    .pending();
            if draw_update_button(ui, &self.settings, pending) {
                if let Some(draft) = self.profile.draft_slice.as_ref() {
                    let valid = draft.y_axis.map_or(Ok(vec![0]), |axis| {
                        parse_profile_indexes(&draft.y_indexes, shape[axis])
                    });
                    if valid.is_ok() {
                        DraftPair::new(&self.profile.draft_slice, &mut self.profile.applied_slice)
                            .apply();
                        self.profile.cache = None;
                    }
                }
            }
        }
        self.profile.footer_height = (ui.cursor_pos_y() - footer_start).max(1.0);
    }
    pub(crate) fn draw_profile_controls(&mut self, ui: &Ui, shape: &[usize]) {
        let pinned = self
            .profile
            .draft_slice
            .as_ref()
            .map(|draft| draft.pinned.clone());
        let coordinate_labels = pinned.as_ref().map(|pinned| {
            if self.profile.job.is_busy() {
                self.cached_pinned_coordinate_labels(pinned)
            } else {
                self.pinned_coordinate_labels(pinned)
            }
        });
        let tutorial_tips = self.settings.tutorial_tips;
        let error_color = self.settings.palette.notice_error;
        let Some(draft) = self.profile.draft_slice.as_mut() else {
            return;
        };
        let labels = axis_option_labels(&self.dataset.axis_names, shape);
        let available = ui.content_region_avail()[0].max(1.0);
        let side_by_side = shape.len() > 1 && available >= 360.0;
        ui.text("X");
        ui.same_line_with_spacing(0.0, PANEL_GAP);
        ui.set_next_item_width(if side_by_side {
            (ui.content_region_avail()[0] * 0.4).max(90.0)
        } else {
            (available * 0.65).max(60.0).min(available)
        });
        if ui.combo_simple_string("##profile_x_axis", &mut draft.x_axis, &labels)
            && draft.y_axis == Some(draft.x_axis)
        {
            draft.y_axis = (0..shape.len()).find(|&axis| axis != draft.x_axis);
            if let Some(axis) = draft.y_axis {
                draft.y_indexes = draft.pinned[axis].to_string();
            }
        }
        item_tip(
            ui,
            tutorial_tips,
            "",
            "Choose the dimension to plot along the horizontal axis.",
        );
        if shape.len() > 1 {
            if side_by_side {
                ui.same_line_with_spacing(0.0, PANEL_GAP);
            }
            ui.text("Profiles");
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            let profile_axes = (0..shape.len())
                .filter(|&axis| axis != draft.x_axis)
                .collect::<Vec<_>>();
            let mut profile_options = vec!["Single (pin other axes)".to_string()];
            profile_options.extend(profile_axes.iter().map(|&axis| {
                format!(
                    "Compare across {}",
                    axis_name(&self.dataset.axis_names, axis)
                )
            }));
            let mut profile_option = draft
                .y_axis
                .and_then(|axis| profile_axes.iter().position(|&candidate| candidate == axis))
                .map_or(0, |index| index + 1);
            ui.set_next_item_width(if side_by_side {
                ui.content_region_avail()[0].max(80.0)
            } else {
                (available * 0.65).max(60.0).min(available)
            });
            if ui.combo_simple_string("##profile_line_axis", &mut profile_option, &profile_options)
            {
                draft.y_axis = profile_option
                    .checked_sub(1)
                    .map(|index| profile_axes[index]);
                if let Some(axis) = draft.y_axis {
                    draft.y_indexes = draft.pinned[axis].to_string();
                }
            }
            item_tip(ui, tutorial_tips, "Choose Single or Compare.", "Single plots one line with every other axis pinned. Compare plots lines at the selected indexes of another axis.");
        }
        if draft.y_axis.is_some() {
            ui.set_next_item_width((available * 0.65).max(60.0).min(available.max(1.0)));
            ui.input_text("Profile indexes", &mut draft.y_indexes)
                .build();
            item_tip(
                ui,
                tutorial_tips,
                "Comma-separated indexes on the comparison axis, for example: 0, 3, 7",
                "Enter the lines you want to compare, then click Update.",
            );
            if let Some(axis) = draft.y_axis {
                if let Err(error) = parse_profile_indexes(&draft.y_indexes, shape[axis]) {
                    ui.text_colored(error_color, error);
                }
            }
        }
        for (axis, &length) in shape.iter().enumerate() {
            if axis == draft.x_axis || draft.y_axis == Some(axis) {
                continue;
            }
            let mut index = draft.pinned[axis] as i32;
            let name = axis_name(&self.dataset.axis_names, axis);
            ui.set_next_item_width((available * 0.65).max(60.0).min(available.max(1.0)));
            ui.slider(
                format!(
                    "{name} {}##profile_pinned_{axis}",
                    coordinate_labels
                        .as_ref()
                        .map_or("", |labels| labels[axis].as_str())
                ),
                0,
                length.saturating_sub(1).min(i32::MAX as usize) as i32,
                &mut index,
            );
            item_tip(
                ui,
                tutorial_tips,
                "",
                "Set the slice index for this dimension, then click Update.",
            );
            draft.pinned[axis] = index as usize;
        }
    }
    pub(crate) fn draw_profile_plot(&mut self, ui: &Ui, selection: &Selection, shape: &[usize]) {
        let Some(slice) = self.profile.applied_slice.clone() else {
            return;
        };
        self.poll_profile(selection, shape, &slice);
        let Some((_, result)) = self.profile.cache.as_ref() else {
            return;
        };
        let (x_len, line_indexes) = match result {
            Ok(data) => (
                data.x_len,
                data.lines.iter().map(|line| line.index).collect::<Vec<_>>(),
            ),
            Err(error) => {
                inline_error(ui, &self.settings.palette, error);
                return;
            }
        };
        let mut x_labels = HashMap::new();
        let loading = self.profile.job.is_busy();
        let x_inverted = self
            .coordinate_axes_for(&selection)
            .is_some_and(|axes| coordinate_is_descending(axes.get(slice.x_axis)));
        for tick_count in 1..=6 {
            for index in axis_ticks(x_len, tick_count) {
                x_labels.entry(index).or_insert_with(|| {
                    if loading {
                        self.cached_coordinate_label(slice.x_axis, index)
                    } else {
                        self.coordinate_label(selection, slice.x_axis, index)
                    }
                });
            }
        }
        let line_labels = line_indexes
            .into_iter()
            .map(|index| {
                slice.y_axis.map_or_else(
                    || "Value".into(),
                    |axis| {
                        if loading {
                            self.cached_coordinate_label(axis, index)
                        } else {
                            self.coordinate_label(selection, axis, index)
                        }
                    },
                )
            })
            .collect::<Vec<_>>();
        let value_label = self.value_label();
        let data = self.profile.cache.as_ref().unwrap().1.as_ref().unwrap();
        let mut log_scale = self.profile.log_scale;
        let mut figure_rect = [0.0; 4];
        let mut figure_legend_rect = None;
        let (nav, visibility_changed) = draw_profile_plot(
            ui,
            data,
            &slice,
            &self.dataset.axis_names,
            &value_label,
            &self.settings.palette,
            &x_labels,
            &line_labels,
            self.settings.display_decimals,
            self.profile.zoom,
            x_inverted,
            self.settings.profile_invert_value_axis,
            &mut self.workspace.value_visibility,
            &mut log_scale,
            self.settings.tutorial_tips,
            self.dataset.numeric_packing.is_some(),
            self.session.pending_export.is_some(),
            &mut figure_rect,
            &mut figure_legend_rect,
        );
        self.session.figure_rect = figure_rect;
        self.session.figure_legend_rect = figure_legend_rect;
        self.profile.log_scale = log_scale;
        if visibility_changed.encoding_changed {
            self.invalidate_value_encoding_caches();
        }
        if visibility_changed.changed {
            self.profile.cache = None;
        }
        self.profile.zoom = match nav {
            PlotNavAction::Reset => 1.0,
            PlotNavAction::ZoomOut => (self.profile.zoom / 1.25).max(1.0),
            PlotNavAction::ZoomIn => (self.profile.zoom * 1.25).min(64.0),
            PlotNavAction::None | PlotNavAction::Center => self.profile.zoom,
        };
    }
}

pub(crate) fn draw_profile_plot(
    ui: &Ui,
    data: &ProfileData,
    slice: &ProfileSlice,
    axis_names: &[String],
    value_label: &str,
    palette: &Palette,
    x_labels: &HashMap<usize, String>,
    line_labels: &[String],
    decimals: usize,
    zoom: f32,
    x_inverted: bool,
    invert_value_axis: bool,
    visibility: &mut ValueVisibility,
    logarithmic: &mut bool,
    tutorial_tips: bool,
    encoding_supported: bool,
    exporting: bool,
    figure_rect: &mut [f32; 4],
    figure_legend_rect: &mut Option<[f32; 4]>,
) -> (PlotNavAction, ValueVisibilityChange) {
    let available = ui.content_region_avail();
    let legend_width = plot_value_panel_width(ui);
    if available[0] < legend_width + PANEL_GAP + 210.0 || available[1] < 160.0 {
        empty_state(ui, palette, "Enlarge this panel to see the profile plot.");
        return (PlotNavAction::None, ValueVisibilityChange::default());
    }
    let plot_width = (available[0] - legend_width - PANEL_GAP).max(1.0);
    let panel_origin = ui.cursor_screen_pos();
    let logarithmic_now = *logarithmic;
    ui.child_window("profile_canvas")
        .size([plot_width, available[1]])
        .flags(WindowFlags::NO_SCROLLBAR)
        .build(ui, || {
            if data.min.is_finite() && data.max.is_finite() {
                draw_profile_canvas(
                    ui,
                    data,
                    slice,
                    axis_names,
                    value_label,
                    palette,
                    x_labels,
                    decimals,
                    zoom,
                    x_inverted,
                    invert_value_axis,
                    logarithmic_now,
                    !exporting,
                    figure_rect,
                );
            } else if data.sample_positions.is_some() {
                empty_state(ui, palette, "No finite values in the overview; refining...");
            } else {
                empty_state(ui, palette, "No finite, non-fill values to plot.");
            }
        });
    ui.set_cursor_screen_pos([
        panel_origin[0] + available[0] - legend_width,
        panel_origin[1],
    ]);
    let mut nav = PlotNavAction::None;
    let mut visibility_changed = ValueVisibilityChange::default();
    ui.child_window("profile_line_legend")
        .size([legend_width, available[1]])
        .build(ui, || {
            let origin = ui.cursor_screen_pos();
            let legend_top = if exporting {
                origin[1]
            } else {
                (nav, visibility_changed) = draw_visibility_navigation(
                    ui,
                    "profile",
                    origin,
                    ui.content_region_avail()[0],
                    zoom,
                    visibility,
                    palette,
                    tutorial_tips,
                    None,
                    encoding_supported,
                );
                let toggle_top = origin[1] + plot_nav_height(encoding_supported, false);
                draw_color_scale_toggle(
                    ui,
                    "profile_color_scale",
                    [origin[0], toggle_top],
                    ui.content_region_avail()[0],
                    logarithmic,
                    tutorial_tips,
                );
                toggle_top + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP
            };
            if !data.min.is_finite() || !data.max.is_finite() {
                return;
            }
            if !exporting {
                ui.set_cursor_screen_pos([origin[0], legend_top]);
            }
            *figure_legend_rect = Some([
                origin[0],
                origin[1],
                ui.content_region_avail()[0],
                ui.content_region_avail()[1],
            ]);
            ui.text_wrapped("Profiles");
            ui.text_wrapped(slice.y_axis.map_or_else(
                || axis_name(axis_names, slice.x_axis),
                |axis| axis_name(axis_names, axis),
            ));
            ui.separator();
            for line_number in 0..data.lines.len() {
                ui.dummy([24.0, ui.text_line_height()]);
                let min = ui.item_rect_min();
                let max = ui.item_rect_max();
                let y = (min[1] + max[1]) * 0.5;
                let draw = ui.get_window_draw_list();
                draw.add_line(
                    [min[0], y],
                    [max[0], y],
                    profile_line_color(palette, line_number),
                )
                .thickness(2.0)
                .build();
                drop(draw);
                ui.same_line();
                ui.text_wrapped(&line_labels[line_number]);
            }
        });
    (nav, visibility_changed)
}
pub(crate) fn profile_line_color(palette: &Palette, index: usize) -> [f32; 4] {
    palette.series[index % palette.series.len()]
}

/// Map a normalized source-axis fraction to screen fraction, optionally
/// reversing it so descending coordinates still read left-to-right or
/// bottom-to-top.
pub(crate) fn plot_fraction(fraction: f64, inverted: bool) -> f32 {
    if inverted {
        (1.0 - fraction) as f32
    } else {
        fraction as f32
    }
}

pub(crate) fn draw_profile_canvas(
    ui: &Ui,
    data: &ProfileData,
    slice: &ProfileSlice,
    axis_names: &[String],
    value_label: &str,
    palette: &Palette,
    x_labels: &HashMap<usize, String>,
    decimals: usize,
    zoom: f32,
    x_inverted: bool,
    invert_value_axis: bool,
    logarithmic: bool,
    show_render_badge: bool,
    figure_rect: &mut [f32; 4],
) {
    let available = ui.content_region_avail();
    let size = [available[0] - 2.0, available[1] - 2.0];
    let line_height = ui.text_line_height();
    let tick_width = x_labels
        .iter()
        .map(|(index, label)| AxisTickLabel::new(*index, label).width(ui))
        .fold(0.0_f32, f32::max);
    let side_padding = (tick_width * 0.5 + 8.0).clamp(16.0, 100.0);
    let right = size[0] - side_padding;
    let bottom = size[1] - (line_height * 3.0 + 24.0).max(64.0);
    if logarithmic && data.log_range.is_none() {
        empty_state(
            ui,
            palette,
            "No positive finite values to plot logarithmically.",
        );
        return;
    }
    let (mut minimum, mut maximum) = if logarithmic {
        let (low, high) = data.log_range.expect("log range checked before layout");
        (low.ln(), high.ln())
    } else {
        (data.min, data.max)
    };
    if !minimum.is_finite() || !maximum.is_finite() {
        empty_state(ui, palette, "No finite values to plot.");
        return;
    }
    if minimum == maximum {
        let margin = if logarithmic {
            (minimum.abs() * 0.05).max(0.1)
        } else {
            (minimum.abs() * 0.05).max(1.0)
        };
        minimum -= margin;
        maximum += margin;
    }
    let midpoint = minimum * 0.5 + maximum * 0.5;
    let half_span = (maximum * 0.5 - minimum * 0.5) / zoom as f64;
    minimum = midpoint - half_span;
    maximum = midpoint + half_span;
    let y_tick_labels = (0..=4)
        .map(|step| {
            let fraction = step as f64 / 4.0;
            let transformed = minimum * (1.0 - fraction) + maximum * fraction;
            let value = if logarithmic {
                transformed.exp()
            } else {
                transformed
            };
            format_value(value, decimals)
        })
        .collect::<Vec<_>>();
    let y_label_width = y_tick_labels
        .iter()
        .map(|label| ui.calc_text_size(label)[0])
        .fold(0.0_f32, f32::max);
    let left = 68.0_f32.max(side_padding).max(y_label_width + 14.0);
    let title_lines = wrap_plot_label(value_label, (right - left).max(1.0), |text| {
        ui.calc_text_size(text)[0]
    });
    let top = (title_lines.len() as f32 * ui.text_line_height_with_spacing() + 8.0).max(28.0);
    if right <= left + 20.0 || bottom <= top + 20.0 {
        empty_state(ui, palette, "Enlarge this panel to see the profile plot.");
        return;
    }
    ui.dummy(size);
    let origin = ui.item_rect_min();
    *figure_rect = [origin[0], origin[1], size[0], size[1]];
    let x0 = origin[0] + left;
    let x1 = origin[0] + right;
    let y0 = origin[1] + top;
    let y1 = origin[1] + bottom;
    let x_span = data.x_len as f32 / zoom;
    let x_min = (data.x_len as f32 - x_span) * 0.5;
    let x_position = |bin: usize, count: usize| {
        let index = data.sample_positions.as_ref().map_or_else(
            || (bin as f32 + 0.5) / count as f32 * data.x_len as f32,
            |positions| positions[bin] as f32 + 0.5,
        );
        let normalized = ((index - x_min) / x_span) as f64;
        x0 + plot_fraction(normalized, x_inverted) * (x1 - x0)
    };
    let y_position = |value: f64| -> Option<f32> {
        let value = if logarithmic {
            if value > 0.0 && value.is_finite() {
                value.ln()
            } else {
                return None;
            }
        } else {
            value
        };
        let fraction = if (maximum - minimum).is_finite() {
            (value - minimum) / (maximum - minimum)
        } else {
            (value * 0.5 - minimum * 0.5) / (maximum * 0.5 - minimum * 0.5)
        };
        Some(y1 - plot_fraction(fraction, invert_value_axis) * (y1 - y0))
    };
    let draw = ui.get_window_draw_list();
    for (index, line) in title_lines.iter().enumerate() {
        draw.add_text(
            [
                x0,
                origin[1] + 1.0 + index as f32 * ui.text_line_height_with_spacing(),
            ],
            palette.text,
            line,
        );
    }
    draw.add_line([x0, y0], [x0, y1], palette.text).build();
    draw.add_line([x0, y1], [x1, y1], palette.text).build();
    for (step, label) in y_tick_labels.iter().enumerate() {
        let fraction = step as f64 / 4.0;
        let y = y1 - plot_fraction(fraction, invert_value_axis) * (y1 - y0);
        draw.add_line([x0 - 4.0, y], [x1, y], palette.border)
            .build();
        let width = ui.calc_text_size(label)[0];
        let label_y = (y - ui.text_line_height() * 0.5)
            .clamp(origin[1] + 1.0, origin[1] + size[1] - line_height - 1.0);
        draw.add_text([x0 - width - 8.0, label_y], palette.text, label);
    }
    let visible_start = x_min.floor().max(0.0) as usize;
    let visible_end = (x_min + x_span).ceil().min(data.x_len as f32) as usize;
    let visible_count = visible_end.saturating_sub(visible_start).max(1);
    let x_ticks = visible_count
        .saturating_sub(1)
        .min(((x1 - x0) / (tick_width + 16.0).max(55.0)).floor().max(1.0) as usize)
        .min(5);
    for index in axis_ticks(visible_count, x_ticks + 1)
        .into_iter()
        .map(|index| visible_start + index)
    {
        let normalized = ((index as f32 + 0.5 - x_min) / x_span) as f64;
        let x = x0 + plot_fraction(normalized, x_inverted) * (x1 - x0);
        draw.add_line([x, y1], [x, y1 + 5.0], palette.text).build();
        let label = x_labels.get(&index);
        let tick = AxisTickLabel::new(index, label.map_or("", String::as_str));
        let width = ui.calc_text_size(tick.index())[0];
        draw.add_text([x - width * 0.5, y1 + 8.0], palette.text, tick.index());
        if let Some(value) = tick.coordinate() {
            let width = ui.calc_text_size(value)[0];
            draw.add_text(
                [x - width * 0.5, y1 + 8.0 + line_height],
                palette.text,
                value,
            );
        }
    }
    draw.add_text(
        [x0, y1 + 14.0 + line_height * 2.0],
        palette.text,
        format!("{} index", axis_name(axis_names, slice.x_axis)),
    );
    let clip = draw.push_clip_rect([x0, y0], [x1, y1], true);
    for (line_number, line) in data.lines.iter().enumerate() {
        let color = profile_line_color(palette, line_number);
        let mut previous = None;
        for (bin_index, bin) in line.bins.iter().enumerate() {
            if bin.count == 0 {
                previous = None;
                continue;
            }
            let x = x_position(bin_index, line.bins.len());
            let first_y = y_position(bin.first);
            if let Some(y) = first_y.filter(|_| previous.is_none() || line.bins.len() <= 256) {
                draw.add_circle([x, y], 2.0, color).filled(true).build();
            }
            if bin.count > 1 {
                if let (Some(min_y), Some(max_y)) = (y_position(bin.min), y_position(bin.max)) {
                    draw.add_line([x, min_y], [x, max_y], color)
                        .thickness(1.5)
                        .build();
                }
            }
            if let (Some((old_x, old_value)), Some(y)) = (previous, first_y) {
                if let Some(old_y) = y_position(old_value) {
                    draw.add_line([old_x, old_y], [x, y], color)
                        .thickness(1.8)
                        .build();
                }
            }
            previous = first_y.and_then(|_| y_position(bin.last).map(|_| (x, bin.last)));
        }
    }
    drop(clip);
    let sample_count = data.sample_positions.as_ref().map_or(data.x_len, Vec::len);
    let status = if data.sample_positions.is_some() {
        "Overview"
    } else {
        "Settled"
    };
    if show_render_badge {
        draw_render_badge(
            ui,
            &draw,
            [x0, y0],
            [x1, y1],
            status,
            &format!("{sample_count} / {} samples/line", data.x_len),
            palette,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::plot_fraction;

    #[test]
    fn inverted_value_axis_starts_at_top() {
        let top = 10.0_f32;
        let bottom = 110.0_f32;
        let y = |fraction: f64, inverted: bool| {
            bottom - plot_fraction(fraction, inverted) * (bottom - top)
        };
        assert_eq!(y(0.0, true), top);
        assert_eq!(y(1.0, true), bottom);
        assert_eq!(y(0.0, false), bottom);
        assert_eq!(y(1.0, false), top);
    }

    #[test]
    fn descending_x_axis_reverses_source_order() {
        let left = 0.0_f32;
        let right = 100.0_f32;
        let x = |fraction: f64, inverted: bool| {
            left + plot_fraction(fraction, inverted) * (right - left)
        };
        assert_eq!(x(0.0, true), right);
        assert_eq!(x(1.0, true), left);
        assert_eq!(x(0.0, false), left);
        assert_eq!(x(1.0, false), right);
    }

    #[test]
    fn plot_fraction_reverses_the_visible_range() {
        assert_eq!(plot_fraction(0.25, false), 0.25);
        assert_eq!(plot_fraction(0.25, true), 0.75);
        assert_eq!(plot_fraction(0.75, false), 0.75);
        assert_eq!(plot_fraction(0.75, true), 0.25);
    }
}

#[cfg(test)]
mod color_tests {
    use super::*;

    #[test]
    fn profile_series_follow_data_colors_independently_of_gui_status_colors() {
        let settings = Settings::load().unwrap();
        let mut palette = settings.palette.clone();
        let original = profile_line_color(&palette, 0);
        palette.accent = [1.0, 0.0, 0.0, 1.0];
        palette.notice_success = [0.0, 0.0, 0.0, 1.0];
        palette.notice_info = [0.0, 0.0, 0.0, 1.0];
        palette.heatmap_low = [0.0, 0.0, 0.0, 1.0];
        palette.heatmap_high = [0.0, 0.0, 0.0, 1.0];
        assert_eq!(profile_line_color(&palette, 0), original);
        palette.series[0] = [0.2, 0.3, 0.4, 1.0];
        assert_eq!(profile_line_color(&palette, 0), palette.series[0]);
        assert_eq!(profile_line_color(&palette, 6), palette.series[0]);
    }
}
