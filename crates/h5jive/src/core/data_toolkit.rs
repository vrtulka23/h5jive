//! Shared dataset selection, value classification, formatting, and coordinate routines.
use super::*;

pub(crate) fn pinned_indices(shape: &[usize], default: PinnedDefault) -> Vec<usize> {
    shape.iter().map(|&length| default.index(length)).collect()
}

/// Build a hyperslab from fixed indexes and overrides for its varying axes.
pub(crate) fn region_from_pins(
    pinned: &[usize],
    varying: &[(usize, usize, usize)],
) -> (Vec<usize>, Vec<usize>) {
    let mut start = pinned.to_vec();
    let mut count = vec![1; pinned.len()];
    for &(axis, first, length) in varying {
        start[axis] = first;
        count[axis] = length;
    }
    (start, count)
}

pub(crate) fn axis_ticks(length: usize, maximum: usize) -> Vec<usize> {
    let count = length.min(maximum.max(1));
    if count == 1 {
        return vec![0];
    }
    (0..count)
        .map(|position| ((position as u128 * (length - 1) as u128) / (count - 1) as u128) as usize)
        .collect()
}

pub(crate) fn axis_center(index: usize, length: usize) -> f32 {
    ((index as f64 + 0.5) / length as f64 - 0.5) as f32
}

/// True when the coordinate attached to an axis decreases along its source order.
///
/// Plots show coordinate values increasing rightward and upward. A descending
/// coordinate therefore needs its plot axis inverted so the first source cell
/// is drawn at the far side instead of the near side.
pub(crate) fn coordinate_is_descending(axis: Option<&CoordinateAxis>) -> bool {
    axis.is_some_and(|axis| {
        axis.variable.is_some()
            && matches!(
                (axis.first, axis.last),
                (Some(first), Some(last)) if last < first
            )
    })
}

pub(crate) fn axis_option_labels(names: &[String], shape: &[usize]) -> Vec<String> {
    shape
        .iter()
        .enumerate()
        .map(|(axis, length)| format!("{} ({length})", axis_name(names, axis)))
        .collect()
}

pub(crate) fn open_dataset_reader(path: &std::path::Path) -> Result<File, String> {
    File::open_with_options(
        path,
        OpenOptions {
            products: Default::default(),
            spectral: None,
            max_depth: 1,
            max_objects: 1,
        },
    )
    .map_err(|err| err.to_string())
}

fn trim_decimal(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}
pub(crate) fn format_value(value: f64, decimals: usize) -> String {
    if value.is_nan() {
        "NaN".into()
    } else if value == f64::INFINITY {
        "+Inf".into()
    } else if value == f64::NEG_INFINITY {
        "-Inf".into()
    } else if value == 0.0 {
        "0".into()
    } else if (0.001..=1000.0).contains(&value.abs()) {
        trim_decimal(&format!("{value:.decimals$}")).to_owned()
    } else {
        let scientific = format!("{value:.decimals$e}");
        let (mantissa, exponent) = scientific.split_once('e').unwrap();
        format!("{}e{exponent}", trim_decimal(mantissa))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpecialValue {
    Fill,
    Nan,
    PositiveInf,
    NegativeInf,
}
impl SpecialValue {
    pub(crate) fn from_region(region: &h5jive_data::Region, index: usize) -> Option<Self> {
        Self::from_value(region.data[index], None)
            .or_else(|| region.is_missing(index).then_some(Self::Fill))
    }
    pub(crate) fn from_value(value: f64, fill: Option<f64>) -> Option<Self> {
        if fill == Some(value) {
            Some(Self::Fill)
        } else if value.is_nan() {
            Some(Self::Nan)
        } else if value == f64::INFINITY {
            Some(Self::PositiveInf)
        } else if value == f64::NEG_INFINITY {
            Some(Self::NegativeInf)
        } else {
            None
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Fill => "Fill",
            Self::Nan => "NaN",
            Self::PositiveInf => "+Inf",
            Self::NegativeInf => "-Inf",
        }
    }
}
pub(crate) fn tick_coordinate<'a>(index: usize, label: &'a str) -> Option<&'a str> {
    label.strip_prefix(&format!("{index} ("))?.strip_suffix(')')
}
pub(crate) fn axis_name(names: &[String], axis: usize) -> String {
    names
        .get(axis)
        .filter(|name| !name.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| format!("Dimension {axis}"))
}
pub(crate) fn format_stat(value: Option<f64>, decimals: usize) -> String {
    value
        .map(|number| format_value(number, decimals))
        .unwrap_or_else(|| "-".into())
}
pub(crate) fn format_attribute_value(attribute: &AttributeValue, decimals: usize) -> String {
    let Some(values) = &attribute.float_values else {
        return attribute.value.clone();
    };
    if values.len() == 1 {
        format_value(values[0], decimals)
    } else {
        let shown = values
            .iter()
            .take(64)
            .map(|&value| format_value(value, decimals))
            .collect::<Vec<_>>()
            .join(", ");
        format!("[{shown}{}]", if values.len() > 64 { ", ..." } else { "" })
    }
}
pub(crate) fn human_bytes(bytes: u128, decimals: usize) -> String {
    let units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < units.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{} {}", format_value(value, decimals), units[unit])
    }
}

/// A value is usable for numeric ranges and profiles when it is finite and not fill.
pub(crate) fn finite_value(value: f64, fill: Option<f64>) -> Option<f64> {
    SpecialValue::from_value(value, fill)
        .is_none()
        .then_some(value)
}

#[cfg(test)]
pub(crate) fn extend_finite_range(
    range: &mut Option<(f64, f64)>,
    values: &[f64],
    fill: Option<f64>,
) {
    for &value in values {
        let Some(value) = finite_value(value, fill) else {
            continue;
        };
        *range = Some(match *range {
            Some((min, max)) => (min.min(value), max.max(value)),
            None => (value, value),
        });
    }
}

/// Finite and positive ranges collected together while a dataset is scanned.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ColorRanges {
    pub(crate) linear: Option<(f64, f64)>,
    pub(crate) logarithmic: Option<(f64, f64)>,
}

impl ColorRanges {
    #[cfg(test)]
    pub(crate) fn add(&mut self, value: f64, fill: Option<f64>) {
        let Some(value) = finite_value(value, fill) else {
            return;
        };
        self.add_finite(value);
    }

    pub(crate) fn add_finite(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        self.linear = Some(match self.linear {
            Some((min, max)) => (min.min(value), max.max(value)),
            None => (value, value),
        });
        if value > 0.0 {
            self.logarithmic = Some(match self.logarithmic {
                Some((min, max)) => (min.min(value), max.max(value)),
                None => (value, value),
            });
        }
    }

    pub(crate) fn select(self, logarithmic: bool) -> Option<(f64, f64)> {
        sanitize_color_range(
            if logarithmic {
                self.logarithmic
            } else {
                self.linear
            },
            logarithmic,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct QuantileRanges {
    pub(crate) quartiles: Option<(f64, f64)>,
    pub(crate) percentiles: Option<(f64, f64)>,
}

/// Reject nonfinite endpoints and, for logarithmic scales, nonpositive endpoints.
///
/// Colorbars must never print `NaN` or `Inf` as limits. Reversed finite ranges are
/// normalized so every renderer receives an ordered pair. Equal finite endpoints
/// are preserved as a constant range.
pub(crate) fn sanitize_color_range(
    range: Option<(f64, f64)>,
    logarithmic: bool,
) -> Option<(f64, f64)> {
    let (first, second) = range?;
    if !first.is_finite() || !second.is_finite() {
        return None;
    }
    let (min, max) = if first <= second {
        (first, second)
    } else {
        (second, first)
    };
    if logarithmic && min <= 0.0 {
        None
    } else {
        Some((min, max))
    }
}

/// Build a non-degenerate presentation range centered on a finite constant value.
///
/// Linear ranges receive a symmetric value margin; logarithmic ranges receive
/// geometric half/double bounds. This is used only to normalize plot scales and
/// seed the custom-limit editor, never to change source data or statistics.
pub(crate) fn centered_constant_color_range(value: f64, logarithmic: bool) -> Option<(f64, f64)> {
    if !value.is_finite() {
        return None;
    }
    if logarithmic {
        if value <= 0.0 {
            return None;
        }
        let min = value * 0.5;
        let max = value * 2.0;
        (min.is_finite() && max.is_finite() && min > 0.0 && max > min).then_some((min, max))
    } else {
        let margin = if value == 0.0 {
            1.0
        } else {
            (value.abs() * 0.05).max(f64::MIN_POSITIVE)
        };
        let min = value - margin;
        let max = value + margin;
        (min.is_finite() && max.is_finite() && max > min).then_some((min, max))
    }
}

/// Parse exact Vmin/Vmax text entered in the colorbar limit editor.
///
/// Rejects unparseable or nonfinite numbers, equal or reversed limits, and
/// nonpositive limits on logarithmic scales. Unlike [`sanitize_color_range`],
/// reversed input is an error rather than being silently swapped.
pub(crate) fn parse_fixed_color_limits(
    vmin: &str,
    vmax: &str,
    logarithmic: bool,
) -> Result<(f64, f64), &'static str> {
    let min = vmin
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter finite numbers.")?;
    let max = vmax
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter finite numbers.")?;
    if !min.is_finite() || !max.is_finite() {
        return Err("Enter finite numbers.");
    }
    if min >= max {
        return Err("Vmin must be below Vmax.");
    }
    if logarithmic && min <= 0.0 {
        return Err("Log limits must be positive.");
    }
    Ok((min, max))
}

/// Map a data value to the 0..1 colorbar fraction used by every continuous view.
pub(crate) fn color_fraction(value: f64, range: Option<(f64, f64)>, logarithmic: bool) -> f32 {
    let Some((min, max)) = sanitize_color_range(range, logarithmic) else {
        return 0.5;
    };
    if logarithmic {
        if value <= 0.0 || !value.is_finite() {
            return 0.0;
        }
        let min = min.max(f64::MIN_POSITIVE);
        if max <= min {
            return 0.5;
        }
        let floor = min.ln();
        let span = max.ln() - floor;
        ((value.ln() - floor) / span).clamp(0.0, 1.0) as f32
    } else {
        if !value.is_finite() {
            return 0.5;
        }
        if max <= min {
            return 0.5;
        }
        ((value - min) / (max - min)).clamp(0.0, 1.0) as f32
    }
}

/// Interpolate a value at a colorbar fraction, using geometric spacing for logs.
pub(crate) fn color_value_at_fraction(
    fraction: f64,
    range: Option<(f64, f64)>,
    logarithmic: bool,
) -> Option<f64> {
    let (min, max) = sanitize_color_range(range, logarithmic)?;
    let fraction = fraction.clamp(0.0, 1.0);
    if logarithmic {
        let min = min.max(f64::MIN_POSITIVE);
        Some((min.ln() + (max.ln() - min.ln()) * fraction).exp())
    } else {
        Some(min + (max - min) * fraction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_hyperslab_overrides_only_varying_axes() {
        let (start, count) = region_from_pins(&[2, 3, 4, 5], &[(1, 7, 8), (3, 9, 10)]);
        assert_eq!(start, [2, 7, 4, 9]);
        assert_eq!(count, [1, 8, 1, 10]);
    }

    #[test]
    fn index_positions_are_at_voxel_centers() {
        assert!((axis_center(0, 10) + 0.45).abs() < 1e-6);
        assert!((axis_center(9, 10) - 0.45).abs() < 1e-6);
    }

    #[test]
    fn descending_coordinates_invert_only_when_a_variable_exists() {
        let descending = CoordinateAxis {
            name: "lat".into(),
            length: 3,
            variable: Some("/lat".into()),
            units: Some("degrees_north".into()),
            first: Some(49.4),
            last: Some(25.0),
        };
        let ascending = CoordinateAxis {
            first: Some(25.0),
            last: Some(49.4),
            ..descending.clone()
        };
        let dimensionless = CoordinateAxis {
            variable: None,
            first: Some(49.4),
            last: Some(25.0),
            ..descending.clone()
        };
        assert!(coordinate_is_descending(Some(&descending)));
        assert!(!coordinate_is_descending(Some(&ascending)));
        assert!(!coordinate_is_descending(Some(&dimensionless)));
        assert!(!coordinate_is_descending(None));
    }

    #[test]
    fn color_ranges_keep_finite_and_positive_limits_separate() {
        let mut ranges = ColorRanges::default();
        for value in [-4.0, 0.0, 0.25, f64::NAN, f64::INFINITY, 8.0] {
            ranges.add(value, None);
        }
        assert_eq!(ranges.linear, Some((-4.0, 8.0)));
        assert_eq!(ranges.logarithmic, Some((0.25, 8.0)));
        assert_eq!(ranges.select(false), Some((-4.0, 8.0)));
        assert_eq!(ranges.select(true), Some((0.25, 8.0)));
    }

    #[test]
    fn color_ranges_ignore_fill_values_and_nonpositive_log_data() {
        let mut ranges = ColorRanges::default();
        for value in [-2.0, 0.0, 4.0, 4.0] {
            ranges.add(value, Some(4.0));
        }
        assert_eq!(ranges.linear, Some((-2.0, 0.0)));
        assert_eq!(ranges.logarithmic, None);
    }

    #[test]
    fn color_range_sanitizing_rejects_nonfinite_and_nonpositive_log_endpoints() {
        assert_eq!(sanitize_color_range(Some((f64::NAN, 1.0)), false), None);
        assert_eq!(
            sanitize_color_range(Some((1.0, f64::INFINITY)), false),
            None
        );
        assert_eq!(
            sanitize_color_range(Some((f64::NEG_INFINITY, f64::INFINITY)), false),
            None
        );
        assert_eq!(
            sanitize_color_range(Some((-10.0, 20.0)), false),
            Some((-10.0, 20.0))
        );
        assert_eq!(sanitize_color_range(Some((-10.0, 20.0)), true), None);
        assert_eq!(
            sanitize_color_range(Some((20.0, 1.0)), true),
            Some((1.0, 20.0))
        );
        assert_eq!(
            sanitize_color_range(Some((7.0, 7.0)), false),
            Some((7.0, 7.0))
        );
        assert_eq!(
            sanitize_color_range(Some((7.0, 7.0)), true),
            Some((7.0, 7.0))
        );
    }

    #[test]
    fn constant_color_range_maps_to_midpoint_and_seeds_centered_editor() {
        let mut ranges = ColorRanges::default();
        ranges.add(1.0, None);
        assert_eq!(ranges.linear, Some((1.0, 1.0)));
        assert_eq!(ranges.logarithmic, Some((1.0, 1.0)));
        assert_eq!(ranges.select(false), Some((1.0, 1.0)));
        assert_eq!(ranges.select(true), Some((1.0, 1.0)));

        let mut zeros = ColorRanges::default();
        zeros.add(0.0, None);
        assert_eq!(zeros.select(false), Some((0.0, 0.0)));
        assert_eq!(zeros.select(true), None);

        assert_eq!(color_fraction(1.0, Some((1.0, 1.0)), false), 0.5);
        assert_eq!(color_fraction(1.0, Some((1.0, 1.0)), true), 0.5);
        assert_eq!(
            color_value_at_fraction(0.25, Some((2.5, 2.5)), false),
            Some(2.5)
        );
        assert_eq!(
            color_value_at_fraction(0.75, Some((2.5, 2.5)), true),
            Some(2.5)
        );

        assert_eq!(centered_constant_color_range(0.0, false), Some((-1.0, 1.0)));
        assert_eq!(
            centered_constant_color_range(100.0, false),
            Some((95.0, 105.0))
        );
        assert_eq!(centered_constant_color_range(10.0, true), Some((5.0, 20.0)));
        assert_eq!(centered_constant_color_range(0.0, true), None);
        assert_eq!(centered_constant_color_range(f64::NAN, false), None);
    }

    #[test]
    fn exact_color_limit_text_accepts_ordered_finite_numbers() {
        assert_eq!(
            parse_fixed_color_limits(" -2.5 ", " 1e3 ", false),
            Ok((-2.5, 1000.0))
        );
        assert_eq!(
            parse_fixed_color_limits("1e-6", "2.5E-6", true),
            Ok((1e-6, 2.5e-6))
        );
    }

    #[test]
    fn exact_color_limit_text_rejects_invalid_or_reversed_limits() {
        assert_eq!(
            parse_fixed_color_limits("abc", "1", false),
            Err("Enter finite numbers.")
        );
        assert_eq!(
            parse_fixed_color_limits("", "1", false),
            Err("Enter finite numbers.")
        );
        assert_eq!(
            parse_fixed_color_limits("NaN", "1", false),
            Err("Enter finite numbers.")
        );
        assert_eq!(
            parse_fixed_color_limits("0", "inf", false),
            Err("Enter finite numbers.")
        );
        assert_eq!(
            parse_fixed_color_limits("2", "2", false),
            Err("Vmin must be below Vmax.")
        );
        assert_eq!(
            parse_fixed_color_limits("3", "2", false),
            Err("Vmin must be below Vmax.")
        );
        assert_eq!(
            parse_fixed_color_limits("0", "1", true),
            Err("Log limits must be positive.")
        );
        assert_eq!(
            parse_fixed_color_limits("-1", "1", true),
            Err("Log limits must be positive.")
        );
    }

    #[test]
    fn color_fraction_maps_linear_and_logarithmic_ranges() {
        assert!((color_fraction(0.0, Some((-1.0, 1.0)), false) - 0.5).abs() < 1e-6);
        assert!((color_fraction(10.0, Some((1.0, 100.0)), true) - 0.5).abs() < 1e-6);
        assert_eq!(color_fraction(0.0, Some((1.0, 100.0)), true), 0.0);
        assert_eq!(color_fraction(10.0, None, true), 0.5);
        assert!(
            (color_value_at_fraction(0.5, Some((1.0, 100.0)), true).unwrap() - 10.0).abs() < 1e-6
        );
    }
}
