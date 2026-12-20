//! Display-only independent channel stretches; source samples remain unchanged.
use crate::core::RgbSamples;

pub(crate) fn color_rgb_map(
    data: &mut crate::core::MapData,
    lower: f64,
    upper: f64,
    gamma: f64,
    fill: [f32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    if let Some(samples) = &data.rgb_samples {
        let rgba = render_rgb(samples, lower, upper, gamma, fill, cancelled)?;
        for (i, point) in data.points.iter_mut().enumerate() {
            if !samples.missing[i] {
                point.rgb = Some([rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2]]);
            }
        }
    }
    Ok(())
}

pub(crate) fn render_rgb(
    samples: &RgbSamples,
    lower: f64,
    upper: f64,
    gamma: f64,
    fill: [f32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    if !(0.0..=100.0).contains(&lower)
        || !(0.0..=100.0).contains(&upper)
        || lower >= upper
        || !gamma.is_finite()
        || gamma <= 0.0
    {
        return Err("Invalid RGB percentile or gamma settings".into());
    }
    let mut limits = [(0.0, 0.0); 3];
    for channel in 0..3 {
        if cancelled() {
            return Err("RGB rendering cancelled".into());
        }
        let mut valid = samples
            .values
            .iter()
            .zip(&samples.missing)
            .filter(|(_, missing)| !**missing)
            .map(|(v, _)| v[channel])
            .collect::<Vec<_>>();
        valid.sort_unstable_by(f64::total_cmp);
        let quantile = |percent: f64| {
            if valid.is_empty() {
                return 0.0;
            }
            let position = (valid.len() - 1) as f64 * percent / 100.0;
            let first = position.floor() as usize;
            let last = position.ceil() as usize;
            valid[first] * (1.0 - position.fract()) + valid[last] * position.fract()
        };
        limits[channel] = (quantile(lower), quantile(upper));
    }
    let fill = fill.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    let mut rgba = Vec::with_capacity(samples.values.len() * 4);
    for (i, values) in samples.values.iter().enumerate() {
        if i % 4096 == 0 && cancelled() {
            return Err("RGB rendering cancelled".into());
        }
        if samples.missing[i] {
            rgba.extend_from_slice(&fill);
            continue;
        }
        for channel in 0..3 {
            let (low, high) = limits[channel];
            let scaled = if high > low {
                let span = high - low;
                if span.is_finite() {
                    ((values[channel] - low) / span).clamp(0.0, 1.0)
                } else {
                    let scale = low.abs().max(high.abs());
                    ((values[channel] / scale - low / scale) / (high / scale - low / scale))
                        .clamp(0.0, 1.0)
                }
            } else {
                0.5
            };
            rgba.push((scaled.powf(1.0 / gamma) * 255.0).round() as u8);
        }
        rgba.push(255);
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rgb_stretch_uses_joint_valid_samples_gamma_and_constant_midpoints() {
        let samples = RgbSamples {
            bounds: [0, 1, 0, 4],
            grid: [1, 4],
            values: vec![
                [0.0, 0.2, 1.0],
                [0.5, 0.2, 0.5],
                [1.0, 0.2, 0.0],
                [999.0, 999.0, 999.0],
            ],
            missing: vec![false, false, false, true],
        };
        let original = samples.values.clone();
        let pixels =
            render_rgb(&samples, 0.0, 100.0, 1.0, [1.0, 0.0, 1.0, 1.0], &|| false).unwrap();
        assert_eq!(
            pixels,
            [0, 128, 255, 255, 128, 128, 128, 255, 255, 128, 0, 255, 255, 0, 255, 255]
        );
        let gamma = render_rgb(&samples, 0.0, 100.0, 2.0, [0.0; 4], &|| false).unwrap();
        assert_eq!(gamma[4], 180);
        assert_eq!(samples.values, original);
        assert!(render_rgb(&samples, 98.0, 2.0, 1.0, [0.0; 4], &|| false).is_err());
        assert!(render_rgb(&samples, 0.0, 100.0, 1.0, [0.0; 4], &|| true).is_err());
    }
    #[test]
    fn rgb_percentiles_clip_outliers_without_overflowing_finite_extremes() {
        let samples = RgbSamples {
            bounds: [0, 1, 0, 5],
            grid: [1, 5],
            values: [0.0, 1.0, 2.0, 3.0, 100.0]
                .into_iter()
                .map(|v| [v; 3])
                .collect(),
            missing: vec![false; 5],
        };
        let pixels = render_rgb(&samples, 25.0, 75.0, 1.0, [0.0; 4], &|| false).unwrap();
        assert_eq!(
            [pixels[0], pixels[4], pixels[8], pixels[12], pixels[16]],
            [0, 0, 128, 255, 255]
        );
        let extremes = RgbSamples {
            bounds: [0, 1, 0, 3],
            grid: [1, 3],
            values: vec![[f64::MIN; 3], [0.0; 3], [f64::MAX; 3]],
            missing: vec![false; 3],
        };
        let pixels = render_rgb(&extremes, 0.0, 100.0, 1.0, [0.0; 4], &|| false).unwrap();
        assert_eq!([pixels[0], pixels[4], pixels[8]], [0, 128, 255]);
    }
}
