//! Pure geometry shared by live plots, picking, and windowless figures.
use crate::core::{
    centered_constant_color_range, PlotData, PlotMapping, PlotSpec, ProfileViewport,
};

fn histogram_interval(data: &PlotData, spec: &PlotSpec, i: usize) -> [f64; 2] {
    let x = data.x[i];
    let half = (data.edges[i + 1] * 0.5 - data.edges[i] * 0.5) * spec.bar_width;
    [(x - half).max(-f64::MAX), (x + half).min(f64::MAX)]
}

fn padded_axis(lo: f64, hi: f64, log: bool) -> Option<[f64; 2]> {
    if !lo.is_finite() || !hi.is_finite() || lo > hi || log && lo <= 0.0 {
        return None;
    }
    let (lo, hi) = if lo == hi {
        centered_constant_color_range(lo, log)?
    } else {
        (lo, hi)
    };
    let (a, b) = if log {
        let span = hi.log10() - lo.log10();
        let a = 10f64.powf(lo.log10() - span * 0.05).max(f64::from_bits(1));
        let b = 10f64.powf(hi.log10() + span * 0.05).min(f64::MAX);
        (a, b)
    } else {
        let pad = (hi * 0.5 - lo * 0.5) * 0.1;
        ((lo - pad).max(-f64::MAX), (hi + pad).min(f64::MAX))
    };
    (a.is_finite() && b.is_finite() && a < b && (b - a).is_finite()).then_some([a, b])
}

pub(crate) fn plot_bounds(data: &PlotData, spec: &PlotSpec) -> Option<[f64; 4]> {
    let histogram = spec.mapping == PlotMapping::Histogram;
    let swap = spec.horizontal && histogram;
    let mut bounds = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut include = |x: f64, y: f64| {
        let (x, y) = if swap { (y, x) } else { (x, y) };
        if x.is_finite()
            && y.is_finite()
            && (!spec.logarithmic_x || x > 0.0)
            && (!spec.logarithmic_y || y > 0.0)
        {
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].max(x);
            bounds[2] = bounds[2].min(y);
            bounds[3] = bounds[3].max(y);
        }
    };
    for (i, (&x, &y)) in data.x.iter().zip(&data.y).enumerate() {
        include(x, y);
        if histogram {
            let [lo, hi] = histogram_interval(data, spec, i);
            include(lo, y);
            include(hi, y);
            include(x, 0.0);
        }
    }
    let [x0, x1] = padded_axis(bounds[0], bounds[1], spec.logarithmic_x)?;
    let [y0, y1] = padded_axis(bounds[2], bounds[3], spec.logarithmic_y)?;
    Some([x0, x1, y0, y1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plot_axis_titles_respect_label_preferences_without_full_paths() {
        let mut style = PlotStyle {
            color: [1.; 4],
            hover_radius: 6.,
            show_units: true,
            show_long_name: true,
        };
        let path = "/observations/weather/temperature";
        assert_eq!(
            style.axis_label("Air temperature", path, Some("K")),
            "Air temperature (K)"
        );
        style.show_long_name = false;
        assert_eq!(
            style.axis_label("Air temperature", path, Some("K")),
            "temperature (K)"
        );
        assert_eq!(
            style.axis_label("Air temperature (stored)", path, None),
            "temperature (stored)"
        );
        assert_eq!(style.axis_label("Count", "", None), "Count");
        assert_eq!(
            style.axis_label("Observation index", "", None),
            "Observation index"
        );
        style.show_units = false;
        assert_eq!(
            style.axis_label("Air temperature", path, Some("K")),
            "temperature"
        );
        style.show_long_name = true;
        assert_eq!(
            style.axis_label("Air temperature", path, Some("K")),
            "Air temperature"
        );
    }

    #[test]
    fn plot_bounds_keep_log_decades_and_histogram_edges() {
        let data = PlotData {
            x: vec![1e-250, 1e250],
            y: vec![1.0, 2.0],
            ..PlotData::default()
        };
        let spec = PlotSpec {
            logarithmic_x: true,
            ..PlotSpec::default()
        };
        let r = plot_bounds(&data, &spec).unwrap();
        assert!(r[0] > 0.0 && r[0] <= 1e-250 && r[1] >= 1e250 && r.iter().all(|v| v.is_finite()));
        let data = PlotData {
            x: vec![0.0, 2.0],
            y: vec![1.0, 2.0],
            edges: vec![-1.0, 1.0, 3.0],
            ..PlotData::default()
        };
        let spec = PlotSpec {
            mapping: PlotMapping::Histogram,
            ..PlotSpec::default()
        };
        let r = plot_bounds(&data, &spec).unwrap();
        assert!(r[0] < -0.8 && r[1] > 2.8 && r[2] < 0.0);
    }
}

use dear_app::imgui::Ui;
use dear_implot::{Axis, AxisFlags, ImPlotPoint, PlotCond, PlotContext, PlotUi, XAxis, YAxis};

/// Full figure and inner canvas geometry are distinct so axes can be passive
/// while canvas gestures remain available, including in independently owned panes.
#[derive(Default)]
pub(crate) struct PlotFrame {
    pub rect: Option<[f32; 4]>,
    pub canvas: Option<[f32; 4]>,
    pub limits: Option<[f64; 4]>,
    pub hover: Option<usize>,
}

pub(crate) fn plot_full_bounds(data: &PlotData, spec: &PlotSpec) -> Option<[f64; 4]> {
    spec.limits.or_else(|| plot_bounds(data, spec))
}

/// Convert physical/logarithmic bounds to the existing bounded profile viewport.
pub(crate) fn plot_viewport(
    full: [f64; 4],
    limits: Option<[f64; 4]>,
    spec: &PlotSpec,
) -> ProfileViewport {
    let current = limits.unwrap_or(full);
    let mut view = ProfileViewport::default();
    for (axis, range) in [&mut view.x, &mut view.y].into_iter().enumerate() {
        let i = axis * 2;
        let log = if axis == 0 {
            spec.logarithmic_x
        } else {
            spec.logarithmic_y
        };
        let transform = |v: f64| if log { v.log10() } else { v };
        let a = transform(full[i]);
        let b = transform(full[i + 1]);
        let span = b - a;
        let lo = (transform(current[i]) - a) / span;
        let hi = (transform(current[i + 1]) - a) / span;
        if lo.is_finite() && hi.is_finite() && lo < hi {
            let width = (hi - lo).clamp(f64::EPSILON, 1.0);
            let start = lo.clamp(0.0, 1.0 - width);
            *range = [start, start + width];
        }
    }
    view
}

pub(crate) fn plot_view_limits(full: [f64; 4], view: ProfileViewport, spec: &PlotSpec) -> [f64; 4] {
    let mut limits = full;
    for (axis, range) in [view.x, view.y].into_iter().enumerate() {
        let i = axis * 2;
        let log = if axis == 0 {
            spec.logarithmic_x
        } else {
            spec.logarithmic_y
        };
        let interpolate = |t: f64| {
            if t <= 0.0 {
                return full[i];
            }
            if t >= 1.0 {
                return full[i + 1];
            }
            if log {
                10f64
                    .powf(full[i].log10() * (1.0 - t) + full[i + 1].log10() * t)
                    .clamp(full[i], full[i + 1])
            } else {
                full[i] * (1.0 - t) + full[i + 1] * t
            }
        };
        limits[i] = interpolate(range[0]);
        limits[i + 1] = interpolate(range[1]);
    }
    limits
}

pub(crate) fn passive_plot_axis_flags() -> AxisFlags {
    AxisFlags::NO_MENUS | AxisFlags::NO_HIGHLIGHT | AxisFlags::NO_SIDE_SWITCH | AxisFlags::LOCK
}

pub(crate) struct PlotStyle {
    pub color: [f32; 4],
    pub hover_radius: f32,
    pub show_units: bool,
    pub show_long_name: bool,
}

impl PlotStyle {
    fn axis_label(&self, name: &str, path: &str, unit: Option<&str>) -> String {
        let name = if !self.show_long_name && !path.is_empty() {
            let short_name = path
                .rsplit('/')
                .find(|part| !part.is_empty())
                .unwrap_or(path);
            format!(
                "{short_name}{}",
                if name.ends_with(" (stored)") {
                    " (stored)"
                } else {
                    ""
                }
            )
        } else {
            name.to_owned()
        };
        if self.show_units {
            unit.map_or_else(|| name.clone(), |u| format!("{name} ({u})"))
        } else {
            name
        }
    }
}

/// Shared prepared-data renderer. Picking returns the retained observation/bin
/// index; the caller owns source descriptions, tooltips, and errors.
pub(crate) fn draw_plot(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    style: &PlotStyle,
    data: &PlotData,
    spec: &PlotSpec,
    limits: Option<[f64; 4]>,
    _fit: bool,
) -> PlotFrame {
    if data.valid == 0 {
        ui.text_wrapped("No values on the selected scales and range.");
        return PlotFrame::default();
    }
    let swap = spec.horizontal && spec.mapping == PlotMapping::Histogram;
    let Some(bounds) = plot_full_bounds(data, spec) else {
        ui.text_wrapped(
            "No values on these scales, or the axis range needs narrower fixed bounds.",
        );
        return PlotFrame::default();
    };
    let applied = plot_view_limits(bounds, plot_viewport(bounds, limits, spec), spec);
    let origin = ui.cursor_screen_pos();
    let available = ui.content_region_avail();
    let mut rect = None;
    let mut viewport = None;
    let mut canvas = None;
    let mut hover = None;
    let x_label = style.axis_label(&data.x_label, &data.x_path, data.x_unit.as_deref());
    let y_label = style.axis_label(&data.y_label, &data.y_path, data.y_unit.as_deref());
    let (xlabel, ylabel) = if swap {
        (&y_label, &x_label)
    } else {
        (&x_label, &y_label)
    };
    plot_ui.with_plot_setup(
        "##xy_scientific_plot",
        ui.content_region_avail(),
        |setup| {
            // PlotUi binds its context only around individual native calls.
            // Bind the explicit owning context for this missing wrapper option,
            // then restore the previous context before calling typed methods.
            unsafe {
                let previous = dear_implot_sys::ImPlot_GetCurrentContext();
                dear_implot_sys::ImPlot_SetCurrentContext(plot_context.raw());
                let current = dear_implot_sys::ImPlot_GetCurrentPlot();
                if !current.is_null() {
                    (*current).Flags |= (dear_implot_sys::ImPlotFlags_NoInputs
                        | dear_implot_sys::ImPlotFlags_NoMenus
                        | dear_implot_sys::ImPlotFlags_NoMouseText)
                        as i32;
                }
                dear_implot_sys::ImPlot_SetCurrentContext(previous);
            }
            setup.setup_axes(
                Some(xlabel),
                Some(ylabel),
                passive_plot_axis_flags(),
                passive_plot_axis_flags(),
            );
            setup.setup_x_axis_scale(
                XAxis::X1,
                if spec.logarithmic_x {
                    dear_implot::AxisScale::Log10
                } else {
                    dear_implot::AxisScale::Linear
                },
            );
            setup.setup_y_axis_scale(
                YAxis::Y1,
                if spec.logarithmic_y {
                    dear_implot::AxisScale::Log10
                } else {
                    dear_implot::AxisScale::Linear
                },
            );
            setup.setup_axis_limits_constraints(Axis::X1, bounds[0], bounds[1]);
            setup.setup_axis_limits_constraints(Axis::Y1, bounds[2], bounds[3]);
            setup.setup_axes_limits(
                applied[0],
                applied[1],
                applied[2],
                applied[3],
                PlotCond::Always,
            );
        },
        |plot| {
            let p = plot.plot_pos();
            let size = plot.plot_size();
            canvas = Some([p[0], p[1], p[0] + size[0], p[1] + size[1]]);
            // Figure geometry includes axis ticks and labels; clipping/picking
            // below still uses the inner data rectangle.
            rect = Some([
                origin[0],
                origin[1],
                origin[0] + available[0],
                origin[1] + available[1],
            ]);
            let limits = plot.plot_limits_axes(XAxis::X1, YAxis::Y1);
            viewport = Some([limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max]);
            let draw = ui.get_window_draw_list();
            let _clip = draw.push_clip_rect(p, [p[0] + size[0], p[1] + size[1]], true);
            let color = style.color;
            let mut previous = None;
            let mut best = style.hover_radius;
            let pixel = |x, y| plot.plot_to_pixels_axes(ImPlotPoint { x, y }, XAxis::X1, YAxis::Y1);
            for i in 0..data.x.len() {
                let (x, y) = (data.x[i], data.y[i]);
                let (px, py) = if swap { (y, x) } else { (x, y) };
                if !px.is_finite()
                    || !py.is_finite()
                    || (spec.logarithmic_x && px <= 0.0)
                    || (spec.logarithmic_y && py <= 0.0)
                {
                    previous = None;
                    continue;
                }
                let point = pixel(px, py);
                if point.iter().any(|v| !v.is_finite()) {
                    previous = None;
                    continue;
                }
                let mut hit_rect = None;
                match spec.mapping {
                    PlotMapping::Line => {
                        if !data.breaks[i] {
                            if let Some(last) = previous {
                                draw.add_line(last, point, color)
                                    .thickness(spec.line_width)
                                    .build();
                            }
                        }
                        previous = Some(point);
                        if (i == 0 || data.breaks[i])
                            && (i + 1 == data.x.len() || data.breaks[i + 1])
                        {
                            draw.add_circle(point, spec.marker_radius, color)
                                .filled(true)
                                .build();
                        }
                    }
                    PlotMapping::Scatter => {
                        draw.add_circle(point, spec.marker_radius, color)
                            .filled(true)
                            .build();
                    }
                    PlotMapping::Histogram => {
                        let [mut lo, hi] = histogram_interval(data, spec, i);
                        if swap && spec.logarithmic_y {
                            lo = lo.max(limits.Y.Min);
                        } else if !swap && spec.logarithmic_x {
                            lo = lo.max(limits.X.Min);
                        }
                        if lo >= hi {
                            continue;
                        }
                        let baseline = 0.0_f64;
                        let baseline = if swap && spec.logarithmic_x {
                            baseline.max(limits.X.Min)
                        } else if !swap && spec.logarithmic_y {
                            baseline.max(limits.Y.Min)
                        } else {
                            baseline
                        };
                        let a = if swap {
                            pixel(baseline, lo)
                        } else {
                            pixel(lo, baseline)
                        };
                        let b = if swap { pixel(y, hi) } else { pixel(hi, y) };
                        if a.iter().chain(&b).any(|v| !v.is_finite()) {
                            continue;
                        }
                        hit_rect = Some([
                            a[0].min(b[0]),
                            a[1].min(b[1]),
                            a[0].max(b[0]),
                            a[1].max(b[1]),
                        ]);
                        draw.add_rect(
                            [a[0].min(b[0]), a[1].min(b[1])],
                            [a[0].max(b[0]), a[1].max(b[1])],
                            color,
                        )
                        .filled(true)
                        .build();
                    }
                }
                if plot.is_plot_hovered()
                    && !ui.is_mouse_down(dear_app::imgui::MouseButton::Left)
                    && !ui.is_mouse_down(dear_app::imgui::MouseButton::Right)
                {
                    let mouse = ui.io().mouse_pos();
                    let distance = if hit_rect.is_some_and(|r| {
                        mouse[0] >= r[0] && mouse[0] <= r[2] && mouse[1] >= r[1] && mouse[1] <= r[3]
                    }) {
                        0.0
                    } else {
                        (point[0] - mouse[0]).hypot(point[1] - mouse[1])
                    };
                    if distance < best {
                        best = distance;
                        hover = Some(i);
                    }
                }
            }
        },
    );
    PlotFrame {
        rect,
        canvas,
        limits: viewport,
        hover,
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;
    #[test]
    fn plot_navigation_clamps_linear_and_logarithmic_viewports() {
        for (full, spec) in [
            ([0., 100., -10., 10.], PlotSpec::default()),
            (
                [1e-250, 1e250, 0.01, 100.],
                PlotSpec {
                    logarithmic_x: true,
                    logarithmic_y: true,
                    ..PlotSpec::default()
                },
            ),
        ] {
            let mut view = plot_viewport(full, None, &spec);
            view.zoom_at([0.25, 0.75], 10., [100.; 2]);
            let limits = plot_view_limits(full, view, &spec);
            for i in [0, 2] {
                assert!(limits[i] >= full[i] && limits[i + 1] <= full[i + 1]);
            }
            view.pan([-100., 100.]);
            let limits = plot_view_limits(full, view, &spec);
            for i in [0, 2] {
                assert!(limits[i] >= full[i] && limits[i + 1] <= full[i + 1]);
            }
            view.zoom_at([0.5; 2], 0.00001, [100.; 2]);
            assert_eq!(plot_view_limits(full, view, &spec), full);
            assert_eq!(
                plot_viewport(full, Some(full), &spec),
                ProfileViewport::default()
            );
        }
        let flags = passive_plot_axis_flags();
        assert!(flags.contains(
            AxisFlags::LOCK
                | AxisFlags::NO_MENUS
                | AxisFlags::NO_HIGHLIGHT
                | AxisFlags::NO_SIDE_SWITCH
        ));
    }
}
