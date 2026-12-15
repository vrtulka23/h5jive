use super::super::super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_heatmap_legend(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    size: [f32; 2],
    value_label: &str,
    value_units: Option<&str>,
    state: &mut ColorbarState,
    resolved: &mut ResolvedColorRange,
    logarithmic: &mut bool,
    pending: bool,
    preset: ColormapPreset,
    palette: &Palette,
    decimals: usize,
    tutorial_tips: bool,
    show_toggle: bool,
    drag_enabled: bool,
) -> bool {
    draw_colorbar(
        ui,
        id,
        origin,
        size,
        0.0,
        value_label,
        value_units,
        state,
        resolved,
        logarithmic,
        pending,
        preset,
        palette,
        decimals,
        tutorial_tips,
        show_toggle,
        drag_enabled,
    )
}
