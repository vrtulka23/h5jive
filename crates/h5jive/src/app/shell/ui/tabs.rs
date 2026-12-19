use super::super::*;

pub(crate) const TAB_MIN_WIDTH: f32 = 58.0;
pub(crate) const TAB_HORIZONTAL_PADDING: f32 = 12.0;
pub(crate) const TAB_ROW_GAP: f32 = 2.0;
pub(crate) const TAB_CONTENT_GAP: f32 = 4.0;

pub(crate) fn draw_tab_bar(
    ui: &Ui,
    id: &str,
    labels: &[&str],
    selected: usize,
    palette: &Palette,
) -> Option<usize> {
    draw_tab_bar_with_tips(ui, id, labels, selected, palette, false, &[])
}

pub(crate) fn draw_tab_bar_with_tips(
    ui: &Ui,
    id: &str,
    labels: &[&str],
    selected: usize,
    palette: &Palette,
    tutorial_tips: bool,
    tips: &[(&str, &str)],
) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let selected = selected.min(labels.len() - 1);
    let available_width = ui.content_region_avail()[0].max(1.0);
    let natural_widths = labels
        .iter()
        .map(|label| {
            (ui.calc_text_size(*label)[0] + 2.0 * TAB_HORIZONTAL_PADDING).max(TAB_MIN_WIDTH)
        })
        .collect::<Vec<_>>();
    let tab_gap = ui.clone_style().item_inner_spacing()[0];
    let rows = wrap_tab_rows(&natural_widths, available_width, tab_gap);
    let row_height = ui.frame_height();
    let tab_rounding = ui.clone_style().tab_rounding();
    let _id = ui.push_id(id);
    let spacing = ui.push_style_var(StyleVar::ItemSpacing([0.0, TAB_ROW_GAP]));

    struct TabLayout {
        index: usize,
        min: [f32; 2],
        max: [f32; 2],
        width: f32,
        hovered: bool,
    }

    let mut drawn_rows = Vec::with_capacity(rows.len());
    let mut clicked = None;
    for row in rows {
        let row_natural = row
            .iter()
            .map(|&index| natural_widths[index])
            .collect::<Vec<_>>();
        let widths = justified_tab_widths(&row_natural, available_width, tab_gap);
        let mut tabs = Vec::with_capacity(row.len());
        let mut row_left = 0.0;
        let mut row_top = 0.0;
        for (position, (&index, width)) in row.iter().zip(widths).enumerate() {
            if position > 0 {
                ui.same_line_with_spacing(0.0, tab_gap);
            }
            let width = width.max(1.0);
            let hit = ui.invisible_button(format!("##tab_{index}"), [width, row_height]);
            let hovered = ui.is_item_hovered();
            let min = ui.item_rect_min();
            let max = ui.item_rect_max();
            if position == 0 {
                row_left = min[0];
                row_top = min[1];
            }
            if hit {
                clicked = Some(index);
            }
            if let Some((normal, tutorial)) = tips.get(index) {
                item_tip(ui, tutorial_tips, normal, tutorial);
            }
            tabs.push(TabLayout {
                index,
                min,
                max,
                width,
                hovered,
            });
        }
        drawn_rows.push(((row_left, row_top), tabs));
    }
    drop(spacing);
    drop(_id);

    let active_index = clicked.unwrap_or(selected);
    let draw = ui.get_window_draw_list();
    for ((row_left, row_top), tabs) in &drawn_rows {
        for tab in tabs {
            let background = tab_background(tab.index == active_index, tab.hovered, palette);
            let rounding = tab_rounding.min(tab.width * 0.5 - 1.0).max(0.0);
            draw.add_rect(
                [tab.min[0], tab.min[1] + 1.0],
                [tab.max[0], tab.max[1] - 1.0],
                background,
            )
            .rounding(rounding)
            .flags(dear_app::imgui::DrawFlags::ROUND_TOP)
            .filled(true)
            .build();
            let label = labels[tab.index];
            let text_size = ui.calc_text_size(label);
            let text_pos = [
                tab.min[0] + (tab.width - text_size[0]) * 0.5,
                tab.min[1] + (row_height - text_size[1]) * 0.5,
            ];
            draw.with_clip_rect(tab.min, tab.max, || {
                draw.add_text(text_pos, palette.text, label);
            });
        }
        draw.add_rect(
            [*row_left, *row_top + row_height - 1.0],
            [*row_left + available_width, *row_top + row_height],
            palette.accent,
        )
        .filled(true)
        .build();
    }
    clicked
}

fn tab_background(active: bool, hovered: bool, palette: &Palette) -> [f32; 4] {
    if active {
        palette.accent
    } else if hovered {
        palette.view_hover
    } else {
        palette.panel
    }
}

fn wrap_tab_rows(natural_widths: &[f32], available_width: f32, tab_gap: f32) -> Vec<Vec<usize>> {
    let available_width = available_width.max(1.0);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut used_width = 0.0;
    for (index, width) in natural_widths.iter().enumerate() {
        let width = width.max(1.0);
        let gap = if row.is_empty() { 0.0 } else { tab_gap };
        if !row.is_empty() && used_width + gap + width > available_width + 0.5 {
            rows.push(std::mem::take(&mut row));
            used_width = 0.0;
        }
        row.push(index);
        used_width += if row.len() == 1 {
            width
        } else {
            tab_gap + width
        };
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

fn justified_tab_widths(natural_widths: &[f32], available_width: f32, tab_gap: f32) -> Vec<f32> {
    if natural_widths.is_empty() {
        return Vec::new();
    }
    let total_gap = tab_gap * natural_widths.len().saturating_sub(1) as f32;
    let available_width = (available_width.max(1.0) - total_gap).max(1.0);
    let total = natural_widths
        .iter()
        .map(|width| width.max(1.0))
        .sum::<f32>();
    let mut widths = natural_widths
        .iter()
        .map(|width| width.max(1.0) / total * available_width)
        .collect::<Vec<_>>();
    let used = widths.iter().sum::<f32>();
    if let Some(last) = widths.last_mut() {
        *last = (*last + available_width - used).max(1.0);
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context, MouseButton};

    const TAB_LABELS: [&str; 5] = [
        "File",
        "Attributes",
        "Statistics",
        "Distribution",
        "Coordinates",
    ];

    fn context(width: f32, height: f32) -> Context {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([width, height]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        context
    }

    #[test]
    fn selected_tab_color_takes_precedence_over_hover() {
        let palette = Settings::load().unwrap().palette;

        assert_eq!(tab_background(true, true, &palette), palette.accent);
        assert_eq!(tab_background(true, false, &palette), palette.accent);
        assert_eq!(tab_background(false, true, &palette), palette.view_hover);
    }

    #[test]
    fn tabs_wrap_when_natural_widths_exceed_the_panel() {
        assert_eq!(
            wrap_tab_rows(&[90.0, 90.0, 110.0, 110.0], 230.0, 6.0),
            vec![vec![0, 1], vec![2, 3]]
        );
    }

    #[test]
    fn tabs_stay_on_one_row_when_they_fit() {
        assert_eq!(
            wrap_tab_rows(&[90.0, 90.0, 110.0, 110.0], 500.0, 6.0),
            vec![vec![0, 1, 2, 3]]
        );
    }

    #[test]
    fn each_tab_gets_its_own_row_in_a_very_narrow_panel() {
        assert_eq!(
            wrap_tab_rows(&[90.0, 90.0, 110.0, 110.0], 80.0, 6.0),
            vec![vec![0], vec![1], vec![2], vec![3]]
        );
    }

    #[test]
    fn justified_widths_fill_the_panel_without_shrinking_labels() {
        let widths = justified_tab_widths(&[90.0, 110.0], 300.0, 6.0);
        assert!((widths.iter().sum::<f32>() + 6.0 - 300.0).abs() < 0.01);
        assert!(widths[0] >= 90.0);
        assert!(widths[1] >= 110.0);
    }

    #[test]
    fn tab_gap_can_force_a_wrap() {
        assert_eq!(
            wrap_tab_rows(&[100.0, 100.0], 205.0, 6.0),
            vec![vec![0], vec![1]]
        );
    }

    fn tab_block_height(width: f32) -> f32 {
        let palette = Settings::load().unwrap().palette;
        let mut context = context(width + 40.0, 400.0);
        let ui = context.frame();
        let mut height = 0.0;
        ui.window("Tabs smoke")
            .size([width, 360.0], Condition::Always)
            .build(|| {
                let start = ui.cursor_pos()[1];
                let _ = draw_tab_bar(&ui, "tabs", &TAB_LABELS, 1, &palette);
                height = ui.cursor_pos()[1] - start;
            });
        height
    }

    #[test]
    fn narrow_panel_draws_multiple_tab_rows() {
        let row_height = 22.0;
        assert!(tab_block_height(150.0) >= row_height * 2.0);
    }

    #[test]
    fn wide_panel_draws_a_single_tab_row() {
        let row_height = 22.0;
        assert!(tab_block_height(900.0) < row_height * 2.0);
    }

    #[test]
    fn clicking_a_tab_returns_the_selected_index() {
        struct Probe {
            origin: [f32; 2],
            row_height: f32,
            width: f32,
            clicked: Option<usize>,
        }
        let labels = ["File A", "File B"];
        let palette = Settings::load().unwrap().palette;
        let mut context = context(400.0, 300.0);
        let mut probe = Probe {
            origin: [0.0, 0.0],
            row_height: 0.0,
            width: 0.0,
            clicked: None,
        };
        let draw = |context: &mut Context, probe: &mut Probe| {
            let ui = context.frame();
            ui.window("Tab click")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 120.0], Condition::Always)
                .build(|| {
                    probe.origin = ui.cursor_screen_pos();
                    probe.row_height = ui.frame_height();
                    probe.width = ui.content_region_avail()[0];
                    probe.clicked = draw_tab_bar(&ui, "file_tabs", &labels, 0, &palette);
                });
            context.end_frame();
        };
        draw(&mut context, &mut probe);
        context.io_mut().add_mouse_pos_event([
            probe.origin[0] + probe.width * 0.75,
            probe.origin[1] + probe.row_height * 0.5,
        ]);
        draw(&mut context, &mut probe);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, &mut probe);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut context, &mut probe);
        assert_eq!(probe.clicked, Some(1));
    }
}
