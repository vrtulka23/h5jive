use super::super::*;

pub(crate) fn control_action_width(ui: &Ui, settings: &Settings) -> f32 {
    settings
        .update_button_width
        .min(ui.content_region_avail()[0] * 0.3)
}

pub(crate) struct ControlColumns<'ui> {
    _table: dear_app::imgui::TableToken<'ui>,
    _cell_padding: dear_app::imgui::StyleStackToken<'ui>,
    pub(crate) stacked: bool,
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

pub(crate) fn begin_control_columns<'ui>(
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

pub(crate) fn begin_control_columns_with_special<'ui>(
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

pub(crate) fn draw_plot_navigation(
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

pub(crate) fn draw_visibility_navigation(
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

pub(crate) const COLOR_SCALE_LABELS: [&str; 2] = ["Linear", "Log"];
pub(crate) const COLOR_RANGE_LABELS: [&str; 3] = ["Auto", "Quart", "Custom"];
pub(crate) const COLOR_SCALE_TOGGLE_GAP: f32 = PLOT_CONTROL_GAP;
pub(crate) const COLOR_SCALE_TOGGLE_HEIGHT: f32 = PLOT_BUTTON_HEIGHT;

/// Two native segments select linear or logarithmic scaling.
pub(crate) fn draw_color_scale_toggle(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    logarithmic: &mut bool,
    tutorial_tips: bool,
) -> bool {
    let current = usize::from(*logarithmic);
    let clicked = draw_segmented_toggle(
        ui,
        id,
        origin,
        width,
        current,
        COLOR_SCALE_LABELS,
        [
            "Use equal value spacing.",
            "Use logarithmic spacing over positive finite values.",
        ],
        tutorial_tips,
    );
    if let Some(index) = clicked.filter(|&index| index != current) {
        *logarithmic = index == 1;
        true
    } else {
        false
    }
}

pub(crate) fn draw_color_range_toggle(
    ui: &Ui,
    id: &str,
    origin: [f32; 2],
    width: f32,
    selected: usize,
    tutorial_tips: bool,
) -> Option<usize> {
    draw_segmented_toggle(
        ui,
        id,
        origin,
        width,
        selected,
        COLOR_RANGE_LABELS,
        [
            "Use the automatic data range.",
            "Use the dataset's Q1-Q3 quartiles.",
            "Open the exact Vmin/Vmax editor for a custom range.",
        ],
        tutorial_tips,
    )
}

pub(crate) fn draw_update_button(ui: &Ui, settings: &Settings, pending: bool) -> bool {
    draw_update_button_with_height(ui, settings, pending, settings.update_button_height)
}

pub(crate) fn draw_update_button_with_height(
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

pub(crate) fn draw_dialog_button(ui: &Ui, label: &str, size: [f32; 2]) -> bool {
    if size == [0.0, 0.0] {
        ui.button(label)
    } else {
        ui.button_with_size(label, size)
    }
}
