use super::super::*;
use super::AxisTickLabel;
use dear_app::imgui::{InvisibleButtonMouseButtons, InvisibleButtonOptions, MouseButton};

#[derive(Default)]
pub(crate) struct ProfileNavigation {
    pub(crate) viewport: ProfileViewport,
    pub(crate) box_start: Option<([f64; 2], [f32; 2])>,
    pub(crate) changed_at: Option<Instant>,
}

/// Shared canvas-only wheel/pan/box interaction, bounded by ProfileViewport.
/// Axis labels and the surrounding figure frame never capture these gestures.
pub(crate) fn navigate_profile_viewport(
    ui: &Ui,
    id: &str,
    rect: [f32; 4],
    navigation: &mut ProfileNavigation,
    captured: bool,
    x_inverted: bool,
    invert_value_axis: bool,
    max_zoom: [f64; 2],
    settings: &Settings,
) -> bool {
    let [x0, y0, x1, y1] = rect;
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let cursor = ui.cursor_screen_pos();
    ui.set_cursor_screen_pos([x0, y0]);
    ui.set_next_item_allow_overlap();
    ui.invisible_button_options(
        id,
        [x1 - x0, y1 - y0],
        InvisibleButtonOptions::new()
            .mouse_buttons(InvisibleButtonMouseButtons::LEFT | InvisibleButtonMouseButtons::RIGHT),
    );
    let mouse = ui.io().mouse_pos();
    let screen_fraction = [
        ((mouse[0] - x0) / (x1 - x0)).clamp(0., 1.) as f64,
        ((mouse[1] - y0) / (y1 - y0)).clamp(0., 1.) as f64,
    ];
    let fraction = [
        if x_inverted {
            1. - screen_fraction[0]
        } else {
            screen_fraction[0]
        },
        if invert_value_axis {
            screen_fraction[1]
        } else {
            1. - screen_fraction[1]
        },
    ];
    let before = navigation.viewport;
    if captured {
        navigation.box_start = None;
    }
    if !captured && ui.is_item_hovered() && ui.io().mouse_wheel() != 0. {
        navigation.box_start = None;
        navigation.viewport.zoom_at(
            fraction,
            settings
                .profile_zoom_factor
                .powf(ui.io().mouse_wheel() as f64),
            max_zoom,
        );
    }
    if !captured && ui.is_item_active() && ui.is_mouse_dragging(MouseButton::Left) {
        navigation.box_start = None;
        let delta = ui.io().mouse_delta();
        navigation.viewport.pan([
            delta[0] as f64 / (x1 - x0) as f64 * if x_inverted { 1. } else { -1. },
            delta[1] as f64 / (y1 - y0) as f64 * if invert_value_axis { -1. } else { 1. },
        ]);
    }
    if !captured && ui.is_item_hovered() && ui.is_mouse_clicked(MouseButton::Right) {
        navigation.box_start = Some((navigation.viewport.at(fraction), mouse));
    }
    if !captured {
        if let Some((start, pixel)) = navigation.box_start {
            if ui.is_mouse_released(MouseButton::Right) {
                navigation.box_start = None;
                if (mouse[0] - pixel[0]).abs() >= settings.profile_box_zoom_min
                    && (mouse[1] - pixel[1]).abs() >= settings.profile_box_zoom_min
                {
                    navigation
                        .viewport
                        .select(start, navigation.viewport.at(fraction), max_zoom);
                }
            } else if ui.is_mouse_down(MouseButton::Right) {
                let draw = ui.get_window_draw_list();
                draw.add_rect(
                    [
                        pixel[0].min(mouse[0]).max(x0),
                        pixel[1].min(mouse[1]).max(y0),
                    ],
                    [
                        pixel[0].max(mouse[0]).min(x1),
                        pixel[1].max(mouse[1]).min(y1),
                    ],
                    settings.palette.accent,
                )
                .build();
            }
        }
    }
    if navigation.viewport != before {
        navigation.changed_at = Some(Instant::now());
    }
    let hover = settings.profile_hover_tooltip
        && !captured
        && ui.is_item_hovered()
        && ui.io().mouse_wheel() == 0.0
        && !ui.is_mouse_down(MouseButton::Left)
        && !ui.is_mouse_down(MouseButton::Right)
        && navigation.box_start.is_none();
    ui.set_cursor_screen_pos(cursor);
    // The overlay moves the cursor inside a reserved figure. Submit the
    // restored position as an item so ImGui's window-boundary accounting stays
    // balanced even when this is the last operation in the canvas child.
    ui.dummy([0.0, 0.0]);
    hover
}

fn profile_navigation_height(encoding_supported: bool) -> f32 {
    (2 + usize::from(encoding_supported)) as f32 * (PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP)
}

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
        let height = (ui.content_region_avail()[1] - self.pane.profile.footer_height)
            .max(self.settings.panel_min_height);
        let origin = ui.cursor_screen_pos();
        self.pane.view_rect = [origin[0], origin[1], ui.content_region_avail()[0], height];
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
            let pending = DraftPair::new(
                &self.pane.profile.draft_slice,
                &mut self.pane.profile.applied_slice,
            )
            .pending();
            if draw_update_button(ui, &self.settings, pending) {
                if let Some(draft) = self.pane.profile.draft_slice.as_ref() {
                    let valid = draft.y_axis.map_or(Ok(vec![0]), |axis| {
                        parse_profile_indexes(&draft.y_indexes, shape[axis])
                    });
                    if valid.is_ok() {
                        DraftPair::new(
                            &self.pane.profile.draft_slice,
                            &mut self.pane.profile.applied_slice,
                        )
                        .apply();
                        self.pane.profile.cache = None;
                    }
                }
            }
        }
        self.pane.profile.footer_height = (ui.cursor_pos_y() - footer_start).max(1.0);
    }
    pub(crate) fn draw_profile_controls(&mut self, ui: &Ui, shape: &[usize]) {
        let pinned = self
            .pane
            .profile
            .draft_slice
            .as_ref()
            .map(|draft| draft.pinned.clone());
        let coordinate_labels = pinned.as_ref().map(|pinned| {
            if self.pane.profile.job.is_busy() {
                self.cached_pinned_coordinate_labels(pinned)
            } else {
                self.pinned_coordinate_labels(pinned)
            }
        });
        let tutorial_tips = self.settings.tutorial_tips;
        let error_color = self.settings.palette.notice_error;
        let Some(draft) = self.pane.profile.draft_slice.as_mut() else {
            return;
        };
        let labels = control_axis_options(&self.pane.coordinate_controls, shape);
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
            control_axis_tip(&self.pane.coordinate_controls, draft.x_axis),
            "Choose the dimension to plot along the horizontal axis.",
        );
        if shape.len() > 1 {
            if side_by_side {
                ui.same_line_with_spacing(0.0, PANEL_GAP);
            }
            ui.text("Plot");
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            let profile_axes = (0..shape.len())
                .filter(|&axis| axis != draft.x_axis)
                .collect::<Vec<_>>();
            let mut profile_options = vec!["Single (pin other axes)".to_string()];
            profile_options.extend(profile_axes.iter().map(|&axis| {
                format!(
                    "Compare across {}",
                    control_axis_name(&self.pane.coordinate_controls, axis)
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
            item_tip(ui, tutorial_tips, draft.y_axis.map_or("Choose Single or Compare.", |axis| control_axis_tip(&self.pane.coordinate_controls, axis)), "Single plots one line with every other axis pinned. Compare plots lines at the selected indexes of another axis.");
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
            let name = control_axis_name(&self.pane.coordinate_controls, axis);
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
                control_axis_tip(&self.pane.coordinate_controls, axis),
                "Set the slice index for this dimension, then click Update.",
            );
            draft.pinned[axis] = index as usize;
        }
    }
    pub(crate) fn draw_profile_plot(&mut self, ui: &Ui, selection: &Selection, shape: &[usize]) {
        let Some(slice) = self.pane.profile.applied_slice.clone() else {
            self.pane.hover_tip.reset();
            return;
        };
        let profile_resolution = ProfileResolution::for_view(
            self.pane.profile.resolution.mode,
            shape[slice.x_axis],
            self.pane.profile.resolution.percent,
            self.settings.profile_max_bins,
            PROFILE_MAX_BINS_LIMIT,
        );
        self.poll_profile(selection, shape, &slice, profile_resolution);
        let wanted = self
            .pane
            .profile
            .navigation
            .viewport
            .source_range(shape[slice.x_axis]);
        let cached = self
            .pane
            .profile
            .cache
            .as_ref()
            .and_then(|(_, result)| result.as_ref().ok());
        let full = self.pane.profile.full_cache.as_ref().map(|(_, data)| data);
        let displayed = cached
            .filter(|data| data.source_range[0] <= wanted[0] && data.source_range[1] >= wanted[1])
            .or(full)
            .or(cached);
        let Some(data) = displayed.map(Arc::clone) else {
            self.pane.hover_tip.reset();
            if let Some((_, Err(error))) = &self.pane.profile.cache {
                inline_error(ui, &self.settings.palette, error);
            }
            return;
        };
        let domain = full.map(Arc::clone).unwrap_or_else(|| Arc::clone(&data));
        let x_len = data.x_len;
        let line_indexes = data.lines.iter().map(|line| line.index).collect::<Vec<_>>();
        let mut x_labels = HashMap::new();
        let loading = self.pane.profile.job.is_busy();
        let x_inverted = self
            .coordinate_axes_for(&selection)
            .is_some_and(|axes| coordinate_is_descending(axes.get(slice.x_axis)));
        let visible_start =
            (self.pane.profile.navigation.viewport.x[0] * x_len as f64).floor() as usize;
        let visible_end =
            (self.pane.profile.navigation.viewport.x[1] * x_len as f64).ceil() as usize;
        for tick_count in 1..=6 {
            for index in axis_ticks(visible_end.saturating_sub(visible_start).max(1), tick_count)
                .into_iter()
                .map(|index| visible_start + index)
            {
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

        let mut log_scale = self.pane.profile.log_scale;
        let mut figure_rect = [0.0; 4];
        let mut figure_legend_rect = None;
        let (nav, visibility_changed, hover) = draw_profile_plot(
            ui,
            &data,
            &domain,
            &slice,
            &self.pane.axis_names,
            &value_label,
            &self.settings.palette,
            &x_labels,
            &line_labels,
            self.settings.display_decimals,
            &mut self.pane.profile.navigation,
            x_inverted,
            self.settings.profile_invert_value_axis,
            &mut self.pane.value_visibility,
            &mut log_scale,
            &self.settings,
            self.pane.numeric_packing.is_some(),
            &mut self.pane.profile.resolution,
            self.session.pending_export.is_some(),
            &mut figure_rect,
            &mut figure_legend_rect,
        );
        self.pane.figure_rect = figure_rect;
        self.pane.figure_legend_rect = figure_legend_rect;
        self.pane.profile.log_scale = log_scale;
        if visibility_changed.encoding_changed {
            self.invalidate_value_encoding_caches();
        }
        if visibility_changed.changed {
            self.pane.profile.cache = None;
        }
        let text = hover
            .sample
            .map(|sample| self.profile_hover_tooltip(selection, &slice, &data, sample));
        show_hover_tip(
            &mut self.pane.hover_tip,
            ui,
            hover.inside,
            text.as_deref(),
            self.settings.hover_tooltip_delay,
        );
        if hover.inside && hover.sample.is_none() {
            show_plain_tip(ui, "Wheel zoom · drag pan · right-drag box");
        }
        let _ = nav;
    }

    fn profile_hover_tooltip(
        &mut self,
        selection: &Selection,
        slice: &ProfileSlice,
        data: &ProfileData,
        sample: ProfileHoverSample,
    ) -> String {
        let line = &data.lines[sample.line];
        let bin = &line.bins[sample.bin];
        let [start, end] = data.bin_source_range(sample.bin, line.bins.len());
        let envelope = end - start > 1;
        let heading = if envelope {
            "Profile envelope"
        } else if data.sample_positions.is_some() {
            "Sampled profile point"
        } else {
            "Profile sample"
        };
        let tooltip = self.hover_value_tooltip(heading, sample.value, None);
        let mut tooltip = if envelope {
            let tooltip = self.hover_coordinate(tooltip, selection, "X start", slice.x_axis, start);
            self.hover_coordinate(tooltip, selection, "X end", slice.x_axis, end - 1)
        } else {
            self.hover_coordinate(tooltip, selection, "X", slice.x_axis, start)
        };
        if let Some(axis) = slice.y_axis {
            tooltip = self.hover_coordinate(tooltip, selection, "Y", axis, line.index);
        }
        for (axis, &index) in slice.pinned.iter().enumerate() {
            if axis != slice.x_axis && Some(axis) != slice.y_axis {
                tooltip = self.hover_coordinate(tooltip, selection, "Slice", axis, index);
            }
        }
        if envelope {
            tooltip = tooltip
                .detail("Samples", &bin.count.to_string())
                .detail(
                    "Minimum",
                    &format_value(bin.min, self.settings.display_decimals),
                )
                .detail(
                    "Maximum",
                    &format_value(bin.max, self.settings.display_decimals),
                );
        }
        tooltip.render()
    }
}

#[derive(Default)]
pub(crate) struct ProfileHover {
    inside: bool,
    sample: Option<ProfileHoverSample>,
}

pub(crate) fn draw_profile_plot(
    ui: &Ui,
    data: &ProfileData,
    domain: &ProfileData,
    slice: &ProfileSlice,
    axis_names: &[String],
    value_label: &str,
    palette: &Palette,
    x_labels: &HashMap<usize, String>,
    line_labels: &[String],
    decimals: usize,
    navigation: &mut ProfileNavigation,
    x_inverted: bool,
    invert_value_axis: bool,
    visibility: &mut ValueVisibility,
    logarithmic: &mut bool,
    settings: &Settings,
    encoding_supported: bool,
    resolution: &mut ResolutionState,
    exporting: bool,
    figure_rect: &mut [f32; 4],
    figure_legend_rect: &mut Option<[f32; 4]>,
) -> (PlotNavAction, ValueVisibilityChange, ProfileHover) {
    let mut hover = ProfileHover::default();
    let available = ui.content_region_avail();
    let legend_width = plot_value_panel_width(ui);
    if available[0] < legend_width + PANEL_GAP + 210.0 || available[1] < 160.0 {
        empty_state(ui, palette, "Enlarge this panel to see the profile plot.");
        return (PlotNavAction::None, ValueVisibilityChange::default(), hover);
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
                    domain,
                    slice,
                    axis_names,
                    value_label,
                    palette,
                    x_labels,
                    decimals,
                    navigation,
                    settings,
                    x_inverted,
                    invert_value_axis,
                    logarithmic_now,
                    resolution,
                    !exporting,
                    figure_rect,
                    &mut hover,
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
                nav = draw_plot_navigation(
                    ui,
                    "profile",
                    origin,
                    ui.content_region_avail()[0],
                    navigation.viewport.magnification(),
                    settings.tutorial_tips,
                    None,
                );
                if encoding_supported {
                    ui.set_cursor_screen_pos([
                        origin[0],
                        origin[1] + profile_navigation_height(false),
                    ]);
                    visibility_changed.encoding_changed = draw_value_encoding_toggle(
                        ui,
                        &mut visibility.encoding,
                        ui.content_region_avail()[0],
                        settings.tutorial_tips,
                        "profile_encoding",
                    );
                    visibility_changed.changed = visibility_changed.encoding_changed;
                }
                let toggle_top = origin[1] + profile_navigation_height(encoding_supported);
                draw_color_scale_toggle(
                    ui,
                    "profile_color_scale",
                    [origin[0], toggle_top],
                    ui.content_region_avail()[0],
                    logarithmic,
                    settings.tutorial_tips,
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
            ui.text_wrapped("Plot");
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
    let before = navigation.viewport;
    let max_zoom = [
        settings.profile_max_zoom.min(data.x_len.max(1) as f64),
        settings.profile_max_zoom,
    ];
    match nav {
        PlotNavAction::Reset => {
            navigation.viewport = ProfileViewport::default();
            navigation.box_start = None;
        }
        PlotNavAction::ZoomIn => {
            navigation
                .viewport
                .zoom_at([0.5; 2], settings.profile_zoom_factor, max_zoom)
        }
        PlotNavAction::ZoomOut => {
            navigation
                .viewport
                .zoom_at([0.5; 2], 1. / settings.profile_zoom_factor, max_zoom)
        }
        _ => {}
    }
    if *logarithmic != logarithmic_now {
        navigation.viewport.y = [0., 1.];
        navigation.box_start = None;
    }
    if navigation.viewport != before {
        navigation.changed_at = Some(Instant::now());
    }
    if nav != PlotNavAction::None || visibility_changed.changed || *logarithmic != logarithmic_now {
        hover = ProfileHover::default();
    }
    (nav, visibility_changed, hover)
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
    domain: &ProfileData,
    slice: &ProfileSlice,
    axis_names: &[String],
    value_label: &str,
    palette: &Palette,
    x_labels: &HashMap<usize, String>,
    decimals: usize,
    navigation: &mut ProfileNavigation,
    settings: &Settings,
    x_inverted: bool,
    invert_value_axis: bool,
    logarithmic: bool,
    resolution: &mut ResolutionState,
    show_render_badge: bool,
    figure_rect: &mut [f32; 4],
    hover: &mut ProfileHover,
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
    if logarithmic && domain.log_range.is_none() {
        empty_state(
            ui,
            palette,
            "No positive finite values to plot logarithmically.",
        );
        return;
    }
    let (mut minimum, mut maximum) = if logarithmic {
        let (low, high) = domain.log_range.expect("log range checked before layout");
        (low.ln(), high.ln())
    } else {
        (domain.min, domain.max)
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
    let full_range = [minimum, maximum];
    let interpolate = |fraction: f64| full_range[0] * (1. - fraction) + full_range[1] * fraction;
    minimum = interpolate(navigation.viewport.y[0]);
    maximum = interpolate(navigation.viewport.y[1]);
    let mut y_tick_labels = (0..=4)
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
    let captured = resolution_captures_pointer(ui, resolution);
    if show_render_badge {
        hover.inside = navigate_profile_viewport(
            ui,
            "##profile_navigation_canvas",
            [x0, y0, x1, y1],
            navigation,
            captured,
            x_inverted,
            invert_value_axis,
            [
                settings.profile_max_zoom.min(data.x_len.max(1) as f64),
                settings.profile_max_zoom,
            ],
            settings,
        );
        ui.set_cursor_screen_pos([origin[0], origin[1] + size[1]]);
    }
    minimum = interpolate(navigation.viewport.y[0]);
    maximum = interpolate(navigation.viewport.y[1]);
    y_tick_labels = (0..=4)
        .map(|step| {
            let fraction = step as f64 / 4.;
            let value = minimum * (1. - fraction) + maximum * fraction;
            format_value(if logarithmic { value.exp() } else { value }, decimals)
        })
        .collect();
    let x_span = data.x_len as f64 * (navigation.viewport.x[1] - navigation.viewport.x[0]);
    let x_min = data.x_len as f64 * navigation.viewport.x[0];
    let x_position = |bin: usize, count: usize| {
        let index = data.sample_positions.as_ref().map_or_else(
            || {
                data.source_range[0] as f64
                    + (bin as f64 + 0.5) / count as f64
                        * (data.source_range[1] - data.source_range[0]) as f64
            },
            |positions| positions[bin] as f64 + 0.5,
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
        // Normalize against the full range before applying the viewport. At high
        // zoom a large-offset visible range can round to identical endpoints.
        let fraction = if (full_range[1] - full_range[0]).is_finite() {
            (value - full_range[0]) / (full_range[1] - full_range[0])
        } else {
            (value * 0.5 - full_range[0] * 0.5) / (full_range[1] * 0.5 - full_range[0] * 0.5)
        };
        let fraction = (fraction - navigation.viewport.y[0])
            / (navigation.viewport.y[1] - navigation.viewport.y[0]);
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
    let visible_end = (x_min + x_span).ceil().min(data.x_len as f64) as usize;
    let visible_count = visible_end.saturating_sub(visible_start).max(1);
    let x_ticks = visible_count
        .saturating_sub(1)
        .min(((x1 - x0) / (tick_width + 16.0).max(55.0)).floor().max(1.0) as usize)
        .min(5);
    for index in axis_ticks(visible_count, x_ticks + 1)
        .into_iter()
        .map(|index| visible_start + index)
    {
        let normalized = (index as f64 + 0.5 - x_min) / x_span;
        if !(0.0..=1.0).contains(&normalized) {
            continue;
        }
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
    let mut picker = ProfileHoverPicker::new(
        ui.io().mouse_pos(),
        [x0, y0, x1, y1],
        settings.profile_hover_radius,
    );
    for (line_number, line) in data.lines.iter().enumerate() {
        let color = profile_line_color(palette, line_number);
        let mut previous = None;
        for (bin_index, bin) in line.bins.iter().enumerate() {
            if bin.count == 0 {
                previous = None;
                continue;
            }
            let x = x_position(bin_index, line.bins.len());
            let sample = |value| ProfileHoverSample {
                line: line_number,
                bin: bin_index,
                value,
            };
            let first_y = y_position(bin.first);
            if let Some(y) = first_y.filter(|_| previous.is_none() || line.bins.len() <= 256) {
                draw.add_circle([x, y], 2.0, color).filled(true).build();
                if hover.inside {
                    picker.point([x, y], sample(bin.first));
                }
            }
            if bin.count > 1 {
                if let (Some(min_y), Some(max_y)) = (y_position(bin.min), y_position(bin.max)) {
                    draw.add_line([x, min_y], [x, max_y], color)
                        .thickness(1.5)
                        .build();
                    if hover.inside {
                        picker.segment([x, min_y], [x, max_y], sample(bin.min), sample(bin.max));
                    }
                }
            }
            if let (Some((old_x, old_value, old_sample)), Some(y)) = (previous, first_y) {
                if let Some(old_y) = y_position(old_value) {
                    draw.add_line([old_x, old_y], [x, y], color)
                        .thickness(1.8)
                        .build();
                    if hover.inside {
                        picker.segment([old_x, old_y], [x, y], old_sample, sample(bin.first));
                    }
                }
            }
            previous =
                first_y.and_then(|_| y_position(bin.last).map(|_| (x, bin.last, sample(bin.last))));
        }
    }
    drop(clip);
    hover.sample = picker.sample;
    let sample_count = data.sample_positions.as_ref().map_or_else(
        || data.lines.first().map_or(0, |line| line.bins.len()),
        Vec::len,
    );
    let status = if data.sample_positions.is_some() {
        "Overview"
    } else if sample_count < data.source_range[1] - data.source_range[0] {
        "Envelope"
    } else {
        "Settled"
    };
    if show_render_badge {
        let detail = format!("{sample_count} / {} samples/line", data.x_len);
        let resolution_limit = ResolutionLimit::fixed(
            data.x_len as u128,
            PROFILE_MAX_BINS_LIMIT,
            "samples/line",
            "profile-bin",
        );
        draw_resolution_control(
            ui,
            &draw,
            palette,
            [x0, y0],
            [x1, y1],
            status,
            &detail,
            resolution_limit,
            resolution,
            settings.tutorial_tips,
            "profile",
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_hover_tooltip_uses_shared_units_coordinates_and_envelope_ranges() {
        let settings = Settings::for_screenshot("").unwrap();
        let mut app = App {
            session: SessionState::new(Vec::new(), &[], None),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, ViewMode::Profiles1d),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        };
        app.pane.label_metadata.units = Some("K".into());
        app.pane.coordinates_cache = Some(Ok(vec![
            CoordinateAxis {
                name: "time".into(),
                length: 5,
                variable: None,
                units: Some("s".into()),
                first: None,
                last: None,
            },
            CoordinateAxis {
                name: "distance".into(),
                length: 20,
                variable: None,
                units: Some("m".into()),
                first: None,
                last: None,
            },
            CoordinateAxis {
                name: "slice".into(),
                length: 2,
                variable: None,
                units: None,
                first: None,
                last: None,
            },
        ]));
        app.pane
            .coordinate_value_cache
            .insert((1, 2), Some("9.5".into()));
        app.pane
            .coordinate_value_cache
            .insert((0, 4), Some("44".into()));
        let mut slice = ProfileSlice::new(&[5, 4, 2], false, PinnedDefault::Start);
        slice.x_axis = 1;
        slice.y_axis = Some(0);
        slice.pinned[2] = 1;
        let bin = ProfileBin {
            first: 12.5,
            last: 12.5,
            min: 10.0,
            max: 15.0,
            count: 1,
        };
        let mut data = ProfileData {
            source_range: [0, 4],
            x_len: 20,
            sample_positions: None,
            min: 10.0,
            max: 15.0,
            log_range: Some((10.0, 15.0)),
            lines: vec![ProfileLine {
                index: 4,
                bins: vec![bin; 4],
            }],
        };
        let selection = Selection {
            file: 0,
            path: "/values".into(),
        };
        let sample = ProfileHoverSample {
            line: 0,
            bin: 2,
            value: 12.5,
        };
        assert_eq!(app.profile_hover_tooltip(&selection, &slice, &data, sample),
            "Profile sample\nValue: 12.5\nUnit: K\nX: Dimension 1 2 (9.5 m)\nY: Dimension 0 4 (44 s)\nSlice: Dimension 2 1");
        data.source_range = [10, 20];
        data.lines[0].bins.truncate(2);
        data.lines[0].bins[0].count = 3;
        let envelope = app.profile_hover_tooltip(
            &selection,
            &slice,
            &data,
            ProfileHoverSample { bin: 0, ..sample },
        );
        assert!(envelope.starts_with("Profile envelope\nValue: 12.5\nUnit: K\nX start: Dimension 1 10\nX end: Dimension 1 14"));
        assert!(envelope.ends_with("Samples: 3\nMinimum: 10\nMaximum: 15"));
        data.sample_positions = Some(vec![11, 18]);
        let preview = app.profile_hover_tooltip(
            &selection,
            &slice,
            &data,
            ProfileHoverSample { bin: 1, ..sample },
        );
        assert!(
            preview.starts_with("Sampled profile point\nValue: 12.5\nUnit: K\nX: Dimension 1 18")
        );
        assert!(!preview.contains("Samples:"));
        app.settings.show_value_units = false;
        app.settings.show_axis_units = false;
        data.sample_positions = None;
        data.source_range = [0, 2];
        let no_units = app.profile_hover_tooltip(
            &selection,
            &slice,
            &data,
            ProfileHoverSample { bin: 0, ..sample },
        );
        assert!(!no_units.contains("Unit:") && !no_units.contains("44 s"));
    }

    #[test]
    fn profile_hover_follows_rendered_lines_gaps_and_navigation_suppression() {
        use dear_app::imgui::{Condition, Context};
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1000.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut settings = Settings::for_screenshot("").unwrap();
        let bin = ProfileBin {
            first: 1.0,
            last: 1.0,
            min: 1.0,
            max: 1.0,
            count: 1,
        };
        let data = ProfileData {
            source_range: [0, 3],
            x_len: 3,
            sample_positions: None,
            min: 1.0,
            max: 1.0,
            log_range: Some((1.0, 1.0)),
            lines: vec![ProfileLine {
                index: 0,
                bins: vec![bin.clone(), ProfileBin::default(), bin],
            }],
        };
        let slice = ProfileSlice::new(&[3], false, PinnedDefault::Start);
        let mut navigation = ProfileNavigation::default();
        let mut resolution = ResolutionState::default();
        let mut hover_tip = HoverTooltipState::default();
        let render = |context: &mut Context,
                      navigation: &mut ProfileNavigation,
                      resolution: &mut ResolutionState,
                      state: &mut HoverTooltipState,
                      settings: &Settings,
                      inverted: bool,
                      logarithmic: bool,
                      exporting: bool| {
            let ui = context.frame();
            let mut hover = ProfileHover::default();
            let mut rect = [0.0; 4];
            let top = (ui.text_line_height_with_spacing() + 8.0).max(28.0);
            let bottom = (ui.text_line_height() * 3.0 + 24.0).max(64.0);
            ui.window("Profile hover interaction")
                .position([0.0, 0.0], Condition::Always)
                .size([900.0, 700.0], Condition::Always)
                .build(|| {
                    hover = draw_profile_plot(
                        &ui,
                        &data,
                        &data,
                        &slice,
                        &["Index".into()],
                        "Value",
                        &settings.palette,
                        &HashMap::new(),
                        &["Value".into()],
                        3,
                        navigation,
                        inverted,
                        inverted,
                        &mut ValueVisibility::default(),
                        &mut logarithmic.clone(),
                        settings,
                        false,
                        resolution,
                        exporting,
                        &mut rect,
                        &mut None,
                    )
                    .2;
                    show_hover_tip(
                        state,
                        &ui,
                        hover.inside,
                        hover.sample.map(|_| "Value: 1"),
                        Duration::from_secs(3600),
                    );
                });
            context.end_frame();
            (
                hover,
                [
                    rect[0] + 68.0,
                    rect[1] + top,
                    rect[0] + rect[2] - 16.0,
                    rect[1] + rect[3] - bottom,
                ],
            )
        };
        for logarithmic in [false, true] {
            for inverted in [false, true] {
                let (_, rect) = render(
                    &mut context,
                    &mut navigation,
                    &mut resolution,
                    &mut hover_tip,
                    &settings,
                    inverted,
                    logarithmic,
                    false,
                );
                let x = if inverted {
                    rect[2] - (rect[2] - rect[0]) / 6.0
                } else {
                    rect[0] + (rect[2] - rect[0]) / 6.0
                };
                let y = (rect[1] + rect[3]) / 2.0;
                context.io_mut().add_mouse_pos_event([x, y]);
                // Dear ImGui learns child-window hover order from the previous frame.
                render(
                    &mut context,
                    &mut navigation,
                    &mut resolution,
                    &mut hover_tip,
                    &settings,
                    inverted,
                    logarithmic,
                    false,
                );
                let (hover, _) = render(
                    &mut context,
                    &mut navigation,
                    &mut resolution,
                    &mut hover_tip,
                    &settings,
                    inverted,
                    logarithmic,
                    false,
                );
                assert_eq!(
                    hover.sample,
                    Some(ProfileHoverSample {
                        line: 0,
                        bin: 0,
                        value: 1.0
                    })
                );
                let deadline = hover_tip.deadline(Duration::from_secs(3600)).unwrap();
                context
                    .io_mut()
                    .add_mouse_pos_event([(rect[0] + rect[2]) / 2.0, y]);
                let (gap, _) = render(
                    &mut context,
                    &mut navigation,
                    &mut resolution,
                    &mut hover_tip,
                    &settings,
                    inverted,
                    logarithmic,
                    false,
                );
                assert!(
                    gap.inside && gap.sample.is_none(),
                    "missing bins must break hoverable line segments"
                );
                assert_eq!(
                    hover_tip.deadline(Duration::from_secs(3600)),
                    Some(deadline)
                );
                context.io_mut().add_mouse_wheel_event([0.0, -1.0]);
                let (wheel, _) = render(
                    &mut context,
                    &mut navigation,
                    &mut resolution,
                    &mut hover_tip,
                    &settings,
                    inverted,
                    logarithmic,
                    false,
                );
                assert!(!wheel.inside && wheel.sample.is_none());
                assert!(hover_tip.deadline(Duration::from_secs(3600)).is_none());
            }
        }
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        let (drag, _) = render(
            &mut context,
            &mut navigation,
            &mut resolution,
            &mut hover_tip,
            &settings,
            false,
            false,
            false,
        );
        assert!(!drag.inside);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (export, _) = render(
            &mut context,
            &mut navigation,
            &mut resolution,
            &mut hover_tip,
            &settings,
            false,
            false,
            true,
        );
        assert!(!export.inside && export.sample.is_none());
        settings.profile_hover_tooltip = false;
        let (disabled, _) = render(
            &mut context,
            &mut navigation,
            &mut resolution,
            &mut hover_tip,
            &settings,
            false,
            false,
            false,
        );
        assert!(!disabled.inside && disabled.sample.is_none());
    }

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
