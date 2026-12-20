use super::super::*;

pub(crate) fn draw_splitter(
    ui: &Ui,
    id: &str,
    size: [f32; 2],
    vertical: bool,
    palette: &Palette,
) -> f32 {
    ui.invisible_button(id, size);
    let active = ui.is_item_active();
    let highlighted = active || ui.is_item_hovered();
    if highlighted {
        ui.set_mouse_cursor(Some(if vertical {
            MouseCursor::ResizeEW
        } else {
            MouseCursor::ResizeNS
        }));
    }
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let color = if highlighted {
        palette.splitter_active
    } else {
        palette.splitter_idle
    };
    let draw = ui.get_window_draw_list();
    if vertical {
        let x = (min[0] + max[0]) * 0.5;
        draw_vertical_divider(&draw, x, min[1], max[1], color);
    } else {
        let y = (min[1] + max[1]) * 0.5;
        draw.add_line([min[0], y], [max[0], y], color)
            .thickness(2.0)
            .build();
    }
    if active {
        ui.io().mouse_delta()[if vertical { 0 } else { 1 }]
    } else {
        0.0
    }
}

pub(crate) fn draw_vertical_divider(
    draw: &DrawListMut<'_>,
    x: f32,
    min_y: f32,
    max_y: f32,
    color: [f32; 4],
) {
    draw.add_line([x, min_y], [x, max_y], color)
        .thickness(2.0)
        .build();
}
