//! Native HDF5 attributes operations.
use crate::{
    error,
    formats::{format_numbers, format_strings, format_values},
    AttributeValue, Result,
};
use hdf5_metno::{
    types::{TypeDescriptor, VarLenAscii, VarLenUnicode},
    Attribute as H5Attribute,
};

pub(crate) fn read_h5_fill_value(attribute: &H5Attribute) -> Option<f64> {
    if attribute.size() == 1 {
        attribute.read_raw::<f64>().ok()?.into_iter().next()
    } else {
        None
    }
}

pub(crate) fn read_h5_attributes(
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
