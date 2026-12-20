//! Attribute, tree, and numeric formatting helpers for the file adapters.
use super::*;

fn cell_selection(dataset: &H5Dataset, coordinates: &[usize]) -> Result<Option<Hyperslab>> {
    let shape = dataset.shape();
    if shape.is_empty() {
        return if coordinates.is_empty() {
            Ok(None)
        } else {
            Err(error("Cell coordinates are outside the dataset"))
        };
    }
    if coordinates.len() != shape.len()
        || coordinates
            .iter()
            .zip(&shape)
            .any(|(&index, &length)| index >= length)
    {
        return Err(error("Cell coordinates are outside the dataset"));
    }
    Ok(Some(Hyperslab::from(
        coordinates
            .iter()
            .map(|&index| SliceOrIndex::from(index..index + 1))
            .collect::<Vec<_>>(),
    )))
}

pub(super) fn normalize_numeric_value(descriptor: &TypeDescriptor, text: &str) -> Result<String> {
    macro_rules! parse_as {
        ($ty:ty) => {
            text.trim()
                .parse::<$ty>()
                .map(|value| value.to_string())
                .map_err(|_| error(format!("Invalid {descriptor} value: {text}")))
        };
    }
    match descriptor {
        TypeDescriptor::Integer(IntSize::U1) => parse_as!(i8),
        TypeDescriptor::Integer(IntSize::U2) => parse_as!(i16),
        TypeDescriptor::Integer(IntSize::U4) => parse_as!(i32),
        TypeDescriptor::Integer(IntSize::U8) => parse_as!(i64),
        TypeDescriptor::Unsigned(IntSize::U1) => parse_as!(u8),
        TypeDescriptor::Unsigned(IntSize::U2) => parse_as!(u16),
        TypeDescriptor::Unsigned(IntSize::U4) => parse_as!(u32),
        TypeDescriptor::Unsigned(IntSize::U8) => parse_as!(u64),
        TypeDescriptor::Float(FloatSize::U4) => parse_as!(f32),
        TypeDescriptor::Float(FloatSize::U8) => parse_as!(f64),
        _ => Err(error(format!(
            "Editing {descriptor} values is not supported"
        ))),
    }
}

pub(super) fn normalize_dataset_numeric_value(
    dataset: &H5Dataset,
    descriptor: &TypeDescriptor,
    text: &str,
) -> Result<String> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("fill") {
        return read_dataset_fill_value(dataset, descriptor);
    }
    let special = if text.eq_ignore_ascii_case("nan") {
        Some(f64::NAN)
    } else if text.eq_ignore_ascii_case("+inf")
        || text.eq_ignore_ascii_case("inf")
        || text.eq_ignore_ascii_case("+infinity")
        || text.eq_ignore_ascii_case("infinity")
    {
        Some(f64::INFINITY)
    } else if text.eq_ignore_ascii_case("-inf") || text.eq_ignore_ascii_case("-infinity") {
        Some(f64::NEG_INFINITY)
    } else {
        None
    };
    if let Some(value) = special {
        return match descriptor {
            TypeDescriptor::Float(FloatSize::U4) => Ok((value as f32).to_string()),
            TypeDescriptor::Float(FloatSize::U8) => Ok(value.to_string()),
            _ => Err(error("NaN and infinities require a floating-point dataset")),
        };
    }
    normalize_numeric_value(descriptor, text)
}

pub(super) fn read_dataset_fill_value(
    dataset: &H5Dataset,
    descriptor: &TypeDescriptor,
) -> Result<String> {
    let attribute = dataset
        .attr("_FillValue")
        .map_err(|_| error("This dataset has no _FillValue attribute"))?;
    if attribute.size() != 1 {
        return Err(error("The _FillValue attribute must contain one value"));
    }
    let fill_type = attribute
        .dtype()
        .map_err(error)?
        .to_descriptor()
        .map_err(error)?;
    if &fill_type != descriptor {
        return Err(error("The _FillValue type does not match the dataset type"));
    }
    macro_rules! read_as {
        ($ty:ty) => {
            attribute
                .read_raw::<$ty>()
                .map_err(error)?
                .into_iter()
                .next()
                .map(|value| value.to_string())
                .ok_or_else(|| error("The _FillValue attribute is empty"))
        };
    }
    match descriptor {
        TypeDescriptor::Integer(IntSize::U1) => read_as!(i8),
        TypeDescriptor::Integer(IntSize::U2) => read_as!(i16),
        TypeDescriptor::Integer(IntSize::U4) => read_as!(i32),
        TypeDescriptor::Integer(IntSize::U8) => read_as!(i64),
        TypeDescriptor::Unsigned(IntSize::U1) => read_as!(u8),
        TypeDescriptor::Unsigned(IntSize::U2) => read_as!(u16),
        TypeDescriptor::Unsigned(IntSize::U4) => read_as!(u32),
        TypeDescriptor::Unsigned(IntSize::U8) => read_as!(u64),
        TypeDescriptor::Float(FloatSize::U4) => read_as!(f32),
        TypeDescriptor::Float(FloatSize::U8) => read_as!(f64),
        _ => Err(error(format!(
            "Editing {descriptor} values is not supported"
        ))),
    }
}

pub(super) fn read_numeric_cell(dataset: &H5Dataset, coordinates: &[usize]) -> Result<String> {
    let descriptor = dataset
        .dtype()
        .map_err(error)?
        .to_descriptor()
        .map_err(error)?;
    macro_rules! read_as {
        ($ty:ty) => {{
            if let Some(selection) = cell_selection(dataset, coordinates)? {
                dataset
                    .read_slice::<$ty, _, IxDyn>(selection)
                    .map_err(error)?
                    .into_raw_vec_and_offset()
                    .0
                    .into_iter()
                    .next()
                    .ok_or_else(|| error("Cell read returned no value"))
                    .map(|value| value.to_string())
            } else {
                dataset
                    .read_scalar::<$ty>()
                    .map(|value| value.to_string())
                    .map_err(error)
            }
        }};
    }
    match descriptor {
        TypeDescriptor::Integer(IntSize::U1) => read_as!(i8),
        TypeDescriptor::Integer(IntSize::U2) => read_as!(i16),
        TypeDescriptor::Integer(IntSize::U4) => read_as!(i32),
        TypeDescriptor::Integer(IntSize::U8) => read_as!(i64),
        TypeDescriptor::Unsigned(IntSize::U1) => read_as!(u8),
        TypeDescriptor::Unsigned(IntSize::U2) => read_as!(u16),
        TypeDescriptor::Unsigned(IntSize::U4) => read_as!(u32),
        TypeDescriptor::Unsigned(IntSize::U8) => read_as!(u64),
        TypeDescriptor::Float(FloatSize::U4) => read_as!(f32),
        TypeDescriptor::Float(FloatSize::U8) => read_as!(f64),
        _ => Err(error(format!(
            "Editing {descriptor} values is not supported"
        ))),
    }
}

pub(super) fn write_numeric_cell(
    dataset: &H5Dataset,
    coordinates: &[usize],
    descriptor: &TypeDescriptor,
    text: &str,
) -> Result<()> {
    let shape = vec![1; coordinates.len()];
    macro_rules! write_as {
        ($ty:ty) => {{
            let value = text.parse::<$ty>().map_err(error)?;
            if let Some(selection) = cell_selection(dataset, coordinates)? {
                let values = ArrayD::from_elem(IxDyn(&shape), value);
                dataset.write_slice(values.view(), selection).map_err(error)
            } else {
                dataset.write_scalar(&value).map_err(error)
            }
        }};
    }
    match descriptor {
        TypeDescriptor::Integer(IntSize::U1) => write_as!(i8),
        TypeDescriptor::Integer(IntSize::U2) => write_as!(i16),
        TypeDescriptor::Integer(IntSize::U4) => write_as!(i32),
        TypeDescriptor::Integer(IntSize::U8) => write_as!(i64),
        TypeDescriptor::Unsigned(IntSize::U1) => write_as!(u8),
        TypeDescriptor::Unsigned(IntSize::U2) => write_as!(u16),
        TypeDescriptor::Unsigned(IntSize::U4) => write_as!(u32),
        TypeDescriptor::Unsigned(IntSize::U8) => write_as!(u64),
        TypeDescriptor::Float(FloatSize::U4) => write_as!(f32),
        TypeDescriptor::Float(FloatSize::U8) => write_as!(f64),
        _ => Err(error(format!(
            "Editing {descriptor} values is not supported"
        ))),
    }
}

pub(super) fn find_entry<'a>(root: &'a Entry, path: &str) -> Option<&'a Entry> {
    if root.path == path {
        return Some(root);
    }
    root.children
        .iter()
        .find_map(|child| find_entry(child, path))
}
pub(super) fn netcdf_type_is_numeric(datatype: &NcType) -> bool {
    matches!(
        datatype,
        NcType::Byte
            | NcType::Short
            | NcType::Int
            | NcType::Float
            | NcType::Double
            | NcType::UByte
            | NcType::UShort
            | NcType::UInt
            | NcType::Int64
            | NcType::UInt64
    )
}
pub(super) fn read_h5_fill_value(attribute: &H5Attribute) -> Option<f64> {
    if attribute.size() == 1 {
        attribute.read_raw::<f64>().ok()?.into_iter().next()
    } else {
        None
    }
}

pub(super) fn read_h5_scalar_text(dataset: &H5Dataset) -> Result<String> {
    if !dataset.shape().is_empty() {
        return Err(error("dataset is not scalar"));
    }
    let descriptor = dataset
        .dtype()
        .map_err(error)?
        .to_descriptor()
        .map_err(error)?;
    match &descriptor {
        TypeDescriptor::Integer(_) => dataset
            .read_scalar::<i64>()
            .map(|value| value.to_string())
            .map_err(error),
        TypeDescriptor::Unsigned(_) => dataset
            .read_scalar::<u64>()
            .map(|value| value.to_string())
            .map_err(error),
        TypeDescriptor::Float(FloatSize::U4) => dataset
            .read_scalar::<f32>()
            .map(|value| value.to_string())
            .map_err(error),
        TypeDescriptor::Float(FloatSize::U8) => dataset
            .read_scalar::<f64>()
            .map(|value| value.to_string())
            .map_err(error),
        TypeDescriptor::Boolean => dataset
            .read_scalar::<bool>()
            .map(|value| value.to_string())
            .map_err(error),
        TypeDescriptor::FixedAscii(length) if *length <= 256 => dataset
            .read_scalar::<FixedAscii<256>>()
            .map(|value| value.as_str().to_owned())
            .map_err(error),
        TypeDescriptor::FixedUnicode(length) if *length <= 256 => dataset
            .read_scalar::<FixedUnicode<256>>()
            .map(|value| value.as_str().to_owned())
            .map_err(error),
        TypeDescriptor::VarLenAscii => dataset
            .read_scalar::<VarLenAscii>()
            .map(|value| value.as_str().to_owned())
            .map_err(error),
        TypeDescriptor::VarLenUnicode => dataset
            .read_scalar::<VarLenUnicode>()
            .map(|value| value.as_str().to_owned())
            .map_err(error),
        _ => Err(error(format!(
            "Scalar display for {descriptor} is not supported"
        ))),
    }
}

pub(super) fn read_netcdf_scalar_text(file: &NcFile, path: &str) -> Result<String> {
    let name = path.trim_start_matches('/');
    let variable = file.variable(name).map_err(error)?;
    if !variable.shape().is_empty() {
        return Err(error("variable is not scalar"));
    }
    if matches!(variable.dtype(), NcType::Char | NcType::String) {
        return file.read_variable_as_string(name).map_err(error);
    }
    file.read_variable_as_f64(name)
        .map_err(error)?
        .iter()
        .next()
        .map(ToString::to_string)
        .ok_or_else(|| error("scalar variable has no value"))
}

pub(super) fn read_h5_text_values(dataset: &H5Dataset, limit: usize) -> Result<Vec<String>> {
    let count = dataset
        .shape()
        .iter()
        .try_fold(1usize, |total, &length| total.checked_mul(length))
        .ok_or_else(|| error("dataset size overflow"))?;
    if count > limit {
        return Err(error(format!(
            "dataset has {count} values; limit is {limit}"
        )));
    }
    let descriptor = dataset
        .dtype()
        .map_err(error)?
        .to_descriptor()
        .map_err(error)?;
    match &descriptor {
        TypeDescriptor::FixedAscii(length) if *length <= 256 => dataset
            .read_raw::<FixedAscii<256>>()
            .map(|values| {
                values
                    .iter()
                    .map(|value| value.as_str().to_owned())
                    .collect()
            })
            .map_err(error),
        TypeDescriptor::FixedUnicode(length) if *length <= 256 => dataset
            .read_raw::<FixedUnicode<256>>()
            .map(|values| {
                values
                    .iter()
                    .map(|value| value.as_str().to_owned())
                    .collect()
            })
            .map_err(error),
        TypeDescriptor::VarLenAscii => dataset
            .read_raw::<VarLenAscii>()
            .map(|values| {
                values
                    .iter()
                    .map(|value| value.as_str().to_owned())
                    .collect()
            })
            .map_err(error),
        TypeDescriptor::VarLenUnicode => dataset
            .read_raw::<VarLenUnicode>()
            .map(|values| {
                values
                    .iter()
                    .map(|value| value.as_str().to_owned())
                    .collect()
            })
            .map_err(error),
        TypeDescriptor::Boolean => dataset
            .read_raw::<bool>()
            .map(|values| values.into_iter().map(|value| value.to_string()).collect())
            .map_err(error),
        _ => Err(error(format!(
            "Text display for {descriptor} is not supported"
        ))),
    }
}

pub(super) fn read_netcdf_text_values(
    file: &NcFile,
    path: &str,
    limit: usize,
) -> Result<Vec<String>> {
    let name = path.trim_start_matches('/');
    let variable = file.variable(name).map_err(error)?;
    let count = variable
        .shape()
        .iter()
        .try_fold(1usize, |total, &length| total.checked_mul(length as usize));
    let count = count.ok_or_else(|| error("variable size overflow"))?;
    if count > limit {
        return Err(error(format!(
            "variable has {count} values; limit is {limit}"
        )));
    }
    if matches!(variable.dtype(), NcType::Char | NcType::String) {
        return file.read_variable_as_strings(name).map_err(error);
    }
    Err(error(format!(
        "Text display for {:?} is not supported",
        variable.dtype()
    )))
}

pub(super) fn normalize_h5_text_value(descriptor: &TypeDescriptor, text: &str) -> Result<String> {
    if text.contains('\0') {
        return Err(error("HDF5 text values cannot contain NUL characters"));
    }
    match descriptor {
        TypeDescriptor::FixedAscii(length) => {
            if text.len() > *length || *length > 256 {
                return Err(error(format!(
                    "Text exceeds the dataset's fixed ASCII capacity of {length} bytes"
                )));
            }
            FixedAscii::<256>::from_ascii(text).map_err(error)?;
        }
        TypeDescriptor::FixedUnicode(length) => {
            if text.len() > *length || *length > 256 {
                return Err(error(format!(
                    "Text exceeds the dataset's fixed Unicode capacity of {length} bytes"
                )));
            }
            text.parse::<FixedUnicode<256>>().map_err(error)?;
        }
        TypeDescriptor::VarLenAscii => {
            VarLenAscii::from_ascii(text).map_err(error)?;
        }
        TypeDescriptor::VarLenUnicode => {
            text.parse::<VarLenUnicode>().map_err(error)?;
        }
        _ => {
            return Err(error(format!(
                "Editing {descriptor} text values is not supported"
            )))
        }
    }
    Ok(text.to_owned())
}

pub(super) fn read_h5_text_cell(dataset: &H5Dataset, coordinates: &[usize]) -> Result<String> {
    let descriptor = dataset
        .dtype()
        .map_err(error)?
        .to_descriptor()
        .map_err(error)?;
    let selection = cell_selection(dataset, coordinates)?;
    macro_rules! read_as {
        ($ty:ty) => {{
            if let Some(selection) = selection.clone() {
                dataset
                    .read_slice::<$ty, _, IxDyn>(selection)
                    .map_err(error)?
                    .into_raw_vec_and_offset()
                    .0
                    .into_iter()
                    .next()
                    .ok_or_else(|| error("Cell read returned no value"))
                    .map(|value| value.as_str().to_owned())
            } else {
                dataset
                    .read_scalar::<$ty>()
                    .map(|value| value.as_str().to_owned())
                    .map_err(error)
            }
        }};
    }
    match &descriptor {
        TypeDescriptor::FixedAscii(length) if *length <= 256 => read_as!(FixedAscii<256>),
        TypeDescriptor::FixedUnicode(length) if *length <= 256 => read_as!(FixedUnicode<256>),
        TypeDescriptor::VarLenAscii => read_as!(VarLenAscii),
        TypeDescriptor::VarLenUnicode => read_as!(VarLenUnicode),
        _ => Err(error(format!(
            "Editing {descriptor} text values is not supported"
        ))),
    }
}

pub(super) fn write_h5_text_cell(
    dataset: &H5Dataset,
    coordinates: &[usize],
    descriptor: &TypeDescriptor,
    text: &str,
) -> Result<()> {
    let selection = cell_selection(dataset, coordinates)?;
    let shape = vec![1; coordinates.len()];
    macro_rules! write_as {
        ($ty:ty, $value:expr) => {{
            if let Some(selection) = selection.clone() {
                let values = ArrayD::from_elem(IxDyn(&shape), $value);
                dataset.write_slice(values.view(), selection).map_err(error)
            } else {
                dataset.write_scalar(&$value).map_err(error)
            }
        }};
    }
    match descriptor {
        TypeDescriptor::FixedAscii(length) if *length <= 256 => write_as!(
            FixedAscii<256>,
            FixedAscii::<256>::from_ascii(text).map_err(error)?
        ),
        TypeDescriptor::FixedUnicode(length) if *length <= 256 => write_as!(
            FixedUnicode<256>,
            text.parse::<FixedUnicode<256>>().map_err(error)?
        ),
        TypeDescriptor::VarLenAscii => {
            write_as!(VarLenAscii, VarLenAscii::from_ascii(text).map_err(error)?)
        }
        TypeDescriptor::VarLenUnicode => {
            write_as!(VarLenUnicode, text.parse::<VarLenUnicode>().map_err(error)?)
        }
        _ => Err(error(format!(
            "Editing {descriptor} text values is not supported"
        ))),
    }
}

pub(super) fn h5_type_is_numeric(descriptor: &TypeDescriptor) -> bool {
    matches!(
        descriptor,
        TypeDescriptor::Integer(_) | TypeDescriptor::Unsigned(_) | TypeDescriptor::Float(_)
    )
}

pub(super) fn h5_type_is_text(descriptor: &TypeDescriptor) -> bool {
    matches!(
        descriptor,
        TypeDescriptor::FixedAscii(_)
            | TypeDescriptor::FixedUnicode(_)
            | TypeDescriptor::VarLenAscii
            | TypeDescriptor::VarLenUnicode
    )
}

pub(super) fn read_h5_cell_text(dataset: &H5Dataset, coordinates: &[usize]) -> Result<String> {
    let descriptor = dataset
        .dtype()
        .map_err(error)?
        .to_descriptor()
        .map_err(error)?;
    if h5_type_is_numeric(&descriptor) {
        read_numeric_cell(dataset, coordinates)
    } else if h5_type_is_text(&descriptor) {
        read_h5_text_cell(dataset, coordinates)
    } else {
        Err(error(format!(
            "Editing {descriptor} values is not supported"
        )))
    }
}

pub(super) fn normalize_h5_cell_value(
    dataset: &H5Dataset,
    descriptor: &TypeDescriptor,
    text: &str,
) -> Result<String> {
    if h5_type_is_numeric(descriptor) {
        normalize_dataset_numeric_value(dataset, descriptor, text)
    } else if h5_type_is_text(descriptor) {
        normalize_h5_text_value(descriptor, text)
    } else {
        Err(error(format!(
            "Editing {descriptor} values is not supported"
        )))
    }
}

pub(super) fn write_h5_cell_value(
    dataset: &H5Dataset,
    coordinates: &[usize],
    descriptor: &TypeDescriptor,
    text: &str,
) -> Result<()> {
    if h5_type_is_numeric(descriptor) {
        write_numeric_cell(dataset, coordinates, descriptor, text)
    } else if h5_type_is_text(descriptor) {
        write_h5_text_cell(dataset, coordinates, descriptor, text)
    } else {
        Err(error(format!(
            "Editing {descriptor} values is not supported"
        )))
    }
}

pub(super) fn read_h5_attributes(
    names: Vec<String>,
    mut open: impl FnMut(&str) -> hdf5_metno::Result<H5Attribute>,
) -> Result<Vec<AttributeValue>> {
    names
        .into_iter()
        .map(|name| {
            let attribute = open(&name).map_err(error)?;
            let datatype = attribute.dtype().map_err(error)?;
            let descriptor = datatype.to_descriptor().map_err(error)?;
            let float_values = if matches!(&descriptor, TypeDescriptor::Float(_)) {
                attribute.read_raw::<f64>().ok()
            } else {
                None
            };
            let value = if let Some(values) = &float_values {
                format_numbers(values)
            } else if let TypeDescriptor::FixedAscii(length) = descriptor {
                read_h5_fixed_strings(&attribute, length)
                    .map(|values| format_strings(values.iter().map(String::as_str)))
                    .unwrap_or_else(|| format!("<{descriptor}; shape {:?}>", attribute.shape()))
            } else if let TypeDescriptor::FixedUnicode(length) = descriptor {
                read_h5_fixed_strings(&attribute, length)
                    .map(|values| format_strings(values.iter().map(String::as_str)))
                    .unwrap_or_else(|| format!("<{descriptor}; shape {:?}>", attribute.shape()))
            } else if matches!(descriptor, TypeDescriptor::Integer(_)) {
                attribute
                    .read_raw::<i64>()
                    .ok()
                    .map(|values| format_values(&values))
                    .unwrap_or_else(|| format!("<{descriptor}; shape {:?}>", attribute.shape()))
            } else if matches!(descriptor, TypeDescriptor::Unsigned(_)) {
                attribute
                    .read_raw::<u64>()
                    .ok()
                    .map(|values| format_values(&values))
                    .unwrap_or_else(|| format!("<{descriptor}; shape {:?}>", attribute.shape()))
            } else if matches!(descriptor, TypeDescriptor::Boolean) {
                attribute
                    .read_raw::<bool>()
                    .ok()
                    .map(|values| format_values(&values))
                    .unwrap_or_else(|| format!("<{descriptor}; shape {:?}>", attribute.shape()))
            } else if let Ok(values) = attribute.read_raw::<VarLenUnicode>() {
                format_strings(values.iter().map(|value| value.as_str()))
            } else if let Ok(values) = attribute.read_raw::<VarLenAscii>() {
                format_strings(values.iter().map(|value| value.as_str()))
            } else if let Ok(values) = attribute.read_raw::<f64>() {
                format_numbers(&values)
            } else {
                format!("<{descriptor}; shape {:?}>", attribute.shape())
            };
            Ok(AttributeValue {
                name,
                value,
                float_values,
            })
        })
        .collect()
}

fn read_h5_fixed_strings(attribute: &H5Attribute, length: usize) -> Option<Vec<String>> {
    if length == 0 {
        return None;
    }
    let count = attribute.size();
    let mut bytes = vec![0_u8; count.checked_mul(length)?];
    let datatype = attribute.dtype().ok()?;
    let status = hdf5_metno::sync::sync(|| unsafe {
        hdf5_metno_sys::h5a::H5Aread(attribute.id(), datatype.id(), bytes.as_mut_ptr().cast())
    });
    if status < 0 {
        return None;
    }
    Some(
        bytes
            .chunks_exact(length)
            .map(|chunk| {
                let end = chunk
                    .iter()
                    .rposition(|&byte| byte != 0)
                    .map_or(0, |index| index + 1);
                String::from_utf8_lossy(&chunk[..end]).into_owned()
            })
            .collect(),
    )
}
pub(super) fn format_strings<'a>(values: impl Iterator<Item = &'a str>) -> String {
    let values: Vec<&str> = values.take(65).collect();
    if values.len() == 1 {
        values[0].to_owned()
    } else {
        format!(
            "[{}{}]",
            values
                .iter()
                .take(64)
                .copied()
                .collect::<Vec<_>>()
                .join(", "),
            if values.len() > 64 { ", …" } else { "" }
        )
    }
}
pub(super) fn format_numbers(values: &[f64]) -> String {
    format_values(values)
}
pub(super) fn format_values<T: ToString>(values: &[T]) -> String {
    if values.len() == 1 {
        values[0].to_string()
    } else {
        format!(
            "[{}{}]",
            values
                .iter()
                .take(64)
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            if values.len() > 64 { ", …" } else { "" }
        )
    }
}
pub(super) fn format_netcdf_attribute(value: &NcAttrValue) -> String {
    match value {
        NcAttrValue::Chars(text) => text.clone(),
        NcAttrValue::Strings(values) => format_values(values),
        NcAttrValue::Bytes(values) => format_values(values),
        NcAttrValue::Shorts(values) => format_values(values),
        NcAttrValue::Ints(values) => format_values(values),
        NcAttrValue::Floats(values) => format_values(values),
        NcAttrValue::Doubles(values) => format_values(values),
        NcAttrValue::UBytes(values) => format_values(values),
        NcAttrValue::UShorts(values) => format_values(values),
        NcAttrValue::UInts(values) => format_values(values),
        NcAttrValue::Int64s(values) => format_values(values),
        NcAttrValue::UInt64s(values) => format_values(values),
    }
}

pub(super) fn netcdf_numeric_attribute(value: &NcAttrValue) -> Vec<f64> {
    macro_rules! numbers {
        ($values:expr) => {
            $values.iter().map(|&value| value as f64).collect()
        };
    }
    match value {
        NcAttrValue::Bytes(values) => numbers!(values),
        NcAttrValue::Shorts(values) => numbers!(values),
        NcAttrValue::Ints(values) => numbers!(values),
        NcAttrValue::Floats(values) => numbers!(values),
        NcAttrValue::Doubles(values) => values.clone(),
        NcAttrValue::UBytes(values) => numbers!(values),
        NcAttrValue::UShorts(values) => numbers!(values),
        NcAttrValue::UInts(values) => numbers!(values),
        NcAttrValue::Int64s(values) => numbers!(values),
        NcAttrValue::UInt64s(values) => numbers!(values),
        NcAttrValue::Chars(_) | NcAttrValue::Strings(_) => Vec::new(),
    }
}
pub(super) fn children(
    group: &Group,
    path: &str,
    depth: usize,
    count: &mut usize,
    options: &OpenOptions,
) -> Result<Vec<Entry>> {
    if depth >= options.max_depth || *count >= options.max_objects {
        return Ok(vec![]);
    }
    let mut entries = Vec::new();
    let mut names = group.member_names().map_err(error)?;
    names.sort();
    for name in names {
        if *count >= options.max_objects {
            break;
        }
        *count += 1;
        let child_path = if path == "/" {
            format!("/{name}")
        } else {
            format!("{path}/{name}")
        };
        let (kind, is_dimension_scale) = match group.loc_type_by_name(&name) {
            Ok(LocationType::Group) => (Kind::Group, false),
            Ok(LocationType::Dataset) => match group.dataset(&name) {
                Ok(dataset) => (
                    Kind::Dataset {
                        shape: dataset.shape(),
                        numeric: dataset
                            .dtype()
                            .map(|dtype| dtype.conv_to::<f64>().is_some())
                            .unwrap_or(false),
                    },
                    h5_dimension_scale(&dataset),
                ),
                Err(_) => (Kind::Other, false),
            },
            _ => (Kind::Other, false),
        };
        let descendants = if matches!(kind, Kind::Group) {
            group
                .group(&name)
                .ok()
                .map(|child| children(&child, &child_path, depth + 1, count, options))
                .transpose()?
                .unwrap_or_default()
        } else {
            vec![]
        };
        entries.push(Entry {
            name,
            path: child_path,
            kind,
            is_dimension_scale,
            children: descendants,
        });
    }
    // Groups first, then datasets (and other entries), each section sorted alphabetically.
    entries.sort_by(|a, b| {
        let group_rank = |e: &Entry| {
            if matches!(e.kind, Kind::Group) {
                0u8
            } else {
                1u8
            }
        };
        group_rank(a)
            .cmp(&group_rank(b))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

fn h5_dimension_scale(dataset: &H5Dataset) -> bool {
    dataset.attr("CLASS").ok().is_some_and(|attribute| {
        attribute
            .read_raw::<FixedAscii<256>>()
            .ok()
            .is_some_and(|values| {
                values
                    .iter()
                    .any(|value| value.as_str().trim() == "DIMENSION_SCALE")
            })
            || attribute
                .read_raw::<VarLenAscii>()
                .ok()
                .is_some_and(|values| {
                    values
                        .iter()
                        .any(|value| value.as_str().trim() == "DIMENSION_SCALE")
                })
    })
}
