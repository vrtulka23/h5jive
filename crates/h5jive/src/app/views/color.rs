use super::super::*;

pub(crate) fn continuous_color(
    fraction: f32,
    preset: ColormapPreset,
    palette: &Palette,
) -> [f32; 4] {
    preset.sample(fraction, palette)
}

/// Register the same sampled data map for inspector and plugin heatmaps.
pub(crate) fn registered_data_colormap(
    settings: &Settings,
    context: &PlotContext,
) -> dear_implot::ColormapIndex {
    let colors = settings.data_colormap().table(&settings.palette, 256);
    let signature = colors
        .iter()
        .flatten()
        .fold(0xcbf29ce484222325_u64, |hash, channel| {
            (hash ^ u64::from(channel.to_bits())).wrapping_mul(0x100000001b3)
        });
    let name = format!(
        "h5jive_data_{}_{signature:016x}",
        settings.data_colormap().key()
    );
    context
        .colormap_index_by_name(&name)
        .unwrap_or_else(|| context.add_colormap(&name, &colors, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heatmap_colormap_registration_tracks_data_profiles_and_ignores_gui_colors() {
        let context = dear_app::imgui::Context::create();
        let plots = PlotContext::create(&context);
        let mut settings = Settings::load().unwrap();
        let original = registered_data_colormap(&settings, &plots);
        settings.palette.accent = [1.0, 0.0, 0.0, 1.0];
        settings.palette.heatmap_low = [0.0; 4];
        assert_eq!(registered_data_colormap(&settings, &plots), original);
        settings.active_data_colors =
            (settings.active_data_colors + 1) % settings.data_color_profiles.len();
        assert_ne!(registered_data_colormap(&settings, &plots), original);
    }
}
