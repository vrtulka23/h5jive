//! Bounded normalized navigation shared by profile rendering and source-window reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProfileViewport {
    pub(crate) x: [f64; 2],
    pub(crate) y: [f64; 2],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_zoom_keeps_pointer_anchor_and_clamps_to_full_domain() {
        let mut view = ProfileViewport::default();
        let pointer = [0.25, 0.75];
        let anchor = view.at(pointer);
        view.zoom_at(pointer, 4., [100.; 2]);
        assert_eq!(view.at(pointer), anchor);
        assert_eq!(view.x, [0.1875, 0.4375]);
        view.zoom_at(pointer, 0.0001, [100.; 2]);
        assert_eq!(view, ProfileViewport::default());
        view.zoom_at([0.; 2], 1e9, [8., 100.]);
        assert_eq!(view.x, [0., 0.125]);
        assert_eq!(view.y, [0., 0.01]);
    }

    #[test]
    fn profile_pan_and_box_zoom_stay_within_domain() {
        let mut view = ProfileViewport::default();
        view.select([0.75, 0.8], [0.25, 0.2], [100.; 2]);
        assert_eq!(view.x, [0.25, 0.75]);
        assert!((view.y[1] - 0.8).abs() < 1e-14);
        view.pan([100., -100.]);
        assert_eq!(view.x, [0.5, 1.]);
        assert_eq!(view.y[0], 0.);
        view.pan([-100., 100.]);
        assert_eq!(view.x, [0., 0.5]);
        assert_eq!(view.y[1], 1.);
    }

    #[test]
    fn profile_source_window_preserves_boundary_samples() {
        let mut view = ProfileViewport::default();
        assert_eq!(view.source_range(10000), [0, 10000]);
        view.select([0.4, 0.], [0.5, 1.], [100.; 2]);
        assert_eq!(view.source_range(10000), [3999, 5001]);
        view.pan([100., 0.]);
        assert_eq!(view.source_range(10000), [8999, 10000]);
        assert_eq!(view.source_range(1), [0, 1]);
    }
}
impl Default for ProfileViewport {
    fn default() -> Self {
        Self {
            x: [0., 1.],
            y: [0., 1.],
        }
    }
}
impl ProfileViewport {
    fn bounded(start: f64, span: f64) -> [f64; 2] {
        let span = span.clamp(f64::EPSILON, 1.);
        let start = start.clamp(0., 1. - span);
        [start, start + span]
    }
    pub(crate) fn at(self, fraction: [f64; 2]) -> [f64; 2] {
        [
            self.x[0] + fraction[0] * (self.x[1] - self.x[0]),
            self.y[0] + fraction[1] * (self.y[1] - self.y[0]),
        ]
    }
    pub(crate) fn zoom_at(&mut self, fraction: [f64; 2], factor: f64, max_zoom: [f64; 2]) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let anchor = self.at(fraction);
        for (axis, range) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            let span = ((range[1] - range[0]) / factor).clamp(1. / max_zoom[axis].max(1.), 1.);
            *range = Self::bounded(anchor[axis] - fraction[axis] * span, span);
        }
    }
    pub(crate) fn pan(&mut self, delta: [f64; 2]) {
        for (axis, range) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            let span = range[1] - range[0];
            *range = Self::bounded(range[0] + delta[axis] * span, span);
        }
    }
    pub(crate) fn select(&mut self, start: [f64; 2], end: [f64; 2], max_zoom: [f64; 2]) {
        for (axis, range) in [&mut self.x, &mut self.y].into_iter().enumerate() {
            let low = start[axis].min(end[axis]).clamp(0., 1.);
            let high = start[axis].max(end[axis]).clamp(0., 1.);
            *range = Self::bounded(low, (high - low).max(1. / max_zoom[axis].max(1.)));
        }
    }
    pub(crate) fn source_range(self, length: usize) -> [usize; 2] {
        let start = (self.x[0] * length as f64).floor() as usize;
        let end = (self.x[1] * length as f64).ceil() as usize;
        [
            start.saturating_sub(1).min(length.saturating_sub(1)),
            end.saturating_add(1).min(length),
        ]
    }
    pub(crate) fn magnification(self) -> f32 {
        (1. / ((self.x[1] - self.x[0]) * (self.y[1] - self.y[0])).sqrt()) as f32
    }
}
