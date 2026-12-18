use super::super::*;

pub(crate) fn detail_row(ui: &Ui, name: &str, value: impl AsRef<str>) {
    ui.table_next_row();
    ui.table_next_column();
    ui.text_wrapped(name);
    ui.table_next_column();
    ui.text_wrapped(value);
}

pub(crate) fn detail_row_special(
    ui: &Ui,
    name: &str,
    special: SpecialValue,
    count: u128,
    total: u128,
    decimals: usize,
    palette: &Palette,
) {
    let value = format_count_percentage(count, total, decimals);
    detail_row_tinted(ui, name, &value, special.color(palette));
}

pub(crate) fn format_count_percentage(count: u128, total: u128, decimals: usize) -> String {
    let percent = if total == 0 {
        0.0
    } else {
        100.0 * count as f64 / total as f64
    };
    format!("{count} ({percent:.decimals$}%)")
}

pub(crate) fn detail_row_tinted(ui: &Ui, name: &str, value: &str, color: [f32; 4]) {
    ui.table_next_row();
    ui.table_next_column();
    let _color = ui.push_style_color(StyleColor::Text, color);
    ui.text_wrapped(name);
    ui.table_next_column();
    ui.text_wrapped(value);
}

pub(crate) fn table_extent_with_row_height(
    ui: &Ui,
    content_width: f32,
    rows: usize,
    padding: f32,
    row_height: f32,
) -> ([f32; 2], bool) {
    let available = ui.content_region_avail();
    let vertical_padding = ui.clone_style().cell_padding()[1];
    let content_height = ui.frame_height() + rows as f32 * row_height + 2.0 * vertical_padding;
    let scroll = content_width + 8.0 > available[0] || content_height + 8.0 > available[1];
    if scroll {
        let scrollbar_space = padding;
        (
            [
                (content_width + scrollbar_space).min(available[0]).max(1.0),
                (content_height + scrollbar_space)
                    .min(available[1])
                    .max(1.0),
            ],
            true,
        )
    } else {
        ([0.0, 0.0], false)
    }
}
