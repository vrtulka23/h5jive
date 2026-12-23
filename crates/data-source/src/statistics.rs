use super::{DatasetInfo, File, Result, ValueEncoding};

#[derive(Debug, Clone)]
pub struct DatasetStatistics {
    pub info: DatasetInfo,
    pub valid: u128,
    pub positive: u128,
    pub zero: u128,
    pub negative: u128,
    pub nan: u128,
    pub positive_infinity: u128,
    pub negative_infinity: u128,
    pub fill: u128,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub variance: Option<f64>,
    pub standard_deviation: Option<f64>,
    pub median: Option<f64>,
    pub first_quartile: Option<f64>,
    pub third_quartile: Option<f64>,
    pub lower_2_percentile: Option<f64>,
    pub upper_98_percentile: Option<f64>,
    pub outliers: u128,
    pub approximate_quartiles: bool,
    pub approximate_outliers: bool,
}

#[derive(Debug, Clone)]
pub struct DatasetDistribution {
    pub bins: Vec<u128>,
    pub lower_whisker: f64,
    pub upper_whisker: f64,
    pub approximate: bool,
}

#[derive(Debug, Clone)]
pub struct DatasetAnalysis {
    pub statistics: DatasetStatistics,
    pub distribution: DatasetDistribution,
}

pub(super) fn distribution(
    file: &File,
    path: &str,
    statistics: &DatasetStatistics,
    bin_count: usize,
    encoding: ValueEncoding,
) -> Result<DatasetDistribution> {
    if bin_count == 0 {
        return Err(super::error("histogram bin count must be positive"));
    }
    let mut bins = vec![0_u128; bin_count];
    let (Some(min), Some(max), Some(q1), Some(q3)) = (
        statistics.min,
        statistics.max,
        statistics.first_quartile,
        statistics.third_quartile,
    ) else {
        return Ok(DatasetDistribution {
            bins,
            lower_whisker: 0.0,
            upper_whisker: 0.0,
            approximate: false,
        });
    };
    let iqr = q3 - q1;
    let lower_fence = q1 - 1.5 * iqr;
    let upper_fence = q3 + 1.5 * iqr;
    let mut lower_whisker = None::<f64>;
    let mut upper_whisker = None::<f64>;
    for_each_value(
        file,
        path,
        &statistics.info.shape,
        encoding,
        &|| false,
        |value, is_fill| {
            if !value.is_finite() || is_fill {
                return;
            }
            let bin = histogram_bin(value, min, max, bin_count);
            bins[bin] += 1;
            if value >= lower_fence && value <= upper_fence {
                lower_whisker = Some(lower_whisker.map_or(value, |current| current.min(value)));
                upper_whisker = Some(upper_whisker.map_or(value, |current| current.max(value)));
            }
        },
    )?;
    Ok(DatasetDistribution {
        bins,
        lower_whisker: lower_whisker.unwrap_or(min),
        upper_whisker: upper_whisker.unwrap_or(max),
        approximate: false,
    })
}

pub(super) fn calculate(
    file: &File,
    path: &str,
    sample_limit: usize,
    encoding: ValueEncoding,
) -> Result<DatasetStatistics> {
    Ok(calculate_with_sample(file, path, sample_limit, encoding, &|| false)?.0)
}

pub(super) fn analyze(
    file: &File,
    path: &str,
    sample_limit: usize,
    bin_count: usize,
    encoding: ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<DatasetAnalysis> {
    let (statistics, sample) =
        calculate_with_sample(file, path, sample_limit, encoding, cancelled)?;
    let distribution = distribution_from_sample(&sample, &statistics, bin_count)?;
    Ok(DatasetAnalysis {
        statistics,
        distribution,
    })
}

fn calculate_with_sample(
    file: &File,
    path: &str,
    sample_limit: usize,
    encoding: ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<(DatasetStatistics, Vec<f64>)> {
    if cancelled() {
        return Err(super::error("Statistics cancelled"));
    }
    let info = file.dataset_info(path)?;
    let mut result = DatasetStatistics {
        info,
        valid: 0,
        positive: 0,
        zero: 0,
        negative: 0,
        nan: 0,
        positive_infinity: 0,
        negative_infinity: 0,
        fill: 0,
        min: None,
        max: None,
        mean: None,
        variance: None,
        standard_deviation: None,
        median: None,
        first_quartile: None,
        third_quartile: None,
        lower_2_percentile: None,
        upper_98_percentile: None,
        outliers: 0,
        approximate_quartiles: false,
        approximate_outliers: false,
    };
    if !result.info.numeric || result.info.elements == 0 {
        return Ok((result, Vec::new()));
    }
    let limit = sample_limit.max(1);
    let mut sample = Vec::with_capacity((result.info.elements.min(limit as u128)) as usize);
    let mut random_state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut squared_deviations = 0.0_f64;
    for_each_value(
        file,
        path,
        &result.info.shape,
        encoding,
        cancelled,
        |value, is_fill| {
            if value.is_nan() {
                result.nan += 1;
            } else if value == f64::INFINITY {
                result.positive_infinity += 1;
            } else if value == f64::NEG_INFINITY {
                result.negative_infinity += 1;
            } else if is_fill {
                result.fill += 1;
            } else {
                result.valid += 1;
                if value > 0.0 {
                    result.positive += 1;
                } else if value < 0.0 {
                    result.negative += 1;
                } else {
                    result.zero += 1;
                }
                result.min = Some(result.min.map_or(value, |current| current.min(value)));
                result.max = Some(result.max.map_or(value, |current| current.max(value)));
                let mean = result.mean.get_or_insert(0.0);
                let delta = value - *mean;
                *mean += delta / result.valid as f64;
                squared_deviations += delta * (value - *mean);
                if sample.len() < limit {
                    sample.push(value);
                } else {
                    random_state ^= random_state << 13;
                    random_state ^= random_state >> 7;
                    random_state ^= random_state << 17;
                    let position = random_state as u128 % result.valid;
                    if position < limit as u128 {
                        sample[position as usize] = value;
                    }
                }
            }
        },
    )?;
    if result.valid > 0 {
        let variance = (squared_deviations / result.valid as f64).max(0.0);
        result.variance = Some(variance);
        result.standard_deviation = Some(variance.sqrt());
    }
    if sample.is_empty() {
        return Ok((result, sample));
    }
    sample.sort_by(f64::total_cmp);
    result.approximate_quartiles = result.valid > sample.len() as u128;
    let q1 = percentile(&sample, 0.25);
    let q2 = percentile(&sample, 0.5);
    let q3 = percentile(&sample, 0.75);
    let p2 = percentile(&sample, 0.02);
    let p98 = percentile(&sample, 0.98);
    result.first_quartile = Some(q1);
    result.median = Some(q2);
    result.third_quartile = Some(q3);
    result.lower_2_percentile = Some(p2);
    result.upper_98_percentile = Some(p98);
    if result.valid >= 4 {
        let range = q3 - q1;
        let lower = q1 - 1.5 * range;
        let upper = q3 + 1.5 * range;
        let sample_outliers = sample
            .iter()
            .filter(|&&value| value < lower || value > upper)
            .count();
        if result.approximate_quartiles {
            result.outliers = estimate_outliers(sample_outliers, sample.len(), result.valid);
            result.approximate_outliers = true;
        } else {
            result.outliers = sample_outliers as u128;
        }
    }
    Ok((result, sample))
}

fn distribution_from_sample(
    sample: &[f64],
    statistics: &DatasetStatistics,
    bin_count: usize,
) -> Result<DatasetDistribution> {
    if bin_count == 0 {
        return Err(super::error("histogram bin count must be positive"));
    }
    let mut bins = vec![0_u128; bin_count];
    let (Some(min), Some(max), Some(q1), Some(q3)) = (
        statistics.min,
        statistics.max,
        statistics.first_quartile,
        statistics.third_quartile,
    ) else {
        return Ok(DatasetDistribution {
            bins,
            lower_whisker: 0.0,
            upper_whisker: 0.0,
            approximate: false,
        });
    };
    let iqr = q3 - q1;
    let lower_fence = q1 - 1.5 * iqr;
    let upper_fence = q3 + 1.5 * iqr;
    let mut lower_whisker = None::<f64>;
    let mut upper_whisker = None::<f64>;
    for &value in sample {
        let bin = histogram_bin(value, min, max, bin_count);
        bins[bin] += 1;
        if value >= lower_fence && value <= upper_fence {
            lower_whisker = Some(lower_whisker.map_or(value, |current| current.min(value)));
            upper_whisker = Some(upper_whisker.map_or(value, |current| current.max(value)));
        }
    }
    let approximate = statistics.approximate_quartiles;
    if approximate && !sample.is_empty() {
        let scale = statistics.valid as f64 / sample.len() as f64;
        for bin in &mut bins {
            *bin = (*bin as f64 * scale).round() as u128;
        }
    }
    Ok(DatasetDistribution {
        bins,
        lower_whisker: lower_whisker.unwrap_or(min),
        upper_whisker: upper_whisker.unwrap_or(max),
        approximate,
    })
}

fn histogram_bin(value: f64, min: f64, max: f64, bin_count: usize) -> usize {
    let fraction = if min == max {
        0.5
    } else if (max - min).is_finite() {
        (value - min) / (max - min)
    } else {
        (value * 0.5 - min * 0.5) / (max * 0.5 - min * 0.5)
    };
    ((fraction.clamp(0.0, 1.0) * bin_count as f64) as usize).min(bin_count - 1)
}

fn estimate_outliers(sample_outliers: usize, sample_len: usize, valid: u128) -> u128 {
    if sample_len == 0 {
        return 0;
    }
    (valid as f64 * sample_outliers as f64 / sample_len as f64).round() as u128
}

/// Linearly interpolated percentile of sorted values.
///
/// `fraction` is clamped to `0.0..=1.0`; an empty slice returns `0.0`.
pub fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let position = fraction.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    if lower == upper {
        sorted[lower]
    } else {
        let weight = position - lower as f64;
        let (low, high) = (sorted[lower], sorted[upper]);
        if low <= 0.0 && high >= 0.0 {
            // Opposite-sign endpoints can have an infinite difference even
            // though every interpolated percentile is finite.
            low * (1.0 - weight) + high * weight
        } else {
            low + (high - low) * weight
        }
    }
}

fn for_each_value(
    file: &File,
    path: &str,
    shape: &[usize],
    encoding: ValueEncoding,
    cancelled: &dyn Fn() -> bool,
    mut visit: impl FnMut(f64, bool),
) -> Result<()> {
    if cancelled() {
        return Err(super::error("Statistics cancelled"));
    }
    if shape.iter().any(|&length| length == 0) {
        return Ok(());
    }
    if shape.is_empty() {
        let region = file.cf_region_with_encoding(path, &[], &[], encoding)?;
        for (value, missing) in region.values.into_iter().zip(region.missing) {
            visit(value, missing);
        }
        return Ok(());
    }
    // Read larger slabs so compressed HDF5 chunks are decompressed fewer times.
    // Keeping each statistics block at one million values bounds its allocation.
    let mut capacity = 1_000_000_usize;
    let mut block = vec![1; shape.len()];
    for axis in (0..shape.len()).rev() {
        block[axis] = shape[axis].min(capacity.max(1));
        capacity = (capacity / block[axis]).max(1);
    }
    let mut start = vec![0; shape.len()];
    loop {
        if cancelled() {
            return Err(super::error("Statistics cancelled"));
        }
        let count: Vec<usize> = shape
            .iter()
            .zip(&start)
            .zip(&block)
            .map(|((&length, &first), &step)| (length - first).min(step))
            .collect();
        let region = file.cf_region_with_encoding(path, &start, &count, encoding)?;
        for (value, missing) in region.values.into_iter().zip(region.missing) {
            visit(value, missing);
        }
        let mut exhausted = true;
        for axis in (0..shape.len()).rev() {
            start[axis] += block[axis];
            if start[axis] < shape[axis] {
                exhausted = false;
                break;
            }
            start[axis] = 0;
        }
        if exhausted {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_interpolates_and_clamps_fractions() {
        let values = [1.0, 2.0, 4.0, 8.0];
        assert_eq!(percentile(&values, 0.0), 1.0);
        assert_eq!(percentile(&values, 1.0), 8.0);
        assert_eq!(percentile(&values, -1.0), 1.0);
        assert_eq!(percentile(&values, 2.0), 8.0);
        assert!((percentile(&values, 0.5) - 3.0).abs() < 1e-12);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }

    #[test]
    fn percentile_interpolates_finite_extremes_without_overflow() {
        let extremes = [-f64::MAX, f64::MAX];
        for fraction in [0.0, 0.02, 0.25, 0.5, 0.75, 0.98, 1.0] {
            let actual = percentile(&extremes, fraction);
            assert!(actual.is_finite(), "nonfinite percentile at {fraction}");
            let expected = 2.0 * fraction - 1.0;
            assert!((actual / f64::MAX - expected).abs() <= f64::EPSILON);
        }
        // Same-sign interpolation must also stay within its finite endpoints.
        for values in [[f64::MAX * 0.5, f64::MAX], [-f64::MAX, -f64::MAX * 0.5]] {
            for fraction in [0.02, 0.5, 0.98] {
                let actual = percentile(&values, fraction);
                assert!(actual.is_finite());
                assert!((values[0]..=values[1]).contains(&actual));
            }
        }
    }

    #[test]
    fn outlier_estimate_scales_the_sample_proportion() {
        assert_eq!(estimate_outliers(0, 10, 100), 0);
        assert_eq!(estimate_outliers(1, 10, 100), 10);
        assert_eq!(estimate_outliers(10, 10, 100), 100);
        assert_eq!(estimate_outliers(1, 3, 10), 3);
        assert_eq!(estimate_outliers(0, 0, 100), 0);
    }
}
