//! Overflow-aware streaming moments and positive-weight means.

/// Convex interpolation avoids an overflowing difference between opposite signs.
pub(crate) fn interpolate_mean(left: f64, right: f64, fraction: f64) -> f64 {
    if left == right {
        left
    } else if left.is_sign_negative() != right.is_sign_negative() {
        left * (1.0 - fraction) + right * fraction
    } else {
        left + (right - left) * fraction
    }
}

#[derive(Default)]
pub(crate) struct Moments {
    count: u128,
    mean: f64,
    m2: f64,
    scale: f64,
    scaled_m2: f64,
}

impl Moments {
    pub(crate) fn push(&mut self, value: f64) {
        self.count += 1;
        let old_mean = self.mean;
        let delta = value - old_mean;
        self.mean = if delta.is_finite() {
            old_mean + delta / self.count as f64
        } else {
            interpolate_mean(old_mean, value, 1.0 / self.count as f64)
        };
        let delta2 = value - self.mean;
        self.m2 += delta * delta2;
        let scale = if delta.is_finite() && delta2.is_finite() {
            delta.abs().max(delta2.abs())
        } else {
            value.abs().max(old_mean.abs()).max(self.mean.abs())
        };
        if scale == 0.0 {
            return;
        }
        if scale > self.scale {
            let ratio = self.scale / scale;
            self.scaled_m2 *= ratio * ratio;
            self.scale = scale;
        }
        let first = if delta.is_finite() {
            delta / self.scale
        } else {
            value / self.scale - old_mean / self.scale
        };
        let second = if delta2.is_finite() {
            delta2 / self.scale
        } else {
            value / self.scale - self.mean / self.scale
        };
        self.scaled_m2 += first * second;
    }

    /// None denotes an unrepresentable result; zero is reserved for zero spread.
    pub(crate) fn finish(&self) -> (Option<f64>, Option<f64>, Option<f64>) {
        if self.count == 0 {
            return (None, None, None);
        }
        let ordinary = self.m2 / self.count as f64;
        let deviation = if ordinary.is_finite()
            && ordinary >= 0.0
            && (ordinary != 0.0 || self.scaled_m2 == 0.0)
        {
            ordinary.sqrt()
        } else {
            self.scale * (self.scaled_m2 / self.count as f64).sqrt()
        };
        let variance = if ordinary.is_finite() && ordinary >= 0.0 && ordinary != 0.0 {
            ordinary
        } else {
            deviation * deviation
        };
        (
            self.mean.is_finite().then_some(self.mean),
            (variance.is_finite() && variance >= 0.0 && (variance != 0.0 || deviation == 0.0))
                .then_some(variance),
            deviation.is_finite().then_some(deviation),
        )
    }
}
