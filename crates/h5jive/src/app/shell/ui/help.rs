use super::super::*;

/// Draw a non-interactive circled `?` hint for static content that needs a
/// brief explanation. Returns whether the hint was rendered.
pub(crate) fn tutorial_hint(ui: &Ui, palette: &Palette, tutorial_tips: bool, text: &str) -> bool {
    if !tutorial_tips {
        return false;
    }
    let diameter = ui.text_line_height().clamp(16.0, 18.0);
    ui.dummy([diameter; 2]);
    let hovered = ui.is_item_hovered();
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let color = if hovered {
        palette.accent
    } else {
        palette.muted
    };
    let draw = ui.get_window_draw_list();
    draw.add_circle(center, diameter * 0.42, color)
        .thickness(1.2)
        .build();
    let text_size = ui.calc_text_size("?");
    draw.add_text(
        [
            center[0] - text_size[0] * 0.5,
            center[1] - text_size[1] * 0.5,
        ],
        color,
        "?",
    );
    item_plain_tip(ui, text);
    true
}

/// Draw a help-popup topic title in the palette accent color.
pub(crate) fn help_title(ui: &Ui, palette: &Palette, text: &str) {
    section_title(ui, palette, text);
}

/// Draw a help-popup section heading in the palette accent color.
pub(crate) fn help_heading(ui: &Ui, palette: &Palette, text: &str) {
    section_heading(ui, palette, text);
}

/// Draw wrapped explanatory help text with secondary emphasis.
pub(crate) fn help_paragraph(ui: &Ui, palette: &Palette, text: &str) {
    muted_paragraph(ui, palette, text);
}

/// Draw a framed, copy-ready code example for help popups.
pub(crate) fn help_code_block(ui: &Ui, palette: &Palette, id: &str, code: &str) {
    ui.spacing();
    let background = mix_color(palette.panel, palette.background, 0.4);
    let _background = ui.push_style_color(StyleColor::ChildBg, background);
    let _border = ui.push_style_color(StyleColor::Border, palette.border);
    let _padding = ui.push_style_var(StyleVar::WindowPadding(CODE_BLOCK_PADDING));
    let _rounding = ui.push_style_var(StyleVar::ChildRounding(4.0));
    let _border_size = ui.push_style_var(StyleVar::ChildBorderSize(1.0));
    let height = code.lines().count() as f32 * ui.text_line_height()
        + CODE_BLOCK_PADDING[1] * 2.0
        + CONTROL_INLINE_GAP;
    ui.child_window(id)
        .size([0.0, height])
        .child_flags(ChildFlags::BORDERS | ChildFlags::ALWAYS_USE_WINDOW_PADDING)
        .build(ui, || {
            ui.text(code);
        });
    ui.spacing();
}

/// Draw a themed external link in a help popup.
pub(crate) fn help_link(ui: &Ui, palette: &Palette, label: &str, url: &str) {
    let _link = ui.push_style_color(StyleColor::TextLink, palette.accent);
    ui.text_link_open_url(label, url);
}
