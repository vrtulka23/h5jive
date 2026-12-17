use super::*;

pub(super) const RESOLUTION_MODE_LABELS: [&str; 2] = ["Adaptive", "Fixed"];
pub(super) const RESOLUTION_MODE_TIPS: [&str; 2] = [
    "Adaptive resolution follows zoom and uses coarse overview data while detailed data loads.",
    "Fixed resolution requests a chosen percentage of native resolution at every zoom level.",
];

#[derive(Clone, Debug)]
pub(super) struct ResolutionState {
    pub(super) mode: ResolutionMode,
    pub(super) percent: usize,
    pub(super) expanded: bool,
    pub(super) badge_rect: Option<[f32; 4]>,
    pub(super) panel_rect: Option<[f32; 4]>,
    pub(super) slider_draft: usize,
    pub(super) slider_active: bool,
}

impl Default for ResolutionState {
    fn default() -> Self {
        Self::new(ResolutionMode::Adaptive, 100)
    }
}

impl ResolutionState {
    pub(super) fn new(mode: ResolutionMode, percent: usize) -> Self {
        let percent = percent.clamp(1, 100);
        Self {
            mode,
            percent,
            expanded: false,
            badge_rect: None,
            panel_rect: None,
            slider_draft: percent,
            slider_active: false,
        }
    }

    pub(super) fn summary(&self) -> String {
        match self.mode {
            ResolutionMode::Adaptive => "Adaptive".to_owned(),
            ResolutionMode::Fixed => format!("Fixed {}%", self.percent),
        }
    }

    pub(super) fn reset_rects(&mut self) {
        self.expanded = false;
        self.badge_rect = None;
        self.panel_rect = None;
        self.slider_active = false;
    }
}

fn rect_contains(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[2] && point[1] >= rect[1] && point[1] <= rect[3]
}

/// True when the pointer is over the resolution control (using last frame's
/// rectangles) or a slider interaction is still active.
pub(super) fn resolution_captures_pointer(ui: &Ui, state: &ResolutionState) -> bool {
    if state.slider_active {
        return true;
    }
    let mouse = ui.io().mouse_pos();
    state
        .badge_rect
        .is_some_and(|rect| rect_contains(rect, mouse))
        || state
            .panel_rect
            .is_some_and(|rect| rect_contains(rect, mouse))
}

/// Draw the collapsed resolution badge and, while hovered, its expanded
/// Adaptive/Fixed and percentage controls. Returns whether the committed
/// resolution policy changed.
pub(super) fn draw_resolution_control(
    ui: &Ui,
    draw: &DrawListMut<'_>,
    palette: &Palette,
    figure_min: [f32; 2],
    figure_max: [f32; 2],
    status: &str,
    detail: &str,
    state: &mut ResolutionState,
    tutorial_tips: bool,
    control_id: &str,
    exporting: bool,
) -> bool {
    if exporting {
        state.reset_rects();
        return false;
    }
    let figure_width = figure_max[0] - figure_min[0];
    let figure_height = figure_max[1] - figure_min[1];
    let summary = state.summary();
    let status_size = ui.calc_text_size(status);
    let detail_size = ui.calc_text_size(detail);
    let summary_size = ui.calc_text_size(&summary);
    let padding = 11.0;
    let line_gap = 3.0;
    let badge_width = status_size[0].max(detail_size[0]).max(summary_size[0]) + padding * 2.0;
    let badge_height =
        7.0 + status_size[1] + line_gap + detail_size[1] + line_gap + summary_size[1] + 7.0;
    if figure_width < badge_width + 24.0 || figure_height < badge_height + 24.0 {
        state.reset_rects();
        return false;
    }

    let right = figure_max[0] - 12.0;
    let top = figure_min[1] + 12.0;
    let badge_min = [right - badge_width, top];
    let badge_max = [right, top + badge_height];
    let badge_rect = [badge_min[0], badge_min[1], badge_max[0], badge_max[1]];
    let mouse = ui.io().mouse_pos();
    let previous_hover = state
        .badge_rect
        .is_some_and(|rect| rect_contains(rect, mouse))
        || state
            .panel_rect
            .is_some_and(|rect| rect_contains(rect, mouse));
    let badge_hover = rect_contains(badge_rect, mouse);

    let panel_padding = 10.0;
    let slider_width = 150.0;
    let segmented_width = segmented_toggle_min_width(ui, RESOLUTION_MODE_LABELS);
    let panel_width = badge_width
        .max(segmented_width + 2.0 * panel_padding)
        .max(slider_width + 2.0 * panel_padding);
    let panel_left = right - panel_width;
    let segmented_y = top + badge_height + 8.0;
    let slider_label_y = segmented_y + PLOT_BUTTON_HEIGHT + 8.0;
    let slider_y = slider_label_y + ui.text_line_height() + 4.0;
    let panel_bottom = slider_y + ui.frame_height() + 8.0;
    let panel_height = panel_bottom - top;
    let expands = state.slider_active || previous_hover || badge_hover;
    let expanded = expands && panel_height + 24.0 <= figure_height;

    let restore_cursor = ui.cursor_screen_pos();
    let mut changed = false;
    if expanded {
        let panel_rect = [panel_left, top, right, panel_bottom];
        let mut background = palette.panel;
        background[3] = 0.96;
        draw_control_surface(
            draw,
            [panel_left, top],
            [right, panel_bottom],
            background,
            palette.border,
            4.0,
        );
        let separator_y = top + badge_height + 4.0;
        let mut separator = palette.border;
        separator[3] *= 0.6;
        draw.add_line(
            [panel_left + 8.0, separator_y],
            [right - 8.0, separator_y],
            separator,
        )
        .build();

        let panel_id = format!("resolution_control_{control_id}");
        let _id = ui.push_id(panel_id.as_str());
        let mut fixed = state.mode == ResolutionMode::Fixed;
        let toggled = draw_segmented_toggle(
            ui,
            &panel_id,
            [panel_left + panel_padding, segmented_y],
            panel_width - 2.0 * panel_padding,
            &mut fixed,
            RESOLUTION_MODE_LABELS,
            RESOLUTION_MODE_TIPS,
            tutorial_tips,
        );
        if toggled {
            let next_mode = if fixed {
                ResolutionMode::Fixed
            } else {
                ResolutionMode::Adaptive
            };
            if next_mode != state.mode {
                state.mode = next_mode;
                changed = true;
            }
        }

        draw.add_text(
            [panel_left + panel_padding, slider_label_y],
            palette.text,
            "Native resolution",
        );
        let mut value = state.slider_draft.clamp(1, 100) as i32;
        let slider_modified = {
            let _disabled = ui.begin_disabled_with_cond(state.mode == ResolutionMode::Adaptive);
            ui.set_cursor_screen_pos([panel_left + panel_padding, slider_y]);
            ui.set_next_item_width(panel_width - 2.0 * panel_padding);
            ui.slider_config("##resolution_percent", 1_i32, 100_i32)
                .try_display_format("%d%%")
                .expect("percentage slider format is valid")
                .build(&mut value)
        };
        item_tip(
            ui,
            tutorial_tips,
            "Requested percentage of native resolution. Higher values load more detail and may take longer.",
            "Drag to request a percentage of native resolution; changes apply when released.",
        );
        let active = ui.is_item_active();
        let deactivated = ui.is_item_deactivated() || ui.is_item_deactivated_after_edit();
        if state.mode == ResolutionMode::Fixed {
            if active || slider_modified {
                state.slider_draft = value.clamp(1, 100) as usize;
                state.slider_active = true;
            }
            if deactivated || (state.slider_active && !active) {
                let committed = value.clamp(1, 100) as usize;
                state.slider_draft = committed;
                state.slider_active = false;
                if committed != state.percent {
                    state.percent = committed;
                    changed = true;
                }
            }
        } else {
            state.slider_draft = state.percent;
            state.slider_active = false;
        }
        state.badge_rect = Some(badge_rect);
        state.panel_rect = Some(panel_rect);
    } else {
        let mut background = palette.panel;
        background[3] = 0.90;
        draw_control_surface(draw, badge_min, badge_max, background, palette.border, 4.0);
        state.badge_rect = Some(badge_rect);
        state.panel_rect = None;
    }
    state.expanded = expanded;

    let text_x = badge_min[0] + padding;
    let mut text_y = badge_min[1] + 7.0;
    draw.add_text([text_x, text_y], palette.accent, status);
    text_y += status_size[1] + line_gap;
    draw.add_text([text_x, text_y], palette.text, detail);
    text_y += detail_size[1] + line_gap;
    let mut summary_color = palette.text;
    summary_color[3] *= 0.75;
    draw.add_text([text_x, text_y], summary_color, &summary);

    ui.set_cursor_screen_pos(restore_cursor);
    changed
}
