use super::*;

pub(super) const RESOLUTION_MODE_LABELS: [&str; 2] = ["Adaptive", "Fixed"];
pub(super) const RESOLUTION_MODE_TIPS: [&str; 2] = [
    "Adaptive resolution follows zoom and uses coarse overview data while detailed data loads.",
    "Fixed resolution uses a chosen percentage of native resolution; the percentage stays fixed as you zoom.",
];
const RESOLUTION_PERCENT_LABEL: &str = "Percentage of native resolution";
const RESOLUTION_PANEL_PADDING: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResolutionCapScope {
    None,
    CompiledCeiling,
    CurrentView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ResolutionLimit {
    /// Highest preferred percentage the slider may commit.
    pub(super) max_percent: usize,
    /// Highest percentage the current view can actually honor.
    effective_max_percent: usize,
    cap: usize,
    unit: &'static str,
    ceiling: &'static str,
    scope: ResolutionCapScope,
}

impl ResolutionLimit {
    pub(super) fn unlimited() -> Self {
        Self {
            max_percent: 100,
            effective_max_percent: 100,
            cap: 0,
            unit: "",
            ceiling: "",
            scope: ResolutionCapScope::None,
        }
    }

    pub(super) fn fixed(
        native: u128,
        limit: usize,
        unit: &'static str,
        ceiling: &'static str,
    ) -> Self {
        let max_percent = fixed_percent_limit(native, limit);
        Self {
            max_percent,
            effective_max_percent: max_percent,
            cap: limit,
            unit,
            ceiling,
            scope: if max_percent < 100 {
                ResolutionCapScope::CompiledCeiling
            } else {
                ResolutionCapScope::None
            },
        }
    }

    /// A limit whose preferred percentage is retained across temporary view caps.
    pub(super) fn viewport(
        visible_native: u128,
        render_limit: usize,
        screen_limit: usize,
        unit: &'static str,
        ceiling: &'static str,
    ) -> Self {
        let limit = render_limit.min(screen_limit);
        let effective_max_percent = fixed_percent_limit(visible_native, limit);
        Self {
            max_percent: 100,
            effective_max_percent,
            cap: limit,
            unit,
            ceiling,
            scope: if effective_max_percent < 100 {
                ResolutionCapScope::CurrentView
            } else {
                ResolutionCapScope::None
            },
        }
    }

    pub(super) fn cap(self) -> usize {
        self.cap
    }

    pub(super) fn effective_percent(self, preferred: usize) -> usize {
        if preferred == 0 || self.effective_max_percent == 0 {
            return 0;
        }
        preferred.min(self.effective_max_percent).min(100)
    }

    fn cap_note(self, state: &ResolutionState) -> Option<String> {
        if self.effective_max_percent >= 100 {
            return None;
        }
        let cap = if self.effective_max_percent == 0 {
            "below 1%".to_owned()
        } else {
            format!("at {}%", self.effective_max_percent)
        };
        match self.scope {
            ResolutionCapScope::None => None,
            ResolutionCapScope::CompiledCeiling => Some(format!(
                "Capped {cap} ({} {}). Lift the compiled {} ceiling to allow 100%.",
                self.cap, self.unit, self.ceiling,
            )),
            ResolutionCapScope::CurrentView if state.mode == ResolutionMode::Fixed => {
                let preferred = state.percent;
                let effective = self.effective_percent(preferred);
                if effective >= preferred {
                    return None;
                }
                let effective_label = if effective == 0 {
                    "below 1%".to_owned()
                } else {
                    format!("{}%", effective)
                };
                Some(format!(
                    "Capped at {effective_label} for this view (at most {} {}). Preferred {}% is kept and restores when the view allows it.",
                    self.cap, self.unit, preferred,
                ))
            }
            ResolutionCapScope::CurrentView => {
                let limit = if self.effective_max_percent == 0 {
                    "below 1%".to_owned()
                } else {
                    format!("{}%", self.effective_max_percent)
                };
                Some(format!(
                    "This view supports up to {limit} in Fixed mode (at most {} {}).",
                    self.cap, self.unit,
                ))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct ResolutionState {
    pub(super) mode: ResolutionMode,
    pub(super) percent: usize,
    pub(super) expanded: bool,
    pub(super) badge_rect: Option<[f32; 4]>,
    pub(super) panel_rect: Option<[f32; 4]>,
    pub(super) slider_draft: usize,
    pub(super) slider_active: bool,
    slider_dirty: bool,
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
            slider_dirty: false,
        }
    }

    pub(super) fn summary(&self, limit: ResolutionLimit) -> String {
        match self.mode {
            ResolutionMode::Adaptive => "Adaptive".to_owned(),
            ResolutionMode::Fixed => {
                let effective = limit.effective_percent(self.percent);
                let label = |percent: usize| {
                    if percent == 0 {
                        "<1%".to_owned()
                    } else {
                        format!("{percent}%")
                    }
                };
                if effective == self.percent {
                    format!("Fixed {}", label(self.percent))
                } else {
                    format!(
                        "Fixed {} (requested {})",
                        label(effective),
                        label(self.percent)
                    )
                }
            }
        }
    }

    pub(super) fn reset_rects(&mut self) {
        self.expanded = false;
        self.badge_rect = None;
        self.panel_rect = None;
        self.slider_active = false;
        self.slider_dirty = false;
    }
}

fn rect_contains(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[2] && point[1] >= rect[1] && point[1] <= rect[3]
}

fn wrap_resolution_note(ui: &Ui, text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && ui.calc_text_size(&candidate)[0] > width {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn resolution_panel_width(
    badge_width: f32,
    segmented_width: f32,
    slider_label_width: f32,
    slider_width: f32,
    note_min_width: f32,
    panel_max_width: f32,
) -> f32 {
    badge_width
        .max(segmented_width + 2.0 * RESOLUTION_PANEL_PADDING)
        .max(slider_width + 2.0 * RESOLUTION_PANEL_PADDING)
        .max(slider_label_width + 2.0 * RESOLUTION_PANEL_PADDING)
        .max(note_min_width)
        .min(panel_max_width.max(badge_width))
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
    limit: ResolutionLimit,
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
    let summary = state.summary(limit);
    let cap_note = limit.cap_note(state);
    let status_size = ui.calc_text_size(status);
    let detail_size = ui.calc_text_size(detail);
    let summary_size = ui.calc_text_size(&summary);
    let padding = PLOT_BADGE_PADDING;
    let line_gap = PLOT_BADGE_LINE_GAP;
    let badge_width = status_size[0].max(detail_size[0]).max(summary_size[0]) + padding * 2.0;
    let badge_height =
        7.0 + status_size[1] + line_gap + detail_size[1] + line_gap + summary_size[1] + 7.0;
    let Some((badge_min, badge_max)) = figure_badge_rect(
        figure_min,
        figure_max,
        [badge_width, badge_height],
        FigureBadgeCorner::TopRight,
    ) else {
        state.reset_rects();
        return false;
    };
    let right = badge_max[0];
    let top = badge_min[1];
    let badge_rect = [badge_min[0], badge_min[1], badge_max[0], badge_max[1]];
    let mouse = ui.io().mouse_pos();
    let previous_hover = state
        .badge_rect
        .is_some_and(|rect| rect_contains(rect, mouse))
        || state
            .panel_rect
            .is_some_and(|rect| rect_contains(rect, mouse));
    let badge_hover = rect_contains(badge_rect, mouse);

    let panel_padding = RESOLUTION_PANEL_PADDING;
    let slider_width = 150.0;
    let segmented_width = segmented_toggle_min_width(ui, RESOLUTION_MODE_LABELS);
    let slider_label_width = ui.calc_text_size(RESOLUTION_PERCENT_LABEL)[0];
    let note_min_width = if cap_note.is_some() { 250.0 } else { 0.0 };
    let panel_max_width = (figure_width - 2.0 * PLOT_BADGE_INSET).max(badge_width);
    let panel_width = resolution_panel_width(
        badge_width,
        segmented_width,
        slider_label_width,
        slider_width,
        note_min_width,
        panel_max_width,
    );
    let note_lines = cap_note.as_deref().map_or_else(Vec::new, |text| {
        wrap_resolution_note(ui, text, panel_width - 2.0 * panel_padding)
    });
    let note_line_height = ui.text_line_height() + 2.0;
    let panel_left = right - panel_width;
    let segmented_y = top + badge_height + 8.0;
    let slider_label_y = segmented_y + PLOT_BUTTON_HEIGHT + 8.0;
    let slider_y = slider_label_y + ui.text_line_height() + 4.0;
    let slider_height = if limit.max_percent == 0 {
        ui.text_line_height()
    } else {
        ui.frame_height()
    };
    let note_top_gap = 8.0;
    let panel_bottom = slider_y
        + slider_height
        + if note_lines.is_empty() {
            8.0
        } else {
            note_top_gap + note_lines.len() as f32 * note_line_height + 8.0
        };
    let panel_height = panel_bottom - top;
    let expands = state.slider_active || previous_hover || badge_hover;
    let expanded = expands && panel_height + 2.0 * PLOT_BADGE_INSET <= figure_height;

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
            PLOT_BADGE_ROUNDING,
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
        let current = usize::from(state.mode == ResolutionMode::Fixed);
        let toggled = draw_segmented_toggle(
            ui,
            &panel_id,
            [panel_left + panel_padding, segmented_y],
            panel_width - 2.0 * panel_padding,
            current,
            RESOLUTION_MODE_LABELS,
            RESOLUTION_MODE_TIPS,
            tutorial_tips,
        )
        .filter(|&index| index != current);
        if let Some(index) = toggled {
            let next_mode = if index == 1 {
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
            RESOLUTION_PERCENT_LABEL,
        );
        if limit.max_percent == 0 {
            draw.add_text([panel_left + panel_padding, slider_y], palette.muted, "<1%");
            state.slider_active = false;
            state.slider_dirty = false;
        } else {
            let max_percent = limit.max_percent as i32;
            if !state.slider_active {
                state.slider_draft = state.percent.clamp(1, limit.max_percent);
                state.slider_dirty = false;
            }
            let mut value = state.slider_draft.clamp(1, limit.max_percent) as i32;
            let slider_modified = {
                let _disabled = ui.begin_disabled_with_cond(state.mode == ResolutionMode::Adaptive);
                ui.set_cursor_screen_pos([panel_left + panel_padding, slider_y]);
                ui.set_next_item_width(panel_width - 2.0 * panel_padding);
                ui.slider_config("##resolution_percent", 1_i32, max_percent)
                    .try_display_format("%d%%")
                    .expect("percentage slider format is valid")
                    .build(&mut value)
            };
            item_tip(
                ui,
                tutorial_tips,
                "Percentage of native resolution used by Fixed mode. Higher values load more detail and may take longer.",
                "Drag to choose a percentage of native resolution; changes apply when released.",
            );
            let active = ui.is_item_active();
            let deactivated = ui.is_item_deactivated() || ui.is_item_deactivated_after_edit();
            if state.mode == ResolutionMode::Fixed {
                if active || slider_modified {
                    state.slider_draft = value.clamp(1, max_percent) as usize;
                    state.slider_active = true;
                    state.slider_dirty |= slider_modified;
                }
                if deactivated || (state.slider_active && !active) {
                    let committed = value.clamp(1, max_percent) as usize;
                    state.slider_draft = committed;
                    state.slider_active = false;
                    if state.slider_dirty && committed != state.percent {
                        state.percent = committed;
                        changed = true;
                    }
                    state.slider_dirty = false;
                    state.slider_draft = state.percent.clamp(1, limit.max_percent);
                }
            } else {
                state.slider_draft = state.percent.clamp(1, limit.max_percent);
                state.slider_active = false;
                state.slider_dirty = false;
            }
        }
        let mut note_y = slider_y + slider_height + note_top_gap;
        for line in &note_lines {
            draw.add_text([panel_left + panel_padding, note_y], palette.muted, line);
            note_y += note_line_height;
        }
        state.badge_rect = Some(badge_rect);
        state.panel_rect = Some(panel_rect);
    } else {
        draw_figure_badge_surface(draw, palette, badge_min, badge_max);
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

#[cfg(test)]
mod tests {
    use super::{
        resolution_panel_width, ResolutionLimit, ResolutionState, RESOLUTION_PANEL_PADDING,
    };
    use crate::core::ResolutionMode;

    #[test]
    fn resolution_panel_includes_native_percent_label_width() {
        let label_width = 210.0;
        let width = resolution_panel_width(170.0, 130.0, label_width, 150.0, 0.0, 500.0);
        assert_eq!(width, label_width + 2.0 * RESOLUTION_PANEL_PADDING);
    }

    #[test]
    fn fixed_limit_reports_maximum_and_ceiling_note() {
        let limit = ResolutionLimit::fixed(5_000_000, 2_000_000, "voxels", "3D volume");
        assert_eq!(limit.max_percent, 40);
        let mut state = ResolutionState::new(ResolutionMode::Fixed, 100);
        assert_eq!(
            limit.cap_note(&state).unwrap(),
            "Capped at 40% (2000000 voxels). Lift the compiled 3D volume ceiling to allow 100%."
        );
        let below_one = ResolutionLimit::fixed(500_000_000, 2_000_000, "voxels", "3D volume");
        assert_eq!(below_one.max_percent, 0);
        assert_eq!(
            below_one.cap_note(&state).unwrap(),
            "Capped below 1% (2000000 voxels). Lift the compiled 3D volume ceiling to allow 100%."
        );
        assert!(ResolutionLimit::unlimited().cap_note(&state).is_none());
        state.mode = ResolutionMode::Adaptive;
        assert!(ResolutionLimit::unlimited().cap_note(&state).is_none());
    }

    #[test]
    fn temporary_view_cap_keeps_the_preferred_percent() {
        let state = ResolutionState::new(ResolutionMode::Fixed, 100);
        let view_cap =
            ResolutionLimit::viewport(1_500_000, 1_000_000, 1_000_000, "points", "map render");
        assert_eq!(view_cap.max_percent, 100);
        assert_eq!(view_cap.effective_percent(state.percent), 66);
        assert_eq!(state.percent, 100);
        assert_eq!(state.summary(view_cap), "Fixed 66% (requested 100%)");
        assert_eq!(
            view_cap.cap_note(&state).unwrap(),
            "Capped at 66% for this view (at most 1000000 points). Preferred 100% is kept and restores when the view allows it."
        );
        let zoomed_in =
            ResolutionLimit::viewport(400_000, 1_000_000, 1_000_000, "points", "map render");
        assert_eq!(zoomed_in.effective_percent(state.percent), 100);
        assert_eq!(state.percent, 100);
        assert_eq!(state.summary(zoomed_in), "Fixed 100%");
        assert!(zoomed_in.cap_note(&state).is_none());
        assert_eq!(state.percent, 100);

        let screen_cap =
            ResolutionLimit::viewport(1_500_000, 1_000_000, 90_000, "points", "map render");
        assert_eq!(screen_cap.effective_percent(100), 6);
        assert_eq!(screen_cap.cap(), 90_000);
        assert_eq!(
            screen_cap.cap_note(&state).unwrap(),
            "Capped at 6% for this view (at most 90000 points). Preferred 100% is kept and restores when the view allows it."
        );
    }
}
