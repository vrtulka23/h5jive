use super::super::*;

pub(crate) fn continuous_color(
    fraction: f32,
    preset: ColormapPreset,
    palette: &Palette,
) -> [f32; 4] {
    preset.sample(fraction, palette)
}
