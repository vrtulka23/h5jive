use super::super::*;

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
