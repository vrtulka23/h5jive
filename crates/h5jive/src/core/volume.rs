//! Volume axis selection and exact data loading.
use super::*;

pub(crate) fn assign_volume_axis(slice: &mut VolumeSlice, slot: usize, axis: usize) {
    let visible_count = slice.visible_count();
    let mut slots: Vec<usize> = slice.axes.iter().flatten().copied().collect();
    if let Some(hidden) = slice.hidden {
        slots.push(hidden);
    }
    if let Some(other) = slots.iter().position(|entry| *entry == axis) {
        slots.swap(slot, other);
        for (index, entry) in slice.axes.iter_mut().enumerate() {
            *entry = slots.get(index).filter(|_| index < visible_count).copied();
        }
        if slice.hidden.is_some() {
            slice.hidden = slots.get(visible_count).copied();
        }
    }
}

/// Match each displayed side to its native number of index pixels.
pub(crate) fn volume_axis_ratios(slice: &VolumeSlice, shape: &[usize]) -> [f32; 3] {
    let longest = slice
        .axes
        .iter()
        .flatten()
        .map(|&axis| shape[axis])
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    std::array::from_fn(|slot| {
        slice.axes[slot].map_or(1.0, |axis| shape[axis].max(1) as f32 / longest)
    })
}

/// Center of the displayed voxel bounds in the renderer's axis coordinates.
pub(crate) fn volume_visible_center(slice: &VolumeSlice, shape: &[usize]) -> [f32; 3] {
    std::array::from_fn(|slot| {
        let Some(axis) = slice.axes[slot] else {
            return 0.0;
        };
        let [first, last] = slice.ranges[axis];
        0.5 - (first as f32 + last as f32 + 1.0) / (2.0 * shape[axis] as f32)
    })
}

pub(crate) fn volume_visible_bounds(slice: &VolumeSlice, shape: &[usize]) -> [[f32; 2]; 3] {
    std::array::from_fn(|slot| {
        slice.axes[slot].map_or([-0.04, 0.04], |axis| {
            let [first, last] = slice.ranges[axis];
            [
                0.5 - (last + 1) as f32 / shape[axis] as f32,
                0.5 - first as f32 / shape[axis] as f32,
            ]
        })
    })
}

/// Use the central value distribution for automatic colors while retaining
/// the exact extrema separately. A bounded, deterministic sample avoids a
/// second full-size copy of large volumes.
pub(crate) fn volume_auto_color_range(
    values: &[f32],
    specials: &[u8],
    exact_range: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    const SAMPLE_LIMIT: usize = 500_000;
    let threshold = if values.len() <= SAMPLE_LIMIT {
        u128::from(u64::MAX)
    } else {
        (u128::from(u64::MAX) * SAMPLE_LIMIT as u128) / values.len() as u128
    };
    let mut sample = values
        .iter()
        .zip(specials)
        .enumerate()
        .filter_map(|(index, (&value, &special))| {
            let chosen = values.len() <= SAMPLE_LIMIT
                || u128::from((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) < threshold;
            (chosen && special == 0 && value.is_finite()).then_some(value)
        })
        .collect::<Vec<_>>();
    if sample.len() < 20 {
        return exact_range;
    }
    sample.sort_unstable_by(f32::total_cmp);
    let low = sample[sample.len() * 5 / 100] as f64;
    let high = sample[sample.len() * 95 / 100] as f64;
    (high > low).then_some((low, high)).or(exact_range)
}

/// Read every native voxel in the selected three-dimensional region.
/// The reader limits each hyperslab to one million values, so chunk along
/// the slowest varying selected axis to retain the source's row-major order.
#[cfg(test)]
pub(crate) fn load_exact_volume(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &VolumeSlice,
) -> Result<ExactVolumeData, String> {
    load_exact_volume_with_cancel(
        file,
        path,
        shape,
        slice,
        h5jive_data::ValueEncoding::Stored,
        &|| false,
    )
}

fn load_exact_volume_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &VolumeSlice,
    encoding: h5jive_data::ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<ExactVolumeData, String> {
    if shape.iter().any(|&length| length == 0) {
        return Err("Empty dataset".into());
    }
    let dimensions = std::array::from_fn::<_, 3, _>(|slot| {
        slice.axes[slot].map_or(1, |axis| {
            let [first, last] = slice.ranges[axis];
            last - first + 1
        })
    });
    let total = dimensions
        .iter()
        .try_fold(1usize, |n, &length| n.checked_mul(length))
        .ok_or("Volume dimensions overflow")?;
    if total > 64_000_000 {
        return Err(
            "More than 64 million voxels; crop the axis ranges for an exact 3D view".into(),
        );
    }
    let mut start = vec![0; shape.len()];
    let mut count = vec![1; shape.len()];
    if let Some(axis) = slice.hidden {
        start[axis] = slice.pinned;
    }
    for axis in slice.axes.iter().flatten().copied() {
        start[axis] = slice.ranges[axis][0];
        count[axis] = slice.ranges[axis][1] - slice.ranges[axis][0] + 1;
    }
    let slow_axis = slice
        .axes
        .iter()
        .flatten()
        .copied()
        .min()
        .ok_or("No visible axis")?;
    let plane = total / count[slow_axis];
    let chunk_size = (h5jive_data::REGION_VALUE_LIMIT / plane).max(1);
    if plane > h5jive_data::REGION_VALUE_LIMIT {
        return Err("One volume plane exceeds the reader limit; crop the axis ranges".into());
    }
    let full_count = count[slow_axis];
    let full_start = start[slow_axis];
    let mut values = Vec::with_capacity(total);
    let mut specials = Vec::with_capacity(total);
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut positive_minimum = f64::INFINITY;
    let mut positive_maximum = f64::NEG_INFINITY;
    for offset in (0..full_count).step_by(chunk_size) {
        if cancelled() {
            return Err("3D loading cancelled".into());
        }
        start[slow_axis] = full_start + offset;
        count[slow_axis] = chunk_size.min(full_count - offset);
        let region = file
            .masked_region_with_encoding(path, &start, &count, encoding)
            .map_err(|err| err.to_string())?;
        for (index, &value) in region.data.iter().enumerate() {
            let special = SpecialValue::from_region(&region, index);
            specials.push(match special {
                None => 0,
                Some(SpecialValue::Fill) => 1,
                Some(SpecialValue::Nan) => 2,
                Some(SpecialValue::PositiveInf) => 3,
                Some(SpecialValue::NegativeInf) => 4,
            });
            if special.is_none() {
                minimum = minimum.min(value);
                maximum = maximum.max(value);
                if value > 0.0 {
                    positive_minimum = positive_minimum.min(value);
                    positive_maximum = positive_maximum.max(value);
                }
            }
            values.push(value as f32);
        }
    }
    let mut stride = 1;
    let mut native_strides = vec![1; shape.len()];
    count[slow_axis] = full_count;
    for axis in (0..shape.len()).rev() {
        native_strides[axis] = stride;
        stride *= count[axis];
    }
    let strides =
        std::array::from_fn(|slot| slice.axes[slot].map_or(0, |axis| native_strides[axis]));
    let bounds = volume_visible_bounds(slice, shape);
    let range = (minimum <= maximum).then_some((minimum, maximum));
    let color_range = volume_auto_color_range(&values, &specials, range);
    let log_color_range =
        (positive_minimum <= positive_maximum).then_some((positive_minimum, positive_maximum));
    Ok(ExactVolumeData {
        values,
        specials,
        direct_colors: None,
        dimensions,
        strides,
        bounds,
        color_range,
        log_color_range,
        sampled: false,
    })
}

#[cfg(test)]
pub(crate) fn load_volume_data(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &VolumeSlice,
    preview_limit: usize,
) -> Result<ExactVolumeData, String> {
    load_volume_data_with_resolution_and_cancel(
        file,
        path,
        shape,
        slice,
        VolumeResolution::adaptive(preview_limit),
        h5jive_data::ValueEncoding::Stored,
        &|| false,
    )
}

pub(crate) fn load_volume_data_with_resolution_and_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &VolumeSlice,
    resolution: VolumeResolution,
    encoding: h5jive_data::ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<ExactVolumeData, String> {
    if cancelled() {
        return Err("3D loading cancelled".into());
    }
    let mut native_axes: Vec<usize> = slice.axes.iter().flatten().copied().collect();
    native_axes.sort_unstable();
    let Some(&slow_axis) = native_axes.first() else {
        return Err("No visible axis".into());
    };
    let lengths: Vec<usize> = native_axes
        .iter()
        .map(|&axis| slice.ranges[axis][1] - slice.ranges[axis][0] + 1)
        .collect();
    let total = lengths
        .iter()
        .try_fold(1usize, |product, &length| product.checked_mul(length))
        .ok_or("Volume dimensions overflow")?;
    let plane = total / lengths[0];
    let force_sampled = resolution.forces_sampling();
    let preview_limit = resolution.sample_limit();
    if !force_sampled && total <= 64_000_000 && plane <= h5jive_data::REGION_VALUE_LIMIT {
        return load_exact_volume_with_cancel(file, path, shape, slice, encoding, cancelled);
    }
    let factor = (preview_limit as f64 / total as f64)
        .powf(1.0 / native_axes.len() as f64)
        .min(1.0);
    let mut target: Vec<usize> = lengths
        .iter()
        .map(|&length| ((length as f64 * factor).ceil() as usize).clamp(1, length))
        .collect();
    while target.iter().product::<usize>() > preview_limit {
        let (index, _) = target
            .iter()
            .enumerate()
            .filter(|(_, length)| **length > 1)
            .max_by_key(|(_, length)| **length)
            .ok_or("Unable to fit volume preview")?;
        target[index] -= 1;
    }
    let mut samples = vec![Vec::new(); shape.len()];
    for (slot, &axis) in native_axes.iter().enumerate() {
        let first = slice.ranges[axis][0];
        samples[axis] = axis_ticks(lengths[slot], target[slot])
            .into_iter()
            .map(|index| first + index)
            .collect();
    }
    let mut start = vec![0; shape.len()];
    let mut count = vec![1; shape.len()];
    if let Some(hidden) = slice.hidden {
        start[hidden] = slice.pinned;
    }
    for &axis in native_axes.iter().skip(1) {
        start[axis] = slice.ranges[axis][0];
        count[axis] = slice.ranges[axis][1] - start[axis] + 1;
    }
    let remaining_axes = &native_axes[1..];
    let remaining_bases: Vec<(usize, usize)> = remaining_axes
        .iter()
        .map(|&axis| (start[axis], count[axis]))
        .collect();
    let mut remaining_chunks = Vec::with_capacity(remaining_axes.len());
    for (slot, &axis) in remaining_axes.iter().enumerate() {
        let full = count[axis];
        let faster: usize = remaining_axes[slot + 1..]
            .iter()
            .map(|&axis| count[axis])
            .product();
        let chunk = if full.saturating_mul(faster.max(1)) > 1_000_000 {
            (1_000_000 / faster.max(1)).clamp(1, full)
        } else {
            full
        };
        let mut ranges = Vec::new();
        let mut offset = 0;
        while offset < full {
            let length = chunk.min(full - offset);
            ranges.push((offset, length));
            offset += length;
        }
        remaining_chunks.push(ranges);
    }
    let target_total = target.iter().product::<usize>();
    let mut values = Vec::with_capacity(target_total);
    let mut specials = Vec::with_capacity(values.capacity());
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut positive_minimum = f64::INFINITY;
    let mut positive_maximum = f64::NEG_INFINITY;
    let mut push_region = |start: &[usize], count: &[usize], region: &Region| {
        let mut stride = 1;
        let mut region_strides = vec![1; shape.len()];
        for axis in (0..shape.len()).rev() {
            region_strides[axis] = stride;
            stride *= count[axis];
        }
        let mut push = |offset: usize| {
            let value = region.data[offset];
            let special = SpecialValue::from_region(region, offset);
            specials.push(match special {
                None => 0,
                Some(SpecialValue::Fill) => 1,
                Some(SpecialValue::Nan) => 2,
                Some(SpecialValue::PositiveInf) => 3,
                Some(SpecialValue::NegativeInf) => 4,
            });
            if special.is_none() {
                minimum = minimum.min(value);
                maximum = maximum.max(value);
                if value > 0.0 {
                    positive_minimum = positive_minimum.min(value);
                    positive_maximum = positive_maximum.max(value);
                }
            }
            values.push(value as f32);
        };
        match native_axes.as_slice() {
            [_] => push(0),
            [_, middle] => {
                for &middle_index in &samples[*middle] {
                    if middle_index >= start[*middle]
                        && middle_index < start[*middle] + count[*middle]
                    {
                        push((middle_index - start[*middle]) * region_strides[*middle]);
                    }
                }
            }
            [_, middle, fast] => {
                for &middle_index in &samples[*middle] {
                    if middle_index < start[*middle]
                        || middle_index >= start[*middle] + count[*middle]
                    {
                        continue;
                    }
                    for &fast_index in &samples[*fast] {
                        if fast_index < start[*fast] || fast_index >= start[*fast] + count[*fast] {
                            continue;
                        }
                        push(
                            (middle_index - start[*middle]) * region_strides[*middle]
                                + (fast_index - start[*fast]) * region_strides[*fast],
                        );
                    }
                }
            }
            _ => unreachable!(),
        }
    };
    for &slow in &samples[slow_axis] {
        if cancelled() {
            return Err("3D loading cancelled".into());
        }
        start[slow_axis] = slow;
        match remaining_axes {
            [] => {
                let region = file
                    .masked_region_with_encoding(path, &start, &count, encoding)
                    .map_err(|err| err.to_string())?;
                push_region(&start, &count, &region);
            }
            [axis_a] => {
                for &(offset_a, length_a) in &remaining_chunks[0] {
                    start[*axis_a] = remaining_bases[0].0 + offset_a;
                    count[*axis_a] = length_a;
                    let region = file
                        .masked_region_with_encoding(path, &start, &count, encoding)
                        .map_err(|err| err.to_string())?;
                    push_region(&start, &count, &region);
                }
            }
            [axis_a, axis_b] => {
                for &(offset_a, length_a) in &remaining_chunks[0] {
                    start[*axis_a] = remaining_bases[0].0 + offset_a;
                    count[*axis_a] = length_a;
                    for &(offset_b, length_b) in &remaining_chunks[1] {
                        start[*axis_b] = remaining_bases[1].0 + offset_b;
                        count[*axis_b] = length_b;
                        let region = file
                            .masked_region_with_encoding(path, &start, &count, encoding)
                            .map_err(|err| err.to_string())?;
                        push_region(&start, &count, &region);
                    }
                }
            }
            _ => unreachable!(),
        }
    }
    let mut sampled_strides = vec![0; shape.len()];
    let mut stride = 1;
    for &axis in native_axes.iter().rev() {
        sampled_strides[axis] = stride;
        stride *= samples[axis].len();
    }
    let dimensions =
        std::array::from_fn(|slot| slice.axes[slot].map_or(1, |axis| samples[axis].len()));
    let strides =
        std::array::from_fn(|slot| slice.axes[slot].map_or(0, |axis| sampled_strides[axis]));
    let range = (minimum <= maximum).then_some((minimum, maximum));
    let color_range = volume_auto_color_range(&values, &specials, range);
    let log_color_range =
        (positive_minimum <= positive_maximum).then_some((positive_minimum, positive_maximum));
    Ok(ExactVolumeData {
        values,
        specials,
        direct_colors: None,
        dimensions,
        strides,
        bounds: volume_visible_bounds(slice, shape),
        color_range,
        log_color_range,
        sampled: target_total < total,
    })
}
