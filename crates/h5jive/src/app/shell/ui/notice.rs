use super::super::*;

fn bring_notice_to_display_front() {
    let window = unsafe { dear_app::imgui::sys::igGetCurrentWindow() };
    if !window.is_null() {
        unsafe { dear_app::imgui::sys::igBringWindowToDisplayFront(window) };
    }
}

fn modal_popup_open() -> bool {
    !unsafe { dear_app::imgui::sys::igGetTopMostPopupModal() }.is_null()
}

fn wrap_notice_text(ui: &Ui, text: &str, max_width: f32) -> Vec<String> {
    fn push_word(ui: &Ui, lines: &mut Vec<String>, line: &mut String, word: &str, max_width: f32) {
        if line.is_empty() {
            if ui.calc_text_size(word)[0] <= max_width {
                line.push_str(word);
                return;
            }
        } else {
            let candidate = format!("{line} {word}");
            if ui.calc_text_size(&candidate)[0] <= max_width {
                *line = candidate;
                return;
            }
            lines.push(std::mem::take(line));
        }
        for character in word.chars() {
            let mut candidate = line.clone();
            candidate.push(character);
            if !line.is_empty() && ui.calc_text_size(&candidate)[0] > max_width {
                lines.push(std::mem::take(line));
            }
            line.push(character);
        }
    }

    let max_width = max_width.max(1.0);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            push_word(ui, &mut lines, &mut line, word, max_width);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn draw_notice_spinner(ui: &Ui, draw: &DrawListMut<'_>, center: [f32; 2], palette: &Palette) {
    let rotation = ui.time() as f32 * 4.0;
    for index in 0..10 {
        let angle = rotation + index as f32 * std::f32::consts::TAU / 10.0;
        let direction = [angle.cos(), angle.sin()];
        let alpha = 0.25 + 0.75 * (index as f32 + 1.0) / 10.0;
        let color = [
            palette.accent[0],
            palette.accent[1],
            palette.accent[2],
            alpha,
        ];
        draw.add_line(
            [
                center[0] + direction[0] * 4.0,
                center[1] + direction[1] * 4.0,
            ],
            [
                center[0] + direction[0] * 7.0,
                center[1] + direction[1] * 7.0,
            ],
            color,
        )
        .thickness(2.0)
        .build();
    }
}

fn draw_notice_success_mark(draw: &DrawListMut<'_>, center: [f32; 2], color: [f32; 4]) {
    draw.add_line(
        [center[0] - 5.0, center[1]],
        [center[0] - 1.0, center[1] + 4.0],
        color,
    )
    .thickness(2.0)
    .build();
    draw.add_line(
        [center[0] - 1.0, center[1] + 4.0],
        [center[0] + 6.0, center[1] - 4.0],
        color,
    )
    .thickness(2.0)
    .build();
}

pub(crate) fn draw_notice_bubble(
    ui: &Ui,
    id: &str,
    center_x: f32,
    top: f32,
    label: &str,
    kind: NoticeKind,
    closable: bool,
    palette: &Palette,
    max_width: f32,
) -> (f32, bool) {
    let display = &NOTICE_DISPLAY;
    let padding_x = display.padding_x;
    let padding_y = display.padding_y;
    let icon_width = display.icon_width;
    let line_gap = display.line_gap;
    let close_size = display.close_size;
    let close_gap = display.close_gap;
    let rounding = display.rounding;

    let color = match kind {
        NoticeKind::Loading | NoticeKind::Info => palette.notice_info,
        NoticeKind::Success => palette.notice_success,
        NoticeKind::Warning => palette.notice_warning,
        NoticeKind::Error => palette.notice_error,
    };
    let icon = match kind {
        NoticeKind::Loading | NoticeKind::Success => "",
        NoticeKind::Info => "i",
        NoticeKind::Warning | NoticeKind::Error => "!",
    };
    let close_width = if closable {
        close_size + close_gap
    } else {
        0.0
    };
    let text_width = (max_width - 2.0 * padding_x - icon_width - close_width).max(1.0);
    let lines = wrap_notice_text(ui, label, text_width);
    let line_height = ui.text_line_height();
    let text_height =
        lines.len() as f32 * line_height + lines.len().saturating_sub(1) as f32 * line_gap;
    let height = text_height + 2.0 * padding_y;
    let content_width = lines
        .iter()
        .map(|line| ui.calc_text_size(line)[0])
        .fold(0.0, f32::max);
    let width = (content_width + icon_width + close_width + 2.0 * padding_x)
        .max(display.min_width)
        .min(max_width);
    let min = [center_x - width * 0.5, top];
    let max = [min[0] + width, top + height];
    let mut flags = WindowFlags::NO_TITLE_BAR
        | WindowFlags::NO_RESIZE
        | WindowFlags::NO_MOVE
        | WindowFlags::NO_SCROLLBAR
        | WindowFlags::NO_SCROLL_WITH_MOUSE
        | WindowFlags::NO_COLLAPSE
        | WindowFlags::NO_BACKGROUND
        | WindowFlags::NO_SAVED_SETTINGS
        | WindowFlags::NO_FOCUS_ON_APPEARING
        | WindowFlags::NO_NAV;
    if !closable {
        flags |= WindowFlags::NO_INPUTS;
    }

    let mut dismissed = false;
    ui.window(format!("##notice_bubble_{id}"))
        .position(min, Condition::Always)
        .size([width, height], Condition::Always)
        .flags(flags)
        .build(|| {
            bring_notice_to_display_front();
            let draw = ui.get_foreground_draw_list();
            draw.add_rect(min, max, palette.panel)
                .rounding(rounding)
                .filled(true)
                .build();
            draw.add_rect(min, max, color)
                .rounding(rounding)
                .thickness(1.5)
                .build();
            let icon_center = [min[0] + padding_x + icon_width * 0.5, min[1] + height * 0.5];
            match kind {
                NoticeKind::Loading => draw_notice_spinner(ui, &draw, icon_center, palette),
                NoticeKind::Success => draw_notice_success_mark(&draw, icon_center, color),
                NoticeKind::Info | NoticeKind::Warning | NoticeKind::Error => {
                    let icon_size = ui.calc_text_size(icon);
                    draw.add_text(
                        [min[0] + padding_x, min[1] + (height - icon_size[1]) * 0.5],
                        color,
                        icon,
                    );
                }
            }
            let mut y = min[1] + padding_y;
            for line in lines {
                draw.add_text([min[0] + padding_x + icon_width, y], palette.text, line);
                y += line_height + line_gap;
            }
            if closable {
                let close_min = [
                    max[0] - padding_x - close_size,
                    min[1] + (height - close_size) * 0.5,
                ];
                let close_max = [close_min[0] + close_size, close_min[1] + close_size];
                let mouse = ui.io().mouse_pos();
                let pointer_over_close = mouse[0] >= close_min[0]
                    && mouse[0] <= close_max[0]
                    && mouse[1] >= close_min[1]
                    && mouse[1] <= close_max[1];
                let modal_open = modal_popup_open();
                let window_hovered = ui.is_window_hovered();
                ui.set_cursor_screen_pos(close_min);
                let close_clicked = ui.invisible_button("##notice_close", [close_size, close_size]);
                let hovered =
                    pointer_over_close && (ui.is_item_hovered() || (modal_open && !window_hovered));
                dismissed = close_clicked
                    || (modal_open
                        && pointer_over_close
                        && ui.is_mouse_released(dear_app::imgui::MouseButton::Left)
                        && !window_hovered);
                if hovered {
                    ui.set_mouse_cursor(Some(MouseCursor::Hand));
                }
                let close_text_size = ui.calc_text_size("x");
                draw.add_text(
                    [
                        close_min[0] + (close_size - close_text_size[0]) * 0.5,
                        close_min[1] + (close_size - close_text_size[1]) * 0.5,
                    ],
                    if hovered { palette.text } else { palette.muted },
                    "x",
                );
            }
        });
    (height, dismissed)
}
