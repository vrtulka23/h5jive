//! Shared interface spacing, typography, and style scopes.
//!
//! These roles preserve the established desktop layout. Plot geometry, data
//! colors, and view-specific size limits remain with their existing owners.
use super::*;

pub(crate) struct GuiSpacing {
    pub(crate) table_cell_padding_x: f32,
    pub(crate) table_cell_padding_y: f32,
    pub(crate) panel_padding_x: f32,
    pub(crate) panel_padding_y: f32,
    pub(crate) browser_panel_padding_x: f32,
    pub(crate) browser_panel_padding_y: f32,
    pub(crate) panel_gap: f32,
    pub(crate) control_inline_gap: f32,
    pub(crate) control_frame_padding_x: f32,
    pub(crate) control_frame_padding_y: f32,
    pub(crate) compact_item_spacing_x: f32,
    pub(crate) compact_item_spacing_y: f32,
    pub(crate) content_padding_x: f32,
    pub(crate) content_padding_y: f32,
    pub(crate) code_block_padding_x: f32,
    pub(crate) code_block_padding_y: f32,
    pub(crate) tip_section_gap: f32,
    pub(crate) plot_button_height: f32,
    pub(crate) plot_value_panel_width: f32,
}

mod compiled_spacing {
    include!(concat!(env!("OUT_DIR"), "/compiled_gui_spacing.rs"));
}
use compiled_spacing::GUI_SPACING;

pub(in crate::app) const TABLE_CELL_PADDING: [f32; 2] = [
    GUI_SPACING.table_cell_padding_x,
    GUI_SPACING.table_cell_padding_y,
];
pub(in crate::app) const PANEL_PADDING: [f32; 2] =
    [GUI_SPACING.panel_padding_x, GUI_SPACING.panel_padding_y];
pub(in crate::app) const BROWSER_PANEL_PADDING: [f32; 2] = [
    GUI_SPACING.browser_panel_padding_x,
    GUI_SPACING.browser_panel_padding_y,
];
pub(in crate::app) const PANEL_GAP: f32 = GUI_SPACING.panel_gap;
pub(in crate::app) const ITEM_SPACING: [f32; 2] = [PANEL_GAP; 2];
pub(in crate::app) const CONTROL_INLINE_GAP: f32 = GUI_SPACING.control_inline_gap;
pub(in crate::app) const CONTROL_FRAME_PADDING: [f32; 2] = [
    GUI_SPACING.control_frame_padding_x,
    GUI_SPACING.control_frame_padding_y,
];
pub(in crate::app) const COMPACT_ITEM_SPACING: [f32; 2] = [
    GUI_SPACING.compact_item_spacing_x,
    GUI_SPACING.compact_item_spacing_y,
];
pub(in crate::app) const CONTROL_INNER_SPACING: [f32; 2] = COMPACT_ITEM_SPACING;
pub(in crate::app) const CONTROL_TABLE_PADDING: [f32; 2] = [PANEL_GAP * 0.5; 2];
pub(in crate::app) const DIALOG_PADDING: [f32; 2] =
    [GUI_SPACING.content_padding_x, GUI_SPACING.content_padding_y];
pub(in crate::app) const TOOLTIP_PADDING: [f32; 2] = DIALOG_PADDING;
pub(in crate::app) const CODE_BLOCK_PADDING: [f32; 2] = [
    GUI_SPACING.code_block_padding_x,
    GUI_SPACING.code_block_padding_y,
];
pub(in crate::app) const TIP_SECTION_GAP: f32 = GUI_SPACING.tip_section_gap;
pub(in crate::app) const PLOT_BUTTON_HEIGHT: f32 = GUI_SPACING.plot_button_height;
pub(in crate::app) const PLOT_BADGE_INSET: f32 = 12.0;
pub(in crate::app) const PLOT_BADGE_PADDING: f32 = 11.0;
pub(in crate::app) const PLOT_BADGE_LINE_GAP: f32 = 3.0;
pub(in crate::app) const PLOT_BADGE_ROUNDING: f32 = 4.0;
pub(in crate::app) const PLOT_BADGE_ALPHA: f32 = 0.90;
// Zero-padding wrappers are structural rather than density preferences.
pub(in crate::app) const FLUSH_PADDING: [f32; 2] = [0.0; 2];
pub(in crate::app) const FLUSH_ITEM_SPACING: [f32; 2] = [0.0; 2];

pub(in crate::app) struct GuiStyleScope<'ui> {
    _variables: Vec<dear_app::imgui::StyleStackToken<'ui>>,
    _colors: ThemeColors<'ui>,
}

impl Drop for GuiStyleScope<'_> {
    fn drop(&mut self) {
        // Dear ImGui tokens must close in reverse creation order, including
        // when a caller returns early from drawing a panel.
        while let Some(token) = self._variables.pop() {
            drop(token);
        }
    }
}

/// The application shell owns interface chrome and the default spacing once.
pub(in crate::app) fn apply_gui_style<'ui>(ui: &'ui Ui, settings: &Settings) -> GuiStyleScope<'ui> {
    let palette = &settings.palette;
    let control_base = mix_color(palette.panel, [1.0, 1.0, 1.0, 1.0], 0.055);
    let control_bg = control_base;
    let control_hover = mix_color(control_base, palette.text, 0.08);
    let control_active = mix_color(control_base, palette.text, 0.14);
    let button_bg = mix_color(control_base, palette.accent, 0.16);
    let button_hover = palette.accent;
    let accent_active = mix_color(palette.accent, palette.text, 0.18);
    let button_active = accent_active;
    let slider_grab = mix_color(control_base, palette.accent, 0.58);
    let text_selected_bg = mix_color(control_bg, palette.accent, 0.45);
    let colors = ThemeColors(
        [
            (StyleColor::Text, palette.text),
            (StyleColor::TextDisabled, palette.muted),
            (StyleColor::WindowBg, palette.background),
            (StyleColor::ChildBg, palette.background),
            (StyleColor::PopupBg, palette.panel),
            (StyleColor::MenuBarBg, palette.panel),
            (StyleColor::TitleBg, palette.panel),
            (StyleColor::TitleBgActive, palette.panel),
            (StyleColor::FrameBg, control_bg),
            (StyleColor::FrameBgHovered, control_hover),
            (StyleColor::FrameBgActive, control_active),
            (StyleColor::Button, button_bg),
            (StyleColor::ButtonHovered, button_hover),
            (StyleColor::ButtonActive, button_active),
            (StyleColor::CheckMark, palette.accent),
            (StyleColor::CheckboxSelectedBg, button_bg),
            (StyleColor::SliderGrab, slider_grab),
            (StyleColor::SliderGrabActive, palette.accent),
            (StyleColor::Header, palette.panel),
            (StyleColor::HeaderHovered, control_hover),
            (StyleColor::HeaderActive, control_active),
            (StyleColor::Tab, palette.panel),
            (StyleColor::TabHovered, palette.view_hover),
            (StyleColor::TabSelected, palette.accent),
            (StyleColor::TableHeaderBg, palette.panel),
            (StyleColor::TableRowBg, palette.background),
            (StyleColor::TableRowBgAlt, palette.table_row_alt),
            (StyleColor::Border, palette.border),
            (StyleColor::TableBorderStrong, palette.border),
            (StyleColor::TableBorderLight, palette.border),
            (StyleColor::Separator, palette.border),
            (StyleColor::ScrollbarBg, palette.background),
            (StyleColor::ScrollbarGrab, control_bg),
            (StyleColor::ScrollbarGrabHovered, control_hover),
            (StyleColor::ScrollbarGrabActive, palette.accent),
            (StyleColor::ResizeGrip, control_bg),
            (StyleColor::ResizeGripHovered, palette.accent),
            (StyleColor::ResizeGripActive, accent_active),
            (StyleColor::SeparatorHovered, palette.accent),
            (StyleColor::SeparatorActive, accent_active),
            (StyleColor::TextSelectedBg, text_selected_bg),
            (StyleColor::InputTextCursor, palette.accent),
            (StyleColor::NavCursor, palette.accent),
        ]
        .into_iter()
        .map(|(name, color)| ui.push_style_color(name, color))
        .collect(),
    );

    let rounding = settings.profiles[settings.active_profile].rounding;
    let variables = [
        StyleVar::WindowRounding(rounding),
        StyleVar::ChildRounding(rounding),
        StyleVar::FrameRounding(rounding),
        StyleVar::PopupRounding(rounding),
        StyleVar::TabRounding(rounding),
        StyleVar::GrabRounding(rounding),
        StyleVar::ScrollbarRounding(rounding),
        StyleVar::CellPadding(TABLE_CELL_PADDING),
        StyleVar::WindowPadding(PANEL_PADDING),
        StyleVar::ItemSpacing(ITEM_SPACING),
        StyleVar::FramePadding(CONTROL_FRAME_PADDING),
        StyleVar::ItemInnerSpacing(CONTROL_INNER_SPACING),
    ]
    .into_iter()
    .map(|value| ui.push_style_var(value))
    .collect();
    GuiStyleScope {
        _variables: variables,
        _colors: colors,
    }
}

pub(in crate::app) fn compact_controls(ui: &Ui) -> dear_app::imgui::StyleStackToken<'_> {
    ui.push_style_var(StyleVar::ItemSpacing(COMPACT_ITEM_SPACING))
}

/// Form/dialog content and tooltips share this inset; simple prompts retain
/// the normal panel inset rather than receiving a second nested margin.
pub(in crate::app) fn dialog_padding(ui: &Ui) -> dear_app::imgui::StyleStackToken<'_> {
    ui.push_style_var(StyleVar::WindowPadding(DIALOG_PADDING))
}

/// Native button chrome for non-data choices. Selected controls use the same
/// active color as ordinary buttons; hover, press, rounding, and focus remain
/// owned by the global theme. Data-class buttons keep their semantic colors.
pub(in crate::app) fn draw_choice_button(
    ui: &Ui,
    label: &str,
    size: [f32; 2],
    selected: bool,
) -> bool {
    let _selected = selected
        .then(|| ui.push_style_color(StyleColor::Button, ui.style_color(StyleColor::ButtonActive)));
    ui.button_with_size(label, size)
}

pub(in crate::app) const PLOT_CONTROL_GAP: f32 = CONTROL_INLINE_GAP;
pub(in crate::app) const SEGMENTED_TOGGLE_GAP: f32 = PLOT_CONTROL_GAP;

pub(in crate::app) fn segmented_toggle_min_width<const N: usize>(
    ui: &Ui,
    labels: [&str; N],
) -> f32 {
    let padding = 2.0 * ui.clone_style().frame_padding()[0];
    let label_widths = labels.map(|label| ui.calc_text_size(label)[0] + padding);
    label_widths.iter().sum::<f32>() + SEGMENTED_TOGGLE_GAP * (N.saturating_sub(1) as f32)
}

pub(in crate::app) fn segmented_toggle_segment_widths<const N: usize>(
    ui: &Ui,
    width: f32,
    labels: [&str; N],
) -> [f32; N] {
    let padding = 2.0 * ui.clone_style().frame_padding()[0];
    let minimum = labels.map(|label| ui.calc_text_size(label)[0] + padding);
    let available = (width - SEGMENTED_TOGGLE_GAP * (N.saturating_sub(1) as f32)).max(2.0);
    let required: f32 = minimum.iter().sum();
    if required <= 0.0 {
        return minimum;
    }
    if available >= required {
        let extra = (available - required) / N.max(1) as f32;
        minimum.map(|width| width + extra)
    } else {
        let scale = available / required;
        minimum.map(|width| width * scale)
    }
}

/// The same fixed width in every figure view, with room for every segmented label.
pub(in crate::app) fn plot_value_panel_width(ui: &Ui) -> f32 {
    let color_range_width = PreferredColorRange::ALL
        .into_iter()
        .map(|preference| segmented_toggle_min_width(ui, [preference.label(), "Custom"]))
        .fold(0.0, f32::max);
    GUI_SPACING
        .plot_value_panel_width
        .max(segmented_toggle_min_width(ui, VALUE_ENCODING_LABELS))
        .max(segmented_toggle_min_width(ui, COLOR_SCALE_LABELS))
        .max(color_range_width)
}

/// Native segmented buttons show every option and highlight the selected one.
/// Returns the segment clicked this frame, including an already selected one.
pub(in crate::app) fn draw_segmented_toggle<const N: usize>(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    selected: usize,
    labels: [&str; N],
    tips: [&str; N],
    tutorial_tips: bool,
) -> Option<usize> {
    draw_segmented_choices(
        ui,
        id,
        origin,
        width,
        selected,
        labels,
        tips,
        tutorial_tips,
        None,
    )
}

/// Icon-only segments retain named hover tips, selection styling and keyboard focus.
pub(in crate::app) fn draw_segmented_icon_toggle<const N: usize>(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    selected: usize,
    labels: [&str; N],
    tips: [&str; N],
    tutorial_tips: bool,
    mut draw_icon: impl FnMut(&Ui, usize, [f32; 2], [f32; 2]),
) -> Option<usize> {
    draw_segmented_choices(
        ui,
        id,
        origin,
        width,
        selected,
        labels,
        tips,
        tutorial_tips,
        Some(&mut draw_icon),
    )
}

fn draw_segmented_choices<const N: usize>(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    selected: usize,
    labels: [&str; N],
    tips: [&str; N],
    tutorial_tips: bool,
    mut draw_icon: Option<&mut dyn FnMut(&Ui, usize, [f32; 2], [f32; 2])>,
) -> Option<usize> {
    let _id = ui.push_id(id);
    let _padding = ui.push_style_var(StyleVar::FramePadding(CONTROL_FRAME_PADDING));
    ui.set_cursor_screen_pos(origin);
    let current = selected.min(N.saturating_sub(1));
    let segment_widths = segmented_toggle_segment_widths(
        ui,
        width,
        if draw_icon.is_some() { [""; N] } else { labels },
    );
    let mut clicked_index = None;
    for (index, label) in labels.into_iter().enumerate() {
        if index > 0 {
            ui.same_line_with_spacing(0.0, SEGMENTED_TOGGLE_GAP);
        }
        let icon_label = draw_icon.is_some().then(|| format!("##{label}"));
        let clicked = draw_choice_button(
            ui,
            icon_label.as_deref().unwrap_or(label),
            [segment_widths[index], PLOT_BUTTON_HEIGHT],
            index == current,
        );
        if let Some(draw_icon) = &mut draw_icon {
            draw_icon(ui, index, ui.item_rect_min(), ui.item_rect_max());
        }
        let tutorial = if index == current {
            format!("Current selection: {label}.")
        } else {
            format!("Click to select {label}.")
        };
        item_tip(ui, tutorial_tips, tips[index], &tutorial);
        if clicked {
            clicked_index = Some(index);
        }
    }
    clicked_index
}

pub(in crate::app) fn section_title(ui: &Ui, palette: &Palette, text: impl AsRef<str>) {
    ui.text_colored(palette.accent, text.as_ref());
}

pub(in crate::app) fn section_heading(ui: &Ui, palette: &Palette, text: impl AsRef<str>) {
    ui.spacing();
    section_title(ui, palette, text);
}

pub(in crate::app) fn muted_text(ui: &Ui, palette: &Palette, text: impl AsRef<str>) {
    ui.text_colored(palette.muted, text.as_ref());
}

pub(in crate::app) fn muted_paragraph(ui: &Ui, palette: &Palette, text: impl AsRef<str>) {
    let _text = ui.push_style_color(StyleColor::Text, palette.muted);
    ui.text_wrapped(text.as_ref());
}

pub(in crate::app) fn empty_state(ui: &Ui, palette: &Palette, text: impl AsRef<str>) {
    muted_paragraph(ui, palette, text);
}

/// Persistent form validation and actionable panel errors. Transient failures
/// still go through NoticeCenter and its existing bubble styling.
pub(in crate::app) fn inline_error(ui: &Ui, palette: &Palette, text: impl AsRef<str>) {
    let _text = ui.push_style_color(StyleColor::Text, palette.notice_error);
    ui.text_wrapped(text.as_ref());
}

/// Common two-column property layout used by File, Attributes, and Statistics.
pub(in crate::app) fn begin_property_table<'ui>(
    ui: &'ui Ui,
    id: &str,
    key_label: &str,
    max_width: f32,
) -> Option<dear_app::imgui::TableToken<'ui>> {
    begin_property_table_with_min_key_width(ui, id, key_label, max_width, 0.0)
}

pub(in crate::app) fn required_property_key_width(ui: &Ui, labels: &[&str]) -> f32 {
    labels
        .iter()
        .map(|label| ui.calc_text_size(*label)[0])
        .fold(0.0, f32::max)
        + 2.0 * TABLE_CELL_PADDING[0]
        + 1.0
}

fn property_table_key_width(content_width: f32, min_key_width: f32) -> f32 {
    let default_key_width = (content_width * 0.36).clamp(50.0, 108.0);
    if min_key_width > default_key_width {
        let balanced_cap = ((content_width - 2.0 * PANEL_GAP) * 0.46).max(default_key_width);
        min_key_width.min(balanced_cap)
    } else {
        default_key_width
    }
}

/// Property table variant for panels with known long labels such as Statistics.
pub(in crate::app) fn begin_property_table_with_min_key_width<'ui>(
    ui: &'ui Ui,
    id: &str,
    key_label: &str,
    max_width: f32,
    min_key_width: f32,
) -> Option<dear_app::imgui::TableToken<'ui>> {
    let table = ui.begin_table_with_flags(
        id,
        2,
        TableOptions::new()
            .flags(TableFlags::ROW_BG | TableFlags::BORDERS_INNER_H | TableFlags::NO_HOST_EXTEND_X)
            .sizing_policy(TableSizingPolicy::FixedFit),
    )?;
    let width = ui.content_region_avail()[0].min(max_width);
    let key_width = property_table_key_width(width, min_key_width);
    ui.table_setup_column_fixed_width(key_label, TableColumnFlags::NONE, key_width);
    ui.table_setup_column_fixed_width(
        "Value",
        TableColumnFlags::NONE,
        (width - key_width - 2.0 * PANEL_GAP).max(24.0),
    );
    Some(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context};
    use std::path::Path;

    fn context() -> Context {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1000.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        context
    }

    #[test]
    fn figure_value_panel_stays_fixed_and_fits_both_encoding_segments_on_one_row() {
        let mut context = context();
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        let _style = apply_gui_style(&ui, &settings);
        let mut widths = Vec::new();
        for canvas_width in [400.0, 600.0, 900.0] {
            ui.window(format!("Figure {canvas_width}"))
                .size([canvas_width, 500.0], Condition::Always)
                .build(|| {
                    let width = plot_value_panel_width(&ui);
                    ui.child_window("Value panel")
                        .size([width, 400.0])
                        .build(&ui, || {
                            let inner_width = ui.content_region_avail()[0];
                            let segment_widths = segmented_toggle_segment_widths(
                                &ui,
                                inner_width,
                                VALUE_ENCODING_LABELS,
                            );
                            assert!(
                                (segment_widths[0] + segment_widths[1] + SEGMENTED_TOGGLE_GAP
                                    - inner_width)
                                    .abs()
                                    < 0.5
                            );
                            for (width, label) in
                                segment_widths.into_iter().zip(VALUE_ENCODING_LABELS)
                            {
                                let required = ui.calc_text_size(label)[0]
                                    + 2.0 * ui.clone_style().frame_padding()[0];
                                assert!(width >= required - 0.5);
                            }
                            let mut encoding = h5jive_data::ValueEncoding::Physical;
                            draw_value_encoding_toggle(
                                &ui,
                                &mut encoding,
                                inner_width,
                                false,
                                "fixed_panel_encoding",
                            );
                            assert_eq!(
                                ui.item_rect_size(),
                                [segment_widths[1], PLOT_BUTTON_HEIGHT]
                            );
                        });
                    widths.push(width);
                });
        }
        assert!(widths.windows(2).all(|pair| pair[0] == pair[1]));
    }

    #[test]
    fn compiled_spacing_parameters_accept_edits_and_reject_invalid_insets() {
        let build = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/build/DIPfile");
        let parse = |overrides: &str| {
            let mut project = scinumtools3::Project::new().unwrap();
            project.add_project(&build).unwrap();
            project.add_override(overrides).unwrap();
            project.parse().map(|_| project)
        };
        let project = parse("gui_spacing.panel_gap = 11.0\ngui_spacing.panel_padding_x = 14.0\ngui_spacing.content_padding_y = 16.0\n").unwrap();
        assert_eq!(
            project
                .node("gui_spacing.panel_gap")
                .unwrap()
                .as_f64()
                .unwrap(),
            11.0
        );
        assert_eq!(
            project
                .node("gui_spacing.panel_padding_x")
                .unwrap()
                .as_f64()
                .unwrap(),
            14.0
        );
        assert_eq!(
            project
                .node("gui_spacing.content_padding_y")
                .unwrap()
                .as_f64()
                .unwrap(),
            16.0
        );
        assert!(parse("gui_spacing.panel_gap = -1.0\n").is_err());
        assert!(parse("gui_spacing.content_padding_y = 65.0\n").is_err());
    }

    #[test]
    fn gui_style_restores_parent_after_nested_panels() {
        let mut context = context();
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        let original = ui.clone_style();
        let original_text = ui.style_color(StyleColor::Text);
        let original_button = ui.style_color(StyleColor::Button);
        {
            let _style = apply_gui_style(&ui, &settings);
            ui.window("Shared style")
                .size([400.0, 300.0], Condition::Always)
                .build(|| {
                    // Established visual defaults survive the extraction.
                    assert_eq!(ui.clone_style().window_padding(), PANEL_PADDING);
                    assert_eq!(ui.clone_style().item_spacing(), ITEM_SPACING);
                    assert_eq!(ui.clone_style().cell_padding(), TABLE_CELL_PADDING);
                    assert_eq!(ui.clone_style().frame_padding(), CONTROL_FRAME_PADDING);
                    let button = ui.style_color(StyleColor::Button);
                    {
                        let _compact = compact_controls(&ui);
                        let _inset = dialog_padding(&ui);
                        assert_eq!(ui.clone_style().item_spacing(), COMPACT_ITEM_SPACING);
                        ui.child_window("Dialog content")
                            .size([300.0, 120.0])
                            .child_flags(ChildFlags::ALWAYS_USE_WINDOW_PADDING)
                            .build(&ui, || {
                                assert_eq!(ui.cursor_pos(), DIALOG_PADDING);
                                inline_error(&ui, &settings.palette, "Invalid input");
                                assert_eq!(ui.style_color(StyleColor::Text), settings.palette.text);
                                assert_eq!(ui.style_color(StyleColor::Button), button);
                            });
                    }
                    assert_eq!(ui.clone_style().item_spacing(), ITEM_SPACING);
                    assert_eq!(ui.clone_style().window_padding(), PANEL_PADDING);
                });
        }
        let restored = ui.clone_style();
        assert_eq!(restored.window_padding(), original.window_padding());
        assert_eq!(restored.item_spacing(), original.item_spacing());
        assert_eq!(restored.cell_padding(), original.cell_padding());
        assert_eq!(restored.frame_padding(), original.frame_padding());
        assert_eq!(restored.item_inner_spacing(), original.item_inner_spacing());
        assert_eq!(restored.frame_rounding(), original.frame_rounding());
        assert_eq!(ui.style_color(StyleColor::Text), original_text);
        assert_eq!(ui.style_color(StyleColor::Button), original_button);
    }

    #[test]
    fn shared_text_and_property_rows_wrap_in_narrow_panels() {
        let mut context = context();
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        let _style = apply_gui_style(&ui, &settings);
        let text = "A long property value that must wrap across several lines in a narrow inspector panel without overlapping the next row.";
        for width in [220.0, 600.0] {
            ui.window(format!("Inspector {width}"))
                .size([width, 500.0], Condition::Always)
                .build(|| {
                    let start = ui.cursor_pos();
                    ui.text_wrapped(text);
                    let ordinary_size = ui.item_rect_size();
                    ui.set_cursor_pos(start);
                    empty_state(&ui, &settings.palette, text);
                    assert_eq!(ui.item_rect_size(), ordinary_size);
                    ui.set_cursor_pos(start);
                    inline_error(&ui, &settings.palette, text);
                    assert_eq!(ui.item_rect_size(), ordinary_size);
                    assert_eq!(ui.style_color(StyleColor::Text), settings.palette.text);

                    if let Some(_table) = begin_property_table(&ui, "Properties", "Property", 520.0)
                    {
                        ui.table_next_row();
                        ui.table_next_column();
                        ui.text("Description");
                        ui.table_next_column();
                        let value_left = ui.cursor_screen_pos()[0];
                        let value_right = value_left + ui.content_region_avail()[0];
                        ui.text_wrapped(text);
                        let value_bottom = ui.item_rect_max()[1];
                        assert!(ui.item_rect_max()[0] <= value_right + 1.0);
                        assert!(ui.item_rect_size()[1] > ui.text_line_height());
                        ui.table_next_row();
                        ui.table_next_column();
                        assert!(ui.cursor_screen_pos()[1] > value_bottom);
                        ui.text("Units");
                        ui.table_next_column();
                        assert!((ui.cursor_screen_pos()[0] - value_left).abs() < 0.5);
                        ui.text("m/s");
                    } else {
                        panic!("property table was clipped at width {width}");
                    }
                });
        }
    }

    #[test]
    fn property_row_keys_wrap_instead_of_clipping_in_narrow_panels() {
        let mut context = context();
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        let _style = apply_gui_style(&ui, &settings);
        let line_height = ui.text_line_height();
        ui.window("Narrow property keys")
            .size([220.0, 300.0], Condition::Always)
            .build(|| {
                let start = ui.cursor_screen_pos();
                if let Some(_table) = begin_property_table(&ui, "ShortKeyTable", "Property", 520.0)
                {
                    detail_row(&ui, "Shape", "None");
                }
                let short_height = ui.cursor_screen_pos()[1] - start[1];
                for (index, key) in ["Compression / filters", "# Outliers (approx.)"]
                    .into_iter()
                    .enumerate()
                {
                    ui.set_cursor_screen_pos(start);
                    let table_id = format!("LongKeyTable{index}");
                    if let Some(_table) = begin_property_table(&ui, &table_id, "Property", 520.0) {
                        detail_row(&ui, key, "None");
                    }
                    let long_height = ui.cursor_screen_pos()[1] - start[1];
                    assert!(
                        long_height > short_height + line_height * 0.5,
                        "long property key {key:?} should wrap instead of clipping"
                    );
                }
            });
    }

    #[test]
    fn statistics_key_column_balances_keys_and_values() {
        let mut context = context();
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        let _style = apply_gui_style(&ui, &settings);
        let min_key_width =
            required_property_key_width(&ui, &["Compression / filters", "# Outliers (approx.)"]);
        for content_width in [270.0, 284.0] {
            let key_width = property_table_key_width(content_width, min_key_width);
            let value_width = content_width - key_width - 2.0 * PANEL_GAP;
            assert!(
                value_width > key_width,
                "values should get more room than keys at {content_width}px"
            );
            assert!(key_width < min_key_width);
        }
        assert_eq!(
            property_table_key_width(420.0, min_key_width),
            min_key_width
        );
    }

    #[test]
    fn statistics_key_column_fits_long_labels_when_panel_is_wide() {
        let mut context = context();
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        let _style = apply_gui_style(&ui, &settings);
        let outlier = "# Outliers (approx.)";
        let compression = "Compression / filters";
        let min_key_width = required_property_key_width(&ui, &[outlier, compression]);
        ui.window("Statistics key column")
            .size([436.0, 300.0], Condition::Always)
            .build(|| {
                fn height(
                    ui: &Ui,
                    start: [f32; 2],
                    id: &str,
                    key: &str,
                    min_key_width: f32,
                ) -> f32 {
                    ui.set_cursor_screen_pos(start);
                    if let Some(_table) = begin_property_table_with_min_key_width(
                        ui,
                        id,
                        "Statistic",
                        420.0,
                        min_key_width,
                    ) {
                        detail_row(ui, key, "None");
                    }
                    ui.cursor_screen_pos()[1] - start[1]
                }

                let start = ui.cursor_screen_pos();
                let short_height = height(&ui, start, "Short", "Shape", min_key_width);
                for (index, key) in [outlier, compression].into_iter().enumerate() {
                    let long_height =
                        height(&ui, start, &format!("Long{index}"), key, min_key_width);
                    assert!(
                        (long_height - short_height).abs() < 0.5,
                        "{key:?} should fit on one line in a wide statistics panel"
                    );
                }
            });
    }
}
