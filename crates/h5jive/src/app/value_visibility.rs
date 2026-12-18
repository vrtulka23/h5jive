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
        let mut changed = false;
        changed |= self.draw_all_button(ui, width, tutorial_tips);
        ui.text("Normal values");
        for (index, (count, enabled, label, tooltip)) in [
            (
                finite_counts[0],
                &mut self.positive,
                "Pos",
                "Positive results",
            ),
            (finite_counts[1], &mut self.zero, "Zero", "Zero results"),
            (
                finite_counts[2],
                &mut self.negative,
                "Neg",
                "Negative results",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let _disabled = ui.begin_disabled_with_cond(count == 0);
            changed |= toggle_button(
                ui,
                enabled,
                &format!("{label}  {count}##comparison_normal_{index}"),
                &format!("{tooltip} ({count} cells)"),
                ValueButtonColor::Neutral,
                width,
                tutorial_tips,
            );
        }
        ui.separator();
        ui.text("Special values");
        for (count, enabled, label, tooltip, color) in [
            (
                counts[0],
                &mut self.nan,
                "NaN",
                "Undefined comparison or NaN input",
                palette.nan,
            ),
            (
                counts[1],
                &mut self.fill,
                "Fill",
                "Fill-value input",
                palette.fill,
            ),
            (
                counts[2],
                &mut self.positive_inf,
                "+Inf",
                "Positive infinity input or result",
                palette.positive_inf,
            ),
            (
                counts[3],
                &mut self.negative_inf,
                "-Inf",
                "Negative infinity input or result",
                palette.negative_inf,
            ),
        ] {
            // Availability disables interaction without washing out data colors.
            let _disabled_alpha = ui.push_style_var(StyleVar::DisabledAlpha(1.0));
            let _disabled = ui.begin_disabled_with_cond(count == 0);
            let caption = format!("{label}  {count}##comparison_{label}");
            changed |= toggle_button(
                ui,
                enabled,
                &caption,
                tooltip,
                ValueButtonColor::Special(color),
                width,
                tutorial_tips,
            );
        }
        changed
    }

    pub(super) fn draw_panel(
        &mut self,
        ui: &Ui,
        palette: &Palette,
        width: f32,
        tutorial_tips: bool,
    ) -> ValueVisibilityChange {
        let mut changed = false;
        let origin = ui.cursor_screen_pos();
        let _padding = ui.push_style_var(StyleVar::FramePadding(CONTROL_FRAME_PADDING));
        let _spacing = ui.push_style_var(StyleVar::ItemSpacing([PLOT_CONTROL_GAP; 2]));
        let button_width = ((width - PLOT_CONTROL_GAP) * 0.5).max(1.0);
        let row_height = PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP;
        let row = |index: f32| [origin[0], origin[1] + index * row_height];
        ui.set_cursor_screen_pos(row(0.0));
        changed |= self.draw_all_button(ui, button_width, tutorial_tips);
        ui.same_line();
        changed |= toggle_button(
            ui,
            &mut self.zero,
            "0",
            "Zero values",
            ValueButtonColor::Neutral,
            button_width,
            tutorial_tips,
        );
        ui.set_cursor_screen_pos(row(1.0));
        changed |= toggle_button(
            ui,
            &mut self.positive,
            "+",
            "Positive values",
            ValueButtonColor::Neutral,
            button_width,
            tutorial_tips,
        );
        ui.same_line();
        changed |= toggle_button(
            ui,
            &mut self.negative,
            "-",
            "Negative values",
            ValueButtonColor::Neutral,
            button_width,
            tutorial_tips,
        );
        ui.set_cursor_screen_pos(row(2.0));
        changed |= toggle_button(
            ui,
            &mut self.nan,
            "NaN",
            "Not-a-number values",
            ValueButtonColor::Special(palette.nan),
            button_width,
            tutorial_tips,
        );
        ui.same_line();
        changed |= toggle_button(
            ui,
            &mut self.fill,
            "Fill",
            "Fill values",
            ValueButtonColor::Special(palette.fill),
            button_width,
            tutorial_tips,
        );
        ui.set_cursor_screen_pos(row(3.0));
        changed |= toggle_button(
            ui,
            &mut self.positive_inf,
            "+Inf",
            "Positive infinity values",
            ValueButtonColor::Special(palette.positive_inf),
            button_width,
            tutorial_tips,
        );
        ui.same_line();
        changed |= toggle_button(
            ui,
            &mut self.negative_inf,
            "-Inf",
            "Negative infinity values",
            ValueButtonColor::Special(palette.negative_inf),
            button_width,
            tutorial_tips,
        );
        ValueVisibilityChange {
            changed,
            encoding_changed: false,
        }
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
}
