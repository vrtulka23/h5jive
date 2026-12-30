use super::super::*;

pub(in crate::app) fn draw_unavailable_control(
    ui: &Ui,
    min: [f32; 2],
    max: [f32; 2],
    settings: &Settings,
) {
    let mut overlay = settings.palette.panel;
    overlay[3] = 1.0 - settings.view_disabled_opacity;
    ui.get_window_draw_list()
        .add_rect(min, max, overlay)
        .rounding(ui.clone_style().frame_rounding())
        .filled(true)
        .build();
}

pub(crate) fn draw_control_surface(
    draw: &DrawListMut<'_>,
    min: [f32; 2],
    max: [f32; 2],
    background: [f32; 4],
    border: [f32; 4],
    rounding: f32,
) {
    draw.add_rect(min, max, background)
        .rounding(rounding)
        .filled(true)
        .build();
    draw.add_rect(min, max, border).rounding(rounding).build();
}
