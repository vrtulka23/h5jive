//! Native NETCDF helpers behind the format-neutral File facade.
mod values;
pub(crate) use values::{netcdf_type_is_numeric, read_netcdf_scalar_text, read_netcdf_text_values};
mod attributes;
pub(crate) use attributes::{format_netcdf_attribute, netcdf_numeric_attribute};
