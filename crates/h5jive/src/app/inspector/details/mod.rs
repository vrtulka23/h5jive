use super::*;

mod attributes;
mod coordinates;
mod distribution;
mod file;
mod statistics;

const DETAILS_TAB_MIN_WIDTH: f32 = 58.0;
const DETAILS_TAB_HORIZONTAL_PADDING: f32 = 12.0;
const DETAILS_TAB_ROW_GAP: f32 = 2.0;
const DETAILS_TAB_CONTENT_GAP: f32 = 4.0;

impl App {
    pub(crate) fn draw_details_panel(&mut self, ui: &Ui, height: f32) {
        let origin = ui.cursor_screen_pos();
        let available = ui.content_region_avail();
        screenshots::record_region(
            "details",
            [
                origin[0],
                origin[1],
                origin[0] + available[0],
                origin[1] + height,
            ],
        );
        ui.child_window("selection_details")
            .size([0.0, height])
            .flags(WindowFlags::NO_SCROLLBAR)
            .build(ui, || {
                let _content_padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
                if self.dataset.details_default_pending {
                    self.dataset.details_tab = DetailsTab::default();
                    self.dataset.details_default_pending = false;
                }
                let palette = self.settings.palette.clone();
                if let Some(tab) = draw_wrapped_details_tabs(ui, self.dataset.details_tab, &palette)
                {
                    self.dataset.details_tab = tab;
                }
                ui.set_cursor_pos([
                    ui.cursor_pos_x(),
                    ui.cursor_pos_y() + DETAILS_TAB_CONTENT_GAP,
                ]);
                match self.dataset.details_tab {
                    DetailsTab::File => {
                        ui.child_window("file_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_file_tab(ui));
                    }
                    DetailsTab::Attributes => {
                        ui.child_window("attributes_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_attributes_tab(ui));
                    }
                    DetailsTab::Statistics => {
                        ui.child_window("statistics_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_statistics_tab(ui));
                    }
                    DetailsTab::Distribution => {
                        ui.child_window("distribution_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_distribution_tab(ui));
                    }
                    DetailsTab::Coordinates => {
                        ui.child_window("coordinates_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_coordinates_tab(ui));
                    }
                }
            });
    }
}

fn draw_wrapped_details_tabs(
    ui: &Ui,
    selected: DetailsTab,
    palette: &Palette,
) -> Option<DetailsTab> {
    let available_width = ui.content_region_avail()[0].max(1.0);
    let natural_widths = DetailsTab::ALL.map(|tab| {
        (ui.calc_text_size(tab.title())[0] + 2.0 * DETAILS_TAB_HORIZONTAL_PADDING)
            .max(DETAILS_TAB_MIN_WIDTH)
    });
    let tab_gap = ui.clone_style().item_inner_spacing()[0];
    let rows = wrap_tab_rows(&natural_widths, available_width, tab_gap);
    let row_height = ui.frame_height();
    let tab_rounding = ui.clone_style().tab_rounding();
    let spacing = ui.push_style_var(StyleVar::ItemSpacing([0.0, DETAILS_TAB_ROW_GAP]));
    let mut clicked = None;
    for row in rows {
        let mut row_left = 0.0;
        let mut row_top = 0.0;
        let row_natural = row
            .iter()
            .map(|&index| natural_widths[index])
            .collect::<Vec<_>>();
        let widths = justified_tab_widths(&row_natural, available_width, tab_gap);
        for (position, (&index, width)) in row.iter().zip(widths).enumerate() {
            if position > 0 {
                ui.same_line_with_spacing(0.0, tab_gap);
            }
            let tab = DetailsTab::ALL[index];
            let hit = ui.invisible_button(
                format!("##details_tab_{index}"),
                [width.max(1.0), row_height],
            );
            let hovered = ui.is_item_hovered();
            let min = ui.item_rect_min();
            let max = ui.item_rect_max();
            if position == 0 {
                row_left = min[0];
                row_top = min[1];
            }
            let active = tab == selected;
            let background = details_tab_background(active, hovered, palette);
            let rounding = tab_rounding.min(width * 0.5 - 1.0).max(0.0);
            let draw = ui.get_window_draw_list();
            draw.add_rect([min[0], min[1] + 1.0], [max[0], max[1] - 1.0], background)
                .rounding(rounding)
                .flags(dear_app::imgui::DrawFlags::ROUND_TOP)
                .filled(true)
                .build();
            let label = tab.title();
            let text_size = ui.calc_text_size(label);
            let text_pos = [
                min[0] + (width - text_size[0]) * 0.5,
                min[1] + (row_height - text_size[1]) * 0.5,
            ];
            let foreground = palette.text;
            draw.with_clip_rect(min, max, || {
                draw.add_text(text_pos, foreground, label);
            });
            if hit {
                clicked = Some(tab);
            }
        }
        ui.get_window_draw_list()
            .add_rect(
                [row_left, row_top + row_height - 1.0],
                [row_left + available_width, row_top + row_height],
                palette.accent,
            )
            .filled(true)
            .build();
    }
    drop(spacing);
    clicked
}

fn details_tab_background(active: bool, hovered: bool, palette: &Palette) -> [f32; 4] {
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
    use dear_app::imgui::{Condition, Context};

    #[test]
    fn file_tab_is_the_default_and_first_tab() {
        assert_eq!(DetailsTab::default(), DetailsTab::File);
        assert_eq!(DetailsTab::ALL.first(), Some(&DetailsTab::File));
    }

    #[test]
    fn selected_tab_color_takes_precedence_over_hover() {
        let palette = Settings::load().unwrap().palette;

        assert_eq!(details_tab_background(true, true, &palette), palette.accent);
        assert_eq!(
            details_tab_background(true, false, &palette),
            palette.accent
        );
        assert_eq!(
            details_tab_background(false, true, &palette),
            palette.view_hover
        );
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
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([width + 40.0, 400.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        let mut height = 0.0;
        ui.window("Details tabs smoke")
            .size([width, 360.0], Condition::Always)
            .build(|| {
                let start = ui.cursor_pos()[1];
                let _ = draw_wrapped_details_tabs(ui, DetailsTab::Attributes, &palette);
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
}
