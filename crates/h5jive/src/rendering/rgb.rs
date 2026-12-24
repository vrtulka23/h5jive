//! Display-only RGB stretches and display transfer; source samples remain unchanged.
#[cfg(test)]
use crate::core::rgb_channel_limits;
use crate::core::{validate_rgb_display, RgbDisplay, RgbLimits, RgbSamples, RgbTransfer};

pub(crate) fn color_rgb_map(
    data: &mut crate::core::MapData,
    display: RgbDisplay,
    limits: RgbLimits,
    fill: [f32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    if let Some(samples) = &data.rgb_samples {
        let rgba = render_rgb_with_limits(samples, display, limits, fill, cancelled)?;
        for (i, point) in data.points.iter_mut().enumerate() {
            if !samples.missing[i] {
                point.rgb = Some([rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2]]);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn render_rgb(
    samples: &RgbSamples,
    display: RgbDisplay,
    fill: [f32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    validate_rgb_display(display)?;
    let limits = rgb_channel_limits(samples, display, cancelled)?;
    render_rgb_with_limits(samples, display, limits, fill, cancelled)
}

pub(crate) fn render_rgb_with_limits(
    samples: &RgbSamples,
    display: RgbDisplay,
    limits: RgbLimits,
    fill: [f32; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    validate_rgb_display(display)?;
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
            let linear = scale_channel(values[channel], limits[channel]);
            rgba.push(transfer_channel(linear, display));
        }
        rgba.push(255);
    }
    Ok(rgba)
}

fn scale_channel(value: f64, (low, high): (f64, f64)) -> f64 {
    if high > low {
        let span = high - low;
        if span.is_finite() {
            ((value - low) / span).clamp(0.0, 1.0)
        } else {
            let scale = low.abs().max(high.abs());
            ((value / scale - low / scale) / (high / scale - low / scale)).clamp(0.0, 1.0)
        }
    } else {
        0.5
    }
}

fn transfer_channel(linear: f64, display: RgbDisplay) -> u8 {
    let encoded = match display.transfer {
        RgbTransfer::Srgb => srgb_encode(linear),
        RgbTransfer::Linear => linear,
        RgbTransfer::Gamma => linear.powf(1.0 / display.gamma),
    };
    (encoded.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn srgb_encode(linear: f64) -> f64 {
    let linear = linear.clamp(0.0, 1.0);
    if linear <= 0.0031308 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::RgbStretch;

    fn display(stretch: RgbStretch, transfer: RgbTransfer) -> RgbDisplay {
        RgbDisplay {
            stretch,
            lower_percentile: 0.0,
            upper_percentile: 100.0,
            fixed_lower: 0.0,
            fixed_upper: 1.0,
            transfer,
            gamma: 1.0,
        }
    }

    #[test]
    fn rgb_display_stretch_modes_and_transfers_use_joint_valid_samples() {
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
        let per_channel = display(RgbStretch::PerChannelPercentile, RgbTransfer::Linear);
        let pixels = render_rgb(&samples, per_channel, [1.0, 0.0, 1.0, 1.0], &|| false).unwrap();
        assert_eq!(
            pixels,
            [0, 128, 255, 255, 128, 128, 128, 255, 255, 128, 0, 255, 255, 0, 255, 255]
        );
        let gamma = RgbDisplay {
            transfer: RgbTransfer::Gamma,
            gamma: 2.0,
            ..per_channel
        };
        let pixels = render_rgb(&samples, gamma, [0.0; 4], &|| false).unwrap();
        assert_eq!(pixels[4], 180);
        assert_eq!(samples.values, original);
        assert!(render_rgb(
            &samples,
            RgbDisplay {
                lower_percentile: 98.0,
                upper_percentile: 2.0,
                ..per_channel
            },
            [0.0; 4],
            &|| false
        )
        .is_err());
        assert!(render_rgb(
            &samples,
            RgbDisplay {
                fixed_lower: 1.0,
                fixed_upper: 0.0,
                ..per_channel
            },
            [0.0; 4],
            &|| false
        )
        .is_err());
        assert!(render_rgb(&samples, per_channel, [0.0; 4], &|| true).is_err());
    }

    #[test]
    fn rgb_srgb_transfer_matches_iec_61966_2_1() {
        assert_eq!(srgb_encode(0.0), 0.0);
        assert!((srgb_encode(1.0) - 1.0).abs() < 1e-12);
        assert!((srgb_encode(0.0031308) - 0.040_449_936).abs() < 1e-6);
        assert!((srgb_encode(0.5) - 0.735_356_983_052_449_5).abs() < 1e-9);
        let samples = RgbSamples {
            bounds: [0, 1, 0, 2],
            grid: [1, 2],
            values: vec![[0.0; 3], [0.5; 3]],
            missing: vec![false, false],
        };
        let srgb = display(RgbStretch::Fixed, RgbTransfer::Srgb);
        let pixels = render_rgb(&samples, srgb, [0.0; 4], &|| false).unwrap();
        assert_eq!(&pixels[..8], &[0, 0, 0, 255, 188, 188, 188, 255]);
        let linear = display(RgbStretch::Fixed, RgbTransfer::Linear);
        let pixels = render_rgb(&samples, linear, [0.0; 4], &|| false).unwrap();
        assert_eq!(&pixels[..8], &[0, 0, 0, 255, 128, 128, 128, 255]);
    }

    #[test]
    fn rgb_shared_percentile_uses_common_limits_and_fixed_range_clamps() {
        let samples = RgbSamples {
            bounds: [0, 1, 0, 2],
            grid: [1, 2],
            values: vec![[0.1, 0.2, 0.3], [0.2, 0.4, 0.6]],
            missing: vec![false, false],
        };
        let shared = display(RgbStretch::SharedPercentile, RgbTransfer::Linear);
        let pixels = render_rgb(&samples, shared, [0.0; 4], &|| false).unwrap();
        assert_eq!(pixels, [0, 51, 102, 255, 51, 153, 255, 255]);
        let per_channel = display(RgbStretch::PerChannelPercentile, RgbTransfer::Linear);
        let pixels = render_rgb(&samples, per_channel, [0.0; 4], &|| false).unwrap();
        assert_eq!(pixels, [0, 0, 0, 255, 255, 255, 255, 255]);
        let over_range = RgbSamples {
            bounds: [0, 1, 0, 2],
            grid: [1, 2],
            values: vec![[0.0, 0.5, 2.0], [-1.0, 0.5, 1.0]],
            missing: vec![false, false],
        };
        let fixed = display(RgbStretch::Fixed, RgbTransfer::Linear);
        let pixels = render_rgb(&over_range, fixed, [0.0; 4], &|| false).unwrap();
        assert_eq!(pixels, [0, 128, 255, 255, 0, 128, 255, 255]);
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
        let mut middle = display(RgbStretch::PerChannelPercentile, RgbTransfer::Linear);
        middle.lower_percentile = 25.0;
        middle.upper_percentile = 75.0;
        let pixels = render_rgb(&samples, middle, [0.0; 4], &|| false).unwrap();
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
        let full = display(RgbStretch::PerChannelPercentile, RgbTransfer::Linear);
        let pixels = render_rgb(&extremes, full, [0.0; 4], &|| false).unwrap();
        assert_eq!([pixels[0], pixels[4], pixels[8]], [0, 128, 255]);
    }

    #[test]
    fn rgb_interpolated_percentiles_keep_finite_extremes_and_display_contrast() {
        let samples = RgbSamples {
            bounds: [0, 1, 0, 2],
            grid: [1, 2],
            values: vec![[-f64::MAX; 3], [f64::MAX; 3]],
            missing: vec![false; 2],
        };
        // Two samples force both default percentiles to interpolate across
        // endpoints whose difference overflows. Also exercise a shared range
        // whose middle percentiles interpolate across that same gap.
        for (stretch, lower, upper) in [
            (RgbStretch::PerChannelPercentile, 2.0, 98.0),
            (RgbStretch::SharedPercentile, 45.0, 55.0),
        ] {
            let display = RgbDisplay {
                lower_percentile: lower,
                upper_percentile: upper,
                ..display(stretch, RgbTransfer::Linear)
            };
            let limits = rgb_channel_limits(&samples, display, &|| false).unwrap();
            for (low, high) in limits {
                assert!(low.is_finite() && high.is_finite());
                assert!(low < 0.0 && high > 0.0);
            }
            let pixels = render_rgb(&samples, display, [0.0; 4], &|| false).unwrap();
            assert_eq!(pixels, [0, 0, 0, 255, 255, 255, 255, 255]);
        }
    }

    #[test]
    fn rgb_overview_limits_stay_stable_for_zoomed_subsets() {
        let display = RgbDisplay {
            stretch: RgbStretch::SharedPercentile,
            lower_percentile: 2.0,
            upper_percentile: 98.0,
            fixed_lower: 0.0,
            fixed_upper: 1.0,
            transfer: RgbTransfer::Linear,
            gamma: 1.0,
        };
        let mut values = (0..40)
            .map(|index| [index as f64 / 100.0; 3])
            .collect::<Vec<_>>();
        values.extend(std::iter::repeat([1.0; 3]).take(10));
        let overview = RgbSamples {
            bounds: [0, 1, 0, values.len()],
            grid: [1, values.len()],
            values,
            missing: vec![false; 50],
        };
        let limits = rgb_channel_limits(&overview, display, &|| false).unwrap();
        let full = render_rgb_with_limits(&overview, display, limits, [0.0; 4], &|| false).unwrap();
        let dark = RgbSamples {
            bounds: [0, 1, 0, 40],
            grid: [1, 40],
            values: overview.values[..40].to_vec(),
            missing: vec![false; 40],
        };
        let zoomed = render_rgb_with_limits(&dark, display, limits, [0.0; 4], &|| false).unwrap();
        assert_eq!(&zoomed[..160], &full[..160]);
        let recomputed = render_rgb(&dark, display, [0.0; 4], &|| false).unwrap();
        assert_ne!(
            zoomed, recomputed,
            "the test must distinguish stable overview limits from zoomed-subset limits"
        );
    }
}
