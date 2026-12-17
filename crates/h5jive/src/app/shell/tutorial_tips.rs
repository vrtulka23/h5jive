use super::*;
use std::cell::Cell;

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

/// Shared tooltip behavior for the app and built-in plugins.
pub(in crate::app) fn item_tip(ui: &Ui, tutorial_tips: bool, normal: &str, tutorial: &str) {
    if tooltips_suppressed() {
        return;
    }
    if tutorial_tips && !tutorial.is_empty() {
        if ui.is_item_hovered() {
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
    } else if !normal.is_empty() {
        item_plain_tip(ui, normal);
    }
}

#[cfg(test)]
mod tests {
    use super::same_tip_text;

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
}
