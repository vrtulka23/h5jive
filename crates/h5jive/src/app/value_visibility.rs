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
        changed |= self.draw_all_button(ui, palette, width, tutorial_tips);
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
                palette.muted,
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
            let _disabled = ui.begin_disabled_with_cond(count == 0);
            let caption = format!("{label}  {count}##comparison_{label}");
            changed |= toggle_button(ui, enabled, &caption, tooltip, color, width, tutorial_tips);
        }
        changed
    }

    pub(super) fn draw_panel(
        &mut self,
        ui: &Ui,
        palette: &Palette,
        width: f32,
        tutorial_tips: bool,
        encoding_supported: bool,
    ) -> ValueVisibilityChange {
        let mut changed = false;
        let mut encoding_changed = false;
        let origin = ui.cursor_screen_pos();
        let spacing = ui.clone_style().item_spacing();
        let button_width = ((width - spacing[0]) * 0.5).max(1.0);
        let row_height = 26.0 + spacing[1];
        let neutral = palette.muted;
        let mut top = origin[1];
        if encoding_supported {
            encoding_changed = draw_value_encoding_toggle(
                ui,
                &mut self.encoding,
                width,
                tutorial_tips,
                "value_encoding_plot",
            );
            changed |= encoding_changed;
            top += row_height;
        }
        let row = |index: f32| [origin[0], top + index * row_height];
        ui.set_cursor_screen_pos(row(0.0));
        changed |= toggle_button(
            ui,
            &mut self.positive,
            "+",
            "Positive values",
            neutral,
            button_width,
            tutorial_tips,
        );
        ui.same_line();
        changed |= toggle_button(
            ui,
            &mut self.negative,
            "-",
            "Negative values",
            neutral,
            button_width,
            tutorial_tips,
        );
        ui.set_cursor_screen_pos(row(1.0));
        changed |= toggle_button(
            ui,
            &mut self.zero,
            "0",
            "Zero values",
            neutral,
            button_width,
            tutorial_tips,
        );
        ui.same_line();
        changed |= self.draw_all_button(ui, palette, button_width, tutorial_tips);
        ui.set_cursor_screen_pos(row(2.0));
        changed |= toggle_button(
            ui,
            &mut self.nan,
            "NaN",
            "Not-a-number values",
            palette.nan,
            button_width,
            tutorial_tips,
        );
        ui.same_line();
        changed |= toggle_button(
            ui,
            &mut self.fill,
            "Fill",
            "Fill values",
            palette.fill,
            button_width,
            tutorial_tips,
        );
        ui.set_cursor_screen_pos(row(3.0));
        changed |= toggle_button(
            ui,
            &mut self.positive_inf,
            "+Inf",
            "Positive infinity values",
            palette.positive_inf,
            button_width,
            tutorial_tips,
        );
        ui.same_line();
        changed |= toggle_button(
            ui,
            &mut self.negative_inf,
            "-Inf",
            "Negative infinity values",
            palette.negative_inf,
            button_width,
            tutorial_tips,
        );
        ValueVisibilityChange {
            changed,
            encoding_changed,
        }
    }

    fn draw_all_button(
        &mut self,
        ui: &Ui,
        palette: &Palette,
        width: f32,
        tutorial_tips: bool,
    ) -> bool {
        let all_background = mix_color(ui.style_color(StyleColor::FrameBg), palette.muted, 0.38);
        let _all_button = ui.push_style_color(StyleColor::Button, all_background);
        let _all_hovered = ui.push_style_color(
            StyleColor::ButtonHovered,
            mix_color(all_background, palette.muted, 0.45),
        );
        let _all_active = ui.push_style_color(
            StyleColor::ButtonActive,
            mix_color(all_background, palette.muted, 0.65),
        );
        let all_enabled = self.all_enabled();
        let label = if all_enabled { "None" } else { "All" };
        let changed = ui.button_with_size(label, [width, 26.0]);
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

pub(super) fn draw_value_encoding_toggle(
    ui: &Ui,
    encoding: &mut ValueEncoding,
    width: f32,
    tutorial_tips: bool,
    id: &str,
) -> bool {
    let physical = *encoding == ValueEncoding::Physical;
    let background = if physical {
        mix_color(
            ui.style_color(StyleColor::FrameBg),
            ui.style_color(StyleColor::ButtonActive),
            0.55,
        )
    } else {
        ui.style_color(StyleColor::FrameBg)
    };
    let _normal = ui.push_style_color(StyleColor::Button, background);
    let _hovered = ui.push_style_color(
        StyleColor::ButtonHovered,
        mix_color(background, ui.style_color(StyleColor::ButtonHovered), 0.45),
    );
    let _active = ui.push_style_color(
        StyleColor::ButtonActive,
        mix_color(background, ui.style_color(StyleColor::ButtonActive), 0.65),
    );
    let label = if physical {
        "Physical values"
    } else {
        "Stored values"
    };
    let changed = ui.button_with_size(format!("{label}##{id}"), [width, 26.0]);
    item_tip(
        ui,
        tutorial_tips,
        "",
        if physical {
            "Showing physical values (stored * scale_factor + add_offset). Click to show exact stored samples."
        } else {
            "Showing exact stored samples. Click to apply scale_factor and add_offset."
        },
    );
    if changed {
        *encoding = if physical {
            ValueEncoding::Stored
        } else {
            ValueEncoding::Physical
        };
    }
    changed
}

impl App {
    pub(super) fn invalidate_value_encoding_caches(&mut self) {
        self.workspace
            .view_load_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.dataset.statistics_cache = None;
        self.dataset.distribution_cache = None;
        self.dataset.statistics_job.reset();
        self.dataset.region_cache.clear();
        self.profile.cache = None;
        self.profile.job.reset();
        self.heatmap.cache = None;
        self.heatmap.tiles.clear();
        self.heatmap.overview_cache = None;
        self.heatmap.view_overview_cache = None;
        self.heatmap.range_cache = None;
        self.heatmap.tick_view = None;
        self.heatmap.overview_job.reset();
        self.heatmap.view_overview_job.reset();
        self.heatmap.range_job.reset();
        self.volume.cache = None;
        self.volume.overview_cache = None;
        self.volume.refined_cache.clear();
        self.volume.raster = None;
        self.volume.overview_raster = None;
        self.volume.raster_job = None;
        self.volume.job.reset();
        self.geo.map_cache = None;
        self.geo.map_plane = None;
        self.geo.map_job.reset();
    }
}

fn toggle_button(
    ui: &Ui,
    enabled: &mut bool,
    label: &str,
    tooltip: &str,
    color: [f32; 4],
    width: f32,
    tutorial_tips: bool,
) -> bool {
    let background = if *enabled {
        mix_color(ui.style_color(StyleColor::FrameBg), color, 0.38)
    } else {
        ui.style_color(StyleColor::FrameBg)
    };
    let _normal = ui.push_style_color(StyleColor::Button, background);
    let _hovered = ui.push_style_color(
        StyleColor::ButtonHovered,
        mix_color(background, color, 0.45),
    );
    let _active = ui.push_style_color(StyleColor::ButtonActive, mix_color(background, color, 0.65));
    let changed = ui.button_with_size(label, [width, 26.0]);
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
    use dear_app::imgui::{Condition, Context};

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
                let _ = visibility.draw_panel(
                    ui,
                    &settings.palette,
                    126.0,
                    settings.tutorial_tips,
                    false,
                );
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
