use super::super::*;
use super::surface::draw_control_surface;

/// Monochrome toolbar symbols: a scalar ramp, preset initials and RGB channels.
/// These are GUI glyphs, not samples of a scientific data colormap.
pub(in crate::app) fn draw_color_presentation_icon(
    ui: &Ui,
    rgb: bool,
    preset: Option<&str>,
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
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let side = (max[0] - min[0]).min(max[1] - min[1]);
    let stroke = palette.view_stroke;
    if let Some(label) = preset {
        let size = ui.calc_text_size(label);
        draw.with_clip_rect(min, max, || {
            draw.add_text(
                [center[0] - size[0] * 0.5, center[1] - size[1] * 0.5],
                stroke,
                label,
            );
        });
    } else if rgb {
        let radius = side * 0.18;
        for offset in [[-0.10, 0.08], [0.10, 0.08], [0.0, -0.10]] {
            draw.add_circle(
                [center[0] + side * offset[0], center[1] + side * offset[1]],
                radius,
                stroke,
            )
            .thickness(1.3)
            .build();
        }
    } else {
        let lo = [center[0] - side * 0.28, center[1] - side * 0.22];
        let hi = [center[0] + side * 0.28, center[1] + side * 0.22];
        draw.add_rect(lo, hi, stroke).build();
        for step in 1..4 {
            let x = lo[0] + (hi[0] - lo[0]) * step as f32 / 4.0;
            draw.add_line([x, lo[1]], [x, hi[1]], stroke).build();
        }
        draw.add_rect(lo, [center[0], hi[1]], stroke)
            .filled(true)
            .build();
    }
}

pub(crate) fn draw_workspace_mode_icon(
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
            for y in [0.30, 0.50, 0.70] {
                for x in [0.16, 0.42, 0.68] {
                    draw.add_line(p(x, y), p(x + 0.16, y), stroke)
                        .thickness(1.7)
                        .build();
                }
            }
        }
        ViewMode::Metadata => {
            // Three property pairs: a short key, colon, and longer value.
            for (y, end) in [(0.30, 0.84), (0.50, 0.74), (0.70, 0.84)] {
                draw.add_rect(p(0.16, y - 0.055), p(0.35, y + 0.055), stroke)
                    .build();
                for offset in [-0.035, 0.035] {
                    draw.add_circle(p(0.45, y + offset), side * 0.018, stroke)
                        .filled(true)
                        .build();
                }
                draw.add_line(p(0.55, y), p(end, y), stroke)
                    .thickness(1.5)
                    .build();
            }
        }
    }
}
