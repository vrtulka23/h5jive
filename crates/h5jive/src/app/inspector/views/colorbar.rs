use super::super::*;
use dear_app::imgui::{MouseButton, PopupOpenFlags};

const LIMITS_POPUP: &str = "colorbar_limits_popup";
const LIMITS_POPUP_WIDTH: f32 = 196.0;
const RANGE_POPUP: &str = "colorbar_range_popup";
const RANGE_POPUP_WIDTH: f32 = 140.0;
const COLORBAR_CONTROL_GAP: f32 = PLOT_CONTROL_GAP * 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ColorRangeMode {
    Auto,
    Quartile,
    Custom { min: f64, max: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorbarHandle {
    Lower,
    Upper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorbarLimitField {
    Min,
    Max,
}

#[derive(Clone, Copy, Debug)]
struct ColorbarDrag {
    handle: ColorbarHandle,
    domain: (f64, f64),
    start_mouse_y: f32,
    moved: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct QuantileRanges {
    pub(in crate::app) quartiles: Option<(f64, f64)>,
    pub(in crate::app) percentiles: Option<(f64, f64)>,
}

impl QuantileRanges {
    pub(crate) fn for_quartile_preference(
        self,
        preference: QuartileRangePreference,
    ) -> Option<(f64, f64)> {
        match preference {
            QuartileRangePreference::Quartiles => self.quartiles,
            QuartileRangePreference::Percentiles2To98 => self.percentiles,
        }
    }

    pub(crate) fn for_preferred_range(self, preference: PreferredColorRange) -> Option<(f64, f64)> {
        match preference {
            PreferredColorRange::Full => None,
            PreferredColorRange::Percentiles2To98 => self.percentiles,
            PreferredColorRange::Quartiles => self.quartiles,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResolvedColorRange {
    pub(in crate::app) range: Option<(f64, f64)>,
    pub(super) fixed: bool,
    pub(super) auto_range: Option<(f64, f64)>,
    quantile_ranges: QuantileRanges,
    mode: ColorRangeMode,
    pub(super) preferred_range: PreferredColorRange,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ColorbarInteraction {
    pub(crate) range_changed: bool,
    pub(crate) preferred_range: Option<PreferredColorRange>,
}

#[derive(Clone, Debug)]
struct ColorbarLimitsEditor {
    min: String,
    max: String,
    error: Option<String>,
    anchor_min: [f32; 2],
    anchor_max: [f32; 2],
    focus: Option<ColorbarLimitField>,
}

impl ColorbarLimitsEditor {
    fn new(
        range: (f64, f64),
        anchor_min: [f32; 2],
        anchor_max: [f32; 2],
        focus: ColorbarLimitField,
    ) -> Self {
        Self {
            min: format_editable_limit(range.0),
            max: format_editable_limit(range.1),
            error: None,
            anchor_min,
            anchor_max,
            focus: Some(focus),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct ColorbarState {
    mode_override: Option<ColorRangeMode>,
    drag: Option<ColorbarDrag>,
    limits_editor: Option<ColorbarLimitsEditor>,
}

impl ColorbarState {
    pub(super) fn selected_mode(&self, settings: &Settings) -> ColorRangeMode {
        self.mode_override
            .unwrap_or(match settings.heatmap_range_preference {
                ColorRangePreference::Auto => ColorRangeMode::Auto,
                ColorRangePreference::Quartile => ColorRangeMode::Quartile,
                ColorRangePreference::Fixed => ColorRangeMode::Custom {
                    min: settings.heatmap_value_min,
                    max: settings.heatmap_value_max,
                },
            })
    }

    pub(in crate::app) fn resolve(
        &self,
        settings: &Settings,
        auto_range: Option<(f64, f64)>,
        quantile_ranges: QuantileRanges,
        logarithmic: bool,
    ) -> ResolvedColorRange {
        let auto_range = sanitize_color_range(auto_range, logarithmic);
        let quartile_range = usable_color_range(
            quantile_ranges.for_quartile_preference(settings.heatmap_quartile_preference),
            logarithmic,
        );
        let mode = self.selected_mode(settings);
        let (range, fixed) = match mode {
            ColorRangeMode::Auto => (auto_range, false),
            ColorRangeMode::Quartile => match quartile_range {
                Some(range) => (Some(range), true),
                None => (auto_range, false),
            },
            ColorRangeMode::Custom { min, max } => {
                (sanitize_color_range(Some((min, max)), logarithmic), true)
            }
        };
        ResolvedColorRange {
            range,
            fixed,
            auto_range,
            quantile_ranges,
            mode,
            preferred_range: settings.colorbar_preferred_range(),
        }
    }

    #[cfg(test)]
    pub(crate) fn is_auto(&self, settings: &Settings) -> bool {
        matches!(self.selected_mode(settings), ColorRangeMode::Auto)
    }

    pub(crate) fn wants_quartiles(&self, settings: &Settings) -> bool {
        matches!(self.selected_mode(settings), ColorRangeMode::Quartile)
    }

    pub(crate) fn needs_auto_range(
        &self,
        settings: &Settings,
        quantile_ranges: QuantileRanges,
        logarithmic: bool,
    ) -> bool {
        let quartile_range =
            quantile_ranges.for_quartile_preference(settings.heatmap_quartile_preference);
        match self.selected_mode(settings) {
            ColorRangeMode::Auto => true,
            ColorRangeMode::Quartile => usable_color_range(quartile_range, logarithmic).is_none(),
            ColorRangeMode::Custom { .. } => false,
        }
    }

    pub(super) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(crate) fn reset_to_auto(&mut self) {
        self.mode_override = Some(ColorRangeMode::Auto);
        self.drag = None;
        self.limits_editor = None;
    }

    pub(crate) fn reset_to_preference(&mut self) {
        self.mode_override = None;
        self.drag = None;
        self.limits_editor = None;
    }

    #[cfg(test)]
    pub(crate) fn force_fixed_range(&mut self, min: f64, max: f64) {
        self.mode_override = Some(ColorRangeMode::Custom { min, max });
    }
}

fn usable_color_range(range: Option<(f64, f64)>, logarithmic: bool) -> Option<(f64, f64)> {
    sanitize_color_range(range, logarithmic).filter(|(min, max)| max > min)
}

fn activate_preferred_range(
    state: &mut ColorbarState,
    preferred: PreferredColorRange,
    auto_range: Option<(f64, f64)>,
    quantile_ranges: QuantileRanges,
    logarithmic: bool,
) -> (ColorRangeMode, Option<(f64, f64)>, bool) {
    if preferred == PreferredColorRange::Full {
        state.reset_to_auto();
        return (ColorRangeMode::Auto, auto_range, false);
    }
    let mode = ColorRangeMode::Quartile;
    state.mode_override = Some(mode);
    state.drag = None;
    state.limits_editor = None;
    match usable_color_range(quantile_ranges.for_preferred_range(preferred), logarithmic) {
        Some(range) => (mode, Some(range), true),
        None => (mode, auto_range, false),
    }
}

fn pointer_in_rect(mouse: [f32; 2], min: [f32; 2], max: [f32; 2]) -> bool {
    mouse[0] >= min[0] && mouse[0] <= max[0] && mouse[1] >= min[1] && mouse[1] <= max[1]
}

fn pointer_in_range_popup_area(
    mouse: [f32; 2],
    button_min: [f32; 2],
    button_max: [f32; 2],
    popup_min: [f32; 2],
    popup_max: [f32; 2],
) -> bool {
    let min = [
        button_min[0].min(popup_min[0]),
        button_min[1].min(popup_min[1]),
    ];
    let max = [
        button_max[0].max(popup_max[0]),
        button_max[1].max(popup_max[1]),
    ];
    pointer_in_rect(mouse, min, max)
}

fn range_preference_tip(preference: PreferredColorRange) -> (&'static str, &'static str) {
    match preference {
        PreferredColorRange::Full => (
            "Use the full data-derived range. Saves viewer.views.slice_2d.range_mode = auto.",
            "Full uses the complete data range. Choosing it stores viewer.views.slice_2d.range_mode = auto in settings/user/overrides.dip.",
        ),
        PreferredColorRange::Percentiles2To98 => (
            "Use the whole-dataset 2nd to 98th percentile range. Stored in settings/user/overrides.dip.",
            "2%-98% uses the same cached whole-dataset statistics sample as the Statistics and Distribution tabs and stores range_mode = quart plus quartile_range = p2_p98.",
        ),
        PreferredColorRange::Quartiles => (
            "Use whole-dataset Q1 to Q3 quartiles from the shared statistics calculation. Stored in settings/user/overrides.dip.",
            "Q1-Q3 reuses the Statistics and Distribution tabs' cached analysis and stores range_mode = quart plus quartile_range = q1_q3. Large datasets may use approximate percentiles.",
        ),
    }
}

fn color_range_editor_seed(range: Option<(f64, f64)>, logarithmic: bool) -> (f64, f64) {
    let fallback = || if logarithmic { (1.0, 10.0) } else { (0.0, 1.0) };
    match range {
        Some((min, max)) if max > min => (min, max),
        Some((value, max)) if value == max => {
            centered_constant_color_range(value, logarithmic).unwrap_or_else(fallback)
        }
        _ => fallback(),
    }
}

fn format_editable_limit(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let magnitude = value.abs();
    if (1e-4..1e6).contains(&magnitude) {
        format!("{value}")
    } else {
        format!("{value:e}")
    }
}

fn limit_field_tip(label: &str, value_units: Option<&str>) -> String {
    match physical_units(value_units) {
        Some(units) => format!("{label} ({units})."),
        None => format!("{label}."),
    }
}

fn apply_limits_editor(editor: &mut ColorbarLimitsEditor, logarithmic: bool) -> Option<(f64, f64)> {
    match parse_fixed_color_limits(&editor.min, &editor.max, logarithmic) {
        Ok(range) => {
            editor.error = None;
            Some(range)
        }
        Err(message) => {
            editor.error = Some(message.to_owned());
            None
        }
    }
}

fn colorbar_domain(
    range: Option<(f64, f64)>,
    auto_range: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    let (min, max) = range?;
    let (domain_min, domain_max) = auto_range.map_or((min, max), |(auto_min, auto_max)| {
        (min.min(auto_min), max.max(auto_max))
    });
    (domain_max > domain_min).then_some((domain_min, domain_max))
}

fn colorbar_fraction(value: f64, domain: (f64, f64), logarithmic: bool) -> f64 {
    f64::from(color_fraction(value, Some(domain), logarithmic))
}

fn colorbar_handle_fractions(
    range: (f64, f64),
    domain: (f64, f64),
    logarithmic: bool,
) -> (f64, f64) {
    (
        colorbar_fraction(range.0, domain, logarithmic).clamp(0.0, 1.0),
        colorbar_fraction(range.1, domain, logarithmic).clamp(0.0, 1.0),
    )
}

fn drag_colorbar_range(
    handle: ColorbarHandle,
    pointer_fraction: f64,
    current: (f64, f64),
    domain: (f64, f64),
    logarithmic: bool,
    min_gap: f64,
) -> Option<(f64, f64)> {
    let (lower_fraction, upper_fraction) = colorbar_handle_fractions(current, domain, logarithmic);
    let target = match handle {
        ColorbarHandle::Upper => pointer_fraction.clamp((lower_fraction + min_gap).min(1.0), 1.0),
        ColorbarHandle::Lower => pointer_fraction.clamp(0.0, (upper_fraction - min_gap).max(0.0)),
    };
    let value = color_value_at_fraction(target, Some(domain), logarithmic)?;
    let (min, max) = current;
    match handle {
        ColorbarHandle::Upper => (value > min).then_some((min, value)),
        ColorbarHandle::Lower => (value < max).then_some((value, max)),
    }
}

fn colorbar_label_centers(
    bar_top: f32,
    bar_bottom: f32,
    label_height: f32,
    desired: [f32; 3],
) -> [Option<f32>; 3] {
    let half = label_height * 0.5;
    let min_center = bar_top + half;
    let max_center = (bar_bottom - half).max(min_center);
    let gap = label_height + 2.0;
    if bar_bottom - bar_top >= 2.0 * gap + label_height {
        let mut centers = desired.map(|center| center.clamp(min_center, max_center));
        centers[1] = centers[1].max(centers[0] + gap);
        centers[2] = centers[2].max(centers[1] + gap);
        if centers[2] > max_center {
            centers[2] = max_center;
            centers[1] = centers[1].min(centers[2] - gap);
            centers[0] = centers[0].min(centers[1] - gap);
        }
        if centers[0] < min_center {
            centers[0] = min_center;
            centers[1] = centers[1].max(centers[0] + gap);
            centers[2] = centers[2].max(centers[1] + gap);
        }
        [Some(centers[0]), Some(centers[1]), Some(centers[2])]
    } else {
        let mut top = desired[0].clamp(min_center, max_center);
        let mut bottom = desired[2].clamp(min_center, max_center);
        if bottom < top + gap {
            top = max_center - gap;
            bottom = max_center;
        }
        [Some(top), None, Some(bottom)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ColorbarVerticalGeometry {
    top_y: f32,
    bar_top: f32,
    bar_height: f32,
    bar_bottom: f32,
    handle_pad: f32,
}

fn colorbar_vertical_geometry(
    origin: [f32; 2],
    size: [f32; 2],
    show_toggle: bool,
    drag_enabled: bool,
) -> ColorbarVerticalGeometry {
    let top_y = if show_toggle {
        origin[1] + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP
    } else {
        origin[1]
    };
    let handle_pad = if show_toggle && drag_enabled {
        3.0
    } else {
        0.0
    };
    let header_height = if show_toggle { PLOT_BUTTON_HEIGHT } else { 0.0 };
    let control_gap = if show_toggle {
        COLORBAR_CONTROL_GAP
    } else {
        0.0
    };
    let bar_top = top_y + header_height + control_gap + handle_pad;
    let bar_height = (size[1] - (bar_top - origin[1]) - handle_pad).max(1.0);
    ColorbarVerticalGeometry {
        top_y,
        bar_top,
        bar_height,
        bar_bottom: bar_top + bar_height,
        handle_pad,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ColorbarPresentation<'a> {
    pub(crate) preset: ColormapPreset,
    pub(crate) palette: &'a Palette,
    pub(crate) decimals: usize,
    pub(crate) tutorial_tips: bool,
    pub(crate) show_toggle: bool,
    pub(crate) drag_enabled: bool,
}

impl<'a> ColorbarPresentation<'a> {
    pub(crate) fn from_settings(settings: &'a Settings, show_toggle: bool) -> Self {
        Self {
            preset: settings.data_colormap(),
            palette: &settings.palette,
            decimals: settings.display_decimals,
            tutorial_tips: settings.tutorial_tips,
            show_toggle,
            drag_enabled: settings.colorbar_range_drag,
        }
    }
}

pub(crate) struct ColorbarDrawContext<'a> {
    pub(crate) id: &'a str,
    pub(crate) origin: [f32; 2],
    pub(crate) size: [f32; 2],
    pub(crate) value_units: Option<&'a str>,
    pub(crate) state: &'a mut ColorbarState,
    pub(crate) resolved: &'a mut ResolvedColorRange,
    pub(crate) logarithmic: &'a mut bool,
    pub(crate) pending: bool,
    pub(crate) presentation: ColorbarPresentation<'a>,
}

pub(crate) fn draw_colorbar(ui: &Ui, context: ColorbarDrawContext<'_>) -> ColorbarInteraction {
    let ColorbarDrawContext {
        id,
        origin,
        size,
        value_units,
        state,
        resolved,
        logarithmic,
        pending,
        presentation,
    } = context;
    let ColorbarPresentation {
        preset,
        palette,
        decimals,
        tutorial_tips,
        show_toggle,
        drag_enabled,
    } = presentation;
    let scale_changed = if show_toggle {
        draw_color_scale_toggle(
            ui,
            &format!("{id}_color_scale"),
            origin,
            size[0],
            logarithmic,
            tutorial_tips,
        )
    } else {
        false
    };
    let _id = ui.push_id(id);
    let range_popup_id = format!("{RANGE_POPUP}_{id}");
    let logarithmic = *logarithmic;
    let mut interaction = ColorbarInteraction::default();
    let mut local_range = resolved.range;
    let mut local_fixed = resolved.fixed;
    let local_auto = resolved.auto_range;
    let quantile_ranges = resolved.quantile_ranges;
    let mut local_mode = resolved.mode;
    let mut local_preferred = resolved.preferred_range;
    if scale_changed {
        state.reset_to_auto();
        local_range = sanitize_color_range(local_auto, logarithmic);
        local_fixed = false;
        local_mode = ColorRangeMode::Auto;
        interaction.range_changed = true;
    }
    let pending = pending || scale_changed;
    let geometry = colorbar_vertical_geometry(origin, size, show_toggle, drag_enabled);
    let top_y = geometry.top_y;
    let mut range_widths = [0.0_f32; 2];
    let mut range_rect = None;
    let mut custom_rect = None;
    let mut range_clicked = false;
    let mut custom_clicked = false;
    if show_toggle {
        let _padding = ui.push_style_var(StyleVar::FramePadding(CONTROL_FRAME_PADDING));
        ui.set_cursor_screen_pos([origin[0], top_y]);
        let labels = [local_preferred.label(), "Custom"];
        range_widths = segmented_toggle_segment_widths(ui, size[0], labels);
        range_clicked = draw_choice_button(
            ui,
            labels[0],
            [range_widths[0], PLOT_BUTTON_HEIGHT],
            !matches!(local_mode, ColorRangeMode::Custom { .. }),
        );
        range_rect = Some((ui.item_rect_min(), ui.item_rect_max()));
        let (normal, tutorial) = range_preference_tip(local_preferred);
        item_tip(ui, tutorial_tips, normal, tutorial);
        ui.same_line_with_spacing(0.0, SEGMENTED_TOGGLE_GAP);
        custom_clicked = draw_choice_button(
            ui,
            labels[1],
            [range_widths[1], PLOT_BUTTON_HEIGHT],
            matches!(local_mode, ColorRangeMode::Custom { .. }),
        );
        custom_rect = Some((ui.item_rect_min(), ui.item_rect_max()));
        item_tip(
            ui,
            tutorial_tips,
            "Open the exact Vmin/Vmax editor for a custom range.",
            "Click to type exact Vmin and Vmax limits and switch the colorbar to Custom.",
        );
    }

    let mouse = ui.mouse_pos();
    let range_popup_was_open = show_toggle && ui.is_popup_open(&range_popup_id);
    let range_hovered = range_rect.is_some_and(|(min, max)| pointer_in_rect(mouse, min, max));
    let custom_hovered = custom_rect.is_some_and(|(min, max)| pointer_in_rect(mouse, min, max));
    if range_popup_was_open && ui.is_mouse_clicked(MouseButton::Left) {
        range_clicked |= range_hovered;
        custom_clicked |= custom_hovered;
    }
    if range_clicked {
        let (mode, range, fixed) = activate_preferred_range(
            state,
            local_preferred,
            local_auto,
            quantile_ranges,
            logarithmic,
        );
        local_mode = mode;
        local_range = range;
        local_fixed = fixed;
        interaction.range_changed = true;
    }

    if show_toggle {
        if range_hovered && !range_popup_was_open {
            ui.open_popup_with_flags(
                &range_popup_id,
                PopupOpenFlags::NO_REOPEN | PopupOpenFlags::NO_OPEN_OVER_EXISTING_POPUP,
            );
        }
        let _popup_padding = ui.push_style_var(StyleVar::WindowPadding(PANEL_PADDING));
        let mut picked_preferred = None;
        if let Some(_popup) = ui.begin_popup_with_flags(
            &range_popup_id,
            WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE,
        ) {
            let popup_width = RANGE_POPUP_WIDTH.min((ui.io().display_size()[0] - 24.0).max(120.0));
            let style = ui.clone_style();
            let spacing = COMPACT_ITEM_SPACING[1];
            let option_count = PreferredColorRange::ALL.len() as f32;
            let estimated_height = style.window_padding()[1] * 2.0
                + option_count * PLOT_BUTTON_HEIGHT
                + (option_count - 1.0).max(0.0) * spacing;
            if let Some((trigger_min, trigger_max)) = range_rect {
                place_choice_popup(ui, trigger_min, trigger_max, popup_width, estimated_height);
            }
            let _spacing = compact_controls(ui);
            for option in PreferredColorRange::ALL {
                if draw_choice_button(
                    ui,
                    option.label(),
                    [popup_width, PLOT_BUTTON_HEIGHT],
                    option == local_preferred,
                ) {
                    picked_preferred = Some(option);
                }
                let (normal, tutorial) = range_preference_tip(option);
                item_tip(ui, tutorial_tips, normal, tutorial);
            }
            let popup_pos = ui.window_pos();
            let popup_size = ui.window_size();
            let popup_max = [popup_pos[0] + popup_size[0], popup_pos[1] + popup_size[1]];
            let (trigger_min, trigger_max) = range_rect.unwrap_or((popup_pos, popup_max));
            let inside_popup_area =
                pointer_in_range_popup_area(mouse, trigger_min, trigger_max, popup_pos, popup_max);
            if let Some(preferred) = picked_preferred {
                local_preferred = preferred;
                let (mode, range, fixed) = activate_preferred_range(
                    state,
                    preferred,
                    local_auto,
                    quantile_ranges,
                    logarithmic,
                );
                local_mode = mode;
                local_range = range;
                local_fixed = fixed;
                interaction.range_changed = true;
                interaction.preferred_range = Some(preferred);
                resolved.preferred_range = preferred;
                ui.close_current_popup();
            } else if custom_clicked || !inside_popup_area {
                ui.close_current_popup();
            }
        }
    }

    if custom_clicked {
        let base_range = local_range
            .filter(|(min, max)| max > min)
            .or(local_auto.filter(|(min, max)| max > min))
            .unwrap_or_else(|| color_range_editor_seed(local_range.or(local_auto), logarithmic));
        let mode = ColorRangeMode::Custom {
            min: base_range.0,
            max: base_range.1,
        };
        state.mode_override = Some(mode);
        state.drag = None;
        local_mode = mode;
        local_range = Some(base_range);
        local_fixed = true;
        let custom_x = origin[0] + range_widths[0] + SEGMENTED_TOGGLE_GAP;
        state.limits_editor = Some(ColorbarLimitsEditor::new(
            base_range,
            [custom_x, top_y],
            [custom_x + range_widths[1], top_y + PLOT_BUTTON_HEIGHT],
            ColorbarLimitField::Min,
        ));
        ui.open_popup(LIMITS_POPUP);
        interaction.range_changed = true;
    }
    let bar_top = geometry.bar_top;
    let bar_height = geometry.bar_height;
    let bar_x = origin[0] + 2.0;
    let bar_width = 22.0;
    let bar_bottom = geometry.bar_bottom;
    let draw = ui.get_window_draw_list();

    let mut hovered_handle = None;
    let mut drag_active = false;
    if !show_toggle {
        state.drag = None;
        state.limits_editor = None;
    }

    if let Some(range) = local_range.filter(|(min, max)| max > min) {
        if show_toggle && drag_enabled {
            let domain = state.drag.map_or_else(
                || colorbar_domain(Some(range), local_auto).unwrap_or(range),
                |drag| drag.domain,
            );
            let (lower_fraction, upper_fraction) =
                colorbar_handle_fractions(range, domain, logarithmic);
            let saved_cursor = ui.cursor_screen_pos();
            let plot_bottom = origin[1] + size[1];
            let hit_top = bar_top - 4.0;
            let hit_bottom = (bar_bottom + 4.0).min(plot_bottom).max(hit_top + 1.0);
            let hit_origin = [bar_x - 4.0, hit_top];
            let hit_size = [bar_width + 8.0, hit_bottom - hit_top];
            ui.set_cursor_screen_pos(hit_origin);
            ui.invisible_button("##range_track", hit_size);
            let hovered = ui.is_item_hovered();
            let mouse_y = ui.mouse_pos()[1];
            if !ui.is_mouse_down(MouseButton::Left) {
                state.drag = None;
            }
            let pointer_fraction =
                ((bar_bottom - mouse_y) / bar_height.max(1.0)).clamp(0.0, 1.0) as f64;
            let upper_y = bar_top + bar_height * (1.0 - upper_fraction as f32);
            let lower_y = bar_top + bar_height * (1.0 - lower_fraction as f32);
            if hovered {
                hovered_handle = Some(if (mouse_y - upper_y).abs() <= (mouse_y - lower_y).abs() {
                    ColorbarHandle::Upper
                } else {
                    ColorbarHandle::Lower
                });
                item_tip(
                    ui,
                    tutorial_tips,
                    &format!(
                        "Range: {} to {}. Drag either handle to adjust contrast.",
                        value_with_units(&format_value(range.0, decimals), value_units),
                        value_with_units(&format_value(range.1, decimals), value_units)
                    ),
                    "Drag the upper or lower colorbar handle to scale the colormap; values outside clamp to the endpoints.",
                );
            }
            if hovered && ui.is_mouse_clicked(MouseButton::Left) {
                state.limits_editor = None;
                state.drag = Some(ColorbarDrag {
                    handle: hovered_handle.unwrap_or(ColorbarHandle::Lower),
                    domain,
                    start_mouse_y: mouse_y,
                    moved: false,
                });
            }
            if let Some(mut drag) = state.drag {
                drag_active = true;
                if ui.is_mouse_down(MouseButton::Left) {
                    drag.moved = drag.moved || (mouse_y - drag.start_mouse_y).abs() >= 0.5;
                    if drag.moved {
                        let min_gap = (8.0 / bar_height.max(1.0) as f64).clamp(0.002, 0.4);
                        if let Some(new_range) = drag_colorbar_range(
                            drag.handle,
                            pointer_fraction,
                            range,
                            drag.domain,
                            logarithmic,
                            min_gap,
                        ) {
                            if !local_fixed || new_range != range {
                                local_range = Some(new_range);
                                local_fixed = true;
                                local_mode = ColorRangeMode::Custom {
                                    min: new_range.0,
                                    max: new_range.1,
                                };
                                state.mode_override = Some(local_mode);
                                interaction.range_changed = true;
                            }
                        }
                    }
                    state.drag = Some(drag);
                } else {
                    state.drag = None;
                    drag_active = false;
                }
            }
            if hovered || drag_active || hovered_handle.is_some() {
                ui.set_mouse_cursor(Some(MouseCursor::ResizeNS));
            }
            ui.set_cursor_screen_pos(saved_cursor);
        }
    } else {
        state.drag = None;
    }

    resolved.range = local_range;
    resolved.fixed = local_fixed;
    resolved.mode = local_mode;
    resolved.preferred_range = local_preferred;

    let Some((min, max)) = local_range else {
        if !pending {
            let message = if local_fixed && logarithmic {
                "Choose positive fixed limits for log scale"
            } else if logarithmic {
                "No positive finite values"
            } else {
                "No finite values"
            };
            draw.add_text([origin[0], bar_top], palette.text, message);
        }
        return interaction;
    };
    let constant = max == min;

    let (lower_fraction, upper_fraction) = if !constant && show_toggle && drag_enabled {
        let domain = state
            .drag
            .map_or_else(
                || colorbar_domain(resolved.range, resolved.auto_range),
                |drag| Some(drag.domain),
            )
            .unwrap_or((min, max));
        let (lower, upper) = colorbar_handle_fractions((min, max), domain, logarithmic);
        (lower, upper)
    } else {
        (0.5, 0.5)
    };
    let steps = (bar_height.ceil() as usize).clamp(1, 256);
    let clipped_low = mix_color(continuous_color(0.0, preset, palette), palette.panel, 0.68);
    let clipped_high = mix_color(continuous_color(1.0, preset, palette), palette.panel, 0.68);
    if constant {
        let color = continuous_color(
            color_fraction(min, Some((min, max)), logarithmic),
            preset,
            palette,
        );
        draw.add_rect([bar_x, bar_top], [bar_x + bar_width, bar_bottom], color)
            .filled(true)
            .build();
    } else {
        for step in 0..steps {
            let y = bar_top + bar_height * step as f32 / steps as f32;
            let next_y = bar_top + bar_height * (step + 1) as f32 / steps as f32;
            let domain_fraction = 1.0 - (step as f32 + 0.5) / steps as f32;
            let color = if show_toggle && drag_enabled {
                if domain_fraction < lower_fraction as f32 {
                    clipped_low
                } else if domain_fraction > upper_fraction as f32 {
                    clipped_high
                } else {
                    let span = (upper_fraction - lower_fraction).max(f64::EPSILON) as f32;
                    let selected_fraction =
                        ((domain_fraction - lower_fraction as f32) / span).clamp(0.0, 1.0);
                    continuous_color(selected_fraction, preset, palette)
                }
            } else {
                continuous_color(domain_fraction, preset, palette)
            };
            draw.add_rect([bar_x, y], [bar_x + bar_width, next_y + 0.5], color)
                .filled(true)
                .build();
        }
    }
    let text_color = palette.text;
    draw.add_rect(
        [bar_x, bar_top],
        [bar_x + bar_width, bar_bottom],
        text_color,
    )
    .build();

    let upper_y = bar_top + bar_height * (1.0 - upper_fraction as f32);
    let lower_y = bar_top + bar_height * (1.0 - lower_fraction as f32);
    if !constant && show_toggle && drag_enabled {
        let grab = ui.style_color(StyleColor::SliderGrab);
        let grab_active = ui.style_color(StyleColor::SliderGrabActive);
        let grab_rounding = ui.clone_style().grab_rounding();
        for (handle, y) in [
            (ColorbarHandle::Lower, lower_y),
            (ColorbarHandle::Upper, upper_y),
        ] {
            let active = state
                .drag
                .as_ref()
                .is_some_and(|drag| drag.handle == handle)
                || hovered_handle == Some(handle);
            let color = if active { grab_active } else { grab };
            draw.add_rect(
                [bar_x - 3.0, y - 3.0],
                [bar_x + bar_width + 3.0, y + 3.0],
                color,
            )
            .filled(true)
            .rounding(grab_rounding)
            .build();
            draw.add_line(
                [bar_x + 4.0, y],
                [bar_x + bar_width - 4.0, y],
                palette.panel,
            )
            .thickness(1.0)
            .build();
        }
    }

    let label_height = ui.calc_text_size("0")[1].max(1.0);
    let label_half = label_height * 0.5;
    let label_min_center = bar_top + label_half;
    let label_max_center = (bar_bottom - label_half).max(label_min_center);
    let midpoint = color_value_at_fraction(0.5, Some((min, max)), logarithmic).unwrap_or(min);
    let constant_center = (bar_top + bar_height * 0.5).clamp(label_min_center, label_max_center);
    let desired = if constant {
        [constant_center; 3]
    } else if show_toggle && drag_enabled {
        [upper_y, (upper_y + lower_y) * 0.5, lower_y]
    } else {
        [bar_top, bar_top + bar_height * 0.5, bar_bottom]
    };
    let centers = if constant {
        [Some(constant_center), None, None]
    } else {
        colorbar_label_centers(bar_top, bar_bottom, label_height, desired)
    };
    let values = if constant {
        [min, min, min]
    } else {
        [max, midpoint, min]
    };
    let editable_fields = if constant {
        [show_toggle.then_some(ColorbarLimitField::Min), None, None]
    } else {
        [
            show_toggle.then_some(ColorbarLimitField::Max),
            None,
            show_toggle.then_some(ColorbarLimitField::Min),
        ]
    };
    let editor_range = if constant {
        color_range_editor_seed(Some((min, max)), logarithmic)
    } else {
        (min, max)
    };
    let label_x = bar_x + bar_width + 8.0;
    let mut opened_editor = None;
    for ((center, value), editable) in centers.into_iter().zip(values).zip(editable_fields) {
        let Some(center) = center else { continue };
        let text = format_value(value, decimals);
        let label_min = [label_x, center - label_height * 0.5];
        let mut hovered = false;
        if let Some(field) = editable {
            let text_size = ui.calc_text_size(&text);
            let saved_cursor = ui.cursor_screen_pos();
            let hit_min = [label_min[0] - 2.0, label_min[1] - 1.0];
            let hit_size = [text_size[0] + 4.0, label_height + 2.0];
            ui.set_cursor_screen_pos(hit_min);
            let id = match field {
                ColorbarLimitField::Min => "##colorbar_edit_min",
                ColorbarLimitField::Max => "##colorbar_edit_max",
            };
            let clicked = ui.invisible_button(id, hit_size);
            hovered = ui.is_item_hovered();
            if hovered {
                ui.set_mouse_cursor(Some(MouseCursor::Hand));
                item_tip(
                    ui,
                    tutorial_tips,
                    "Click to type exact Vmin and Vmax limits.",
                    "Click the limit label to open the exact-limits editor.",
                );
            }
            ui.set_cursor_screen_pos(saved_cursor);
            if clicked {
                opened_editor = Some(ColorbarLimitsEditor::new(
                    editor_range,
                    hit_min,
                    [hit_min[0] + hit_size[0], hit_min[1] + hit_size[1]],
                    field,
                ));
            }
        }
        draw.add_text(
            label_min,
            if hovered { palette.accent } else { text_color },
            &text,
        );
    }
    if let Some(editor) = opened_editor {
        state.limits_editor = Some(editor);
        ui.open_popup(LIMITS_POPUP);
    }
    if state.limits_editor.is_some() {
        let mut commit: Option<Option<(f64, f64)>> = None;
        // The view content runs inside a flush-padding container; restore the
        // standard panel inset before the popup window is begun.
        let _popup_padding = ui.push_style_var(StyleVar::WindowPadding(PANEL_PADDING));
        if let Some(_popup) = ui.begin_popup_with_flags(
            LIMITS_POPUP,
            WindowFlags::NO_SCROLLBAR | WindowFlags::NO_SCROLL_WITH_MOUSE,
        ) {
            let popup_width = LIMITS_POPUP_WIDTH.min((ui.io().display_size()[0] - 24.0).max(120.0));
            let style = ui.clone_style();
            let line_height = ui.text_line_height();
            let frame_height = ui.frame_height();
            let spacing = style.item_spacing()[1];
            let editor = state.limits_editor.as_ref().expect("limits editor is open");
            let estimated_height = style.window_padding()[1] * 2.0
                + 2.0 * (line_height + spacing + frame_height + spacing)
                + if editor.error.is_some() {
                    line_height + spacing
                } else {
                    0.0
                }
                + PLOT_BUTTON_HEIGHT;
            place_choice_popup(
                ui,
                editor.anchor_min,
                editor.anchor_max,
                popup_width,
                estimated_height,
            );
            let mut submitted = false;
            let mut auto_clicked = false;
            if let Some(editor) = state.limits_editor.as_mut() {
                ui.text("Vmin");
                if editor.focus == Some(ColorbarLimitField::Min) {
                    ui.set_keyboard_focus_here();
                    editor.focus = None;
                }
                ui.set_next_item_width(popup_width);
                submitted |= ui
                    .input_text("##colorbar_vmin", &mut editor.min)
                    .auto_select_all(true)
                    .enter_returns_true(true)
                    .build();
                item_tip(
                    ui,
                    tutorial_tips,
                    &limit_field_tip("Lower color limit", value_units),
                    "Type an exact limit; Enter applies, Esc cancels.",
                );
                ui.text("Vmax");
                if editor.focus == Some(ColorbarLimitField::Max) {
                    ui.set_keyboard_focus_here();
                    editor.focus = None;
                }
                ui.set_next_item_width(popup_width);
                submitted |= ui
                    .input_text("##colorbar_vmax", &mut editor.max)
                    .auto_select_all(true)
                    .enter_returns_true(true)
                    .build();
                item_tip(
                    ui,
                    tutorial_tips,
                    &limit_field_tip("Upper color limit", value_units),
                    "Type an exact limit; Enter applies, Esc cancels.",
                );
                if let Some(error) = editor.error.as_deref() {
                    inline_error(ui, palette, error);
                }
                let button_width = ((popup_width - CONTROL_INLINE_GAP) * 0.5).max(1.0);
                if draw_choice_button(ui, "Apply", [button_width, PLOT_BUTTON_HEIGHT], false) {
                    submitted = true;
                }
                ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
                if draw_choice_button(ui, "Auto", [button_width, PLOT_BUTTON_HEIGHT], !local_fixed)
                {
                    auto_clicked = true;
                }
            }
            if auto_clicked {
                commit = Some(None);
            } else if submitted {
                if let Some(editor) = state.limits_editor.as_mut() {
                    if let Some(range) = apply_limits_editor(editor, logarithmic) {
                        commit = Some(Some(range));
                    }
                }
            }
            if let Some(commit) = commit {
                state.limits_editor = None;
                state.drag = None;
                match commit {
                    Some((min, max)) => {
                        local_mode = ColorRangeMode::Custom { min, max };
                        state.mode_override = Some(local_mode);
                        local_range = Some((min, max));
                        local_fixed = true;
                    }
                    None => {
                        state.reset_to_auto();
                        local_mode = ColorRangeMode::Auto;
                        local_range = local_auto;
                        local_fixed = false;
                    }
                }
                resolved.range = local_range;
                resolved.fixed = local_fixed;
                resolved.mode = local_mode;
                resolved.preferred_range = local_preferred;
                interaction.range_changed = true;
                ui.close_current_popup();
            }
        }
        if !ui.is_popup_open(LIMITS_POPUP) {
            state.limits_editor = None;
        }
    }

    interaction
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context, Key};

    fn context() -> Context {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([400.0, 700.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        context
    }

    fn draw_test_colorbar(
        context: &mut Context,
        settings: &Settings,
        state: &mut ColorbarState,
        logarithmic: &mut bool,
    ) -> ResolvedColorRange {
        draw_test_colorbar_with_auto(context, settings, state, logarithmic, Some((0.0, 100.0)))
    }

    fn draw_test_colorbar_with_auto(
        context: &mut Context,
        settings: &Settings,
        state: &mut ColorbarState,
        logarithmic: &mut bool,
        auto_range: Option<(f64, f64)>,
    ) -> ResolvedColorRange {
        draw_test_colorbar_with_ranges(context, settings, state, logarithmic, auto_range, None)
    }

    fn draw_test_colorbar_with_ranges(
        context: &mut Context,
        settings: &Settings,
        state: &mut ColorbarState,
        logarithmic: &mut bool,
        auto_range: Option<(f64, f64)>,
        quartile_range: Option<(f64, f64)>,
    ) -> ResolvedColorRange {
        draw_test_colorbar_with_quantile_ranges(
            context,
            settings,
            state,
            logarithmic,
            auto_range,
            QuantileRanges {
                quartiles: quartile_range,
                percentiles: None,
            },
        )
        .0
    }

    fn draw_test_colorbar_with_quantile_ranges(
        context: &mut Context,
        settings: &Settings,
        state: &mut ColorbarState,
        logarithmic: &mut bool,
        auto_range: Option<(f64, f64)>,
        quantile_ranges: QuantileRanges,
    ) -> (ResolvedColorRange, ColorbarInteraction) {
        let mut resolved = state.resolve(settings, auto_range, quantile_ranges, *logarithmic);
        let mut interaction = ColorbarInteraction::default();
        {
            let ui = context.frame();
            let _style = apply_gui_style(&ui, settings);
            let _view_padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
            ui.window("Colorbar interaction")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 600.0], Condition::Always)
                .build(|| {
                    ui.set_cursor_screen_pos([20.0, 20.0]);
                    interaction = draw_colorbar(
                        ui,
                        ColorbarDrawContext {
                            id: "test",
                            origin: [20.0, 20.0],
                            size: [126.0, 500.0],
                            value_units: None,
                            state,
                            resolved: &mut resolved,
                            logarithmic,
                            pending: false,
                            presentation: ColorbarPresentation {
                                preset: settings.data_colormap(),
                                palette: &settings.palette,
                                decimals: 2,
                                tutorial_tips: false,
                                show_toggle: true,
                                drag_enabled: settings.colorbar_range_drag,
                            },
                        },
                    );
                });
        }
        context.end_frame();
        (resolved, interaction)
    }

    fn color_range_button_centers(
        context: &mut Context,
        settings: &Settings,
        preferred: PreferredColorRange,
    ) -> [f32; 2] {
        let widths = {
            let ui = context.frame();
            let _style = apply_gui_style(&ui, settings);
            let _padding = ui.push_style_var(StyleVar::FramePadding(CONTROL_FRAME_PADDING));
            segmented_toggle_segment_widths(&ui, 126.0, [preferred.label(), "Custom"])
        };
        context.end_frame();
        let mut centers = [0.0; 2];
        let mut x = 20.0;
        for (index, width) in widths.into_iter().enumerate() {
            centers[index] = x + width * 0.5;
            x += width + SEGMENTED_TOGGLE_GAP;
        }
        centers
    }

    fn click_test_colorbar_position_with_quantiles(
        context: &mut Context,
        settings: &Settings,
        state: &mut ColorbarState,
        logarithmic: &mut bool,
        auto_range: Option<(f64, f64)>,
        quantile_ranges: QuantileRanges,
        position: [f32; 2],
    ) -> (ResolvedColorRange, ColorbarInteraction) {
        context.io_mut().add_mouse_pos_event(position);
        draw_test_colorbar_with_quantile_ranges(
            context,
            settings,
            state,
            logarithmic,
            auto_range,
            quantile_ranges,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw_test_colorbar_with_quantile_ranges(
            context,
            settings,
            state,
            logarithmic,
            auto_range,
            quantile_ranges,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw_test_colorbar_with_quantile_ranges(
            context,
            settings,
            state,
            logarithmic,
            auto_range,
            quantile_ranges,
        )
    }

    fn render_test_colorbar_midpoint_vertices(
        context: &mut Context,
        settings: &Settings,
        state: &mut ColorbarState,
        logarithmic: &mut bool,
        auto_range: Option<(f64, f64)>,
    ) -> (ResolvedColorRange, usize) {
        let mut resolved = state.resolve(
            settings,
            auto_range,
            QuantileRanges::default(),
            *logarithmic,
        );
        let mut expected_color = 0;
        let frame = context.begin_frame();
        {
            let ui = frame.ui();
            let _style = apply_gui_style(ui, settings);
            let _view_padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
            ui.window("Colorbar constant rendering")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 600.0], Condition::Always)
                .build(|| {
                    ui.set_cursor_screen_pos([20.0, 20.0]);
                    draw_colorbar(
                        ui,
                        ColorbarDrawContext {
                            id: "constant",
                            origin: [20.0, 20.0],
                            size: [126.0, 500.0],
                            value_units: None,
                            state,
                            resolved: &mut resolved,
                            logarithmic,
                            pending: false,
                            presentation: ColorbarPresentation {
                                preset: settings.data_colormap(),
                                palette: &settings.palette,
                                decimals: 2,
                                tutorial_tips: false,
                                show_toggle: true,
                                drag_enabled: settings.colorbar_range_drag,
                            },
                        },
                    );
                    expected_color = ui.get_color_u32_from_rgba(continuous_color(
                        0.5,
                        settings.data_colormap(),
                        &settings.palette,
                    ));
                });
        }
        let rendered = frame.render_legacy();
        let vertices = rendered
            .draw_data()
            .draw_lists()
            .flat_map(|list| list.vtx_buffer())
            .filter(|vertex| vertex.col == expected_color)
            .count();
        (resolved, vertices)
    }

    #[test]
    fn constant_colorbar_range_stays_visible_in_linear_and_log_modes() {
        assert_eq!(
            color_range_editor_seed(Some((0.0, 0.0)), false),
            (-1.0, 1.0)
        );
        assert_eq!(
            color_range_editor_seed(Some((100.0, 100.0)), false),
            (95.0, 105.0)
        );
        assert_eq!(
            color_range_editor_seed(Some((10.0, 10.0)), true),
            (5.0, 20.0)
        );
        assert_eq!(color_range_editor_seed(Some((1.0, 2.0)), false), (1.0, 2.0));
        assert_eq!(color_range_editor_seed(None, true), (1.0, 10.0));

        for (value, logarithmic) in [
            (0.0, false),
            (1.0, false),
            (-2.5, false),
            (1.0, true),
            (10.0, true),
        ] {
            let mut settings = Settings::load().unwrap();
            settings.heatmap_range_preference = ColorRangePreference::Auto;
            settings.colorbar_range_drag = true;
            let mut context = context();
            let mut state = ColorbarState::default();
            let mut logarithmic = logarithmic;
            let (resolved, vertices) = render_test_colorbar_midpoint_vertices(
                &mut context,
                &settings,
                &mut state,
                &mut logarithmic,
                Some((value, value)),
            );
            assert_eq!(resolved.range, Some((value, value)));
            assert!(!resolved.fixed);
            assert_eq!(resolved.mode, ColorRangeMode::Auto);
            assert!(
                vertices >= 4,
                "constant bar {value} (log={logarithmic}) rendered no midpoint swatch"
            );
        }
    }

    #[test]
    fn exported_colorbar_uses_long_name_and_units_without_a_log_suffix() {
        let settings = Settings::load().unwrap();
        let value_name = "Calibrated spectral radiance";
        let value_units = "W m-2 sr-1 nm-1";
        let mut context = context();
        for logarithmic in [false, true] {
            let mut logarithmic = logarithmic;
            let mut state = ColorbarState::default();
            let mut resolved = state.resolve(
                &settings,
                Some((1.0, 100.0)),
                QuantileRanges::default(),
                logarithmic,
            );
            let ui = context.frame();
            let _style = apply_gui_style(ui, &settings);
            ui.window("Exported colorbar")
                .size([300.0, 600.0], Condition::Always)
                .build(|| {
                    draw_value_badge(
                        ui,
                        &settings.palette,
                        [20.0, 20.0],
                        [320.0, 420.0],
                        value_name,
                        Some(value_units),
                    );
                    draw_colorbar(
                        ui,
                        ColorbarDrawContext {
                            id: "export",
                            origin: [20.0, 20.0],
                            size: [plot_value_panel_width(ui), 500.0],
                            value_units: Some(value_units),
                            state: &mut state,
                            resolved: &mut resolved,
                            logarithmic: &mut logarithmic,
                            pending: false,
                            presentation: ColorbarPresentation {
                                preset: settings.data_colormap(),
                                palette: &settings.palette,
                                decimals: 2,
                                tutorial_tips: false,
                                show_toggle: false,
                                drag_enabled: false,
                            },
                        },
                    );
                });
            drop(_style);
            context.end_frame();
        }
    }

    #[test]
    fn unit_field_tips_omit_unity_units() {
        assert_eq!(
            limit_field_tip("Lower color limit", Some("1")),
            "Lower color limit."
        );
        assert_eq!(
            limit_field_tip("Lower color limit", Some("K")),
            "Lower color limit (K)."
        );
    }

    #[test]
    fn colorbar_handles_drag_independently_and_scale_the_colormap() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Auto;
        settings.colorbar_range_drag = true;
        let mut context = context();
        let mut state = ColorbarState::default();
        let mut logarithmic = false;
        let origin = [20.0, 20.0];
        let size = [126.0, 500.0];
        let title_y = origin[1] + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP;
        let bar_top = title_y + PLOT_BUTTON_HEIGHT + COLORBAR_CONTROL_GAP + 3.0;
        let bar_bottom = origin[1] + size[1] - 3.0;
        let bar_height = bar_bottom - bar_top;
        let bar_x = origin[0] + 13.0;

        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context.io_mut().add_mouse_pos_event([bar_x, bar_top]);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_pos_event([bar_x, bar_top + bar_height * 0.5]);
        let resolved = draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        assert!(resolved.fixed);
        assert!(matches!(resolved.mode, ColorRangeMode::Custom { .. }));
        assert!(matches!(
            state.selected_mode(&settings),
            ColorRangeMode::Custom { .. }
        ));
        let range = resolved.range.unwrap();
        assert!(range.0.abs() < 1e-6);
        assert!((range.1 - 50.0).abs() < 1.0, "upper handle: {range:?}");
        assert_eq!(color_fraction(50.0, resolved.range, false), 1.0);
        assert_eq!(color_fraction(0.0, resolved.range, false), 0.0);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);

        context.io_mut().add_mouse_pos_event([bar_x, bar_bottom]);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_pos_event([bar_x, bar_top + bar_height * 0.75]);
        let resolved = draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        let range = resolved.range.unwrap();
        assert!((range.0 - 25.0).abs() < 1.0, "lower handle: {range:?}");
        assert!((range.1 - 50.0).abs() < 1.0, "upper handle: {range:?}");
        assert!(range.0 < range.1);
    }

    #[test]
    fn disabled_colorbar_drag_keeps_the_automatic_range() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Auto;
        settings.colorbar_range_drag = false;
        let mut context = context();
        let mut state = ColorbarState::default();
        let mut logarithmic = false;
        let origin = [20.0, 20.0];
        let size = [126.0, 500.0];
        let title_y = origin[1] + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP;
        let bar_top = title_y + PLOT_BUTTON_HEIGHT + COLORBAR_CONTROL_GAP;
        let bar_bottom = origin[1] + size[1];
        let bar_x = origin[0] + 13.0;

        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context.io_mut().add_mouse_pos_event([bar_x, bar_top]);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_pos_event([bar_x, bar_top + (bar_bottom - bar_top) * 0.5]);
        let resolved = draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        assert!(!resolved.fixed);
        assert_eq!(resolved.range, Some((0.0, 100.0)));
    }

    #[test]
    fn switching_linear_and_log_resets_fixed_colorbar_limits() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Auto;
        settings.colorbar_range_drag = true;
        let mut context = context();
        let mut state = ColorbarState::default();
        state.mode_override = Some(ColorRangeMode::Custom {
            min: 20.0,
            max: 80.0,
        });
        let mut logarithmic = false;
        let auto_range = Some((1.0, 100.0));
        let origin = [20.0, 20.0];
        let size = [126.0, 500.0];
        let toggle_y = origin[1] + 4.0 + PLOT_BUTTON_HEIGHT * 0.5;

        let resolved = draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        assert!(resolved.fixed);
        assert_eq!(resolved.range, Some((20.0, 80.0)));

        context
            .io_mut()
            .add_mouse_pos_event([origin[0] + size[0] - 10.0, toggle_y]);
        draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let resolved = draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        assert!(logarithmic);
        assert!(!resolved.fixed);
        assert_eq!(resolved.mode, ColorRangeMode::Auto);
        assert_eq!(resolved.range, auto_range);

        state.mode_override = Some(ColorRangeMode::Custom {
            min: 10.0,
            max: 90.0,
        });
        let resolved = draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        assert!(resolved.fixed);

        context
            .io_mut()
            .add_mouse_pos_event([origin[0] + 10.0, toggle_y]);
        draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let resolved = draw_test_colorbar_with_auto(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
        );
        assert!(!logarithmic);
        assert!(!resolved.fixed);
        assert_eq!(resolved.mode, ColorRangeMode::Auto);
        assert_eq!(resolved.range, auto_range);
    }

    #[test]
    fn fixed_colorbar_range_maps_the_full_colormap_between_handles() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Auto;
        let mut state = ColorbarState::default();
        state.mode_override = Some(ColorRangeMode::Custom {
            min: 40.0,
            max: 60.0,
        });
        let resolved = state.resolve(
            &settings,
            Some((0.0, 100.0)),
            QuantileRanges::default(),
            false,
        );
        assert_eq!(resolved.range, Some((40.0, 60.0)));
        assert_eq!(
            colorbar_domain(resolved.range, resolved.auto_range),
            Some((0.0, 100.0))
        );
        let (lower, upper) = colorbar_handle_fractions((40.0, 60.0), (0.0, 100.0), false);
        assert!((lower - 0.4).abs() < 1e-6);
        assert!((upper - 0.6).abs() < 1e-6);
        let range = resolved.range;
        assert_eq!(color_fraction(40.0, range, false), 0.0);
        assert!((color_fraction(50.0, range, false) - 0.5).abs() < 1e-6);
        assert_eq!(color_fraction(60.0, range, false), 1.0);
        assert_eq!(color_fraction(0.0, range, false), 0.0);
        assert_eq!(color_fraction(100.0, range, false), 1.0);
    }

    #[test]
    fn logarithmic_colorbar_handles_use_geometric_spacing() {
        let domain = (1.0, 1000.0);
        let (lower, upper) = colorbar_handle_fractions((10.0, 100.0), domain, true);
        assert!((lower - 1.0 / 3.0).abs() < 1e-6);
        assert!((upper - 2.0 / 3.0).abs() < 1e-6);
        let dragged = drag_colorbar_range(
            ColorbarHandle::Upper,
            0.0,
            (10.0, 100.0),
            domain,
            true,
            0.02,
        )
        .unwrap();
        assert!(dragged.0 < dragged.1);
        assert!(dragged.1 > 10.0);
    }

    #[test]
    fn dragging_handles_never_crosses_or_collapses_the_range() {
        let domain = (0.0, 100.0);
        let current = (20.0, 80.0);
        let upper =
            drag_colorbar_range(ColorbarHandle::Upper, 0.0, current, domain, false, 0.05).unwrap();
        assert_eq!(upper.0, 20.0);
        assert!((upper.1 - 25.0).abs() < 1e-4);
        let lower =
            drag_colorbar_range(ColorbarHandle::Lower, 1.0, current, domain, false, 0.05).unwrap();
        assert!((lower.0 - 75.0).abs() < 1e-4);
        assert_eq!(lower.1, 80.0);
        assert!(lower.0 < lower.1);
    }

    #[test]
    fn auto_reset_restores_the_data_range_after_fixed_settings() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Fixed;
        settings.heatmap_value_min = -5.0;
        settings.heatmap_value_max = 5.0;
        let mut state = ColorbarState::default();
        let fixed = state.resolve(
            &settings,
            Some((0.0, 100.0)),
            QuantileRanges::default(),
            false,
        );
        assert!(fixed.fixed);
        assert_eq!(fixed.range, Some((-5.0, 5.0)));
        state.drag = Some(ColorbarDrag {
            handle: ColorbarHandle::Lower,
            domain: (0.0, 100.0),
            start_mouse_y: 0.0,
            moved: true,
        });
        state.limits_editor = Some(ColorbarLimitsEditor::new(
            (-5.0, 5.0),
            [0.0, 0.0],
            [1.0, 1.0],
            ColorbarLimitField::Min,
        ));
        state.reset_to_auto();
        assert!(state.drag.is_none());
        assert!(state.limits_editor.is_none());
        let auto = state.resolve(
            &settings,
            Some((0.0, 100.0)),
            QuantileRanges::default(),
            false,
        );
        assert!(!auto.fixed);
        assert_eq!(auto.range, Some((0.0, 100.0)));
    }

    #[test]
    fn quartile_color_range_uses_configured_quantiles_and_falls_back_while_pending() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Quartile;
        settings.heatmap_quartile_preference = QuartileRangePreference::Quartiles;
        let state = ColorbarState::default();
        let quantiles = QuantileRanges {
            quartiles: Some((25.0, 75.0)),
            percentiles: Some((5.0, 95.0)),
        };
        assert_eq!(state.selected_mode(&settings), ColorRangeMode::Quartile);
        assert!(state.wants_quartiles(&settings));
        assert!(state.needs_auto_range(&settings, QuantileRanges::default(), false));
        assert!(!state.needs_auto_range(&settings, quantiles, false));

        let resolved = state.resolve(&settings, Some((0.0, 100.0)), quantiles, false);
        assert!(resolved.fixed);
        assert_eq!(resolved.range, Some((25.0, 75.0)));
        assert_eq!(resolved.auto_range, Some((0.0, 100.0)));
        assert_eq!(resolved.mode, ColorRangeMode::Quartile);

        let pending = state.resolve(
            &settings,
            Some((0.0, 100.0)),
            QuantileRanges::default(),
            false,
        );
        assert!(!pending.fixed);
        assert_eq!(pending.range, Some((0.0, 100.0)));
        assert_eq!(pending.mode, ColorRangeMode::Quartile);

        settings.heatmap_quartile_preference = QuartileRangePreference::Percentiles2To98;
        let percentiles = state.resolve(&settings, Some((0.0, 100.0)), quantiles, false);
        assert!(percentiles.fixed);
        assert_eq!(percentiles.range, Some((5.0, 95.0)));

        let log_fallback = state.resolve(
            &settings,
            Some((1.0, 100.0)),
            QuantileRanges {
                quartiles: Some((0.0, 50.0)),
                percentiles: Some((0.0, 80.0)),
            },
            true,
        );
        assert!(!log_fallback.fixed);
        assert_eq!(log_fallback.range, Some((1.0, 100.0)));

        settings.heatmap_range_preference = ColorRangePreference::Fixed;
        assert!(!state.wants_quartiles(&settings));
        assert!(!state.needs_auto_range(&settings, quantiles, false));
    }

    #[test]
    fn colorbar_preferred_button_activates_preferred_range_without_cycling() {
        let mut settings = Settings::load().unwrap();
        settings.colorbar_range_drag = true;
        let mut context = context();
        let mut state = ColorbarState::default();
        let mut logarithmic = false;
        let auto_range = Some((0.0, 100.0));
        let quantiles = QuantileRanges {
            quartiles: Some((25.0, 75.0)),
            percentiles: Some((5.0, 95.0)),
        };
        let button_y =
            20.0 + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP + PLOT_BUTTON_HEIGHT * 0.5;

        settings.heatmap_range_preference = ColorRangePreference::Auto;
        settings.heatmap_quartile_preference = QuartileRangePreference::Quartiles;
        let preferred = settings.colorbar_preferred_range();
        assert_eq!(preferred, PreferredColorRange::Full);
        let centers = color_range_button_centers(&mut context, &settings, preferred);
        let (resolved, interaction) = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            [centers[0], button_y],
        );
        assert_eq!(resolved.mode, ColorRangeMode::Auto);
        assert!(!resolved.fixed);
        assert_eq!(resolved.range, auto_range);
        assert_eq!(interaction.preferred_range, None);

        settings.heatmap_range_preference = ColorRangePreference::Quartile;
        settings.heatmap_quartile_preference = QuartileRangePreference::Quartiles;
        state.reset_to_preference();
        let preferred = settings.colorbar_preferred_range();
        assert_eq!(preferred, PreferredColorRange::Quartiles);
        assert_eq!(preferred.label(), "Q1-Q3");
        let centers = color_range_button_centers(&mut context, &settings, preferred);
        let (resolved, interaction) = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            [centers[0], button_y],
        );
        assert_eq!(resolved.mode, ColorRangeMode::Quartile);
        assert!(resolved.fixed);
        assert_eq!(resolved.range, Some((25.0, 75.0)));
        assert_eq!(interaction.preferred_range, None);
        let repeated = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            [centers[0], button_y],
        )
        .0;
        assert_eq!(repeated.mode, ColorRangeMode::Quartile);
        assert_eq!(repeated.range, Some((25.0, 75.0)));

        settings.heatmap_quartile_preference = QuartileRangePreference::Percentiles2To98;
        state.reset_to_preference();
        let preferred = settings.colorbar_preferred_range();
        assert_eq!(preferred, PreferredColorRange::Percentiles2To98);
        assert_eq!(preferred.label(), "2%-98%");
        let centers = color_range_button_centers(&mut context, &settings, preferred);
        let (resolved, _) = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            [centers[0], button_y],
        );
        assert_eq!(resolved.mode, ColorRangeMode::Quartile);
        assert_eq!(resolved.range, Some((5.0, 95.0)));

        state.mode_override = Some(ColorRangeMode::Custom { min: 1.0, max: 2.0 });
        let resolved = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            [centers[0], button_y],
        )
        .0;
        assert_eq!(resolved.mode, ColorRangeMode::Quartile);
        assert_eq!(resolved.range, Some((5.0, 95.0)));
    }

    #[test]
    fn colorbar_range_hover_popup_switches_preferred_range() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Auto;
        settings.heatmap_quartile_preference = QuartileRangePreference::Quartiles;
        settings.colorbar_range_drag = true;
        let mut context = context();
        let mut state = ColorbarState::default();
        let mut logarithmic = false;
        let auto_range = Some((0.0, 100.0));
        let quantiles = QuantileRanges {
            quartiles: Some((25.0, 75.0)),
            percentiles: Some((5.0, 95.0)),
        };
        let button_y =
            20.0 + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP + PLOT_BUTTON_HEIGHT * 0.5;
        let popup_row_height = PLOT_BUTTON_HEIGHT + COMPACT_ITEM_SPACING[1];
        let popup_y = 20.0
            + COLOR_SCALE_TOGGLE_HEIGHT
            + COLOR_SCALE_TOGGLE_GAP
            + PLOT_BUTTON_HEIGHT
            + ITEM_SPACING[1];
        let popup_x = 20.0 + PANEL_PADDING[0] + RANGE_POPUP_WIDTH * 0.5;
        let option = |index: usize| {
            [
                popup_x,
                popup_y
                    + PANEL_PADDING[1]
                    + popup_row_height * index as f32
                    + PLOT_BUTTON_HEIGHT * 0.5,
            ]
        };

        let trigger = color_range_button_centers(
            &mut context,
            &settings,
            settings.colorbar_preferred_range(),
        )[0];
        context.io_mut().add_mouse_pos_event([trigger, button_y]);
        draw_test_colorbar_with_quantile_ranges(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
        );
        let (resolved, interaction) = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            option(1),
        );
        assert_eq!(
            interaction.preferred_range,
            Some(PreferredColorRange::Percentiles2To98)
        );
        assert_eq!(
            resolved.preferred_range,
            PreferredColorRange::Percentiles2To98
        );
        assert_eq!(resolved.mode, ColorRangeMode::Quartile);
        assert!(resolved.fixed);
        assert_eq!(resolved.range, Some((5.0, 95.0)));

        settings.heatmap_range_preference = ColorRangePreference::Quartile;
        settings.heatmap_quartile_preference = QuartileRangePreference::Percentiles2To98;
        let trigger = color_range_button_centers(
            &mut context,
            &settings,
            settings.colorbar_preferred_range(),
        )[0];
        context.io_mut().add_mouse_pos_event([trigger, button_y]);
        draw_test_colorbar_with_quantile_ranges(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
        );
        let (resolved, interaction) = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            option(2),
        );
        assert_eq!(
            interaction.preferred_range,
            Some(PreferredColorRange::Quartiles)
        );
        assert_eq!(resolved.mode, ColorRangeMode::Quartile);
        assert_eq!(resolved.range, Some((25.0, 75.0)));

        settings.heatmap_quartile_preference = QuartileRangePreference::Quartiles;
        let trigger = color_range_button_centers(
            &mut context,
            &settings,
            settings.colorbar_preferred_range(),
        )[0];
        context.io_mut().add_mouse_pos_event([trigger, button_y]);
        draw_test_colorbar_with_quantile_ranges(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
        );
        let (resolved, interaction) = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            option(0),
        );
        assert_eq!(interaction.preferred_range, Some(PreferredColorRange::Full));
        assert_eq!(resolved.mode, ColorRangeMode::Auto);
        assert!(!resolved.fixed);
        assert_eq!(resolved.range, auto_range);
    }

    #[test]
    fn colorbar_custom_button_opens_and_commits_exact_limit_editor() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Auto;
        settings.colorbar_range_drag = true;
        let mut context = context();
        let mut state = ColorbarState::default();
        let mut logarithmic = false;
        let auto_range = Some((0.0, 100.0));
        let quantiles = QuantileRanges {
            quartiles: Some((25.0, 75.0)),
            percentiles: Some((5.0, 95.0)),
        };
        let button_y =
            20.0 + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP + PLOT_BUTTON_HEIGHT * 0.5;
        let centers = color_range_button_centers(
            &mut context,
            &settings,
            settings.colorbar_preferred_range(),
        );
        let (resolved, interaction) = click_test_colorbar_position_with_quantiles(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles,
            [centers[1], button_y],
        );
        assert!(matches!(resolved.mode, ColorRangeMode::Custom { .. }));
        assert!(resolved.fixed);
        assert_eq!(resolved.range, auto_range);
        assert_eq!(interaction.preferred_range, None);
        let editor = state
            .limits_editor
            .as_mut()
            .expect("custom editor should open");
        assert_eq!(editor.min, "0");
        assert_eq!(editor.max, "100");
        editor.min = "15".into();
        editor.max = "85".into();
        editor.focus = Some(ColorbarLimitField::Min);

        draw_test_colorbar_with_ranges(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles.quartiles,
        );
        draw_test_colorbar_with_ranges(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles.quartiles,
        );
        context.io_mut().add_key_event(Key::Enter, true);
        let resolved = draw_test_colorbar_with_ranges(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles.quartiles,
        );
        context.io_mut().add_key_event(Key::Enter, false);
        draw_test_colorbar_with_ranges(
            &mut context,
            &settings,
            &mut state,
            &mut logarithmic,
            auto_range,
            quantiles.quartiles,
        );
        assert!(state.limits_editor.is_none());
        assert_eq!(
            resolved.mode,
            ColorRangeMode::Custom {
                min: 15.0,
                max: 85.0
            }
        );
        assert!(resolved.fixed);
        assert_eq!(resolved.range, Some((15.0, 85.0)));
    }

    #[test]
    fn colorbar_labels_stay_ordered_and_drop_midpoint_when_short() {
        let centers = colorbar_label_centers(0.0, 100.0, 12.0, [45.0, 50.0, 55.0]);
        let centers = centers.map(Option::unwrap);
        assert!(centers[0] < centers[1]);
        assert!(centers[1] < centers[2]);
        assert!(centers[0] >= 6.0 && centers[2] <= 94.0);
        let short = colorbar_label_centers(0.0, 30.0, 12.0, [2.0, 15.0, 28.0]);
        assert!(short[0].is_some());
        assert!(short[1].is_none());
        assert!(short[2].is_some());
    }

    #[test]
    fn colorbar_controls_keep_padding_and_align_with_the_figure_bottom() {
        let origin = [20.0, 20.0];
        let size = [126.0, 500.0];
        let geometry = colorbar_vertical_geometry(origin, size, true, true);
        let buttons_bottom = geometry.top_y + PLOT_BUTTON_HEIGHT;
        let upper_handle_top = geometry.bar_top - geometry.handle_pad;
        assert!((upper_handle_top - buttons_bottom - COLORBAR_CONTROL_GAP).abs() < 1e-6);
        assert!(COLORBAR_CONTROL_GAP > PLOT_CONTROL_GAP);
        assert!(upper_handle_top > buttons_bottom);
        assert!((geometry.bar_bottom + geometry.handle_pad - (origin[1] + size[1])).abs() < 1e-6);

        let label_height = 14.0;
        let labels = colorbar_label_centers(
            geometry.bar_top,
            geometry.bar_bottom,
            label_height,
            [
                geometry.bar_top,
                (geometry.bar_top + geometry.bar_bottom) * 0.5,
                geometry.bar_bottom,
            ],
        );
        let vmin_bottom = labels[2].expect("Vmin label") + label_height * 0.5;
        assert!((vmin_bottom + geometry.handle_pad - (origin[1] + size[1])).abs() < 1e-6);

        let no_drag = colorbar_vertical_geometry(origin, size, true, false);
        assert_eq!(no_drag.bar_bottom, origin[1] + size[1]);
        assert!(
            (no_drag.bar_top - (no_drag.top_y + PLOT_BUTTON_HEIGHT + COLORBAR_CONTROL_GAP)).abs()
                < 1e-6
        );
    }

    #[test]
    fn editable_limit_text_round_trips_with_scientific_extremes() {
        for value in [
            0.0,
            -12.5,
            0.0001,
            0.0000123456,
            123456.0,
            1.2345678901234567e-12,
            9.87654321e20,
        ] {
            let text = format_editable_limit(value);
            let parsed = text.parse::<f64>().unwrap();
            assert_eq!(parsed, value, "round trip for {text}");
        }
        assert!(format_editable_limit(1e-8).contains('e'));
        assert!(format_editable_limit(1e9).contains('e'));
    }

    #[test]
    fn limit_editor_commit_updates_fixed_range_or_reports_error() {
        let mut editor = ColorbarLimitsEditor::new(
            (0.0, 100.0),
            [0.0, 0.0],
            [1.0, 1.0],
            ColorbarLimitField::Min,
        );
        assert_eq!(editor.min, "0");
        assert_eq!(editor.max, "100");
        editor.min = "12.5".into();
        editor.max = "87.5".into();
        assert_eq!(apply_limits_editor(&mut editor, false), Some((12.5, 87.5)));
        assert!(editor.error.is_none());
        editor.min = "90".into();
        assert_eq!(apply_limits_editor(&mut editor, false), None);
        assert_eq!(editor.error.as_deref(), Some("Vmin must be below Vmax."));
        editor.min = "0".into();
        assert_eq!(apply_limits_editor(&mut editor, true), None);
        assert_eq!(
            editor.error.as_deref(),
            Some("Log limits must be positive.")
        );
    }

    #[test]
    fn clicking_colorbar_limit_label_opens_exact_limit_editor() {
        let mut settings = Settings::load().unwrap();
        settings.heatmap_range_preference = ColorRangePreference::Auto;
        settings.colorbar_range_drag = true;
        let mut context = context();
        let mut state = ColorbarState::default();
        let mut logarithmic = false;
        let origin = [20.0, 20.0];
        let title_y = origin[1] + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP;
        let bar_top = title_y + PLOT_BUTTON_HEIGHT + COLORBAR_CONTROL_GAP + 3.0;
        let label_click = [origin[0] + 2.0 + 22.0 + 8.0 + 4.0, bar_top];

        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context.io_mut().add_mouse_pos_event(label_click);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let resolved = draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        let editor = state
            .limits_editor
            .as_ref()
            .expect("limit editor should open");
        assert_eq!(editor.min, "0");
        assert_eq!(editor.max, "100");
        assert!(editor.focus.is_none());
        assert!(!resolved.fixed);
        assert_eq!(resolved.range, Some((0.0, 100.0)));

        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context.io_mut().add_input_characters_utf8("42");
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        assert_eq!(
            state.limits_editor.as_ref().unwrap().max,
            "42",
            "focused Vmax field should accept typed input"
        );
        context.io_mut().add_key_event(Key::Enter, true);
        let resolved = draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        context.io_mut().add_key_event(Key::Enter, false);
        draw_test_colorbar(&mut context, &settings, &mut state, &mut logarithmic);
        assert!(state.limits_editor.is_none());
        assert!(resolved.fixed);
        assert_eq!(resolved.range, Some((0.0, 42.0)));
    }
}
