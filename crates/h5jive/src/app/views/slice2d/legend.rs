use super::super::super::*;

pub(crate) fn draw_heatmap_legend(
    ui: &Ui,
    origin: [f32; 2],
    size: [f32; 2],
    range: Option<(f64, f64)>,
    logarithmic: &mut bool,
    pending: bool,
    fixed_log_range_invalid: bool,
    preset: ColormapPreset,
    palette: &Palette,
    decimals: usize,
    tutorial_tips: bool,
    show_toggle: bool,
) {
    if show_toggle {
        draw_color_scale_toggle(
            ui,
            "heatmap_color_scale",
            [origin[0], origin[1] + 4.0],
            size[0],
            logarithmic,
            palette,
            tutorial_tips,
        );
    }
    let logarithmic = *logarithmic;
    let range = sanitize_color_range(range, logarithmic);
    let draw = ui.get_window_draw_list();
    let text_color = palette.text;
    let title_y = if show_toggle {
        origin[1] + COLOR_SCALE_TOGGLE_HEIGHT + COLOR_SCALE_TOGGLE_GAP
    } else {
        origin[1]
    };
    draw.add_text(
        [origin[0], title_y],
        text_color,
        if pending {
            "Visible range"
        } else if logarithmic {
            "Data values (log)"
        } else {
            "Data values"
        },
    );
    let bar_top = title_y + 24.0;
    let bar_height = (size[1] - (bar_top - origin[1])).max(1.0);
    if let Some((min, _max)) = range {
        let bar_x = origin[0] + 2.0;
        let bar_width = 22.0;
        let steps = (bar_height.ceil() as usize).clamp(1, 256);
        for step in 0..steps {
            let y = bar_top + bar_height * step as f32 / steps as f32;
            let next_y = bar_top + bar_height * (step + 1) as f32 / steps as f32;
            let fraction = 1.0 - (step as f32 + 0.5) / steps as f32;
            draw.add_rect(
                [bar_x, y],
                [bar_x + bar_width, next_y + 0.5],
                continuous_color(fraction, preset, palette),
            )
            .filled(true)
            .build();
        }
        draw.add_rect(
            [bar_x, bar_top],
            [bar_x + bar_width, bar_top + bar_height],
            text_color,
        )
        .build();
        let label_x = bar_x + bar_width + 8.0;
        for (y, fraction) in [
            (bar_top, 1.0),
            (bar_top + bar_height * 0.5, 0.5),
            (bar_top + bar_height, 0.0),
        ] {
            let value = color_value_at_fraction(fraction, range, logarithmic).unwrap_or(min);
            let label = format_value(value, decimals);
            let label_height = ui.calc_text_size(&label)[1];
            let label_y = (y - label_height * 0.5)
                .clamp(bar_top, bar_top + (bar_height - label_height).max(0.0));
            draw.add_text([label_x, label_y], text_color, label);
        }
    } else if !pending {
        let message = if fixed_log_range_invalid {
            "Choose positive fixed limits for log scale"
        } else if logarithmic {
            "No positive finite values"
        } else {
            "No finite values"
        };
        draw.add_text([origin[0], bar_top], text_color, message);
    }
}
