use super::*;

/// Draw a non-interactive circled `?` hint for static content that needs a
/// brief explanation. Returns whether the hint was rendered.
pub(super) fn tutorial_hint(ui: &Ui, palette: &Palette, tutorial_tips: bool, text: &str) -> bool {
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
pub(super) fn help_title(ui: &Ui, palette: &Palette, text: &str) {
    section_title(ui, palette, text);
}

/// Draw a help-popup section heading in the palette accent color.
pub(super) fn help_heading(ui: &Ui, palette: &Palette, text: &str) {
    section_heading(ui, palette, text);
}

/// Draw wrapped explanatory help text with secondary emphasis.
pub(super) fn help_paragraph(ui: &Ui, palette: &Palette, text: &str) {
    muted_paragraph(ui, palette, text);
}

/// Draw a framed, copy-ready code example for help popups.
pub(super) fn help_code_block(ui: &Ui, palette: &Palette, id: &str, code: &str) {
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
pub(super) fn help_link(ui: &Ui, palette: &Palette, label: &str, url: &str) {
    let _link = ui.push_style_color(StyleColor::TextLink, palette.accent);
    ui.text_link_open_url(label, url);
}

fn file_browser_program() -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    {
        Some("open")
    }
    #[cfg(target_os = "windows")]
    {
        Some("explorer")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Some("xdg-open")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        None
    }
}

fn file_browser_command(directory: &std::path::Path) -> std::io::Result<std::process::Command> {
    let program = file_browser_program().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "no system file browser is available for this platform",
        )
    })?;
    let mut command = std::process::Command::new(program);
    command.arg(directory);
    Ok(command)
}

pub(super) fn open_directory_in_file_browser(directory: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        file_browser_command(directory)?.spawn()?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let status = file_browser_command(directory)?.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "{} exited with {status}",
                file_browser_program().unwrap_or("file browser")
            )))
        }
    }
}

/// Draw a sampled or native heatmap with the same ImPlot settings in core views and plugins.
pub(super) fn plot_heatmap_grid(
    plot_ui: &PlotScope<'_>,
    label: &str,
    values: &[f64],
    grid: [usize; 2],
    range: (f64, f64),
    bounds: [f64; 4],
    logarithmic: bool,
) {
    let scale = sanitize_color_range(Some(range), logarithmic).unwrap_or(if logarithmic {
        (1.0, 10.0)
    } else {
        (0.0, 1.0)
    });
    let scale = if logarithmic {
        (scale.0.ln(), scale.1.ln())
    } else {
        scale
    };
    let transformed = logarithmic.then(|| {
        values
            .iter()
            .map(|&value| {
                if value.is_finite() && value > 0.0 {
                    value.ln()
                } else {
                    scale.0
                }
            })
            .collect::<Vec<_>>()
    });
    let plotted = transformed.as_deref().unwrap_or(values);
    HeatmapPlot::new(label, plotted, grid[0], grid[1])
        .with_item_flags(ItemFlags::NO_LEGEND)
        .with_scale(scale.0, scale.1)
        .with_bounds(bounds[0], bounds[1], bounds[2], bounds[3])
        .without_value_labels()
        .plot(plot_ui);
}

/// Cover a filtered heatmap cell through its outer pixels so the underlying
/// ImPlot rectangle cannot leave a colored seam at fractional pixel edges.
fn heatmap_cell_rect(first: [f32; 2], last: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    (
        [first[0].min(last[0]).floor(), first[1].min(last[1]).floor()],
        [first[0].max(last[0]).ceil(), first[1].max(last[1]).ceil()],
    )
}

pub(super) fn cover_heatmap_cell(
    draw: &DrawListMut<'_>,
    first: [f32; 2],
    last: [f32; 2],
    color: [f32; 4],
) {
    let (min, max) = heatmap_cell_rect(first, last);
    draw.add_rect(min, max, color).filled(true).build();
}

pub(super) fn control_action_width(ui: &Ui, settings: &Settings) -> f32 {
    settings
        .update_button_width
        .min(ui.content_region_avail()[0] * 0.3)
}

pub(super) struct ControlColumns<'ui> {
    _table: dear_app::imgui::TableToken<'ui>,
    _cell_padding: dear_app::imgui::StyleStackToken<'ui>,
    pub(super) stacked: bool,
}

fn begin_stacked_controls<'ui>(
    ui: &'ui Ui,
    id: &str,
) -> Option<(
    dear_app::imgui::TableToken<'ui>,
    dear_app::imgui::StyleStackToken<'ui>,
)> {
    let cell_padding = ui.push_style_var(StyleVar::CellPadding(CONTROL_TABLE_PADDING));
    let table = ui.begin_table(id, 1)?;
    ui.table_setup_column_stretch_weight("Controls", TableColumnFlags::NONE, 1.0);
    ui.table_next_row();
    ui.table_next_column();
    Some((table, cell_padding))
}

pub(super) fn begin_control_columns<'ui>(
    ui: &'ui Ui,
    id: &str,
    action_width: f32,
    min_controls_width: f32,
) -> Option<ControlColumns<'ui>> {
    let width = ui.content_region_avail()[0].max(1.0);
    let action_width = action_width.max(1.0);
    let stacked = width < min_controls_width + action_width + PANEL_GAP;
    if stacked {
        return begin_stacked_controls(ui, id).map(|(table, cell_padding)| ControlColumns {
            _table: table,
            _cell_padding: cell_padding,
            stacked: true,
        });
    }
    let cell_padding = ui.push_style_var(StyleVar::CellPadding(CONTROL_TABLE_PADDING));
    let table = ui.begin_table(id, 2)?;
    ui.table_setup_column_fixed_width(
        "Controls",
        TableColumnFlags::NONE,
        (width - action_width - PANEL_GAP).max(1.0),
    );
    ui.table_setup_column_fixed_width("Actions", TableColumnFlags::NONE, action_width);
    ui.table_next_row();
    ui.table_next_column();
    Some(ControlColumns {
        _table: table,
        _cell_padding: cell_padding,
        stacked: false,
    })
}

pub(super) fn begin_control_columns_with_special<'ui>(
    ui: &'ui Ui,
    id: &str,
    special_width: f32,
    action_width: f32,
    min_controls_width: f32,
) -> Option<ControlColumns<'ui>> {
    let width = ui.content_region_avail()[0].max(1.0);
    let action_width = action_width.max(1.0);
    let special_width = special_width.max(1.0);
    let stacked = width < min_controls_width + special_width + action_width + 2.0 * PANEL_GAP;
    if stacked {
        return begin_stacked_controls(ui, id).map(|(table, cell_padding)| ControlColumns {
            _table: table,
            _cell_padding: cell_padding,
            stacked: true,
        });
    }
    let cell_padding = ui.push_style_var(StyleVar::CellPadding(CONTROL_TABLE_PADDING));
    let table = ui.begin_table(id, 3)?;
    ui.table_setup_column_fixed_width(
        "Controls",
        TableColumnFlags::NONE,
        (width - special_width - action_width - 2.0 * PANEL_GAP).max(1.0),
    );
    ui.table_setup_column_fixed_width("Special", TableColumnFlags::NONE, special_width);
    ui.table_setup_column_fixed_width("Update", TableColumnFlags::NONE, action_width);
    ui.table_next_row();
    ui.table_next_column();
    Some(ControlColumns {
        _table: table,
        _cell_padding: cell_padding,
        stacked: false,
    })
}

pub(super) fn draw_control_surface(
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

/// A passive status badge anchored inside the figure, clear of its right rail.
pub(super) fn draw_render_badge(
    ui: &Ui,
    draw: &DrawListMut<'_>,
    min: [f32; 2],
    max: [f32; 2],
    status: &str,
    detail: &str,
    palette: &Palette,
) {
    let status_size = ui.calc_text_size(status);
    let detail_size = ui.calc_text_size(detail);
    let width = status_size[0].max(detail_size[0]) + 22.0;
    let height = status_size[1] + detail_size[1] + 19.0;
    if max[0] - min[0] < width + 24.0 || max[1] - min[1] < height + 24.0 {
        return;
    }
    let left = max[0] - width - 12.0;
    let top = min[1] + 12.0;
    let mut background = palette.panel;
    background[3] = 0.90;
    draw_control_surface(
        draw,
        [left, top],
        [left + width, top + height],
        background,
        palette.border,
        4.0,
    );
    draw.add_text([left + 11.0, top + 7.0], palette.accent, status);
    draw.add_text(
        [left + 11.0, top + 10.0 + status_size[1]],
        palette.text,
        detail,
    );
}

pub(super) fn geo_render_badge(data: &MapData, current: bool) -> (&'static str, String) {
    let status = if !current {
        "Updating"
    } else if data.preview {
        "Preview"
    } else if data.aggregated {
        "Aggregated"
    } else if data.sampled {
        "Sampled"
    } else {
        "Native"
    };
    let unit = if data.aggregated { "cells" } else { "points" };
    (status, format!("{} {unit}", data.points.len()))
}

pub(super) fn draw_plot_navigation(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    zoom: f32,
    tutorial_tips: bool,
    center_available: Option<bool>,
) -> PlotNavAction {
    ui.set_cursor_screen_pos(origin);
    let _padding = ui.push_style_var(StyleVar::FramePadding(CONTROL_FRAME_PADDING));
    let reset_width = width.max(1.0);
    let reset = ui.button_with_size(
        format!("Zoom reset##plot_nav_{id}"),
        [reset_width, PLOT_BUTTON_HEIGHT],
    );
    item_tip(
        ui,
        tutorial_tips,
        "Restore the initial view",
        "Return to the initial zoom and position.",
    );
    let center = if let Some(available) = center_available {
        ui.set_cursor_screen_pos([origin[0], origin[1] + PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP]);
        let _disabled = ui.begin_disabled_with_cond(!available);
        let clicked = ui.button_with_size(
            format!("Center##plot_nav_center_{id}"),
            [reset_width, PLOT_BUTTON_HEIGHT],
        );
        item_tip(
            ui,
            tutorial_tips,
            "Center on the selected dataset",
            "Recenter the view and fit the selected dataset's extent.",
        );
        clicked
    } else {
        false
    };
    ui.set_cursor_screen_pos([
        origin[0],
        origin[1]
            + (1 + usize::from(center_available.is_some())) as f32
                * (PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP),
    ]);
    let label = format!("{zoom:.1}×");
    let button_width =
        ((width - ui.calc_text_size(&label)[0] - 2.0 * CONTROL_INLINE_GAP) * 0.5).max(1.0);
    let out = ui.button_with_size(
        format!("<##plot_nav_out_{id}"),
        [button_width, PLOT_BUTTON_HEIGHT],
    );
    item_tip(
        ui,
        tutorial_tips,
        "",
        "Zoom out to see more of the dataset.",
    );
    ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
    let label_size = ui.calc_text_size(&label);
    ui.dummy([label_size[0], PLOT_BUTTON_HEIGHT]);
    let label_min = ui.item_rect_min();
    ui.get_window_draw_list().add_text(
        [
            label_min[0],
            label_min[1] + (PLOT_BUTTON_HEIGHT - label_size[1]) * 0.5,
        ],
        ui.style_color(StyleColor::Text),
        &label,
    );
    ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
    let inside = ui.button_with_size(
        format!(">##plot_nav_in_{id}"),
        [button_width, PLOT_BUTTON_HEIGHT],
    );
    item_tip(ui, tutorial_tips, "", "Zoom in for more detail.");
    if reset {
        PlotNavAction::Reset
    } else if center {
        PlotNavAction::Center
    } else if out {
        PlotNavAction::ZoomOut
    } else if inside {
        PlotNavAction::ZoomIn
    } else {
        PlotNavAction::None
    }
}

pub(super) fn draw_visibility_navigation(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    zoom: f32,
    visibility: &mut ValueVisibility,
    palette: &Palette,
    tutorial_tips: bool,
    center_available: Option<bool>,
    encoding_supported: bool,
) -> (PlotNavAction, ValueVisibilityChange) {
    ui.set_cursor_screen_pos(origin);
    let mut changed = visibility.draw_panel(ui, palette, width, tutorial_tips);
    let nav = draw_plot_navigation(
        ui,
        id,
        [
            origin[0],
            origin[1] + value_grid_height() + PLOT_CONTROL_GAP,
        ],
        width,
        zoom,
        tutorial_tips,
        center_available,
    );
    if encoding_supported {
        ui.set_cursor_screen_pos([
            origin[0],
            origin[1] + plot_nav_height(false, center_available.is_some()),
        ]);
        changed.encoding_changed = draw_value_encoding_toggle(
            ui,
            &mut visibility.encoding,
            width,
            tutorial_tips,
            &format!("value_encoding_{id}"),
        );
        changed.changed |= changed.encoding_changed;
    }
    (nav, changed)
}

pub(super) const COLOR_SCALE_LABELS: [&str; 2] = ["Linear", "Log"];
pub(super) const COLOR_SCALE_TOGGLE_GAP: f32 = PLOT_CONTROL_GAP;

pub(super) const COLOR_SCALE_TOGGLE_HEIGHT: f32 = PLOT_BUTTON_HEIGHT;

/// Two native segments select linear or logarithmic scaling.
pub(super) fn draw_color_scale_toggle(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    logarithmic: &mut bool,
    tutorial_tips: bool,
) -> bool {
    draw_segmented_toggle(
        ui,
        id,
        origin,
        width,
        logarithmic,
        COLOR_SCALE_LABELS,
        [
            "Use equal value spacing.",
            "Use logarithmic spacing over positive finite values.",
        ],
        tutorial_tips,
    )
}

#[cfg(test)]
mod navigation_tests {
    use super::*;
    use dear_app::imgui::{Condition, Context, MouseButton};

    fn plot_controls_context() -> Context {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 700.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        context
    }

    #[test]
    fn value_filter_grid_places_all_zero_above_positive_negative() {
        let mut context = plot_controls_context();
        let settings = Settings::load().unwrap();
        let mut visibility = ValueVisibility::default();
        let draw = |context: &mut Context, visibility: &mut ValueVisibility| {
            let ui = context.frame();
            let _style = apply_gui_style(ui, &settings);
            ui.window("Value filter order")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 400.0], Condition::Always)
                .build(|| {
                    ui.set_cursor_screen_pos([20.0, 40.0]);
                    visibility.draw_panel(ui, &settings.palette, 126.0, false);
                });
            drop(_style);
            context.end_frame();
        };
        let click = |context: &mut Context, visibility: &mut ValueVisibility, point: [f32; 2]| {
            context.io_mut().add_mouse_pos_event(point);
            draw(context, visibility);
            context
                .io_mut()
                .add_mouse_button_event(MouseButton::Left, true);
            draw(context, visibility);
            context
                .io_mut()
                .add_mouse_button_event(MouseButton::Left, false);
            draw(context, visibility);
        };
        draw(&mut context, &mut visibility);
        let top = 40.0 + PLOT_BUTTON_HEIGHT * 0.5;
        let second = top + PLOT_BUTTON_HEIGHT + PANEL_GAP;
        click(&mut context, &mut visibility, [45.0, top]);
        assert!(!visibility.any_enabled(), "top-left None hides all classes");
        click(&mut context, &mut visibility, [120.0, top]);
        assert!(visibility.zero && !visibility.positive && !visibility.negative);
        click(&mut context, &mut visibility, [45.0, second]);
        assert!(visibility.zero && visibility.positive && !visibility.negative);
        click(&mut context, &mut visibility, [120.0, second]);
        assert!(visibility.zero && visibility.positive && visibility.negative);
        assert!(!visibility.nan && !visibility.fill);
        click(&mut context, &mut visibility, [45.0, top]);
        assert!(
            visibility.all_enabled(),
            "top-left All restores all classes"
        );
    }

    #[test]
    fn encoding_and_scale_choices_are_adjacent_and_keep_independent_state() {
        let settings = Settings::load().unwrap();
        let panel_width = {
            let mut measurement_context = plot_controls_context();
            let ui = measurement_context.frame();
            let width = {
                let _style = apply_gui_style(&ui, &settings);
                plot_value_panel_width(&ui)
            };
            measurement_context.end_frame();
            width
        };
        for width in [panel_width, panel_width + 32.0] {
            let mut context = plot_controls_context();
            let mut visibility = ValueVisibility::default();
            let mut logarithmic = false;
            let draw = |context: &mut Context,
                        visibility: &mut ValueVisibility,
                        logarithmic: &mut bool| {
                let mut result = (ValueVisibilityChange::default(), false, [[0.0; 2]; 4]);
                {
                    let ui = context.frame();
                    let _style = apply_gui_style(ui, &settings);
                    ui.window("Plot modes")
                        .position([0.0, 0.0], Condition::Always)
                        .size([300.0, 600.0], Condition::Always)
                        .build(|| {
                            let normal = ui.style_color(StyleColor::Button);
                            let origin = [20.0, 40.0];
                            let encoding_top = origin[1] + plot_nav_height(false, false);
                            let scale_top = origin[1] + plot_nav_height(true, false);
                            let (_, changed) = draw_visibility_navigation(
                                ui,
                                "modes",
                                origin,
                                width,
                                1.0,
                                visibility,
                                &settings.palette,
                                false,
                                None,
                                true,
                            );
                            let encoding_min = ui.item_rect_min();
                            let encoding_max = ui.item_rect_max();
                            assert!(
                                (encoding_min[1] - encoding_top).abs() < 0.5,
                                "Physical/Stored must stay on one row at the shared figure-panel width"
                            );
                            assert!(
                                (encoding_max[1] - encoding_min[1] - PLOT_BUTTON_HEIGHT).abs()
                                    < 0.5
                            );
                            assert!((scale_top - encoding_max[1] - PLOT_CONTROL_GAP).abs() < 0.5);
                            let scale_changed = draw_color_scale_toggle(
                                ui,
                                "scale",
                                [origin[0], scale_top],
                                width,
                                logarithmic,
                                false,
                            );
                            let scale_min = ui.item_rect_min();
                            let scale_max = ui.item_rect_max();
                            assert!((scale_max[1] - scale_min[1] - PLOT_BUTTON_HEIGHT).abs() < 0.5);
                            assert!(
                                (scale_max[1] - scale_top - COLOR_SCALE_TOGGLE_HEIGHT)
                                    .abs()
                                    < 0.5
                            );
                            assert_eq!(ui.style_color(StyleColor::Button), normal);
                            let encoding_layout =
                                segmented_toggle_segment_widths(ui, width, VALUE_ENCODING_LABELS);
                            let scale_layout =
                                segmented_toggle_segment_widths(ui, width, COLOR_SCALE_LABELS);
                            let center = |left: f32, segment_width: f32, top: f32| {
                                [
                                    origin[0] + left + segment_width * 0.5,
                                    top + PLOT_BUTTON_HEIGHT * 0.5,
                                ]
                            };
                            result = (
                                changed,
                                scale_changed,
                                [
                                    center(0.0, encoding_layout[0], encoding_top),
                                    center(
                                        encoding_layout[0] + SEGMENTED_TOGGLE_GAP,
                                        encoding_layout[1],
                                        encoding_top,
                                    ),
                                    center(0.0, scale_layout[0], scale_top),
                                    center(
                                        scale_layout[0] + SEGMENTED_TOGGLE_GAP,
                                        scale_layout[1],
                                        scale_top,
                                    ),
                                ],
                            );
                        });
                }
                context.end_frame();
                result
            };
            let (_, _, points) = draw(&mut context, &mut visibility, &mut logarithmic);
            let [physical, stored, linear, log] = points;
            let click = |context: &mut Context,
                         visibility: &mut ValueVisibility,
                         logarithmic: &mut bool,
                         point: [f32; 2]| {
                context.io_mut().add_mouse_pos_event(point);
                draw(context, visibility, logarithmic);
                context
                    .io_mut()
                    .add_mouse_button_event(MouseButton::Left, true);
                draw(context, visibility, logarithmic);
                context
                    .io_mut()
                    .add_mouse_button_event(MouseButton::Left, false);
                draw(context, visibility, logarithmic)
            };
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, stored);
            assert!(changed.encoding_changed && changed.changed);
            assert!(!scale_changed && !logarithmic);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Stored);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, stored);
            assert!(!changed.encoding_changed && !changed.changed);
            assert!(!scale_changed && !logarithmic);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Stored);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, physical);
            assert!(changed.encoding_changed && changed.changed);
            assert!(!scale_changed && !logarithmic);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Physical);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, physical);
            assert!(!changed.encoding_changed && !changed.changed);
            assert!(!scale_changed && !logarithmic);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, log);
            assert!(scale_changed && logarithmic);
            assert!(!changed.encoding_changed);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Physical);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, log);
            assert!(!scale_changed && logarithmic);
            assert!(!changed.encoding_changed);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, linear);
            assert!(scale_changed && !logarithmic);
            assert!(!changed.encoding_changed);
        }
    }

    #[test]
    fn file_name_opens_picker_while_file_icon_selects_root() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/arrays/space_demo.hdf5");
        let file = File::open(&path).unwrap();
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut selected = None;
        let draw = |context: &mut Context, selected: &mut Option<Selection>| {
            let ui = context.frame();
            let mut clicked_name = false;
            let mut name_x = 0.0;
            let mut icon_x = 0.0;
            let mut row_y = 0.0;
            ui.window("File tree click")
                .position([0.0, 0.0], Condition::Always)
                .size([400.0, 150.0], Condition::Always)
                .build(|| {
                    let row_x = ui.cursor_screen_pos()[0];
                    let prefix = tree_label_prefix(ui, row_x, false);
                    name_x = row_x + ui.calc_text_size(format!("{prefix}X"))[0]
                        - ui.calc_text_size("X")[0];
                    icon_x = tree_icon_x(ui, row_x, false, false);
                    clicked_name = draw_file_root(ui, &file, 0, selected, false, &palette);
                    row_y = (ui.item_rect_min()[1] + ui.item_rect_max()[1]) * 0.5;
                });
            context.end_frame();
            (clicked_name, name_x, icon_x, row_y)
        };
        let (_, name_x, icon_x, row_y) = draw(&mut context, &mut selected);
        context.io_mut().add_mouse_pos_event([name_x + 4.0, row_y]);
        draw(&mut context, &mut selected);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        let pressed = draw(&mut context, &mut selected).0;
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let released = draw(&mut context, &mut selected).0;
        assert!(pressed || released);
        assert!(selected.is_none());
        context.io_mut().add_mouse_pos_event([icon_x + 5.0, row_y]);
        draw(&mut context, &mut selected);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, &mut selected);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut context, &mut selected);
        assert_eq!(
            selected.as_ref().map(|selection| selection.path.as_str()),
            Some("/")
        );
    }

    #[test]
    fn globe_center_button_reports_center_action() {
        use dear_app::imgui::MouseButton;

        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([300.0, 200.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let draw = |context: &mut Context| {
            let ui = context.frame();
            let mut action = PlotNavAction::None;
            ui.window("Globe navigation")
                .position([0.0, 0.0], Condition::Always)
                .size([200.0, 140.0], Condition::Always)
                .build(|| {
                    action = draw_plot_navigation(
                        ui,
                        "globe",
                        [20.0, 40.0],
                        110.0,
                        1.0,
                        false,
                        Some(true),
                    );
                });
            context.end_frame();
            action
        };
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context.io_mut().add_mouse_pos_event([105.0, 80.0]);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        assert_eq!(draw(&mut context), PlotNavAction::Center);
        context.io_mut().add_mouse_pos_event([45.0, 50.0]);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        assert_eq!(draw(&mut context), PlotNavAction::Reset);
    }

    #[test]
    fn value_table_row_height_is_stable_while_editing() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut next_row_positions = Vec::new();
        let mut cell_bounds = Vec::new();
        for editing in [false, true] {
            let ui = context.frame();
            ui.window("Stable value rows")
                .size([400.0, 200.0], Condition::Always)
                .build(|| {
                    let _padding = ui.push_style_var(StyleVar::CellPadding(TABLE_CELL_PADDING));
                    if let Some(_table) = ui.begin_table("values", 1) {
                        let row_height = ui.frame_height() + 2.0 * TABLE_CELL_PADDING[1];
                        ui.table_next_row_with_flags(TableRowFlags::NONE, row_height);
                        ui.table_next_column();
                        if editing {
                            let mut value = "42".to_owned();
                            ui.set_next_item_width(120.0);
                            ui.input_text("##cell", &mut value).build();
                        } else {
                            let _align = ui.push_style_var(StyleVar::ButtonTextAlign([0.5, 0.5]));
                            ui.button_with_size("42##cell", [120.0, ui.frame_height()]);
                        }
                        cell_bounds.push((ui.item_rect_min(), ui.item_rect_max()));
                        ui.table_next_row_with_flags(TableRowFlags::NONE, row_height);
                        ui.table_next_column();
                        ui.text("next row");
                        next_row_positions.push(ui.item_rect_min()[1]);
                    }
                });
            context.end_frame();
        }
        assert_eq!(next_row_positions.len(), 2);
        assert!((next_row_positions[0] - next_row_positions[1]).abs() < 0.5);
        for axis in 0..2 {
            assert!((cell_bounds[0].0[axis] - cell_bounds[1].0[axis]).abs() < 0.5);
            assert!((cell_bounds[0].1[axis] - cell_bounds[1].1[axis]).abs() < 0.5);
        }
    }

    #[test]
    fn selected_group_and_dataset_render_without_scope_errors() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/arrays/space_demo.hdf5");
        let file = File::open(&path).unwrap();
        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 400.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut geolocation_cache = HashMap::new();
        for selected_path in ["/observations", "/observations/swath_2d"] {
            let mut selected = Some(Selection {
                file: 0,
                path: selected_path.into(),
            });
            let ui = context.frame();
            ui.window("Selected tree row").build(|| {
                for entry in &file.tree.children {
                    draw_entry(
                        ui,
                        entry,
                        &file,
                        0,
                        false,
                        &mut selected,
                        &mut geolocation_cache,
                        &mut HashMap::new(),
                        &mut NoticeCenter::default(),
                        true,
                        &settings.dataset_rules,
                        true,
                        settings.tutorial_tips,
                        &settings.palette,
                    );
                }
            });
            context.end_frame();
        }
    }

    #[test]
    fn double_click_on_selected_dataset_requests_reload() {
        use dear_app::imgui::MouseButton;

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/arrays/space_demo.hdf5");
        let file = File::open(&path).unwrap();
        let entry = find_entry(&file.tree, "/observations/swath_2d").unwrap();
        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut selection = Some(Selection {
            file: 0,
            path: entry.path.clone(),
        });
        let mut geolocation_cache = HashMap::new();
        fn draw(
            context: &mut Context,
            entry: &Entry,
            file: &File,
            selection: &mut Option<Selection>,
            geolocation_cache: &mut HashMap<(usize, String), Option<Geolocation>>,
            settings: &Settings,
        ) -> (bool, ([f32; 2], [f32; 2])) {
            let ui = context.frame();
            let mut reload = false;
            let mut bounds = ([0.0; 2], [0.0; 2]);
            ui.window("Double click dataset")
                .position([0.0, 0.0], Condition::Always)
                .size([400.0, 200.0], Condition::Always)
                .build(|| {
                    reload = draw_entry(
                        ui,
                        entry,
                        &file,
                        0,
                        false,
                        selection,
                        geolocation_cache,
                        &mut HashMap::new(),
                        &mut NoticeCenter::default(),
                        true,
                        &settings.dataset_rules,
                        true,
                        false,
                        &settings.palette,
                    );
                    bounds = (ui.item_rect_min(), ui.item_rect_max());
                });
            context.end_frame();
            (reload, bounds)
        }
        let (_, (min, max)) = draw(
            &mut context,
            entry,
            &file,
            &mut selection,
            &mut geolocation_cache,
            &settings,
        );
        let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
        context.io_mut().add_mouse_pos_event(center);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert!(
            !draw(
                &mut context,
                entry,
                &file,
                &mut selection,
                &mut geolocation_cache,
                &settings
            )
            .0
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        assert!(
            !draw(
                &mut context,
                entry,
                &file,
                &mut selection,
                &mut geolocation_cache,
                &settings
            )
            .0
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert!(
            draw(
                &mut context,
                entry,
                &file,
                &mut selection,
                &mut geolocation_cache,
                &settings
            )
            .0
        );
    }

    #[test]
    fn dataset_icon_sits_below_parent_folder_icon() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        ui.window("Tree alignment").build(|| {
            let folder_row_x = ui.cursor_screen_pos()[0];
            let folder_icon_x = tree_icon_x(ui, folder_row_x, true, false);
            let root_prefix = tree_label_prefix(ui, folder_row_x, false);
            let root_name_x = folder_row_x + ui.calc_text_size(format!("{root_prefix}X"))[0]
                - ui.calc_text_size("X")[0];
            let root_geo_icon_right = tree_icon_x(ui, folder_row_x, false, false) + 29.0;
            assert!(root_name_x >= root_geo_icon_right + 6.0);
            let node = ui
                .tree_node_config("folder")
                .opened(true, Condition::Always)
                .push();
            if let Some(_node) = node {
                let dataset_row_x = ui.cursor_screen_pos()[0];
                let prefix = tree_label_prefix(ui, dataset_row_x, true);
                let name_x = dataset_row_x + ui.calc_text_size(format!("{prefix}X"))[0]
                    - ui.calc_text_size("X")[0];
                let geo_icon_right = tree_icon_x(ui, dataset_row_x, false, true) + 29.0;
                assert!(name_x >= geo_icon_right + 6.0);
                assert!((name_x - root_name_x).abs() <= ui.calc_text_size(" ")[0].max(4.0));
                ui.selectable_config("dataset").build();
                let dataset_icon_x = tree_icon_x(ui, dataset_row_x, false, true);
                assert!((dataset_icon_x - folder_icon_x).abs() < 0.5);
            } else {
                panic!("folder should be open");
            }
        });
    }

    #[test]
    fn root_dataset_icon_aligns_with_root_group_icon() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        ui.window("Root tree alignment").build(|| {
            let group_row_x = ui.cursor_screen_pos()[0];
            let group_icon_x = tree_icon_x(ui, group_row_x, true, false);
            ui.tree_node_config("group")
                .opened(false, Condition::Always)
                .push();
            let dataset_row_x = ui.cursor_screen_pos()[0];
            let dataset_icon_x = tree_icon_x(ui, dataset_row_x, false, false);
            assert!((dataset_icon_x - group_icon_x).abs() < 0.5);
        });
    }

    #[test]
    fn dimension_scale_entries_use_the_dimension_icon() {
        let mut entry = Entry {
            name: "ground_pixel".into(),
            path: "/ground_pixel".into(),
            kind: Kind::Dataset {
                shape: vec![32],
                numeric: true,
            },
            is_dimension_scale: false,
            children: Vec::new(),
        };
        assert_eq!(leaf_tree_icon(&entry), TreeEntryIcon::Dataset);
        entry.is_dimension_scale = true;
        assert_eq!(leaf_tree_icon(&entry), TreeEntryIcon::Dimension);
    }

    #[test]
    fn overlay_navigation_does_not_scroll_a_child_panel() {
        let mut context = Context::create();
        let settings = Settings::load().unwrap();
        let mut visibility = ValueVisibility::default();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([700.0, 500.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        for frame in 0..2 {
            let ui = context.frame();
            ui.window("Volume layout smoke")
                .size([600.0, 400.0], Condition::Always)
                .build(|| {
                    ui.child_window("volume_panel")
                        .size([0.0, 280.0])
                        .build(ui, || {
                            let available = ui.content_region_avail();
                            let origin = ui.cursor_screen_pos();
                            ui.invisible_button(
                                "##volume_orbit",
                                [available[0] - 130.0, available[1] - 2.0],
                            );
                            draw_visibility_navigation(
                                ui,
                                "volume",
                                [origin[0] + available[0] - 126.0, origin[1]],
                                126.0,
                                1.0,
                                &mut visibility,
                                &settings.palette,
                                settings.tutorial_tips,
                                None,
                                false,
                            );
                            if frame == 1 {
                                assert_eq!(ui.scroll_max_y(), 0.0);
                            }
                        });
                });
            context.end_frame();
        }
    }
}

#[cfg(test)]
mod notice_tests {
    use super::*;
    use dear_app::imgui::{Condition, Context, MouseButton};

    #[test]
    fn error_notice_dismisses_over_modal_popup() {
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let message =
            "A long error message that forces the notice to use its maximum width. ".repeat(8);
        let draw = |context: &mut Context, open_dialog: bool| {
            let ui = context.frame();
            let mut result = (0.0, false);
            ui.window("Notice host")
                .position([0.0, 0.0], Condition::Always)
                .size([800.0, 600.0], Condition::Always)
                .build(|| {
                    if open_dialog {
                        ui.open_popup("Modal dialog");
                    }
                    if let Some(_popup) = ui.begin_modal_popup_config("Modal dialog").begin() {
                        ui.text("Dialog content");
                    }
                    result = draw_notice_bubble(
                        &ui,
                        "error",
                        400.0,
                        40.0,
                        &message,
                        NoticeKind::Error,
                        true,
                        &palette,
                        520.0,
                    );
                });
            context.end_frame();
            result
        };

        let (height, _) = draw(&mut context, true);
        assert!(height > 0.0);
        let close = [400.0 + 260.0 - 21.0, 40.0 + height * 0.5];
        context.io_mut().add_mouse_pos_event(close);
        draw(&mut context, false);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, false);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (_, dismissed) = draw(&mut context, false);
        assert!(dismissed, "error notice should dismiss over a modal popup");
    }

    #[test]
    fn error_notice_dismisses_without_a_popup() {
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let message = "Could not read coordinate metadata: not a dataset. ".repeat(8);
        let draw = |context: &mut Context| {
            let ui = context.frame();
            ui.window("Notice host")
                .position([0.0, 0.0], Condition::Always)
                .size([800.0, 600.0], Condition::Always)
                .build(|| {});
            let result = draw_notice_bubble(
                &ui,
                "error",
                400.0,
                40.0,
                &message,
                NoticeKind::Error,
                true,
                &palette,
                520.0,
            );
            context.end_frame();
            result
        };

        let (height, _) = draw(&mut context);
        assert!(height > 0.0);
        context
            .io_mut()
            .add_mouse_pos_event([400.0 + 260.0 - 21.0, 40.0 + height * 0.5]);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (_, dismissed) = draw(&mut context);
        assert!(dismissed, "error notice should dismiss without a popup");
    }

    #[test]
    fn loading_notice_cancels_over_a_modal_popup() {
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let message = "Loading a large dataset from a remote HDF5 file. ".repeat(8);
        let draw = |context: &mut Context| {
            let ui = context.frame();
            let mut result = (0.0, false);
            ui.window("Notice host")
                .position([0.0, 0.0], Condition::Always)
                .size([800.0, 600.0], Condition::Always)
                .build(|| {
                    ui.open_popup("Loading modal dialog");
                    if let Some(_popup) =
                        ui.begin_modal_popup_config("Loading modal dialog").begin()
                    {
                        ui.text("Dialog content");
                    }
                    result = draw_notice_bubble(
                        &ui,
                        "loading",
                        400.0,
                        40.0,
                        &message,
                        NoticeKind::Loading,
                        true,
                        &palette,
                        520.0,
                    );
                });
            context.end_frame();
            result
        };

        let (height, _) = draw(&mut context);
        assert!(height > 0.0);
        let close = [400.0 + 260.0 - 21.0, 40.0 + height * 0.5];
        context.io_mut().add_mouse_pos_event(close);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (_, cancelled) = draw(&mut context);
        assert!(cancelled, "loading notice should cancel over a modal popup");
    }
}

pub(super) fn draw_update_button(ui: &Ui, settings: &Settings, pending: bool) -> bool {
    draw_update_button_with_height(ui, settings, pending, settings.update_button_height)
}

pub(super) fn draw_update_button_with_height(
    ui: &Ui,
    settings: &Settings,
    pending: bool,
    height: f32,
) -> bool {
    let clicked = ui.button_with_size("Update", [ui.content_region_avail()[0].max(1.0), height]);
    if pending {
        let draw = ui.get_window_draw_list();
        draw.add_rect(
            ui.item_rect_min(),
            ui.item_rect_max(),
            settings.palette.accent,
        )
        .rounding(ui.clone_style().frame_rounding())
        .thickness(3.0)
        .build();
        item_tip(
            ui,
            settings.tutorial_tips,
            "Changes pending - click Update",
            "Apply the view controls to refresh what is shown.",
        );
    } else {
        item_tip(
            ui,
            settings.tutorial_tips,
            "",
            "Change a view control, then click Update to redraw.",
        );
    }
    clicked
}

pub(super) fn draw_dialog_button(ui: &Ui, label: &str, size: [f32; 2]) -> bool {
    if size == [0.0, 0.0] {
        ui.button(label)
    } else {
        ui.button_with_size(label, size)
    }
}

pub(super) fn draw_workspace_mode_icon(
    draw: &DrawListMut<'_>,
    mode: WorkspaceMode,
    origin: [f32; 2],
    color: [f32; 4],
) {
    let p = |x: f32, y: f32| [origin[0] + x, origin[1] + y];
    match mode {
        WorkspaceMode::DatasetBrowser => {
            draw.add_rect(p(1.5, 5.0), p(18.5, 17.0), color)
                .rounding(2.0)
                .thickness(1.5)
                .build();
            draw.add_line(p(2.0, 5.0), p(7.0, 5.0), color)
                .thickness(1.5)
                .build();
            draw.add_line(p(3.0, 3.0), p(8.0, 3.0), color)
                .thickness(1.5)
                .build();
            draw.add_line(p(8.0, 3.0), p(10.0, 5.0), color)
                .thickness(1.5)
                .build();
            draw.add_line(p(5.0, 10.0), p(15.0, 10.0), color).build();
            draw.add_line(p(5.0, 13.0), p(12.0, 13.0), color).build();
        }
        WorkspaceMode::DataInspector => {
            draw.add_rect(p(2.0, 2.0), p(13.0, 16.0), color)
                .rounding(1.5)
                .thickness(1.5)
                .build();
            for y in [5.0, 8.0, 11.0] {
                draw.add_line(p(5.0, y), p(10.0, y), color).build();
            }
            draw.add_circle(p(13.0, 12.0), 4.0, color)
                .thickness(1.5)
                .build();
            draw.add_line(p(15.8, 14.8), p(19.0, 18.0), color)
                .thickness(1.5)
                .build();
        }
        WorkspaceMode::PluginLab => {
            draw.add_rect(p(1.5, 3.0), p(9.0, 16.0), color)
                .rounding(1.0)
                .thickness(1.5)
                .build();
            draw.add_rect(p(11.0, 3.0), p(18.5, 16.0), color)
                .rounding(1.0)
                .thickness(1.5)
                .build();
            draw.add_line(p(4.0, 7.0), p(7.0, 7.0), color).build();
            draw.add_line(p(13.5, 7.0), p(16.5, 7.0), color).build();
            draw.add_line(p(4.0, 11.0), p(7.0, 11.0), color).build();
            draw.add_line(p(13.5, 11.0), p(16.5, 11.0), color).build();
        }
    }
}

fn wrap_notice_text(ui: &Ui, text: &str, max_width: f32) -> Vec<String> {
    fn push_word(ui: &Ui, lines: &mut Vec<String>, line: &mut String, word: &str, max_width: f32) {
        if line.is_empty() {
            if ui.calc_text_size(word)[0] <= max_width {
                line.push_str(word);
                return;
            }
        } else {
            let candidate = format!("{line} {word}");
            if ui.calc_text_size(&candidate)[0] <= max_width {
                *line = candidate;
                return;
            }
            lines.push(std::mem::take(line));
        }
        for character in word.chars() {
            let mut candidate = line.clone();
            candidate.push(character);
            if !line.is_empty() && ui.calc_text_size(&candidate)[0] > max_width {
                lines.push(std::mem::take(line));
            }
            line.push(character);
        }
    }

    let max_width = max_width.max(1.0);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            push_word(ui, &mut lines, &mut line, word, max_width);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn draw_notice_spinner(ui: &Ui, draw: &DrawListMut<'_>, center: [f32; 2], palette: &Palette) {
    let rotation = ui.time() as f32 * 4.0;
    for index in 0..10 {
        let angle = rotation + index as f32 * std::f32::consts::TAU / 10.0;
        let direction = [angle.cos(), angle.sin()];
        let alpha = 0.25 + 0.75 * (index as f32 + 1.0) / 10.0;
        let color = [
            palette.accent[0],
            palette.accent[1],
            palette.accent[2],
            alpha,
        ];
        draw.add_line(
            [
                center[0] + direction[0] * 4.0,
                center[1] + direction[1] * 4.0,
            ],
            [
                center[0] + direction[0] * 7.0,
                center[1] + direction[1] * 7.0,
            ],
            color,
        )
        .thickness(2.0)
        .build();
    }
}

fn draw_notice_success_mark(draw: &DrawListMut<'_>, center: [f32; 2], color: [f32; 4]) {
    draw.add_line(
        [center[0] - 5.0, center[1]],
        [center[0] - 1.0, center[1] + 4.0],
        color,
    )
    .thickness(2.0)
    .build();
    draw.add_line(
        [center[0] - 1.0, center[1] + 4.0],
        [center[0] + 6.0, center[1] - 4.0],
        color,
    )
    .thickness(2.0)
    .build();
}

pub(super) fn draw_notice_bubble(
    ui: &Ui,
    id: &str,
    center_x: f32,
    top: f32,
    label: &str,
    kind: NoticeKind,
    closable: bool,
    palette: &Palette,
    max_width: f32,
) -> (f32, bool) {
    let display = &NOTICE_DISPLAY;
    let padding_x = display.padding_x;
    let padding_y = display.padding_y;
    let icon_width = display.icon_width;
    let line_gap = display.line_gap;
    let close_size = display.close_size;
    let close_gap = display.close_gap;
    let rounding = display.rounding;

    let color = match kind {
        NoticeKind::Loading | NoticeKind::Info => palette.notice_info,
        NoticeKind::Success => palette.notice_success,
        NoticeKind::Warning => palette.notice_warning,
        NoticeKind::Error => palette.notice_error,
    };
    let icon = match kind {
        NoticeKind::Loading | NoticeKind::Success => "",
        NoticeKind::Info => "i",
        NoticeKind::Warning | NoticeKind::Error => "!",
    };
    let close_width = if closable {
        close_size + close_gap
    } else {
        0.0
    };
    let text_width = (max_width - 2.0 * padding_x - icon_width - close_width).max(1.0);
    let lines = wrap_notice_text(ui, label, text_width);
    let line_height = ui.text_line_height();
    let text_height =
        lines.len() as f32 * line_height + lines.len().saturating_sub(1) as f32 * line_gap;
    let height = text_height + 2.0 * padding_y;
    let content_width = lines
        .iter()
        .map(|line| ui.calc_text_size(line)[0])
        .fold(0.0, f32::max);
    let width = (content_width + icon_width + close_width + 2.0 * padding_x)
        .max(display.min_width)
        .min(max_width);
    let min = [center_x - width * 0.5, top];
    let max = [min[0] + width, top + height];
    let mut flags = WindowFlags::NO_TITLE_BAR
        | WindowFlags::NO_RESIZE
        | WindowFlags::NO_MOVE
        | WindowFlags::NO_SCROLLBAR
        | WindowFlags::NO_SCROLL_WITH_MOUSE
        | WindowFlags::NO_COLLAPSE
        | WindowFlags::NO_BACKGROUND
        | WindowFlags::NO_SAVED_SETTINGS
        | WindowFlags::NO_FOCUS_ON_APPEARING
        | WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS
        | WindowFlags::NO_NAV;
    if !closable {
        flags |= WindowFlags::NO_INPUTS;
    }

    let mut dismissed = false;
    ui.window(format!("##notice_bubble_{id}"))
        .position(min, Condition::Always)
        .size([width, height], Condition::Always)
        .flags(flags)
        .build(|| {
            let draw = ui.get_foreground_draw_list();
            draw.add_rect(min, max, palette.panel)
                .rounding(rounding)
                .filled(true)
                .build();
            draw.add_rect(min, max, color)
                .rounding(rounding)
                .thickness(1.5)
                .build();
            let icon_center = [min[0] + padding_x + icon_width * 0.5, min[1] + height * 0.5];
            match kind {
                NoticeKind::Loading => draw_notice_spinner(ui, &draw, icon_center, palette),
                NoticeKind::Success => draw_notice_success_mark(&draw, icon_center, color),
                NoticeKind::Info | NoticeKind::Warning | NoticeKind::Error => {
                    let icon_size = ui.calc_text_size(icon);
                    draw.add_text(
                        [min[0] + padding_x, min[1] + (height - icon_size[1]) * 0.5],
                        color,
                        icon,
                    );
                }
            }
            let mut y = min[1] + padding_y;
            for line in lines {
                draw.add_text([min[0] + padding_x + icon_width, y], palette.text, line);
                y += line_height + line_gap;
            }
            if closable {
                let close_min = [
                    max[0] - padding_x - close_size,
                    min[1] + (height - close_size) * 0.5,
                ];
                let close_max = [close_min[0] + close_size, close_min[1] + close_size];
                let mouse = ui.io().mouse_pos();
                let hovered = mouse[0] >= close_min[0]
                    && mouse[0] <= close_max[0]
                    && mouse[1] >= close_min[1]
                    && mouse[1] <= close_max[1];
                dismissed = hovered && ui.is_mouse_released(dear_app::imgui::MouseButton::Left);
                if hovered {
                    ui.set_mouse_cursor(Some(MouseCursor::Hand));
                }
                let close_text_size = ui.calc_text_size("x");
                draw.add_text(
                    [
                        close_min[0] + (close_size - close_text_size[0]) * 0.5,
                        close_min[1] + (close_size - close_text_size[1]) * 0.5,
                    ],
                    if hovered { palette.text } else { palette.muted },
                    "x",
                );
            }
        });
    (height, dismissed)
}

pub(crate) fn draw_view_icon(
    ui: &Ui,
    mode: ViewMode,
    min: [f32; 2],
    max: [f32; 2],
    selected: bool,
    hovered: bool,
    palette: &Palette,
) {
    let draw = ui.get_window_draw_list();
    let background = if selected {
        palette.view_selected
    } else if hovered {
        palette.view_hover
    } else {
        palette.view_idle
    };
    let stroke = palette.view_stroke;
    let border = if selected {
        palette.view_border_selected
    } else {
        palette.view_border_idle
    };
    draw_control_surface(
        &draw,
        min,
        max,
        background,
        border,
        ui.clone_style().frame_rounding(),
    );
    let width = max[0] - min[0];
    let height = max[1] - min[1];
    let side = width.min(height).max(0.0);
    let icon_min = [
        min[0] + (width - side) * 0.5,
        min[1] + (height - side) * 0.5,
    ];
    let p = |x: f32, y: f32| [icon_min[0] + side * x, icon_min[1] + side * y];
    match mode {
        ViewMode::Spatial3d => {
            draw.add_rect(p(0.22, 0.38), p(0.64, 0.78), stroke).build();
            draw.add_rect(p(0.37, 0.23), p(0.78, 0.63), stroke).build();
            for (a, b) in [
                ((0.22, 0.38), (0.37, 0.23)),
                ((0.64, 0.38), (0.78, 0.23)),
                ((0.22, 0.78), (0.37, 0.63)),
                ((0.64, 0.78), (0.78, 0.63)),
            ] {
                draw.add_line(p(a.0, a.1), p(b.0, b.1), stroke).build();
            }
        }
        ViewMode::Slice2d => {
            draw.add_rect(p(0.22, 0.23), p(0.78, 0.77), stroke).build();
            draw.add_rect(p(0.41, 0.41), p(0.59, 0.59), stroke)
                .filled(true)
                .build();
            for fraction in [0.41, 0.59] {
                draw.add_line(p(fraction, 0.23), p(fraction, 0.77), stroke)
                    .build();
                draw.add_line(p(0.22, fraction), p(0.78, fraction), stroke)
                    .build();
            }
        }
        ViewMode::Profiles1d => {
            draw.add_line(p(0.22, 0.76), p(0.78, 0.76), stroke).build();
            draw.add_line(p(0.22, 0.76), p(0.22, 0.24), stroke).build();
            for (a, b) in [
                ((0.27, 0.65), (0.40, 0.47)),
                ((0.40, 0.47), (0.53, 0.58)),
                ((0.53, 0.58), (0.74, 0.29)),
            ] {
                draw.add_line(p(a.0, a.1), p(b.0, b.1), stroke)
                    .thickness(1.8)
                    .build();
            }
        }
        ViewMode::WorldMap => {
            draw.add_rect(p(0.16, 0.30), p(0.84, 0.70), stroke).build();
            draw.add_line(p(0.16, 0.50), p(0.84, 0.50), stroke).build();
            for fraction in [0.36, 0.64] {
                draw.add_line(p(fraction, 0.30), p(fraction, 0.70), stroke)
                    .build();
            }
        }
        ViewMode::Globe => {
            draw.add_circle(p(0.50, 0.50), side * 0.28, stroke).build();
            draw.add_line(p(0.23, 0.50), p(0.77, 0.50), stroke).build();
            draw.add_line(p(0.50, 0.22), p(0.50, 0.78), stroke).build();
            draw.add_circle(p(0.50, 0.50), side * 0.14, stroke).build();
        }
        ViewMode::Data => {
            for y in [0.32, 0.50, 0.68] {
                draw.add_rect(p(0.22, y - 0.04), p(0.30, y + 0.04), stroke)
                    .filled(true)
                    .build();
                draw.add_line(p(0.39, y), p(0.78, y), stroke)
                    .thickness(1.7)
                    .build();
            }
        }
        ViewMode::Metadata => {
            draw.add_rect(p(0.25, 0.20), p(0.75, 0.80), stroke).build();
            for y in [0.34, 0.49, 0.64] {
                draw.add_line(p(0.33, y), p(0.67, y), stroke).build();
            }
            draw.add_circle(p(0.68, 0.73), side * 0.09, stroke)
                .filled(true)
                .build();
        }
    }
}
pub(crate) fn find_entry<'a>(root: &'a Entry, path: &str) -> Option<&'a Entry> {
    if root.path == path {
        return Some(root);
    }
    root.children
        .iter()
        .find_map(|entry| find_entry(entry, path))
}
fn tree_label_prefix(ui: &Ui, row_x: f32, has_parent: bool) -> String {
    // Reserve the geo icon column for every dataset so neighboring names align.
    let icon_right = tree_icon_x(ui, row_x, false, has_parent) + 29.0;
    let space_width = (ui.calc_text_size(" X")[0] - ui.calc_text_size("X")[0]).max(1.0);
    " ".repeat(((icon_right - row_x + 7.0) / space_width).ceil().max(0.0) as usize)
}

pub(super) fn draw_file_root(
    ui: &Ui,
    source: &File,
    file: usize,
    selected: &mut Option<Selection>,
    tutorial_tips: bool,
    palette: &Palette,
) -> bool {
    let row_x = ui.cursor_screen_pos()[0];
    let is_selected = selected
        .as_ref()
        .is_some_and(|current| current.file == file && current.path == "/");
    let prefix = tree_label_prefix(ui, row_x, false);
    let label = format!("{prefix}{}##file_root_{file}", source.name);
    let clicked = ui.selectable_config(&label).selected(is_selected).build();
    let name_x = row_x + ui.calc_text_size(format!("{prefix}X"))[0] - ui.calc_text_size("X")[0];
    let name_right = name_x + ui.calc_text_size(&source.name)[0];
    let pointer_x = ui.io().mouse_pos()[0];
    let name_hovered = ui.is_item_hovered() && (name_x..=name_right).contains(&pointer_x);
    if clicked && !name_hovered {
        *selected = Some(Selection {
            file,
            path: "/".into(),
        });
    }
    if is_selected {
        draw_selected_tree_row(ui, palette);
    }
    draw_tree_entry_icons(ui, row_x, TreeEntryIcon::Group, false, false, palette);
    if name_hovered {
        ui.set_mouse_cursor(Some(MouseCursor::Hand));
        let y = ui.item_rect_max()[1] - 2.0;
        ui.get_window_draw_list()
            .add_line([name_x, y], [name_right, y], palette.accent)
            .build();
    }
    item_tip(
        ui,
        tutorial_tips,
        if name_hovered { "Choose a file" } else { "" },
        if name_hovered {
            "Click the file name to open the picker for this tab."
        } else {
            "Click the file icon to inspect root attributes."
        },
    );
    clicked && name_hovered
}

pub(crate) fn draw_entry(
    ui: &Ui,
    entry: &Entry,
    source: &File,
    file: usize,
    has_parent: bool,
    selected: &mut Option<Selection>,
    geolocation_cache: &mut HashMap<(usize, String), Option<Geolocation>>,
    label_cache: &mut HashMap<(usize, String), Result<DatasetLabelMetadata, String>>,
    notices: &mut NoticeCenter,
    show_metadata: bool,
    dataset_rules: &[GeolocationRule],
    show_shape: bool,
    tutorial_tips: bool,
    palette: &Palette,
) -> bool {
    let geolocation = match &entry.kind {
        Kind::Dataset {
            shape,
            numeric: true,
        } if matches!(shape.len(), 2..=4) => geolocation_cache
            .entry((file, entry.path.clone()))
            .or_insert_with(|| {
                source
                    .geolocation_with_rules(&entry.path, dataset_rules)
                    .ok()
                    .flatten()
            })
            .clone(),
        _ => None,
    };
    let row_x = ui.cursor_screen_pos()[0];
    let dataset_prefix = tree_label_prefix(ui, row_x, has_parent);
    let visible_label = match &entry.kind {
        Kind::Group => format!("      {}", entry.name),
        Kind::Dataset { shape, .. } if show_shape => {
            format!("{dataset_prefix}{}  {:?}", entry.name, shape)
        }
        Kind::Dataset { .. } => format!("{dataset_prefix}{}", entry.name),
        Kind::Other => format!("      {}", entry.name),
    };
    let label = format!("{visible_label}##{}", entry.path);
    if matches!(entry.kind, Kind::Group) {
        let row_x = ui.cursor_screen_pos()[0];
        let is_selected = selected
            .as_ref()
            .is_some_and(|s| s.file == file && s.path == entry.path);
        let node = {
            let mut node = ui
                .tree_node_config(&label)
                .selected(is_selected)
                .open_on_arrow(true)
                .open_on_double_click(true)
                .span_avail_width(true);
            if selected.as_ref().is_some_and(|s| {
                s.file == file
                    && s.path.starts_with(&entry.path)
                    && s.path.as_bytes().get(entry.path.len()) == Some(&b'/')
            }) {
                node = node.opened(true, Condition::Once);
            }
            node.push()
        };
        let clicked = ui.is_item_clicked();
        if is_selected {
            draw_selected_tree_row(ui, palette);
        }
        draw_tree_entry_icons(ui, row_x, TreeEntryIcon::Group, false, has_parent, palette);
        item_tip(
            ui,
            tutorial_tips,
            "",
            "Click to inspect this group; use its arrow to expand children.",
        );
        if clicked {
            *selected = Some(Selection {
                file,
                path: entry.path.clone(),
            });
        }
        let mut reload_requested = false;
        if let Some(_node) = node {
            for child in &entry.children {
                reload_requested |= draw_entry(
                    ui,
                    child,
                    source,
                    file,
                    true,
                    selected,
                    geolocation_cache,
                    label_cache,
                    notices,
                    show_metadata,
                    dataset_rules,
                    show_shape,
                    tutorial_tips,
                    palette,
                );
            }
        }
        reload_requested
    } else {
        let row_x = ui.cursor_screen_pos()[0];
        let is_selected = selected
            .as_ref()
            .is_some_and(|s| s.file == file && s.path == entry.path);
        let clicked = ui.selectable_config(&label).selected(is_selected).build();
        let is_dataset = matches!(entry.kind, Kind::Dataset { .. });
        let is_dimension = is_dataset && entry.is_dimension_scale;
        let reload_requested = is_dataset
            && ui.is_item_hovered()
            && ui.is_mouse_double_clicked(dear_app::imgui::MouseButton::Left);
        let mut normal_tip = if is_dimension {
            "Dimension scale\nDouble-click to reload.".into()
        } else if is_dataset {
            geolocation
                .as_ref()
                .map(|geo| {
                    if let Some(projected) = &geo.projected {
                        let epsg = projected
                            .crs
                            .epsg
                            .map(|code| format!(" (EPSG:{code})"))
                            .unwrap_or_default();
                        format!(
                            "Geolocated dataset (projected CRS)\nCRS: {}{}\nX: {}\nY: {}\nDouble-click to reload.",
                            projected.crs.name, epsg, projected.x, projected.y
                        )
                    } else {
                        format!(
                            "Geolocated dataset\nLatitude: {}\nLongitude: {}\nDouble-click to reload.",
                            geo.latitude, geo.longitude
                        )
                    }
                })
                .unwrap_or_else(|| "Double-click to reload this dataset.".into())
        } else {
            String::new()
        };
        if is_dataset && ui.is_item_hovered() && show_metadata {
            let key = (file, entry.path.clone());
            if reload_requested {
                label_cache.remove(&key);
            }
            let metadata = label_cache.entry(key).or_insert_with(|| {
                let result = DatasetLabelMetadata::read(source, &entry.path);
                if let Err(error) = &result {
                    notices.error(format!("Could not read dataset labels: {error}"));
                }
                result
            });
            if let Ok(metadata) = metadata {
                let text = metadata.tooltip();
                if !text.is_empty() {
                    normal_tip = format!("{text}\n{normal_tip}");
                }
            }
        }
        if clicked || reload_requested {
            *selected = Some(Selection {
                file,
                path: entry.path.clone(),
            });
        }
        if is_selected {
            draw_selected_tree_row(ui, palette);
        }
        draw_tree_entry_icons(
            ui,
            row_x,
            leaf_tree_icon(entry),
            geolocation.is_some(),
            has_parent,
            palette,
        );
        item_tip(
            ui,
            tutorial_tips,
            &normal_tip,
            if is_dimension {
                "Select this dimension to inspect its metadata."
            } else if is_dataset {
                "Click to select this dataset; double-click to reload it."
            } else {
                "Select this entry to inspect it."
            },
        );
        reload_requested
    }
}

fn draw_selected_tree_row(ui: &Ui, palette: &Palette) {
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let draw = ui.get_window_draw_list();
    let fill = [
        palette.accent[0],
        palette.accent[1],
        palette.accent[2],
        0.24,
    ];
    draw.add_rect(min, max, fill)
        .rounding(3.0)
        .filled(true)
        .build();
    draw.add_rect(min, max, palette.accent)
        .rounding(3.0)
        .thickness(1.5)
        .build();
    draw.add_rect(min, [min[0] + 3.0, max[1]], palette.accent)
        .filled(true)
        .build();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeEntryIcon {
    Group,
    Dataset,
    Dimension,
}

fn leaf_tree_icon(entry: &Entry) -> TreeEntryIcon {
    match entry.kind {
        Kind::Dataset { .. } if entry.is_dimension_scale => TreeEntryIcon::Dimension,
        _ => TreeEntryIcon::Dataset,
    }
}

fn draw_tree_entry_icons(
    ui: &Ui,
    row_x: f32,
    icon: TreeEntryIcon,
    geolocated: bool,
    has_parent: bool,
    palette: &Palette,
) {
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let x = tree_icon_x(ui, row_x, icon == TreeEntryIcon::Group, has_parent);
    let y = (min[1] + max[1]) * 0.5;
    let color = if icon == TreeEntryIcon::Group {
        palette.accent
    } else {
        palette.muted
    };
    let draw = ui.get_window_draw_list();
    match icon {
        TreeEntryIcon::Group => {
            // A tab and body make the folder readable even at small font sizes.
            draw.add_rect([x, y - 6.0], [x + 6.0, y - 3.0], color)
                .filled(true)
                .build();
            draw.add_rect([x, y - 3.0], [x + 13.0, y + 6.0], color)
                .rounding(1.0)
                .filled(true)
                .build();
        }
        TreeEntryIcon::Dataset => {
            draw.add_rect([x, y - 6.0], [x + 12.0, y + 6.0], color)
                .rounding(1.0)
                .build();
            for offset in [-2.0, 2.0] {
                draw.add_line([x + 3.0, y + offset], [x + 9.0, y + offset], color)
                    .build();
            }
        }
        TreeEntryIcon::Dimension => {
            // Extension lines and arrows read as a measurement/dimension icon.
            draw.add_line([x + 1.0, y - 5.5], [x + 1.0, y + 5.0], color)
                .build();
            draw.add_line([x + 11.0, y - 5.5], [x + 11.0, y + 5.0], color)
                .build();
            draw.add_line([x + 1.0, y], [x + 11.0, y], color).build();
            for (from, to) in [
                ([x + 1.0, y], [x + 4.0, y - 2.0]),
                ([x + 1.0, y], [x + 4.0, y + 2.0]),
                ([x + 11.0, y], [x + 8.0, y - 2.0]),
                ([x + 11.0, y], [x + 8.0, y + 2.0]),
            ] {
                draw.add_line(from, to, color).build();
            }
        }
    }
    if geolocated {
        let center = [x + 24.0, y];
        let color = palette.accent;
        draw.add_circle(center, 5.0, color).thickness(1.2).build();
        draw.add_line(
            [center[0] - 4.5, center[1]],
            [center[0] + 4.5, center[1]],
            color,
        )
        .build();
        draw.add_line(
            [center[0], center[1] - 4.5],
            [center[0], center[1] + 4.5],
            color,
        )
        .build();
        draw.add_circle(center, 2.7, color).thickness(1.0).build();
    }
}

fn tree_icon_x(ui: &Ui, row_x: f32, group: bool, has_parent: bool) -> f32 {
    // Only nested leaves include a tree indent that their parent folder icon
    // does not. Root leaves share the same icon column as root folders.
    row_x + ui.text_line_height() + 4.0
        - if !group && has_parent {
            ui.clone_style().indent_spacing()
        } else {
            0.0
        }
}

pub(super) fn detail_row(ui: &Ui, name: &str, value: impl AsRef<str>) {
    ui.table_next_row();
    ui.table_next_column();
    ui.text(name);
    ui.table_next_column();
    ui.text_wrapped(value);
}
pub(super) fn detail_row_special(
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
pub(super) fn format_count_percentage(count: u128, total: u128, decimals: usize) -> String {
    let percent = if total == 0 {
        0.0
    } else {
        100.0 * count as f64 / total as f64
    };
    format!("{count} ({percent:.decimals$}%)")
}
pub(super) fn detail_row_tinted(ui: &Ui, name: &str, value: &str, color: [f32; 4]) {
    ui.table_next_row();
    ui.table_next_column();
    ui.text_colored(color, name);
    ui.table_next_column();
    ui.text_colored(color, value);
}
pub(super) fn draw_splitter(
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

pub(super) fn draw_vertical_divider(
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

pub(super) fn table_extent_with_row_height(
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

#[cfg(test)]
mod tests {
    use super::{
        begin_control_columns, begin_control_columns_with_special, file_browser_command,
        heatmap_cell_rect, PANEL_GAP,
    };
    use dear_app::imgui::{Condition, Context, Ui};
    use std::ffi::OsStr;
    use std::path::Path;

    fn footer_control_rects(
        ui: &Ui,
        name: &str,
        window_width: f32,
        special: bool,
    ) -> (bool, Vec<([f32; 2], [f32; 2])>) {
        let mut stacked = false;
        let mut rects = Vec::new();
        let table_id = format!("{name}_footer");
        ui.window(name)
            .size([window_width, 200.0], Condition::Always)
            .build(|| {
                let columns = if special {
                    begin_control_columns_with_special(ui, &table_id, 80.0, 80.0, 230.0)
                } else {
                    begin_control_columns(ui, &table_id, 80.0, 230.0)
                };
                if let Some(columns) = columns {
                    stacked = columns.stacked;
                    let groups = if special { 3 } else { 2 };
                    for group in 0..groups {
                        let width = ui.content_region_avail()[0].max(1.0);
                        ui.button_with_size(format!("group {group}"), [width, 24.0]);
                        rects.push((ui.item_rect_min(), ui.item_rect_max()));
                        if group + 1 < groups {
                            if columns.stacked {
                                ui.table_next_row();
                            }
                            ui.table_next_column();
                        }
                    }
                }
            });
        (stacked, rects)
    }

    #[test]
    fn footer_controls_stack_with_fixed_gaps() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([900.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();

        let (stacked, rects) = footer_control_rects(&ui, "Narrow", 260.0, false);
        assert!(stacked);
        assert_eq!(rects.len(), 2);
        let gap = rects[1].0[1] - rects[0].1[1];
        assert!(
            (gap - PANEL_GAP).abs() < 0.5,
            "expected {PANEL_GAP}px vertical gap, got {gap}px: {rects:?}"
        );

        let (stacked, rects) = footer_control_rects(&ui, "Wide", 600.0, false);
        assert!(!stacked);
        assert_eq!(rects.len(), 2);
        assert!((rects[0].0[1] - rects[1].0[1]).abs() < 0.5);
        let gap = rects[1].0[0] - rects[0].1[0];
        assert!(
            (gap - PANEL_GAP).abs() < 0.5,
            "expected {PANEL_GAP}px horizontal gap, got {gap}px: {rects:?}"
        );

        let (stacked, rects) = footer_control_rects(&ui, "Narrow special", 300.0, true);
        assert!(stacked);
        assert_eq!(rects.len(), 3);
        for pair in rects.windows(2) {
            let gap = pair[1].0[1] - pair[0].1[1];
            assert!(
                (gap - PANEL_GAP).abs() < 0.5,
                "expected {PANEL_GAP}px vertical gap, got {gap}px: {rects:?}"
            );
        }

        let (stacked, rects) = footer_control_rects(&ui, "Wide special", 700.0, true);
        assert!(!stacked);
        assert_eq!(rects.len(), 3);
        for pair in rects.windows(2) {
            assert!((pair[0].0[1] - pair[1].0[1]).abs() < 0.5);
            let gap = pair[1].0[0] - pair[0].1[0];
            assert!(
                (gap - PANEL_GAP).abs() < 0.5,
                "expected {PANEL_GAP}px horizontal gap, got {gap}px: {rects:?}"
            );
        }
    }

    #[test]
    fn file_browser_command_uses_the_platform_launcher_and_directory() {
        let directory = Path::new("/tmp/settings/user");
        let command = file_browser_command(directory).unwrap();
        let expected = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(target_os = "windows") {
            "explorer"
        } else {
            "xdg-open"
        };
        assert_eq!(command.get_program(), OsStr::new(expected));
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [OsStr::new("/tmp/settings/user")]
        );
    }

    #[test]
    fn heatmap_cell_rect_normalizes_inverted_corners() {
        assert_eq!(
            heatmap_cell_rect([2.4, 5.2], [1.1, 3.6]),
            ([1.0, 3.0], [3.0, 6.0])
        );
    }
}
