use super::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    static TOOLTIPS_SUPPRESSED: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::app) struct TooltipSuppression {
    previous: bool,
}

impl Drop for TooltipSuppression {
    fn drop(&mut self) {
        TOOLTIPS_SUPPRESSED.set(self.previous);
    }
}

pub(in crate::app) fn suppress_tooltips(suppressed: bool) -> TooltipSuppression {
    let previous = TOOLTIPS_SUPPRESSED.replace(suppressed);
    TooltipSuppression { previous }
}

fn tooltips_suppressed() -> bool {
    TOOLTIPS_SUPPRESSED.get()
}

#[derive(Debug, Default)]
pub(in crate::app) struct HoverTooltipState {
    entered_at: Option<Instant>,
    shown: bool,
}

impl HoverTooltipState {
    pub(in crate::app) fn reset(&mut self) {
        self.entered_at = None;
        self.shown = false;
    }

    pub(in crate::app) fn deadline(&self, delay: Duration) -> Option<Instant> {
        if self.shown || delay.is_zero() {
            return None;
        }
        self.entered_at.map(|entered| entered + delay)
    }

    fn update_at(&mut self, now: Instant, hovered: bool, delay: Duration) -> bool {
        if !hovered {
            self.reset();
            return false;
        }
        let entered = *self.entered_at.get_or_insert(now);
        if delay.is_zero() || now.saturating_duration_since(entered) >= delay {
            self.shown = true;
        }
        self.shown
    }
}

/// Show a figure data-value tooltip only after the pointer has dwelled on the figure.
pub(in crate::app) fn show_hover_tip(
    state: &mut HoverTooltipState,
    ui: &Ui,
    hovered: bool,
    text: Option<&str>,
    delay: Duration,
) {
    if tooltips_suppressed() {
        state.reset();
        return;
    }
    if !state.update_at(Instant::now(), hovered, delay) {
        return;
    }
    if let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) {
        show_plain_tip(ui, text);
    }
}

fn gap(ui: &Ui) {
    ui.set_cursor_pos([ui.cursor_pos_x(), ui.cursor_pos_y() + TIP_SECTION_GAP]);
}

/// Show plain content using the same inset as tutorial tips.
pub(in crate::app) fn show_plain_tip(ui: &Ui, text: &str) {
    show_plain_tip_with(ui, || ui.text(text));
}

/// Show custom tooltip content with the shared plain-tooltip inset.
pub(in crate::app) fn show_plain_tip_with(ui: &Ui, content: impl FnOnce()) {
    if tooltips_suppressed() {
        return;
    }
    let _padding = ui.push_style_var(StyleVar::WindowPadding(TOOLTIP_PADDING));
    ui.tooltip(content);
}

pub(in crate::app) fn item_plain_tip(ui: &Ui, text: &str) {
    if ui.is_item_hovered() {
        show_plain_tip(ui, text);
    }
}

fn same_tip_text(normal: &str, tutorial: &str) -> bool {
    let normal = normal.trim();
    !normal.is_empty() && normal == tutorial.trim()
}

fn item_tip_inner(ui: &Ui, tutorial_tips: bool, normal: &str, tutorial: &str, hovered: bool) {
    if tooltips_suppressed() {
        return;
    }
    if tutorial_tips && !tutorial.is_empty() {
        if hovered {
            let _padding = ui.push_style_var(StyleVar::WindowPadding(TOOLTIP_PADDING));
            ui.tooltip(|| {
                if !normal.is_empty() {
                    ui.text(normal);
                    if !same_tip_text(normal, tutorial) {
                        gap(ui);
                        ui.text(tutorial);
                    }
                } else {
                    ui.text(tutorial);
                }
                gap(ui);
                ui.text_colored(
                    ui.style_color(StyleColor::TextDisabled),
                    "Click \"Help / Tutorial tips\" to turn off",
                );
            });
        }
    } else if hovered && !normal.is_empty() {
        show_plain_tip(ui, normal);
    }
}

/// Shared tooltip behavior for the app and built-in plugins.
pub(in crate::app) fn item_tip(ui: &Ui, tutorial_tips: bool, normal: &str, tutorial: &str) {
    item_tip_inner(ui, tutorial_tips, normal, tutorial, ui.is_item_hovered());
}

/// Tooltip for a disabled item, where standard ImGui hover checks are suppressed.
pub(in crate::app) fn item_tip_allowing_disabled(
    ui: &Ui,
    tutorial_tips: bool,
    normal: &str,
    tutorial: &str,
) {
    item_tip_inner(
        ui,
        tutorial_tips,
        normal,
        tutorial,
        ui.is_item_hovered_with_flags(dear_app::imgui::ItemHoveredFlags::ALLOW_WHEN_DISABLED),
    );
}

#[cfg(test)]
mod tests {
    use super::{same_tip_text, HoverTooltipState};
    use std::time::{Duration, Instant};

    #[test]
    fn identical_normal_and_tutorial_text_is_not_repeated() {
        assert!(same_tip_text("Browse for file A", "Browse for file A"));
        assert!(same_tip_text("  Browse for file A\n", "Browse for file A"));
        assert!(!same_tip_text("", "Tutorial only"));
        assert!(!same_tip_text(
            "Browse for file A",
            "Type a path or click the folder icon."
        ));
    }

    #[test]
    fn hover_tip_waits_for_the_configured_delay() {
        let delay = Duration::from_millis(250);
        let mut state = HoverTooltipState::default();
        let start = Instant::now();

        assert!(!state.update_at(start, true, delay));
        assert_eq!(state.deadline(delay), Some(start + delay));
        assert!(!state.update_at(start + Duration::from_millis(249), true, delay));
        assert!(state.update_at(start + delay, true, delay));
        assert_eq!(state.deadline(delay), None);
        assert!(state.update_at(start + Duration::from_secs(10), true, delay));
    }

    #[test]
    fn hover_tip_resets_when_the_pointer_leaves_the_figure() {
        let delay = Duration::from_millis(250);
        let mut state = HoverTooltipState::default();
        let start = Instant::now();

        assert!(!state.update_at(start, true, delay));
        assert!(!state.update_at(start + Duration::from_millis(100), false, delay));
        assert_eq!(state.deadline(delay), None);
        assert!(!state.update_at(start + Duration::from_millis(200), true, delay));
        assert_eq!(
            state.deadline(delay),
            Some(start + Duration::from_millis(450))
        );
    }

    #[test]
    fn zero_delay_shows_the_hover_tip_immediately() {
        let mut state = HoverTooltipState::default();
        let now = Instant::now();

        assert!(state.update_at(now, true, Duration::ZERO));
        assert_eq!(state.deadline(Duration::ZERO), None);
        assert!(!state.update_at(now, false, Duration::ZERO));
        assert!(state.update_at(now, true, Duration::ZERO));
    }
}
