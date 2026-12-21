//! Native HDF5 values operations.
use crate::{error, Result};
use hdf5_metno::{
    types::{
        FixedAscii, FixedUnicode, FloatSize, IntSize, TypeDescriptor, VarLenAscii, VarLenUnicode,
    },
    Dataset as H5Dataset, Hyperslab, SliceOrIndex,
};
use ndarray::{ArrayD, IxDyn};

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

fn normalize_numeric_value(descriptor: &TypeDescriptor, text: &str) -> Result<String> {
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

pub(crate) fn normalize_dataset_numeric_value(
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

fn read_dataset_fill_value(dataset: &H5Dataset, descriptor: &TypeDescriptor) -> Result<String> {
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

fn read_numeric_cell(dataset: &H5Dataset, coordinates: &[usize]) -> Result<String> {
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

fn write_numeric_cell(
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

pub(crate) fn read_h5_scalar_text(dataset: &H5Dataset) -> Result<String> {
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

pub(crate) fn read_h5_text_values(dataset: &H5Dataset, limit: usize) -> Result<Vec<String>> {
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

fn normalize_h5_text_value(descriptor: &TypeDescriptor, text: &str) -> Result<String> {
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

fn read_h5_text_cell(dataset: &H5Dataset, coordinates: &[usize]) -> Result<String> {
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

fn write_h5_text_cell(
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

fn h5_type_is_numeric(descriptor: &TypeDescriptor) -> bool {
    matches!(
        descriptor,
        TypeDescriptor::Integer(_) | TypeDescriptor::Unsigned(_) | TypeDescriptor::Float(_)
    )
}

fn h5_type_is_text(descriptor: &TypeDescriptor) -> bool {
    matches!(
        descriptor,
        TypeDescriptor::FixedAscii(_)
            | TypeDescriptor::FixedUnicode(_)
            | TypeDescriptor::VarLenAscii
            | TypeDescriptor::VarLenUnicode
    )
}

pub(crate) fn read_h5_cell_text(dataset: &H5Dataset, coordinates: &[usize]) -> Result<String> {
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

pub(crate) fn normalize_h5_cell_value(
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

pub(crate) fn write_h5_cell_value(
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
