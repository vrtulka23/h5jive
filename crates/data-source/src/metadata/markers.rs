use super::*;

pub fn rewrite_h5_marker_values<T: H5Type + Copy>(
    dataset: &H5Dataset,
    replacements: &[(T, T)],
    matches: impl Fn(T, T) -> bool,
) -> Result<u64, String> {
    let shape = dataset.shape();
    if shape.is_empty() {
        let current = dataset.read_scalar::<T>().map_err(|e| e.to_string())?;
        if let Some(index) = replacements
            .iter()
            .position(|(old, _)| matches(current, *old))
        {
            dataset
                .write_scalar(&replacements[index].1)
                .map_err(|e| e.to_string())?;
            return Ok(1);
        }
        return Ok(0);
    }
    if shape.iter().any(|&size| size == 0) {
        return Ok(0);
    }
    let width = *shape.last().expect("shape is not empty");
    let prefix = &shape[..shape.len() - 1];
    let rows = prefix
        .iter()
        .try_fold(1usize, |total, &size| total.checked_mul(size))
        .ok_or_else(|| "Dataset is too large to rewrite".to_owned())?;
    let mut rewritten = 0;
    for row in 0..rows {
        let mut position = vec![0; prefix.len()];
        let mut remaining = row;
        for axis in (0..prefix.len()).rev() {
            position[axis] = remaining % prefix[axis];
            remaining /= prefix[axis];
        }
        for offset in (0..width).step_by(FILL_CHUNK) {
            let length = (width - offset).min(FILL_CHUNK);
            let mut start = position.clone();
            start.push(offset);
            let mut count = vec![1; shape.len()];
            *count.last_mut().expect("shape is not empty") = length;
            let selection = Hyperslab::from(
                start
                    .iter()
                    .zip(&count)
                    .map(|(&start, &length)| SliceOrIndex::from(start..start + length))
                    .collect::<Vec<_>>(),
            );
            let mut values = dataset
                .read_slice::<T, _, IxDyn>(selection.clone())
                .map_err(|e| e.to_string())?
                .into_raw_vec_and_offset()
                .0;
            let mut changed = false;
            for value in &mut values {
                if let Some(index) = replacements
                    .iter()
                    .position(|(old, _)| matches(*value, *old))
                {
                    *value = replacements[index].1;
                    rewritten += 1;
                    changed = true;
                }
            }
            if changed {
                let array =
                    ArrayD::from_shape_vec(IxDyn(&count), values).map_err(|e| e.to_string())?;
                dataset
                    .write_slice(array.view(), selection)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(rewritten)
}

pub fn rewrite_h5_markers(
    dataset: &H5Dataset,
    old: &[NcValue],
    new: &[NcValue],
) -> Result<u64, String> {
    if old.is_empty() || old.len() != new.len() {
        return Err("Missing marker and replacement counts must match".into());
    }
    macro_rules! rewrite {
        ($variant:ident, $ty:ty, $matches:expr) => {{
            let old = old
                .iter()
                .map(|value| match value {
                    NcValue::$variant(value) => Ok(*value),
                    _ => Err("Missing markers must keep the dataset's numeric type".to_owned()),
                })
                .collect::<Result<Vec<$ty>, _>>()?;
            let new = new
                .iter()
                .map(|value| match value {
                    NcValue::$variant(value) => Ok(*value),
                    _ => Err("Missing markers must keep the dataset's numeric type".to_owned()),
                })
                .collect::<Result<Vec<$ty>, _>>()?;
            let replacements = old.into_iter().zip(new).collect::<Vec<_>>();
            rewrite_h5_marker_values(dataset, &replacements, $matches)
        }};
    }
    match old.first().expect("markers are nonempty") {
        NcValue::Schar(_) => rewrite!(Schar, i8, |a: i8, b: i8| a == b),
        NcValue::Uchar(_) => rewrite!(Uchar, u8, |a: u8, b: u8| a == b),
        NcValue::Short(_) => rewrite!(Short, i16, |a: i16, b: i16| a == b),
        NcValue::Ushort(_) => rewrite!(Ushort, u16, |a: u16, b: u16| a == b),
        NcValue::Int(_) => rewrite!(Int, i32, |a: i32, b: i32| a == b),
        NcValue::Uint(_) => rewrite!(Uint, u32, |a: u32, b: u32| a == b),
        NcValue::Longlong(_) => rewrite!(Longlong, i64, |a: i64, b: i64| a == b),
        NcValue::Ulonglong(_) => rewrite!(Ulonglong, u64, |a: u64, b: u64| a == b),
        NcValue::Float(_) => rewrite!(Float, f32, |a: f32, b: f32| {
            a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
        }),
        NcValue::Double(_) => rewrite!(Double, f64, |a: f64, b: f64| {
            a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
        }),
        _ => Err("Missing markers must be numeric values".into()),
    }
}

pub fn rewrite_netcdf_marker_values<T: NcTypeDescriptor + Copy>(
    file: &mut netcdf::FileMut,
    name: &str,
    replacements: &[(T, T)],
    matches: impl Fn(T, T) -> bool,
) -> Result<u64, String> {
    let shape = file
        .variable(name)
        .ok_or_else(|| "Fill-value dataset is no longer available".to_owned())?
        .dimensions()
        .iter()
        .map(netcdf::Dimension::len)
        .collect::<Vec<_>>();
    if shape.is_empty() {
        let mut variable = file
            .variable_mut(name)
            .ok_or_else(|| "Missing-value dataset is no longer available".to_owned())?;
        let current = variable.get_value::<T, _>(..).map_err(|e| e.to_string())?;
        if let Some(index) = replacements
            .iter()
            .position(|(old, _)| matches(current, *old))
        {
            variable
                .put_values(&[replacements[index].1], ..)
                .map_err(|e| e.to_string())?;
            return Ok(1);
        }
        return Ok(0);
    }
    let width = *shape.last().expect("shape is not empty");
    let prefix = &shape[..shape.len() - 1];
    let rows = prefix
        .iter()
        .try_fold(1usize, |total, &size| total.checked_mul(size))
        .ok_or_else(|| "Dataset is too large to rewrite".to_owned())?;
    let mut rewritten = 0;
    for row in 0..rows {
        let mut position = vec![0; prefix.len()];
        let mut remaining = row;
        for axis in (0..prefix.len()).rev() {
            position[axis] = remaining % prefix[axis];
            remaining /= prefix[axis];
        }
        for offset in (0..width).step_by(FILL_CHUNK) {
            let length = (width - offset).min(FILL_CHUNK);
            let mut start = position.clone();
            start.push(offset);
            let mut count = vec![1; shape.len()];
            *count.last_mut().expect("shape is not empty") = length;
            let mut values = {
                let variable = file
                    .variable_mut(name)
                    .ok_or_else(|| "Missing-value dataset is no longer available".to_owned())?;
                variable
                    .get_values::<T, _>((start.clone(), count.clone()))
                    .map_err(|e| e.to_string())?
            };
            let mut changed = false;
            for value in &mut values {
                if let Some(index) = replacements
                    .iter()
                    .position(|(old, _)| matches(*value, *old))
                {
                    *value = replacements[index].1;
                    rewritten += 1;
                    changed = true;
                }
            }
            if changed {
                let mut variable = file
                    .variable_mut(name)
                    .ok_or_else(|| "Missing-value dataset is no longer available".to_owned())?;
                variable
                    .put_values(&values, (start, count))
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(rewritten)
}

pub fn rewrite_netcdf_markers(
    file: &mut netcdf::FileMut,
    name: &str,
    old: &[NcValue],
    new: &[NcValue],
) -> Result<u64, String> {
    if old.is_empty() || old.len() != new.len() {
        return Err("Missing marker and replacement counts must match".into());
    }
    macro_rules! rewrite {
        ($variant:ident, $ty:ty, $matches:expr) => {{
            let old = old
                .iter()
                .map(|value| match value {
                    NcValue::$variant(value) => Ok(*value),
                    _ => Err("Missing markers must keep the dataset's numeric type".to_owned()),
                })
                .collect::<Result<Vec<$ty>, _>>()?;
            let new = new
                .iter()
                .map(|value| match value {
                    NcValue::$variant(value) => Ok(*value),
                    _ => Err("Missing markers must keep the dataset's numeric type".to_owned()),
                })
                .collect::<Result<Vec<$ty>, _>>()?;
            let replacements = old.into_iter().zip(new).collect::<Vec<_>>();
            rewrite_netcdf_marker_values(file, name, &replacements, $matches)
        }};
    }
    match old.first().expect("markers are nonempty") {
        NcValue::Schar(_) => rewrite!(Schar, i8, |a: i8, b: i8| a == b),
        NcValue::Uchar(_) => rewrite!(Uchar, u8, |a: u8, b: u8| a == b),
        NcValue::Short(_) => rewrite!(Short, i16, |a: i16, b: i16| a == b),
        NcValue::Ushort(_) => rewrite!(Ushort, u16, |a: u16, b: u16| a == b),
        NcValue::Int(_) => rewrite!(Int, i32, |a: i32, b: i32| a == b),
        NcValue::Uint(_) => rewrite!(Uint, u32, |a: u32, b: u32| a == b),
        NcValue::Longlong(_) => rewrite!(Longlong, i64, |a: i64, b: i64| a == b),
        NcValue::Ulonglong(_) => rewrite!(Ulonglong, u64, |a: u64, b: u64| a == b),
        NcValue::Float(_) => rewrite!(Float, f32, |a: f32, b: f32| {
            a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
        }),
        NcValue::Double(_) => rewrite!(Double, f64, |a: f64, b: f64| {
            a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
        }),
        _ => Err("Missing markers must be numeric values".into()),
    }
}
