use super::super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureBadgeCorner {
    TopLeft,
    TopRight,
    BottomLeft,
}

pub(crate) fn figure_badge_rect(
    figure_min: [f32; 2],
    figure_max: [f32; 2],
    badge_size: [f32; 2],
    corner: FigureBadgeCorner,
) -> Option<([f32; 2], [f32; 2])> {
    let figure_width = figure_max[0] - figure_min[0];
    let figure_height = figure_max[1] - figure_min[1];
    if figure_width < badge_size[0] + 2.0 * PLOT_BADGE_INSET
        || figure_height < badge_size[1] + 2.0 * PLOT_BADGE_INSET
    {
        return None;
    }
    let top = figure_min[1] + PLOT_BADGE_INSET;
    let bottom = figure_max[1] - PLOT_BADGE_INSET - badge_size[1];
    let min = match corner {
        FigureBadgeCorner::TopLeft => [figure_min[0] + PLOT_BADGE_INSET, top],
        FigureBadgeCorner::TopRight => [figure_max[0] - PLOT_BADGE_INSET - badge_size[0], top],
        FigureBadgeCorner::BottomLeft => [figure_min[0] + PLOT_BADGE_INSET, bottom],
    };
    Some((min, [min[0] + badge_size[0], min[1] + badge_size[1]]))
}

pub(crate) fn draw_figure_badge_surface(
    draw: &DrawListMut<'_>,
    palette: &Palette,
    min: [f32; 2],
    max: [f32; 2],
) {
    let mut background = palette.panel;
    background[3] = PLOT_BADGE_ALPHA;
    draw_control_surface(
        draw,
        min,
        max,
        background,
        palette.border,
        PLOT_BADGE_ROUNDING,
    );
}

fn value_badge_lines(
    value_name: &str,
    value_units: Option<&str>,
    width: f32,
    measure: impl Fn(&str) -> f32,
) -> (Vec<String>, Vec<String>) {
    let name = value_name.trim();
    let name = if name.is_empty() { "Data values" } else { name };
    let name_lines = wrap_plot_label(name, width, |text| measure(text));
    let unit_lines = physical_units(value_units).map_or_else(Vec::new, |units| {
        wrap_plot_label(units, width, |text| measure(text))
    });
    (name_lines, unit_lines)
}

pub(crate) fn draw_value_badge(
    ui: &Ui,
    palette: &Palette,
    figure_min: [f32; 2],
    figure_max: [f32; 2],
    value_name: &str,
    value_units: Option<&str>,
) {
    let available_width = figure_max[0] - figure_min[0] - 2.0 * PLOT_BADGE_INSET;
    if available_width <= 0.0 {
        return;
    }
    let preferred_width = (available_width * 0.42)
        .max(plot_value_panel_width(ui))
        .min(300.0)
        .min(available_width);
    let max_text_width = (preferred_width - 2.0 * PLOT_BADGE_PADDING).max(0.0);
    if max_text_width < 1.0 {
        return;
    }
    let (name_lines, unit_lines) =
        value_badge_lines(value_name, value_units, max_text_width, |text| {
            ui.calc_text_size(text)[0]
        });
    let text_width = name_lines
        .iter()
        .chain(unit_lines.iter())
        .map(|line| ui.calc_text_size(line)[0])
        .fold(0.0_f32, f32::max);
    let line_count = name_lines.len() + unit_lines.len();
    let line_height = ui.text_line_height();
    let text_height =
        line_count as f32 * line_height + line_count.saturating_sub(1) as f32 * PLOT_BADGE_LINE_GAP;
    let badge_size = [text_width + 2.0 * PLOT_BADGE_PADDING, text_height + 14.0];
    let Some((badge_min, badge_max)) = figure_badge_rect(
        figure_min,
        figure_max,
        badge_size,
        FigureBadgeCorner::TopLeft,
    ) else {
        return;
    };
    let draw = ui.get_window_draw_list();
    draw_figure_badge_surface(&draw, palette, badge_min, badge_max);
    let text_x = badge_min[0] + PLOT_BADGE_PADDING;
    let mut text_y = badge_min[1] + 7.0;
    for (index, line) in name_lines.iter().chain(unit_lines.iter()).enumerate() {
        let color = if index < name_lines.len() {
            palette.accent
        } else {
            palette.text
        };
        draw.add_text([text_x, text_y], color, line);
        text_y += line_height + PLOT_BADGE_LINE_GAP;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_badge_sits_opposite_the_resolution_badge() {
        let (min, max) = figure_badge_rect(
            [10.0, 20.0],
            [410.0, 320.0],
            [120.0, 40.0],
            FigureBadgeCorner::TopLeft,
        )
        .unwrap();
        assert_eq!(min, [22.0, 32.0]);
        assert_eq!(max, [142.0, 72.0]);
        assert!(figure_badge_rect(
            [0.0, 0.0],
            [100.0, 60.0],
            [120.0, 40.0],
            FigureBadgeCorner::TopLeft,
        )
        .is_none());
    }

    #[test]
    fn bottom_left_badge_is_inset_from_the_lower_left_figure_corner() {
        let (min, max) = figure_badge_rect(
            [10.0, 20.0],
            [410.0, 320.0],
            [96.0, 30.0],
            FigureBadgeCorner::BottomLeft,
        )
        .unwrap();
        assert_eq!(min, [22.0, 278.0]);
        assert_eq!(max, [118.0, 308.0]);
    }

    #[test]
    fn value_badge_wraps_its_name_and_units() {
        let measure = |text: &str| text.chars().count() as f32 * 8.0;
        let (name_lines, unit_lines) = value_badge_lines(
            "Calibrated spectral radiance",
            Some("W m-2 sr-1 nm-1"),
            120.0,
            measure,
        );
        assert_eq!(name_lines.join(" "), "Calibrated spectral radiance");
        assert_eq!(unit_lines.join(" "), "W m-2 sr-1 nm-1");
        assert!(name_lines.len() > 1);
        assert!(name_lines
            .iter()
            .chain(unit_lines.iter())
            .all(|line| !line.contains('(') && !line.contains(')') && !line.contains("log")));
        let (fallback, fallback_units) = value_badge_lines("", None, 120.0, measure);
        assert_eq!(fallback.join(" "), "Data values");
        assert!(fallback_units.is_empty());
        let (_, unity_units) = value_badge_lines("Count", Some("1"), 120.0, measure);
        assert!(unity_units.is_empty());
    }
}
