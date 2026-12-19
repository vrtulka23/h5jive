use super::*;
use h5jive_data::ValueEncoding;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ValueVisibilityChange {
    pub(super) changed: bool,
    pub(super) encoding_changed: bool,
}

impl ValueVisibility {
    pub(super) fn draw_comparison_panel(
        &mut self,
        ui: &Ui,
        palette: &Palette,
        width: f32,
        tutorial_tips: bool,
        finite_counts: [usize; 3],
        counts: [usize; 4],
    ) -> bool {
        self.draw_value_grid(
            ui,
            palette,
            width,
            tutorial_tips,
            Some((finite_counts, counts)),
        )
    }

    pub(super) fn draw_panel(
        &mut self,
        ui: &Ui,
        palette: &Palette,
        width: f32,
        tutorial_tips: bool,
    ) -> ValueVisibilityChange {
        ValueVisibilityChange {
            changed: self.draw_value_grid(ui, palette, width, tutorial_tips, None),
            encoding_changed: false,
        }
    }

    fn draw_value_grid(
        &mut self,
        ui: &Ui,
        palette: &Palette,
        width: f32,
        tutorial_tips: bool,
        counts: Option<([usize; 3], [usize; 4])>,
    ) -> bool {
        let mut changed = false;
        let origin = ui.cursor_screen_pos();
        let _padding = ui.push_style_var(StyleVar::FramePadding(CONTROL_FRAME_PADDING));
        let _spacing = ui.push_style_var(StyleVar::ItemSpacing([PLOT_CONTROL_GAP; 2]));
        let button_width = ((width - PLOT_CONTROL_GAP) * 0.5).max(1.0);
        let row_height = PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP;
        let row = |index: f32| [origin[0], origin[1] + index * row_height];
        let normal_counts = counts.map(|(finite, _)| finite);
        let special_counts = counts.map(|(_, special)| special);

        ui.set_cursor_screen_pos(row(0.0));
        changed |= self.draw_all_button(ui, button_width, tutorial_tips);
        ui.same_line();
        changed |= toggle_value_button(
            ui,
            &mut self.zero,
            "0",
            "Zero values",
            normal_counts.map(|counts| counts[1]),
            ValueButtonColor::Neutral,
            button_width,
            tutorial_tips,
            false,
        );
        ui.set_cursor_screen_pos(row(1.0));
        changed |= toggle_value_button(
            ui,
            &mut self.positive,
            "+",
            "Positive values",
            normal_counts.map(|counts| counts[0]),
            ValueButtonColor::Neutral,
            button_width,
            tutorial_tips,
            false,
        );
        ui.same_line();
        changed |= toggle_value_button(
            ui,
            &mut self.negative,
            "-",
            "Negative values",
            normal_counts.map(|counts| counts[2]),
            ValueButtonColor::Neutral,
            button_width,
            tutorial_tips,
            false,
        );
        ui.set_cursor_screen_pos(row(2.0));
        changed |= toggle_value_button(
            ui,
            &mut self.nan,
            "NaN",
            "Not-a-number values",
            special_counts.map(|counts| counts[0]),
            ValueButtonColor::Special(palette.nan),
            button_width,
            tutorial_tips,
            true,
        );
        ui.same_line();
        changed |= toggle_value_button(
            ui,
            &mut self.fill,
            "Fill",
            "Fill values",
            special_counts.map(|counts| counts[1]),
            ValueButtonColor::Special(palette.fill),
            button_width,
            tutorial_tips,
            true,
        );
        ui.set_cursor_screen_pos(row(3.0));
        changed |= toggle_value_button(
            ui,
            &mut self.positive_inf,
            "+Inf",
            "Positive infinity values",
            special_counts.map(|counts| counts[2]),
            ValueButtonColor::Special(palette.positive_inf),
            button_width,
            tutorial_tips,
            true,
        );
        ui.same_line();
        changed |= toggle_value_button(
            ui,
            &mut self.negative_inf,
            "-Inf",
            "Negative infinity values",
            special_counts.map(|counts| counts[3]),
            ValueButtonColor::Special(palette.negative_inf),
            button_width,
            tutorial_tips,
            true,
        );
        changed
    }

    fn draw_all_button(&mut self, ui: &Ui, width: f32, tutorial_tips: bool) -> bool {
        let all_enabled = self.all_enabled();
        let label = if all_enabled { "None" } else { "All" };
        let changed = ui.button_with_size(label, [width, PLOT_BUTTON_HEIGHT]);
        if changed {
            self.set_all(!all_enabled);
        }
        item_tip(
            ui,
            tutorial_tips,
            if all_enabled {
                "Hide all value classes"
            } else {
                "Show all value classes"
            },
            "Use these buttons to control which value classes appear in plots.",
        );
        changed
    }
}

pub(super) const VALUE_ENCODING_LABELS: [&str; 2] = ["Physical", "Stored"];

pub(super) fn draw_value_encoding_toggle(
    ui: &Ui,
    encoding: &mut ValueEncoding,
    width: f32,
    tutorial_tips: bool,
    id: &str,
) -> bool {
    let current = usize::from(*encoding == ValueEncoding::Stored);
    let clicked = draw_segmented_toggle(
        ui,
        id,
        ui.cursor_screen_pos(),
        width,
        current,
        VALUE_ENCODING_LABELS,
        [
            "Apply scale_factor and add_offset to stored samples.",
            "Show exact stored samples without scale_factor or add_offset.",
        ],
        tutorial_tips,
    );
    if let Some(index) = clicked.filter(|&index| index != current) {
        *encoding = if index == 1 {
            ValueEncoding::Stored
        } else {
            ValueEncoding::Physical
        };
        true
    } else {
        false
    }
}

impl App {
    pub(super) fn invalidate_value_encoding_caches(&mut self) {
        self.dataset.statistics_cache.clear();
        self.dataset.statistics_job.reset();
        self.clear_selected_dataset_views();
    }
}

#[derive(Clone, Copy)]
enum ValueButtonColor {
    Neutral,
    Special([f32; 4]),
}

// A special value keeps its hue when hidden. The full-color lower edge always
// matches the validated data color, including disabled zero-count buttons.
fn special_button_background(color: [f32; 4], enabled: bool) -> [f32; 4] {
    let brightness = if enabled { 1.0 } else { 0.55 };
    [
        color[0] * brightness,
        color[1] * brightness,
        color[2] * brightness,
        1.0,
    ]
}

fn special_button_text(background: [f32; 4]) -> [f32; 4] {
    let linear = |value: f32| {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(background[0])
        + 0.7152 * linear(background[1])
        + 0.0722 * linear(background[2]);
    if (luminance + 0.05) / 0.05 >= 1.05 / (luminance + 0.05) {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [1.0; 4]
    }
}

fn toggle_button(
    ui: &Ui,
    enabled: &mut bool,
    label: &str,
    tooltip: &str,
    color: ValueButtonColor,
    width: f32,
    tutorial_tips: bool,
) -> bool {
    let changed = match color {
        ValueButtonColor::Neutral => {
            draw_choice_button(ui, label, [width, PLOT_BUTTON_HEIGHT], *enabled)
        }
        ValueButtonColor::Special(color) => {
            let background = special_button_background(color, *enabled);
            let _normal = ui.push_style_color(StyleColor::Button, background);
            let _hovered = ui.push_style_color(
                StyleColor::ButtonHovered,
                mix_color(background, [1.0; 4], 0.06),
            );
            let _active = ui.push_style_color(
                StyleColor::ButtonActive,
                mix_color(background, [0.0, 0.0, 0.0, 1.0], 0.06),
            );
            let _text = ui.push_style_color(StyleColor::Text, special_button_text(background));
            let changed = ui.button_with_size(label, [width, PLOT_BUTTON_HEIGHT]);
            let min = ui.item_rect_min();
            let max = ui.item_rect_max();
            ui.get_window_draw_list()
                .add_rect(
                    [min[0] + 2.0, max[1] - 4.0],
                    [max[0] - 2.0, max[1] - 2.0],
                    color,
                )
                .filled(true)
                .build();
            changed
        }
    };
    item_tip(
        ui,
        tutorial_tips,
        &format!("{tooltip}: {}", if *enabled { "shown" } else { "hidden" }),
        "Click to show or hide this value class in the plot.",
    );
    if changed {
        *enabled = !*enabled;
    }
    changed
}

fn toggle_value_button(
    ui: &Ui,
    enabled: &mut bool,
    label: &str,
    tooltip: &str,
    count: Option<usize>,
    color: ValueButtonColor,
    width: f32,
    tutorial_tips: bool,
    preserve_color_when_disabled: bool,
) -> bool {
    let _disabled_alpha =
        preserve_color_when_disabled.then(|| ui.push_style_var(StyleVar::DisabledAlpha(1.0)));
    let _disabled = ui.begin_disabled_with_cond(count == Some(0));
    let tooltip = match count {
        Some(count) => format!("{tooltip} ({count} cells)"),
        None => tooltip.to_owned(),
    };
    toggle_button(ui, enabled, label, &tooltip, color, width, tutorial_tips)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Color, Condition, Context};

    #[test]
    fn special_filters_keep_their_data_colors_across_themes_and_visibility_states() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let settings = Settings::load().unwrap();
        for theme in &settings.profiles {
            for data in &settings.data_color_profiles {
                let mut palette = theme.palette.clone();
                palette.nan = data.nan;
                palette.fill = data.fill;
                palette.positive_inf = data.positive_inf;
                palette.negative_inf = data.negative_inf;
                for (enabled, count) in [(true, 4), (false, 4), (true, 0)] {
                    let mut panels = Vec::new();
                    {
                        let ui = context.frame();
                        let _frame = ui.push_style_color(StyleColor::FrameBg, palette.panel);
                        let _text = ui.push_style_color(StyleColor::Text, palette.text);
                        ui.window("Special filter colors")
                            .position([0.0, 0.0], Condition::Always)
                            .size([600.0, 500.0], Condition::Always)
                            .build(|| {
                                for comparison in [false, true] {
                                    let mut visibility = ValueVisibility::default();
                                    visibility.set_all(enabled);
                                    ui.child_window(if comparison {
                                        "Plugin"
                                    } else {
                                        "Inspector"
                                    })
                                    .size([180.0, 450.0])
                                    .build(ui, || {
                                        let min = ui.cursor_screen_pos();
                                        let available = ui.content_region_avail();
                                        let max = [min[0] + available[0], min[1] + available[1]];
                                        if comparison {
                                            visibility.draw_comparison_panel(
                                                ui,
                                                &palette,
                                                available[0],
                                                false,
                                                [count; 3],
                                                [count; 4],
                                            );
                                        } else {
                                            visibility.draw_panel(
                                                ui,
                                                &palette,
                                                available[0],
                                                false,
                                            );
                                        }
                                        panels.push((
                                            min,
                                            max,
                                            ui.item_rect_min(),
                                            ui.item_rect_max(),
                                        ));
                                    });
                                    ui.same_line();
                                }
                            });
                    }
                    let frame = context.render_legacy();
                    let vertices = frame
                        .draw_data()
                        .draw_lists()
                        .flat_map(|list| list.vtx_buffer().iter())
                        .collect::<Vec<_>>();
                    for (min, max, last_min, last_max) in panels {
                        for color in [data.nan, data.fill, data.positive_inf, data.negative_inf] {
                            let packed = Color::from(color).to_imgui_u32();
                            assert!(vertices.iter().any(|vertex| {
                                vertex.col == packed && vertex.pos[0] >= min[0] && vertex.pos[0] <= max[0]
                                    && vertex.pos[1] >= min[1] && vertex.pos[1] <= max[1]
                            }), "missing data color: GUI {}, data {}, enabled {enabled}, count {count}", theme.name, data.name);
                        }
                        if enabled {
                            // Check the button face as well as the swatch: a zero
                            // count must not turn it into grey disabled chrome.
                            let packed = Color::from(data.negative_inf).to_imgui_u32();
                            assert!(vertices.iter().any(|vertex| {
                                vertex.col == packed
                                    && vertex.pos[0] >= last_min[0]
                                    && vertex.pos[0] <= last_max[0]
                                    && vertex.pos[1] >= last_min[1]
                                    && vertex.pos[1] < last_max[1] - 5.0
                            }));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn bottom_visibility_row_stays_in_the_right_rail() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([700.0, 450.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let settings = Settings::load().unwrap();
        let mut visibility = ValueVisibility::default();
        let ui = context.frame();
        ui.window("Right rail")
            .size([600.0, 350.0], Condition::Always)
            .build(|| {
                let origin = ui.cursor_screen_pos();
                let rail_x = origin[0] + ui.content_region_avail()[0] - 126.0;
                ui.set_cursor_screen_pos([rail_x, origin[1]]);
                let _ = visibility.draw_panel(ui, &settings.palette, 126.0, settings.tutorial_tips);
                let last_button = ui.item_rect_min();
                assert!(last_button[0] > rail_x + 60.0);
                assert!(last_button[0] < rail_x + 126.0);
            });
    }

    #[test]
    fn comparison_special_buttons_stay_in_their_side_panel() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([700.0, 450.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let settings = Settings::load().unwrap();
        let mut visibility = ValueVisibility::default();
        let ui = context.frame();
        ui.window("Comparison")
            .size([600.0, 350.0], Condition::Always)
            .build(|| {
                ui.dummy([250.0, 150.0]);
                ui.same_line();
                let panel_x = ui.cursor_screen_pos()[0];
                ui.child_window("Special values")
                    .size([116.0, 180.0])
                    .build(ui, || {
                        visibility.draw_comparison_panel(
                            ui,
                            &settings.palette,
                            ui.content_region_avail()[0],
                            false,
                            [4, 1, 3],
                            [1, 0, 2, 0],
                        );
                        assert!(ui.item_rect_min()[0] >= panel_x);
                    });
            });
    }

    #[test]
    fn comparison_visibility_controls_stay_anchored_in_the_right_rail() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([700.0, 450.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let settings = Settings::load().unwrap();
        let mut visibility = ValueVisibility::default();
        let ui = context.frame();
        ui.window("Comparison rail")
            .size([600.0, 350.0], Condition::Always)
            .build(|| {
                let origin = ui.cursor_screen_pos();
                let available = ui.content_region_avail();
                let rail_width = 126.0;
                ui.dummy([(available[0] - rail_width - 8.0).max(1.0), 150.0]);
                let rail_x = origin[0] + available[0] - rail_width;
                ui.set_cursor_screen_pos([rail_x, origin[1]]);
                let _ = visibility.draw_comparison_panel(
                    ui,
                    &settings.palette,
                    rail_width,
                    settings.tutorial_tips,
                    [4, 1, 3],
                    [1, 0, 2, 0],
                );
                let last_min = ui.item_rect_min();
                let last_max = ui.item_rect_max();
                assert!(
                    last_min[0] >= rail_x - 0.5,
                    "last control jumped left: {last_min:?}"
                );
                assert!(
                    last_max[0] <= rail_x + rail_width + 0.5,
                    "last control overflowed the rail: {last_max:?}"
                );
            });
    }

    #[test]
    fn comparison_labels_fit_the_shared_view_grid() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1100.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .add_font(
                &[dear_app::imgui::FontSource::default_vector_with_size(13.0)
                    .with_config(dear_app::imgui::FontConfig::new().rasterizer_density(2.0))],
            );
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        let _style = apply_gui_style(&ui, &settings);
        ui.window("Compact comparison rail")
            .size([600.0, 400.0], Condition::Always)
            .build(|| {
                let panel = plot_value_panel_width(ui);
                let padding = 2.0 * ui.clone_style().frame_padding()[0];
                let button_width = ((panel - PLOT_CONTROL_GAP) / 2.0).max(1.0);
                for label in ["None", "All", "0", "+", "-", "NaN", "Fill", "+Inf", "-Inf"] {
                    assert!(
                        ui.calc_text_size(label)[0] + padding <= button_width + 0.5,
                        "{label:?} does not fit the shared value grid"
                    );
                }
            });
    }
}
