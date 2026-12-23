//! GUI-independent two-dataset comparison requests and calculations.
use super::*;
use h5jive_data::{percentile, ValueEncoding};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ValueComparisonOperation {
    #[default]
    Difference,
    Ratio,
}

impl ValueComparisonOperation {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Difference => "Left - Right",
            Self::Ratio => "Left ÷ Right",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValueComparisonRequest {
    pub(crate) left: DatasetChoice,
    pub(crate) right: DatasetChoice,
    pub(crate) slice: TableSlice,
    pub(crate) operation: ValueComparisonOperation,
    pub(crate) grid: [usize; 2],
    pub(crate) encoding: ValueEncoding,
}

pub(crate) struct PreparedValueComparison {
    pub(crate) values: Vec<f64>,
    pub(crate) left_values: Vec<f64>,
    pub(crate) right_values: Vec<f64>,
    pub(crate) plotted: Vec<f64>,
    pub(crate) specials: Vec<Option<SpecialValue>>,
    pub(crate) finite_counts: [usize; 3],
    pub(crate) special_counts: [usize; 4],
    pub(crate) ranges: ColorRanges,
    pub(crate) quantiles: QuantileRanges,
    pub(crate) invalid: usize,
}

pub(crate) fn count_specials(specials: &[Option<SpecialValue>]) -> [usize; 4] {
    let mut counts = [0; 4];
    for special in specials.iter().flatten() {
        let index = match special {
            SpecialValue::Nan => 0,
            SpecialValue::Fill => 1,
            SpecialValue::PositiveInf => 2,
            SpecialValue::NegativeInf => 3,
        };
        counts[index] += 1;
    }
    counts
}

fn count_finite(values: &[f64], specials: &[Option<SpecialValue>]) -> [usize; 3] {
    let mut counts = [0; 3];
    for (&value, special) in values.iter().zip(specials) {
        if special.is_none() {
            counts[if value > 0.0 {
                0
            } else if value == 0.0 {
                1
            } else {
                2
            }] += 1;
        }
    }
    counts
}

pub(crate) fn compare_cell(
    left: f64,
    right: f64,
    left_fill: Option<f64>,
    right_fill: Option<f64>,
    operation: ValueComparisonOperation,
) -> f64 {
    if finite_value(left, left_fill).is_none() || finite_value(right, right_fill).is_none() {
        return f64::NAN;
    }
    let result = match operation {
        ValueComparisonOperation::Difference => left - right,
        ValueComparisonOperation::Ratio if right != 0.0 => left / right,
        ValueComparisonOperation::Ratio => return f64::NAN,
    };
    if result.is_finite() {
        result
    } else {
        f64::NAN
    }
}

pub(crate) fn comparison_special(
    left: f64,
    right: f64,
    left_fill: Option<f64>,
    right_fill: Option<f64>,
    operation: ValueComparisonOperation,
) -> Option<SpecialValue> {
    let left_special = SpecialValue::from_value(left, left_fill);
    let right_special = SpecialValue::from_value(right, right_fill);
    if left_special == Some(SpecialValue::Fill) || right_special == Some(SpecialValue::Fill) {
        return Some(SpecialValue::Fill);
    }
    if left.is_nan() || right.is_nan() {
        return Some(SpecialValue::Nan);
    }
    if left.is_infinite() && right.is_infinite() {
        return Some(SpecialValue::Nan);
    }
    if let Some(special) = left_special.or(right_special) {
        return Some(special);
    }
    let result = match operation {
        ValueComparisonOperation::Difference => left - right,
        ValueComparisonOperation::Ratio if right != 0.0 => left / right,
        ValueComparisonOperation::Ratio => return Some(SpecialValue::Nan),
    };
    SpecialValue::from_value(result, None)
}

pub(crate) fn comparison_grid(shape: &[usize], slice: &TableSlice, max_cells: usize) -> [usize; 2] {
    let mut grid = [slice.rows(shape).min(512), slice.columns(shape).min(512)];
    if grid[0].saturating_mul(grid[1]) > max_cells {
        let scale = (max_cells as f64 / grid[0] as f64 / grid[1] as f64).sqrt();
        grid[0] = ((grid[0] as f64 * scale).floor() as usize).max(1);
        grid[1] = ((grid[1] as f64 * scale).floor() as usize).max(1);
    }
    grid
}

pub(crate) fn comparison_quantile_ranges(
    values: &[f64],
    specials: &[Option<SpecialValue>],
) -> QuantileRanges {
    let mut finite = values
        .iter()
        .zip(specials)
        .filter_map(|(&value, &special)| (special.is_none() && value.is_finite()).then_some(value))
        .collect::<Vec<_>>();
    if finite.is_empty() {
        return QuantileRanges::default();
    }
    finite.sort_by(f64::total_cmp);
    QuantileRanges {
        quartiles: Some((percentile(&finite, 0.25), percentile(&finite, 0.75))),
        percentiles: Some((percentile(&finite, 0.02), percentile(&finite, 0.98))),
    }
}

pub(crate) fn comparison_auto_range(
    preview: &PreparedValueComparison,
    operation: ValueComparisonOperation,
    logarithmic: bool,
) -> Option<(f64, f64)> {
    if logarithmic {
        preview.ranges.select(true)
    } else if operation == ValueComparisonOperation::Difference {
        let (min, max) = preview.ranges.select(false)?;
        let magnitude = min.abs().max(max.abs());
        let magnitude = if magnitude == 0.0 { 1.0 } else { magnitude };
        Some((-magnitude, magnitude))
    } else {
        preview.ranges.select(false)
    }
}

pub(crate) fn prepare_value_comparison(
    left: &File,
    right: &File,
    request: &ValueComparisonRequest,
    cancelled: &dyn Fn() -> bool,
) -> Result<PreparedValueComparison, String> {
    if cancelled() {
        return Err("Comparison cancelled".into());
    }
    let left_info = left
        .dataset_info(&request.left.path)
        .map_err(|error| error.to_string())?;
    let right_info = right
        .dataset_info(&request.right.path)
        .map_err(|error| error.to_string())?;
    if !left_info.numeric
        || !right_info.numeric
        || left_info.shape != right_info.shape
        || left_info.shape != request.left.shape
    {
        return Err("The selected datasets must be numeric and have identical shapes".into());
    }
    let bounds = [
        0,
        request.slice.rows(&left_info.shape),
        0,
        request.slice.columns(&left_info.shape),
    ];
    let left_image = load_heatmap_overview_with_cancel(
        left,
        &request.left.path,
        &left_info.shape,
        &request.slice,
        bounds,
        request.grid,
        request.encoding,
        cancelled,
    )?;
    let right_image = load_heatmap_overview_with_cancel(
        right,
        &request.right.path,
        &right_info.shape,
        &request.slice,
        bounds,
        request.grid,
        request.encoding,
        cancelled,
    )?;
    let values = left_image
        .values
        .iter()
        .zip(&right_image.values)
        .map(|(&left, &right)| {
            compare_cell(
                left,
                right,
                left_image.fill_value,
                right_image.fill_value,
                request.operation,
            )
        })
        .collect::<Vec<_>>();
    let specials = left_image
        .values
        .iter()
        .zip(&right_image.values)
        .map(|(&left, &right)| {
            comparison_special(
                left,
                right,
                left_image.fill_value,
                right_image.fill_value,
                request.operation,
            )
        })
        .collect::<Vec<_>>();
    let mut ranges = ColorRanges::default();
    for (&value, special) in values.iter().zip(&specials) {
        if special.is_none() {
            ranges.add_finite(value);
        }
    }
    let quantiles = comparison_quantile_ranges(&values, &specials);
    let replacement = ranges.select(false).map_or(0.0, |(min, _)| min);
    let mut plotted = Vec::with_capacity(values.len());
    for row in (0..request.grid[0]).rev() {
        for column in 0..request.grid[1] {
            let value = values[row * request.grid[1] + column];
            plotted.push(if value.is_finite() {
                value
            } else {
                replacement
            });
        }
    }
    let special_counts = count_specials(&specials);
    let finite_counts = count_finite(&values, &specials);
    let invalid = special_counts.iter().sum();
    if cancelled() {
        return Err("Comparison cancelled".into());
    }
    Ok(PreparedValueComparison {
        values,
        left_values: left_image.values,
        right_values: right_image.values,
        plotted,
        specials,
        finite_counts,
        special_counts,
        ranges,
        quantiles,
        invalid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_cells_preserve_masks_and_fill_collisions() {
        assert_eq!(
            compare_cell(8.0, 2.0, None, None, ValueComparisonOperation::Difference),
            6.0
        );
        assert_eq!(
            compare_cell(8.0, 2.0, None, None, ValueComparisonOperation::Ratio),
            4.0
        );
        assert!(compare_cell(8.0, 0.0, None, None, ValueComparisonOperation::Ratio).is_nan());
        assert!(compare_cell(
            -999.0,
            2.0,
            Some(-999.0),
            None,
            ValueComparisonOperation::Difference
        )
        .is_nan());
        assert_eq!(
            comparison_special(
                -999.0,
                2.0,
                Some(-999.0),
                None,
                ValueComparisonOperation::Difference
            ),
            Some(SpecialValue::Fill)
        );
        assert_eq!(
            comparison_special(
                f64::NAN,
                2.0,
                None,
                None,
                ValueComparisonOperation::Difference
            ),
            Some(SpecialValue::Nan)
        );
        assert_eq!(
            comparison_special(
                f64::INFINITY,
                2.0,
                None,
                None,
                ValueComparisonOperation::Difference
            ),
            Some(SpecialValue::PositiveInf)
        );
        assert_eq!(
            comparison_special(2.0, 0.0, None, None, ValueComparisonOperation::Ratio),
            Some(SpecialValue::Nan)
        );
    }

    #[test]
    fn comparison_quantiles_and_symmetric_difference_range_are_stable() {
        let first = comparison_quantile_ranges(&[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, -10.0], &[None; 7]);
        assert_eq!(first.quartiles, Some((0.5, 3.5)));
        assert!((first.percentiles.unwrap().0 - -8.8).abs() < 1e-10);
        assert!((first.percentiles.unwrap().1 - 4.88).abs() < 1e-10);
        let mut ranges = ColorRanges::default();
        for value in [-3.0, 1.5] {
            ranges.add_finite(value);
        }
        let prepared = PreparedValueComparison {
            values: Vec::new(),
            left_values: Vec::new(),
            right_values: Vec::new(),
            plotted: Vec::new(),
            specials: Vec::new(),
            finite_counts: [0; 3],
            special_counts: [0; 4],
            ranges,
            quantiles: first,
            invalid: 0,
        };
        assert_eq!(
            comparison_auto_range(&prepared, ValueComparisonOperation::Difference, false),
            Some((-3.0, 3.0))
        );
        assert_eq!(
            comparison_auto_range(&prepared, ValueComparisonOperation::Ratio, false),
            Some((-3.0, 1.5))
        );
        assert_eq!(
            comparison_auto_range(&prepared, ValueComparisonOperation::Difference, true),
            Some((1.5, 1.5))
        );
        let mut nonpositive = ranges;
        nonpositive.logarithmic = None;
        let prepared = PreparedValueComparison {
            values: Vec::new(),
            left_values: Vec::new(),
            right_values: Vec::new(),
            plotted: Vec::new(),
            specials: Vec::new(),
            finite_counts: [0; 3],
            special_counts: [0; 4],
            ranges: nonpositive,
            quantiles: first,
            invalid: 0,
        };
        assert_eq!(
            comparison_auto_range(&prepared, ValueComparisonOperation::Difference, true),
            None
        );
    }
}
