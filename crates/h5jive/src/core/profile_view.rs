//! Bounded normalized navigation shared by profile rendering and source-window reads.
use super::ProfileData;

/// A stored representative value, never an interpolation along a drawn line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProfileHoverSample {
    pub(crate) line: usize,
    pub(crate) bin: usize,
    pub(crate) value: f64,
}

pub(crate) struct ProfileHoverPicker {
    mouse: [f32; 2],
    rect: [f32; 4],
    distance: f32,
    pub(crate) sample: Option<ProfileHoverSample>,
}

impl ProfileHoverPicker {
    pub(crate) fn new(mouse: [f32; 2], rect: [f32; 4], radius: f32) -> Self {
        Self {
            mouse,
            rect,
            distance: radius * radius,
            sample: None,
        }
    }

    pub(crate) fn point(&mut self, point: [f32; 2], sample: ProfileHoverSample) {
        self.segment(point, point, sample, sample);
    }

    /// Hit-test the clipped visual segment but report its nearest stored endpoint.
    pub(crate) fn segment(
        &mut self,
        a: [f32; 2],
        b: [f32; 2],
        first: ProfileHoverSample,
        last: ProfileHoverSample,
    ) {
        if a.into_iter()
            .chain(b)
            .chain(self.mouse)
            .any(|value| !value.is_finite())
        {
            return;
        }
        let delta = [b[0] - a[0], b[1] - a[1]];
        let mut start = 0.0_f32;
        let mut end = 1.0_f32;
        for axis in 0..2 {
            let low = self.rect[axis];
            let high = self.rect[axis + 2];
            if self.mouse[axis] < low || self.mouse[axis] > high {
                return;
            }
            if delta[axis] == 0.0 {
                if a[axis] < low || a[axis] > high {
                    return;
                }
            } else {
                let t0 = (low - a[axis]) / delta[axis];
                let t1 = (high - a[axis]) / delta[axis];
                start = start.max(t0.min(t1));
                end = end.min(t0.max(t1));
            }
        }
        if start > end {
            return;
        }
        let length = delta[0] * delta[0] + delta[1] * delta[1];
        let t = if length > 0.0 {
            (((self.mouse[0] - a[0]) * delta[0] + (self.mouse[1] - a[1]) * delta[1]) / length)
                .clamp(start, end)
        } else {
            0.0
        };
        let point = [a[0] + t * delta[0], a[1] + t * delta[1]];
        let distance = (self.mouse[0] - point[0]).powi(2) + (self.mouse[1] - point[1]).powi(2);
        if distance <= self.distance {
            self.distance = distance;
            self.sample = Some(if t <= 0.5 { first } else { last });
        }
    }
}

impl ProfileData {
    /// Exact source-index interval assigned to a display bin by the loader.
    pub(crate) fn bin_source_range(&self, bin: usize, count: usize) -> [usize; 2] {
        if let Some(positions) = &self.sample_positions {
            return [positions[bin], positions[bin] + 1];
        }
        let length = (self.source_range[1] - self.source_range[0]) as u128;
        let edge = |index: usize| {
            self.source_range[0] + (index as u128 * length).div_ceil(count as u128) as usize
        };
        [edge(bin), edge(bin + 1)]
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProfileViewport {
    pub(crate) x: [f64; 2],
    pub(crate) y: [f64; 2],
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_hover_picks_nearest_cached_endpoint_and_clips_geometry() {
        let a = ProfileHoverSample {
            line: 0,
            bin: 0,
            value: 10.0,
        };
        let b = ProfileHoverSample {
            line: 0,
            bin: 1,
            value: 20.0,
        };
        let mut picker = ProfileHoverPicker::new([40.0, 51.0], [0.0, 0.0, 100.0, 100.0], 6.0);
        picker.segment([0.0, 50.0], [100.0, 50.0], a, b);
        assert_eq!(picker.sample, Some(a));
        assert_ne!(
            picker.sample.unwrap().value,
            14.0,
            "visual lines are not interpolated measurements"
        );
        let closer = ProfileHoverSample {
            line: 1,
            bin: 0,
            value: 99.0,
        };
        picker.segment([0.0, 51.0], [100.0, 51.0], closer, closer);
        assert_eq!(picker.sample, Some(closer));
        let mut clipped = ProfileHoverPicker::new([1.0, 50.0], [0.0, 0.0, 100.0, 100.0], 6.0);
        clipped.segment([-5.0, 0.0], [-5.0, 100.0], a, b);
        assert!(
            clipped.sample.is_none(),
            "offscreen lines must not be selectable through the clip edge"
        );
        clipped.point([1.0, 57.0], a);
        assert!(clipped.sample.is_none());
        clipped.point([1.0, 55.0], b);
        assert_eq!(clipped.sample, Some(b));
        let mut outside = ProfileHoverPicker::new([-1.0, 50.0], [0.0, 0.0, 100.0, 100.0], 6.0);
        outside.segment([0.0, 50.0], [100.0, 50.0], a, b);
        assert!(outside.sample.is_none());
    }

    #[test]
    fn profile_hover_bin_ranges_follow_loader_partition_and_preview_indexes() {
        let mut data = ProfileData {
            source_range: [10, 20],
            x_len: 100,
            sample_positions: None,
            min: 0.0,
            max: 1.0,
            log_range: None,
            lines: Vec::new(),
        };
        assert_eq!(data.bin_source_range(0, 3), [10, 14]);
        assert_eq!(data.bin_source_range(1, 3), [14, 17]);
        assert_eq!(data.bin_source_range(2, 3), [17, 20]);
        assert_eq!(data.bin_source_range(4, 10), [14, 15]);
        data.sample_positions = Some(vec![2, 45, 99]);
        assert_eq!(data.bin_source_range(1, 3), [45, 46]);
    }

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
