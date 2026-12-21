//! Native HDF5 helpers behind the format-neutral File facade.
mod values;
pub(crate) use values::{
    normalize_dataset_numeric_value, normalize_h5_cell_value, read_h5_cell_text,
    read_h5_scalar_text, read_h5_text_values, write_h5_cell_value,
};
mod attributes;
pub(crate) use attributes::{read_h5_attributes, read_h5_fill_value};
mod tree;
pub(crate) use tree::children;
