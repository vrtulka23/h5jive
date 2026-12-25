//! GUI-independent two-dataset comparison requests and calculations.
use super::*;
pub(crate) use h5jive_data::ComparisonMode;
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
    pub(crate) mode: ComparisonMode,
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

/// Arithmetic consumes authoritative stored-space classifications, never sentinels.
#[cfg(test)]
pub(crate) fn compare_cell(
    left: f64,
    right: f64,
    left_special: Option<SpecialValue>,
    right_special: Option<SpecialValue>,
    operation: ValueComparisonOperation,
) -> f64 {
    if comparison_special(left, right, left_special, right_special, operation).is_some() {
        f64::NAN
    } else {
        comparison_arithmetic(left, right, operation)
    }
}

fn comparison_arithmetic(left: f64, right: f64, operation: ValueComparisonOperation) -> f64 {
    match operation {
        ValueComparisonOperation::Difference => left - right,
        ValueComparisonOperation::Ratio if right != 0.0 => left / right,
        ValueComparisonOperation::Ratio => f64::NAN,
    }
}

pub(crate) fn comparison_special(
    left: f64,
    right: f64,
    left_special: Option<SpecialValue>,
    right_special: Option<SpecialValue>,
    operation: ValueComparisonOperation,
) -> Option<SpecialValue> {
    if left_special == Some(SpecialValue::Fill) || right_special == Some(SpecialValue::Fill) {
        return Some(SpecialValue::Fill);
    }
    let result = comparison_arithmetic(left, right, operation);
    let special = SpecialValue::from_value(result, None);
    // Nonfinite observations cannot become valid finite results (e.g. 2 / inf).
    // For nonfinite results, classify the actual arithmetic so signs are correct.
    if left_special.is_some() || right_special.is_some() || !left.is_finite() || !right.is_finite()
    {
        special.or(Some(SpecialValue::Nan))
    } else {
        special
    }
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
    if request.mode == ComparisonMode::Physical {
        if request.encoding != ValueEncoding::Physical {
            return Err("Physical comparison requires physical value encoding; select index comparison for stored arithmetic".into());
        }
        h5jive_data::validate_physical_comparison(
            left,
            &request.left.path,
            right,
            &request.right.path,
            request.operation == ValueComparisonOperation::Ratio,
            cancelled,
        )?;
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
    let mut values = Vec::with_capacity(left_image.values.len());
    let mut specials = Vec::with_capacity(left_image.values.len());
    for (((&left, &right), &left_special), &right_special) in left_image
        .values
        .iter()
        .zip(&right_image.values)
        .zip(&left_image.specials)
        .zip(&right_image.specials)
    {
        let special =
            comparison_special(left, right, left_special, right_special, request.operation);
        values.push(if special.is_none() {
            comparison_arithmetic(left, right, request.operation)
        } else {
            f64::NAN
        });
        specials.push(special);
    }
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

    fn prepared(
        path: &std::path::Path,
        left: &str,
        right: &str,
        encoding: ValueEncoding,
        operation: ValueComparisonOperation,
        grid: [usize; 2],
    ) -> PreparedValueComparison {
        let file = File::open(path).unwrap();
        let choice = |name: &str| DatasetChoice {
            file: 0,
            path: name.into(),
            shape: vec![2, 3],
        };
        let request = ValueComparisonRequest {
            mode: h5jive_data::ComparisonMode::Index,
            left: choice(left),
            right: choice(right),
            slice: TableSlice::new(&[2, 3], PinnedDefault::Start),
            operation,
            grid,
            encoding,
        };
        prepare_value_comparison(&file, &file, &request, &|| false).unwrap()
    }

    #[test]
    fn comparison_preparation_preserves_packed_masks_and_decoded_collisions() {
        let workspace = h5jive_data::TempWorkspace::new("comparison-masks").unwrap();
        let path = workspace.path().join("packed.h5");
        let file = hdf5_metno::File::create(&path).unwrap();
        let packed = file
            .new_dataset::<i16>()
            .shape([2, 3])
            .create("packed")
            .unwrap();
        packed.write_raw(&[-9_i16, 1, 2, -9, 1, 2]).unwrap();
        packed
            .new_attr::<i16>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9)
            .unwrap();
        packed
            .new_attr::<f64>()
            .create("add_offset")
            .unwrap()
            .write_scalar(&-10.0)
            .unwrap();
        file.new_dataset::<f64>()
            .shape([2, 3])
            .create("constant")
            .unwrap()
            .write_raw(&[2.0; 6])
            .unwrap();
        drop(packed);
        drop(file);
        for grid in [[2, 3], [1, 3]] {
            for encoding in [ValueEncoding::Physical, ValueEncoding::Stored] {
                for swapped in [false, true] {
                    for operation in [
                        ValueComparisonOperation::Difference,
                        ValueComparisonOperation::Ratio,
                    ] {
                        let (left, right) = if swapped {
                            ("/constant", "/packed")
                        } else {
                            ("/packed", "/constant")
                        };
                        let result = prepared(&path, left, right, encoding, operation, grid);
                        let valid = if encoding == ValueEncoding::Physical {
                            [-9.0, -8.0]
                        } else {
                            [1.0, 2.0]
                        };
                        for row in 0..grid[0] {
                            let offset = row * 3;
                            assert_eq!(result.specials[offset], Some(SpecialValue::Fill));
                            assert!(result.values[offset].is_nan());
                            for (column, value) in valid.into_iter().enumerate() {
                                let (a, b) = if swapped { (2.0, value) } else { (value, 2.0) };
                                let expected = if operation == ValueComparisonOperation::Difference
                                {
                                    a - b
                                } else {
                                    a / b
                                };
                                assert_eq!(result.specials[offset + column + 1], None);
                                assert_eq!(result.values[offset + column + 1], expected);
                            }
                        }
                        assert_eq!(result.invalid, grid[0]);
                        assert_eq!(result.finite_counts.iter().sum::<usize>(), grid[0] * 2);
                        assert!(result.quantiles.quartiles.is_some());
                    }
                }
            }
        }
    }

    #[test]
    fn comparison_preparation_preserves_vector_validity_and_exact_integer_masks() {
        let workspace = h5jive_data::TempWorkspace::new("comparison-validity").unwrap();
        let path = workspace.path().join("validity.h5");
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file
            .new_dataset::<i16>()
            .shape([2, 3])
            .create("markers")
            .unwrap();
        dataset.write_raw(&[-9_i16, -8, -7, 1, 2, 100]).unwrap();
        dataset
            .new_attr::<i16>()
            .shape([2])
            .create("missing_value")
            .unwrap()
            .write_raw(&[-8_i16, -7])
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9)
            .unwrap();
        dataset
            .new_attr::<i16>()
            .shape([2])
            .create("valid_range")
            .unwrap()
            .write_raw(&[-9_i16, 50])
            .unwrap();
        let wide = file
            .new_dataset::<u64>()
            .shape([2, 3])
            .create("wide")
            .unwrap();
        let marker = 1_u64 << 63;
        wide.write_raw(&[
            marker,
            marker + 1,
            marker + 2,
            marker,
            marker + 1,
            marker + 2,
        ])
        .unwrap();
        wide.new_attr::<u64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&marker)
            .unwrap();
        file.new_dataset::<f64>()
            .shape([2, 3])
            .create("constant")
            .unwrap()
            .write_raw(&[2.0; 6])
            .unwrap();
        drop(wide);
        drop(dataset);
        drop(file);
        let markers = prepared(
            &path,
            "/markers",
            "/constant",
            ValueEncoding::Physical,
            ValueComparisonOperation::Difference,
            [2, 3],
        );
        assert_eq!(markers.special_counts, [0, 4, 0, 0]);
        assert_eq!(markers.values[3..5], [-1.0, 0.0]);
        assert_eq!(markers.ranges.select(false), Some((-1.0, 0.0)));
        let wide = prepared(
            &path,
            "/wide",
            "/constant",
            ValueEncoding::Physical,
            ValueComparisonOperation::Difference,
            [2, 3],
        );
        assert_eq!(wide.special_counts, [0, 2, 0, 0]);
        assert_eq!(wide.finite_counts, [4, 0, 0]);
    }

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
            Some(SpecialValue::Fill),
            None,
            ValueComparisonOperation::Difference
        )
        .is_nan());
        assert_eq!(
            comparison_special(
                -999.0,
                2.0,
                Some(SpecialValue::Fill),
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
    fn comparison_nonfinite_results_follow_arithmetic_sign_and_exclude_invalid_inputs() {
        use ValueComparisonOperation::*;
        assert_eq!(
            comparison_special(
                2.,
                f64::INFINITY,
                None,
                Some(SpecialValue::PositiveInf),
                Difference
            ),
            Some(SpecialValue::NegativeInf)
        );
        assert_eq!(
            comparison_special(
                2.,
                f64::NEG_INFINITY,
                None,
                Some(SpecialValue::NegativeInf),
                Ratio
            ),
            Some(SpecialValue::Nan)
        );
        assert_eq!(
            comparison_special(f64::MAX, -f64::MAX, None, None, Difference),
            Some(SpecialValue::PositiveInf)
        );
        assert_eq!(
            comparison_special(-f64::MAX, f64::MAX, None, None, Difference),
            Some(SpecialValue::NegativeInf)
        );
        assert_eq!(
            comparison_special(2., 0., None, None, Ratio),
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
