//! Searchable numeric dataset selection shared by plugins.
use super::*;

const COMBO_MIN_WIDTH: f32 = 120.0;
const COMBO_MAX_VISIBLE_ROWS: usize = 20;
const POPUP_ITEM_SPACING: [f32; 2] = [6.0, 4.0];

fn popup_width_for_text(ui: &Ui, longest: f32) -> f32 {
    let style = ui.clone_style();
    let chrome = style.frame_padding()[0] * 2.0 + style.scrollbar_size();
    let available = (ui.content_region_avail()[0] - style.window_padding()[0] * 2.0).max(1.0);
    (longest + chrome).max(COMBO_MIN_WIDTH).min(available)
}

fn max_label_width<'a>(ui: &Ui, labels: impl IntoIterator<Item = &'a str>) -> f32 {
    labels
        .into_iter()
        .map(|label| ui.calc_text_size(label)[0])
        .fold(0.0, f32::max)
}

fn dataset_choice_width(ui: &Ui, choices: &[&DatasetChoice]) -> f32 {
    let mut label = String::new();
    let longest = choices
        .iter()
        .map(|choice| {
            choice.write_label(&mut label);
            ui.calc_text_size(&label)[0]
        })
        .fold(0.0, f32::max);
    popup_width_for_text(ui, longest)
}

fn draw_choice_trigger(ui: &Ui, id: &str, preview: &str) -> ([f32; 2], [f32; 2], bool) {
    let width = ui.content_region_avail()[0].max(1.0);
    let height = ui.frame_height();
    let frame_bg = ui.style_color(StyleColor::FrameBg);
    let frame_hovered = ui.style_color(StyleColor::FrameBgHovered);
    let frame_active = ui.style_color(StyleColor::FrameBgActive);
    let _button = ui.push_style_color(StyleColor::Button, frame_bg);
    let _hovered = ui.push_style_color(StyleColor::ButtonHovered, frame_hovered);
    let _active = ui.push_style_color(StyleColor::ButtonActive, frame_active);
    let clicked = ui
        .button_config(format!("###{id}"))
        .size([width, height])
        .build();
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let style = ui.clone_style();
    let text_left = min[0] + style.frame_padding()[0];
    let text_y = min[1] + (height - ui.text_line_height()) * 0.5;
    let arrow_x = max[0] - style.frame_padding()[0] - 6.0;
    let arrow_y = (min[1] + max[1]) * 0.5;
    let draw = ui.get_window_draw_list();
    draw.with_clip_rect([text_left, min[1]], [arrow_x - 8.0, max[1]], || {
        draw.add_text(
            [text_left, text_y],
            ui.style_color(StyleColor::Text),
            preview,
        );
    });
    draw.add_triangle(
        [arrow_x - 4.0, arrow_y - 2.0],
        [arrow_x + 4.0, arrow_y - 2.0],
        [arrow_x, arrow_y + 2.5],
        ui.style_color(StyleColor::Text),
    )
    .filled(true)
    .build();
    (min, max, clicked)
}

fn popup_list_height(ui: &Ui, rows: usize) -> f32 {
    let row_height = ui.text_line_height() + POPUP_ITEM_SPACING[1];
    row_height * rows.clamp(1, COMBO_MAX_VISIBLE_ROWS) as f32
}

fn place_choice_popup(
    ui: &Ui,
    trigger_min: [f32; 2],
    trigger_max: [f32; 2],
    body_width: f32,
    estimated_height: f32,
) {
    let style = ui.clone_style();
    let display = ui.io().display_size();
    let popup_width = body_width + style.window_padding()[0] * 2.0;
    let x = trigger_min[0]
        .min((display[0] - popup_width).max(0.0))
        .max(0.0);
    let below = trigger_max[1] + style.item_spacing()[1];
    let y = if below + estimated_height <= display[1] {
        below
    } else {
        (trigger_min[1] - estimated_height - style.item_spacing()[1]).max(0.0)
    };
    ui.set_window_pos([x, y]);
}

fn draw_choice_list<T, F>(
    ui: &Ui,
    id: &str,
    body_width: f32,
    rows: usize,
    mut draw_row: F,
) -> Option<T>
where
    F: FnMut(usize, &Ui) -> Option<T>,
{
    if rows == 0 {
        return None;
    }
    let popup_bg = ui.style_color(StyleColor::PopupBg);
    let selected_bg = ui.style_color(StyleColor::FrameBgActive);
    let _child_bg = ui.push_style_color(StyleColor::ChildBg, popup_bg);
    let _scrollbar_bg = ui.push_style_color(StyleColor::ScrollbarBg, popup_bg);
    let _selected = ui.push_style_color(StyleColor::Header, selected_bg);
    let _spacing = ui.push_style_var(StyleVar::ItemSpacing(POPUP_ITEM_SPACING));
    let mut picked = None;
    let height = popup_list_height(ui, rows);
    ui.child_window(format!("##{id}_list"))
        .size([body_width, height])
        .build(ui, || {
            let mut clipper = ListClipper::new(rows).begin(ui);
            while clipper.step() {
                for index in clipper.display_start()..clipper.display_end() {
                    if picked.is_none() {
                        picked = draw_row(index, ui);
                    }
                }
            }
        });
    picked
}

/// Compact text combo used by plugin dataset and source selectors.
pub(super) fn fit_combo(ui: &Ui, label: &str, current: &mut usize, items: &[&str]) -> bool {
    let preview = items.get(*current).copied().unwrap_or("");
    let body_width = popup_width_for_text(ui, max_label_width(ui, items.iter().copied()));
    let popup_id = format!("fit_combo_popup{label}");
    let (trigger_min, trigger_max, open) =
        draw_choice_trigger(ui, &format!("fit_combo_trigger{label}"), preview);
    if open {
        ui.open_popup(&popup_id);
    }
    let mut changed = false;
    if let Some(_popup) = ui.begin_popup_with_flags(
        &popup_id,
        WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE,
    ) {
        place_choice_popup(
            ui,
            trigger_min,
            trigger_max,
            body_width,
            popup_list_height(ui, items.len()) + ui.clone_style().window_padding()[1] * 2.0,
        );
        if let Some(index) =
            draw_choice_list(ui, &popup_id, body_width, items.len(), |index, ui| {
                ui.selectable_config(items[index])
                    .selected(*current == index)
                    .build()
                    .then_some(index)
            })
        {
            *current = index;
            changed = true;
        }
    }
    changed
}

pub(super) fn dataset_choice_picker(
    ui: &Ui,
    id: &str,
    title: &str,
    choices: &[&DatasetChoice],
    selected: Option<&DatasetChoice>,
    search: &mut String,
    tutorial_tips: bool,
) -> Option<DatasetChoice> {
    ui.text(title);
    let preview = selected.map_or_else(|| "Select a dataset".to_owned(), DatasetChoice::label);
    let body_width = dataset_choice_width(ui, choices);
    let popup_id = format!("dataset_select_popup_{id}");
    let (trigger_min, trigger_max, open) = draw_choice_trigger(ui, id, &preview);
    item_tip(
        ui,
        tutorial_tips,
        &preview,
        "Choose a numeric dataset from file A or B.",
    );
    if open {
        ui.open_popup(&popup_id);
    }
    let mut picked = None;
    if let Some(_popup) = ui.begin_popup_with_flags(
        &popup_id,
        WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE,
    ) {
        let _spacing = ui.push_style_var(StyleVar::ItemSpacing(POPUP_ITEM_SPACING));
        let style = ui.clone_style();
        let header_height = ui.frame_height() + ui.text_line_height() + POPUP_ITEM_SPACING[1] * 2.0;
        place_choice_popup(
            ui,
            trigger_min,
            trigger_max,
            body_width,
            popup_list_height(ui, choices.len()) + header_height + style.window_padding()[1] * 2.0,
        );
        ui.set_next_item_width(body_width);
        ui.input_text(format!("##search_{id}"), search)
            .hint("Search paths...")
            .build();
        let query = search.trim().to_lowercase();
        let visible = choices
            .iter()
            .filter(|choice| {
                query.is_empty()
                    || choice.path.to_lowercase().contains(&query)
                    || (if choice.file == 0 { "a" } else { "b" }).contains(&query)
            })
            .copied()
            .collect::<Vec<_>>();
        ui.text_disabled(format!("{} matching datasets", visible.len()));
        if visible.is_empty() {
            ui.text_disabled("No datasets match this search.");
        } else {
            picked = draw_choice_list(ui, &popup_id, body_width, visible.len(), |index, ui| {
                let choice = visible[index];
                let clicked = ui
                    .selectable_config(format!("{}###{id}_{index}", choice.label()))
                    .selected(selected == Some(choice))
                    .build();
                if ui.is_item_hovered() {
                    item_plain_tip(ui, &choice.label());
                }
                clicked.then(|| choice.clone())
            });
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context, MouseButton};

    #[test]
    fn popup_width_fits_the_longest_label_without_exceeding_the_panel() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        let measured = std::cell::Cell::new((0.0, 0.0, 0.0, 0.0));
        ui.window("combo width")
            .position([0.0, 0.0], Condition::Always)
            .size([400.0, 200.0], Condition::Always)
            .build(|| {
                let available = ui.content_region_avail()[0];
                let short = popup_width_for_text(&ui, max_label_width(&ui, ["short"]));
                let long = popup_width_for_text(
                    &ui,
                    max_label_width(&ui, ["a much longer dataset label"]),
                );
                let oversized = "x".repeat(2000);
                let capped = popup_width_for_text(&ui, max_label_width(&ui, [oversized.as_str()]));
                measured.set((short, long, capped, available));
            });
        let (short, long, capped, available) = measured.get();
        assert!(short < long, "{short} should be narrower than {long}");
        assert!(long <= available, "{long} should fit inside {available}");
        assert!(
            capped < available,
            "{capped} should stay inside {available}"
        );
        context.end_frame();
    }

    #[test]
    fn popup_width_follows_the_longest_option_not_the_select_trigger() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let items = ["short", "a much longer dataset label"];
        let mut trigger_center = [0.0, 0.0];
        let mut trigger_width = 0.0;
        let mut expected_popup_width = 0.0;
        let mut popup_widths = Vec::new();
        let draw = |context: &mut Context,
                    trigger_center: &mut [f32; 2],
                    trigger_width: &mut f32,
                    expected_popup_width: &mut f32,
                    popup_widths: &mut Vec<f32>| {
            let ui = context.frame();
            ui.window("choice popup width")
                .position([0.0, 0.0], Condition::Always)
                .size([400.0, 220.0], Condition::Always)
                .build(|| {
                    let body_width =
                        popup_width_for_text(&ui, max_label_width(&ui, items.iter().copied()));
                    let (min, max, open) = draw_choice_trigger(&ui, "choice_test", "short");
                    *trigger_center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
                    *trigger_width = max[0] - min[0];
                    *expected_popup_width = body_width + ui.clone_style().window_padding()[0] * 2.0;
                    if open {
                        ui.open_popup("choice_test_popup");
                    }
                    if let Some(_popup) = ui.begin_popup_with_flags(
                        "choice_test_popup",
                        WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE,
                    ) {
                        place_choice_popup(
                            &ui,
                            min,
                            max,
                            body_width,
                            popup_list_height(&ui, items.len())
                                + ui.clone_style().window_padding()[1] * 2.0,
                        );
                        popup_widths.push(ui.window_size()[0]);
                        draw_choice_list(
                            &ui,
                            "choice_test",
                            body_width,
                            items.len(),
                            |index, ui| {
                                ui.selectable(items[index]);
                                None::<()>
                            },
                        );
                    }
                });
            context.end_frame();
        };
        draw(
            &mut context,
            &mut trigger_center,
            &mut trigger_width,
            &mut expected_popup_width,
            &mut popup_widths,
        );
        context.io_mut().add_mouse_pos_event(trigger_center);
        draw(
            &mut context,
            &mut trigger_center,
            &mut trigger_width,
            &mut expected_popup_width,
            &mut popup_widths,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(
            &mut context,
            &mut trigger_center,
            &mut trigger_width,
            &mut expected_popup_width,
            &mut popup_widths,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        for _ in 0..3 {
            draw(
                &mut context,
                &mut trigger_center,
                &mut trigger_width,
                &mut expected_popup_width,
                &mut popup_widths,
            );
        }
        let popup_width = *popup_widths.last().expect("popup should open");
        assert!(
            popup_width < trigger_width,
            "popup {popup_width} should stay narrower than trigger {trigger_width}"
        );
        assert!(
            (popup_width - expected_popup_width).abs() < 1.0,
            "popup {popup_width} should fit its content width {expected_popup_width}"
        );
    }
}
