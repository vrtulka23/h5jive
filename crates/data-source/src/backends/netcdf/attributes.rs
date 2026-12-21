//! Native NETCDF attributes operations.
use crate::formats::format_values;
use netcdf_reader::NcAttrValue;

pub(crate) fn format_netcdf_attribute(value: &NcAttrValue) -> String {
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

pub(crate) fn netcdf_numeric_attribute(value: &NcAttrValue) -> Vec<f64> {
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
