//! Native NETCDF values operations.
use crate::{error, Result};
use netcdf_reader::{NcFile, NcType};

pub(crate) fn netcdf_type_is_numeric(datatype: &NcType) -> bool {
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

pub(crate) fn read_netcdf_scalar_text(file: &NcFile, path: &str) -> Result<String> {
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

pub(crate) fn read_netcdf_text_values(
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
