//! Backend-neutral extraction for DIPL data patterns.
//!
//! This module owns all format-specific traversal. It records the logical
//! group/dataset structure, primitive datatypes, attributes, selected values,
//! and NetCDF named dimensions. Features outside the initial data pattern
//! profile return an explicit error instead of being silently omitted.

use crate::{canonical_path, display_path};
use hdf5_metno::{
    types::{FixedAscii, FixedUnicode, TypeDescriptor, VarLenAscii, VarLenUnicode},
    File as H5File, Group as H5Group, IndexType, IterationOrder, LinkType,
};
use netcdf_reader::{NcAttrValue, NcAttribute, NcFile, NcFormat, NcGroup, NcType, NcVariable};
use std::{collections::BTreeMap, path::Path};

const MAX_FIXED_STRING_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataPatternFormat {
    Hdf5,
    Netcdf4,
    NetcdfClassic,
}

impl DataPatternFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hdf5 => "hdf5",
            Self::Netcdf4 => "netcdf4",
            Self::NetcdfClassic => "netcdf-classic",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "hdf5" => Some(Self::Hdf5),
            "netcdf4" => Some(Self::Netcdf4),
            "netcdf-classic" => Some(Self::NetcdfClassic),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataPatternOptions {
    pub include_dataset_values: bool,
    pub include_attributes: bool,
    pub include_attribute_values: bool,
    pub include_dimensions: bool,
    pub include_unlimited_dimensions: bool,
    pub max_dataset_values: usize,
    pub max_attribute_values: usize,
}

impl Default for DataPatternOptions {
    fn default() -> Self {
        Self {
            include_dataset_values: false,
            include_attributes: true,
            include_attribute_values: true,
            include_dimensions: true,
            include_unlimited_dimensions: false,
            max_dataset_values: 100_000,
            max_attribute_values: 100_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataPatternType {
    Bool,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Str,
}

impl DataPatternType {
    pub fn dipl_name(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::I8 => "int8",
            Self::U8 => "uint8",
            Self::I16 => "int16",
            Self::U16 => "uint16",
            Self::I32 => "int32",
            Self::U32 => "uint32",
            Self::I64 => "int64",
            Self::U64 => "uint64",
            Self::F32 => "float32",
            Self::F64 => "float64",
            Self::Str => "str",
        }
    }

    pub fn from_dipl_name(name: &str) -> Option<Self> {
        match name {
            "bool" => Some(Self::Bool),
            "int8" => Some(Self::I8),
            "uint8" => Some(Self::U8),
            "int16" => Some(Self::I16),
            "uint16" => Some(Self::U16),
            "int32" => Some(Self::I32),
            "uint32" => Some(Self::U32),
            "int64" => Some(Self::I64),
            "uint64" => Some(Self::U64),
            "float32" => Some(Self::F32),
            "float64" => Some(Self::F64),
            "str" => Some(Self::Str),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum DataPatternValue {
    Bool(bool),
    I8(i8),
    U8(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F32(f32),
    F64(f64),
    Str(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DataPatternFlags {
    pub optional: bool,
    pub required: bool,
    pub allow_extra: bool,
    pub ignore_value: bool,
    pub ignore_attributes: bool,
    pub ignore_dimensions: bool,
}

impl DataPatternFlags {
    pub fn is_default(self) -> bool {
        self == Self::default()
    }
}

impl PartialEq for DataPatternValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::F32(left), Self::F32(right)) => {
                left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan())
            }
            (Self::F64(left), Self::F64(right)) => {
                left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan())
            }
            _ => {
                std::mem::discriminant(self) == std::mem::discriminant(other)
                    && value_parts_equal(self, other)
            }
        }
    }
}

fn value_parts_equal(left: &DataPatternValue, right: &DataPatternValue) -> bool {
    match (left, right) {
        (DataPatternValue::Bool(left), DataPatternValue::Bool(right)) => left == right,
        (DataPatternValue::I8(left), DataPatternValue::I8(right)) => left == right,
        (DataPatternValue::U8(left), DataPatternValue::U8(right)) => left == right,
        (DataPatternValue::I16(left), DataPatternValue::I16(right)) => left == right,
        (DataPatternValue::U16(left), DataPatternValue::U16(right)) => left == right,
        (DataPatternValue::I32(left), DataPatternValue::I32(right)) => left == right,
        (DataPatternValue::U32(left), DataPatternValue::U32(right)) => left == right,
        (DataPatternValue::I64(left), DataPatternValue::I64(right)) => left == right,
        (DataPatternValue::U64(left), DataPatternValue::U64(right)) => left == right,
        (DataPatternValue::Str(left), DataPatternValue::Str(right)) => left == right,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataPatternAttribute {
    pub name: String,
    pub dtype: DataPatternType,
    pub shape: Vec<u64>,
    /// `None` records a known attribute whose value was intentionally omitted.
    pub value: Option<Vec<DataPatternValue>>,
    pub flags: DataPatternFlags,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataPatternDataset {
    pub name: String,
    pub dtype: DataPatternType,
    pub shape: Vec<u64>,
    /// `None` records a known dataset whose payload was intentionally omitted.
    pub value: Option<Vec<DataPatternValue>>,
    /// Absolute DIPL paths to dimension definitions, including the synthetic
    /// `__dims` component. Empty for HDF5 and when dimensions are disabled.
    pub dimensions: Vec<Vec<String>>,
    pub attributes: Vec<DataPatternAttribute>,
    pub flags: DataPatternFlags,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataPatternDimension {
    pub name: String,
    pub size: u64,
    pub unlimited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataPatternGroupNode {
    pub name: String,
    pub group: DataPatternGroup,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataPatternGroup {
    pub flags: DataPatternFlags,
    pub attributes: Vec<DataPatternAttribute>,
    pub dimensions: Vec<DataPatternDimension>,
    pub groups: Vec<DataPatternGroupNode>,
    pub datasets: Vec<DataPatternDataset>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiplDataPattern {
    pub format: DataPatternFormat,
    pub options: DataPatternOptions,
    pub root: DataPatternGroup,
}

pub fn extract_dipl_data_pattern(
    path: &Path,
    options: DataPatternOptions,
) -> Result<DiplDataPattern, String> {
    let path = canonical_path(path);
    match H5File::open(&path) {
        Ok(file) => {
            let root = file.group("/").map_err(|error| error.to_string())?;
            if root.attr("_NCProperties").is_ok() {
                drop(root);
                drop(file);
                extract_netcdf(&path, options)
            } else {
                extract_hdf5(&path, &root, options)
            }
        }
        Err(_) => extract_netcdf(&path, options),
    }
}

fn element_count(shape: &[u64]) -> Result<usize, String> {
    shape.iter().try_fold(1usize, |total, &size| {
        let size = usize::try_from(size).map_err(|_| "array extent exceeds this platform")?;
        total
            .checked_mul(size)
            .ok_or_else(|| "array element count overflows this platform".to_owned())
    })
}

fn hdf5_type(descriptor: &TypeDescriptor) -> Result<DataPatternType, String> {
    use hdf5_metno::types::{FloatSize, IntSize};
    Ok(match descriptor {
        TypeDescriptor::Boolean => DataPatternType::Bool,
        TypeDescriptor::Integer(IntSize::U1) => DataPatternType::I8,
        TypeDescriptor::Integer(IntSize::U2) => DataPatternType::I16,
        TypeDescriptor::Integer(IntSize::U4) => DataPatternType::I32,
        TypeDescriptor::Integer(IntSize::U8) => DataPatternType::I64,
        TypeDescriptor::Unsigned(IntSize::U1) => DataPatternType::U8,
        TypeDescriptor::Unsigned(IntSize::U2) => DataPatternType::U16,
        TypeDescriptor::Unsigned(IntSize::U4) => DataPatternType::U32,
        TypeDescriptor::Unsigned(IntSize::U8) => DataPatternType::U64,
        TypeDescriptor::Float(FloatSize::U4) => DataPatternType::F32,
        TypeDescriptor::Float(FloatSize::U8) => DataPatternType::F64,
        TypeDescriptor::FixedAscii(_)
        | TypeDescriptor::FixedUnicode(_)
        | TypeDescriptor::VarLenAscii
        | TypeDescriptor::VarLenUnicode => DataPatternType::Str,
        _ => {
            return Err(format!(
                "unsupported HDF5 datatype `{descriptor}`; compound, enum, array, reference, variable-length array, and other non-primitive types are outside the initial data pattern profile"
            ));
        }
    })
}

fn hdf5_attribute(
    path: &str,
    name: String,
    attribute: hdf5_metno::Attribute,
    options: DataPatternOptions,
) -> Result<DataPatternAttribute, String> {
    let descriptor = attribute
        .dtype()
        .and_then(|dtype| dtype.to_descriptor())
        .map_err(|error| format!("{path}: attribute {name}: {error}"))?;
    let dtype =
        hdf5_type(&descriptor).map_err(|error| format!("{path}: attribute {name}: {error}"))?;
    if attribute
        .space()
        .map_err(|error| error.to_string())?
        .is_null()
    {
        return Err(format!(
            "{path}: attribute {name}: null dataspaces are outside the initial DIPL data pattern profile"
        ));
    }
    let shape = attribute
        .shape()
        .into_iter()
        .map(|size| size as u64)
        .collect::<Vec<_>>();
    let value = if options.include_attribute_values {
        let count = element_count(&shape)?;
        if count > options.max_attribute_values {
            return Err(format!(
                "{path}: attribute {name} has {count} values, above the configured limit of {}",
                options.max_attribute_values
            ));
        }
        if count == 0 {
            None
        } else {
            Some(hdf5_attribute_values(&attribute, dtype).map_err(|error| {
                format!("{path}: attribute {name}: could not read values: {error}")
            })?)
        }
    } else {
        None
    };
    Ok(DataPatternAttribute {
        name,
        dtype,
        shape,
        value,
        flags: DataPatternFlags::default(),
    })
}

fn hdf5_values(
    dataset: &hdf5_metno::Dataset,
    dtype: DataPatternType,
) -> Result<Vec<DataPatternValue>, String> {
    macro_rules! numeric {
        ($ty:ty, $variant:ident) => {
            dataset
                .read_raw::<$ty>()
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(DataPatternValue::$variant)
                .collect()
        };
    }
    Ok(match dtype {
        DataPatternType::Bool => dataset
            .read_raw::<bool>()
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(DataPatternValue::Bool)
            .collect(),
        DataPatternType::I8 => numeric!(i8, I8),
        DataPatternType::U8 => numeric!(u8, U8),
        DataPatternType::I16 => numeric!(i16, I16),
        DataPatternType::U16 => numeric!(u16, U16),
        DataPatternType::I32 => numeric!(i32, I32),
        DataPatternType::U32 => numeric!(u32, U32),
        DataPatternType::I64 => numeric!(i64, I64),
        DataPatternType::U64 => numeric!(u64, U64),
        DataPatternType::F32 => numeric!(f32, F32),
        DataPatternType::F64 => numeric!(f64, F64),
        DataPatternType::Str => {
            let descriptor = dataset
                .dtype()
                .and_then(|dtype| dtype.to_descriptor())
                .map_err(|error| error.to_string())?;
            match descriptor {
                TypeDescriptor::FixedAscii(length) => {
                    if length > MAX_FIXED_STRING_BYTES {
                        return Err(format!(
                            "fixed-width ASCII length {length} exceeds the supported limit of {MAX_FIXED_STRING_BYTES} bytes"
                        ));
                    }
                    dataset
                        .read_raw::<FixedAscii<MAX_FIXED_STRING_BYTES>>()
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .map(|value| DataPatternValue::Str(value.as_str().to_owned()))
                        .collect()
                }
                TypeDescriptor::FixedUnicode(length) => {
                    if length > MAX_FIXED_STRING_BYTES {
                        return Err(format!(
                            "fixed-width Unicode length {length} exceeds the supported limit of {MAX_FIXED_STRING_BYTES} bytes"
                        ));
                    }
                    dataset
                        .read_raw::<FixedUnicode<MAX_FIXED_STRING_BYTES>>()
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .map(|value| DataPatternValue::Str(value.as_str().to_owned()))
                        .collect()
                }
                TypeDescriptor::VarLenUnicode => dataset
                    .read_raw::<VarLenUnicode>()
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .map(|value| DataPatternValue::Str(value.to_string()))
                    .collect(),
                TypeDescriptor::VarLenAscii => dataset
                    .read_raw::<VarLenAscii>()
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .map(|value| DataPatternValue::Str(value.to_string()))
                    .collect(),
                descriptor => {
                    return Err(format!("unsupported string datatype `{descriptor}`"));
                }
            }
        }
    })
}

fn hdf5_attribute_values(
    attribute: &hdf5_metno::Attribute,
    dtype: DataPatternType,
) -> Result<Vec<DataPatternValue>, String> {
    macro_rules! numeric {
        ($ty:ty, $variant:ident) => {
            attribute
                .read_raw::<$ty>()
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(DataPatternValue::$variant)
                .collect()
        };
    }
    Ok(match dtype {
        DataPatternType::Bool => attribute
            .read_raw::<bool>()
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(DataPatternValue::Bool)
            .collect(),
        DataPatternType::I8 => numeric!(i8, I8),
        DataPatternType::U8 => numeric!(u8, U8),
        DataPatternType::I16 => numeric!(i16, I16),
        DataPatternType::U16 => numeric!(u16, U16),
        DataPatternType::I32 => numeric!(i32, I32),
        DataPatternType::U32 => numeric!(u32, U32),
        DataPatternType::I64 => numeric!(i64, I64),
        DataPatternType::U64 => numeric!(u64, U64),
        DataPatternType::F32 => numeric!(f32, F32),
        DataPatternType::F64 => numeric!(f64, F64),
        DataPatternType::Str => {
            let descriptor = attribute
                .dtype()
                .and_then(|dtype| dtype.to_descriptor())
                .map_err(|error| error.to_string())?;
            match descriptor {
                TypeDescriptor::FixedAscii(length) => {
                    if length > MAX_FIXED_STRING_BYTES {
                        return Err(format!(
                            "fixed-width ASCII length {length} exceeds the supported limit of {MAX_FIXED_STRING_BYTES} bytes"
                        ));
                    }
                    attribute
                        .read_raw::<FixedAscii<MAX_FIXED_STRING_BYTES>>()
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .map(|value| DataPatternValue::Str(value.as_str().to_owned()))
                        .collect()
                }
                TypeDescriptor::FixedUnicode(length) => {
                    if length > MAX_FIXED_STRING_BYTES {
                        return Err(format!(
                            "fixed-width Unicode length {length} exceeds the supported limit of {MAX_FIXED_STRING_BYTES} bytes"
                        ));
                    }
                    attribute
                        .read_raw::<FixedUnicode<MAX_FIXED_STRING_BYTES>>()
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .map(|value| DataPatternValue::Str(value.as_str().to_owned()))
                        .collect()
                }
                TypeDescriptor::VarLenUnicode => attribute
                    .read_raw::<VarLenUnicode>()
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .map(|value| DataPatternValue::Str(value.to_string()))
                    .collect(),
                TypeDescriptor::VarLenAscii => attribute
                    .read_raw::<VarLenAscii>()
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .map(|value| DataPatternValue::Str(value.to_string()))
                    .collect(),
                descriptor => {
                    return Err(format!("unsupported string datatype `{descriptor}`"));
                }
            }
        }
    })
}

fn hdf5_attributes(
    group: &H5Group,
    path: &str,
    options: DataPatternOptions,
) -> Result<Vec<DataPatternAttribute>, String> {
    if !options.include_attributes {
        return Ok(Vec::new());
    }
    let mut names = group
        .attr_names()
        .map_err(|error| format!("{path}: {error}"))?;
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let attribute = group
                .attr(&name)
                .map_err(|error| format!("{path}: attribute {name}: {error}"))?;
            hdf5_attribute(path, name, attribute, options)
        })
        .collect()
}

fn hdf5_dataset_attributes(
    dataset: &hdf5_metno::Dataset,
    path: &str,
    options: DataPatternOptions,
) -> Result<Vec<DataPatternAttribute>, String> {
    if !options.include_attributes {
        return Ok(Vec::new());
    }
    let mut names = dataset
        .attr_names()
        .map_err(|error| format!("{path}: {error}"))?;
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let attribute = dataset
                .attr(&name)
                .map_err(|error| format!("{path}: attribute {name}: {error}"))?;
            hdf5_attribute(path, name, attribute, options)
        })
        .collect()
}

fn extract_hdf5(
    _file_path: &Path,
    root: &H5Group,
    options: DataPatternOptions,
) -> Result<DiplDataPattern, String> {
    Ok(DiplDataPattern {
        format: DataPatternFormat::Hdf5,
        options,
        root: hdf5_group(root, "/", options)?,
    })
}

fn hdf5_group(
    group: &H5Group,
    path: &str,
    options: DataPatternOptions,
) -> Result<DataPatternGroup, String> {
    let attributes = hdf5_attributes(group, path, options)?;
    let mut groups = Vec::new();
    let mut datasets = Vec::new();
    let mut links = group
        .links(IndexType::Name, IterationOrder::Increasing)
        .map_err(|error| format!("{path}: {error}"))?;
    links.sort_by(|left, right| left.0.cmp(&right.0));
    for (name, info) in links {
        let object_path = joined_path(path, &name);
        if info.link_type != LinkType::Hard {
            return Err(format!(
                "{object_path}: soft and external links are outside the initial DIPL data pattern profile"
            ));
        }
        if let Ok(child) = group.group(&name) {
            let link_count = child
                .loc_info()
                .map_err(|error| error.to_string())?
                .num_links;
            if link_count > 1 {
                return Err(format!(
                    "{object_path}: hard-link aliases are outside the initial DIPL data pattern profile"
                ));
            }
            groups.push(DataPatternGroupNode {
                name,
                group: hdf5_group(&child, &object_path, options)?,
            });
        } else if let Ok(dataset) = group.dataset(&name) {
            let link_count = dataset
                .loc_info()
                .map_err(|error| error.to_string())?
                .num_links;
            if link_count > 1 {
                return Err(format!(
                    "{object_path}: hard-link aliases are outside the initial DIPL data pattern profile"
                ));
            }
            let spaces = dataset.space().map_err(|error| error.to_string())?;
            if spaces.is_null() {
                return Err(format!(
                    "{object_path}: null dataspaces are outside the initial DIPL data pattern profile"
                ));
            }
            let shape = spaces
                .shape()
                .into_iter()
                .map(|size| size as u64)
                .collect::<Vec<_>>();
            let descriptor = dataset
                .dtype()
                .and_then(|dtype| dtype.to_descriptor())
                .map_err(|error| format!("{object_path}: {error}"))?;
            let dtype =
                hdf5_type(&descriptor).map_err(|error| format!("{object_path}: {error}"))?;
            let value = if options.include_dataset_values {
                let count = element_count(&shape)?;
                if count > options.max_dataset_values {
                    return Err(format!(
                        "{object_path}: dataset has {count} values, above the configured limit of {}",
                        options.max_dataset_values
                    ));
                }
                if count == 0 {
                    None
                } else {
                    Some(hdf5_values(&dataset, dtype).map_err(|error| {
                        format!("{object_path}: could not read dataset values: {error}")
                    })?)
                }
            } else {
                None
            };
            datasets.push(DataPatternDataset {
                name,
                dtype,
                shape,
                value,
                dimensions: Vec::new(),
                attributes: hdf5_dataset_attributes(&dataset, &object_path, options)?,
                flags: DataPatternFlags::default(),
            });
        } else {
            return Err(format!(
                "{object_path}: unsupported HDF5 object; only groups and datasets are in the initial data pattern profile"
            ));
        }
    }
    Ok(DataPatternGroup {
        flags: DataPatternFlags::default(),
        attributes,
        dimensions: Vec::new(),
        groups,
        datasets,
    })
}

fn netcdf_format(format: NcFormat) -> DataPatternFormat {
    match format {
        NcFormat::Nc4 | NcFormat::Nc4Classic => DataPatternFormat::Netcdf4,
        NcFormat::Classic | NcFormat::Offset64 | NcFormat::Cdf5 => DataPatternFormat::NetcdfClassic,
    }
}

fn extract_netcdf(path: &Path, options: DataPatternOptions) -> Result<DiplDataPattern, String> {
    let file = NcFile::open(path).map_err(|error| format!("{}: {error}", display_path(path)))?;
    let root = file.root_group().map_err(|error| error.to_string())?;
    let mut visible_dimensions = BTreeMap::new();
    Ok(DiplDataPattern {
        format: netcdf_format(file.format()),
        options,
        root: netcdf_group(&file, root, &[], &mut visible_dimensions, options)?,
    })
}

fn netcdf_group(
    file: &NcFile,
    group: &NcGroup,
    group_path: &[String],
    inherited_dimensions: &mut BTreeMap<String, Vec<String>>,
    options: DataPatternOptions,
) -> Result<DataPatternGroup, String> {
    let path = display_group_path(group_path);
    let attributes = if options.include_attributes {
        let mut attributes = group
            .attributes
            .iter()
            .map(|attribute| netcdf_attribute(&path, attribute, options))
            .collect::<Result<Vec<_>, _>>()?;
        attributes.sort_by(|left, right| left.name.cmp(&right.name));
        attributes
    } else {
        Vec::new()
    };

    let mut visible_dimensions = inherited_dimensions.clone();
    let mut dimensions = group
        .dimensions
        .iter()
        .map(|dimension| DataPatternDimension {
            name: dimension.name.clone(),
            size: dimension.size,
            unlimited: options.include_unlimited_dimensions && dimension.is_unlimited,
        })
        .collect::<Vec<_>>();
    dimensions.sort_by(|left, right| left.name.cmp(&right.name));
    if options.include_dimensions {
        for dimension in &dimensions {
            let mut target = group_path.to_vec();
            target.push("__dims".into());
            target.push(dimension.name.clone());
            visible_dimensions.insert(dimension.name.clone(), target);
        }
    }

    let mut variables = group.variables.iter().collect::<Vec<_>>();
    variables.sort_by(|left, right| left.name.cmp(&right.name));
    let datasets = variables
        .into_iter()
        .map(|variable| netcdf_variable(file, &path, variable, &visible_dimensions, options))
        .collect::<Result<Vec<_>, _>>()?;

    let mut groups = group.groups.iter().collect::<Vec<_>>();
    groups.sort_by(|left, right| left.name.cmp(&right.name));
    let groups = groups
        .into_iter()
        .map(|child| {
            let mut child_path = group_path.to_vec();
            child_path.push(child.name.clone());
            Ok(DataPatternGroupNode {
                name: child.name.clone(),
                group: netcdf_group(file, child, &child_path, &mut visible_dimensions, options)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(DataPatternGroup {
        flags: DataPatternFlags::default(),
        attributes,
        dimensions: if options.include_dimensions {
            dimensions
        } else {
            Vec::new()
        },
        groups,
        datasets,
    })
}

fn netcdf_type(dtype: &NcType) -> Result<DataPatternType, String> {
    Ok(match dtype {
        NcType::Byte => DataPatternType::I8,
        NcType::UByte => DataPatternType::U8,
        NcType::Short => DataPatternType::I16,
        NcType::UShort => DataPatternType::U16,
        NcType::Int => DataPatternType::I32,
        NcType::UInt => DataPatternType::U32,
        NcType::Int64 => DataPatternType::I64,
        NcType::UInt64 => DataPatternType::U64,
        NcType::Float => DataPatternType::F32,
        NcType::Double => DataPatternType::F64,
        NcType::String => DataPatternType::Str,
        NcType::Char => {
            return Err("NetCDF char variables are outside the initial data pattern profile; convert them to strings before exporting a data pattern".into());
        }
        NcType::Enum { .. }
        | NcType::Compound { .. }
        | NcType::Opaque { .. }
        | NcType::Array { .. }
        | NcType::VLen { .. } => {
            return Err(format!("unsupported NetCDF datatype {dtype:?}; user-defined types are outside the initial data pattern profile"));
        }
    })
}

fn netcdf_variable(
    file: &NcFile,
    group_path: &str,
    variable: &NcVariable,
    visible_dimensions: &BTreeMap<String, Vec<String>>,
    options: DataPatternOptions,
) -> Result<DataPatternDataset, String> {
    let path = joined_path(group_path, &variable.name);
    let shape = variable.shape();
    let dtype = netcdf_type(&variable.dtype).map_err(|error| format!("{path}: {error}"))?;
    let dimensions = if options.include_dimensions {
        variable
            .dimensions
            .iter()
            .map(|dimension| {
                visible_dimensions
                    .get(&dimension.name)
                    .cloned()
                    .ok_or_else(|| {
                        format!(
                            "{path}: cannot resolve NetCDF dimension `{}` to its declaring group",
                            dimension.name
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let attributes = if options.include_attributes {
        let mut attributes = variable
            .attributes
            .iter()
            .map(|attribute| netcdf_attribute(&path, attribute, options))
            .collect::<Result<Vec<_>, _>>()?;
        attributes.sort_by(|left, right| left.name.cmp(&right.name));
        attributes
    } else {
        Vec::new()
    };
    let value = if options.include_dataset_values {
        let count = element_count(&shape)?;
        if count > options.max_dataset_values {
            return Err(format!(
                "{path}: dataset has {count} values, above the configured limit of {}",
                options.max_dataset_values
            ));
        }
        if count == 0 {
            None
        } else {
            let values = read_netcdf_variable_values(file, &path, dtype)?;
            if values.len() != count {
                return Err(format!(
                    "{path}: read {} values but the dataset shape requires {count}",
                    values.len()
                ));
            }
            Some(values)
        }
    } else {
        None
    };
    Ok(DataPatternDataset {
        name: variable.name.clone(),
        dtype,
        shape,
        value,
        dimensions,
        attributes,
        flags: DataPatternFlags::default(),
    })
}

fn read_netcdf_variable_values(
    file: &NcFile,
    path: &str,
    dtype: DataPatternType,
) -> Result<Vec<DataPatternValue>, String> {
    let name = path.trim_start_matches('/');
    macro_rules! numeric {
        ($ty:ty, $variant:ident) => {
            file.read_variable::<$ty>(name)
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(DataPatternValue::$variant)
                .collect()
        };
    }
    Ok(match dtype {
        DataPatternType::Bool => {
            return Err("NetCDF has no native boolean variable type".into());
        }
        DataPatternType::I8 => numeric!(i8, I8),
        DataPatternType::U8 => numeric!(u8, U8),
        DataPatternType::I16 => numeric!(i16, I16),
        DataPatternType::U16 => numeric!(u16, U16),
        DataPatternType::I32 => numeric!(i32, I32),
        DataPatternType::U32 => numeric!(u32, U32),
        DataPatternType::I64 => numeric!(i64, I64),
        DataPatternType::U64 => numeric!(u64, U64),
        DataPatternType::F32 => numeric!(f32, F32),
        DataPatternType::F64 => numeric!(f64, F64),
        DataPatternType::Str => file
            .read_variable_as_strings(name)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(DataPatternValue::Str)
            .collect(),
    })
}

fn netcdf_attribute(
    path: &str,
    attribute: &NcAttribute,
    options: DataPatternOptions,
) -> Result<DataPatternAttribute, String> {
    let (dtype, shape, values) = netcdf_attribute_value(&attribute.value)
        .map_err(|error| format!("{path}: attribute {}: {error}", attribute.name))?;
    let value = if options.include_attribute_values {
        let count = element_count(&shape)?;
        if count > options.max_attribute_values {
            return Err(format!(
                "{path}: attribute {} has {count} values, above the configured limit of {}",
                attribute.name, options.max_attribute_values
            ));
        }
        if count == 0 {
            None
        } else {
            Some(values)
        }
    } else {
        None
    };
    Ok(DataPatternAttribute {
        name: attribute.name.clone(),
        dtype,
        shape,
        value,
        flags: DataPatternFlags::default(),
    })
}

fn scalar_or_array<T, F>(
    values: Vec<T>,
    dtype: DataPatternType,
    map: F,
) -> (DataPatternType, Vec<u64>, Vec<DataPatternValue>)
where
    F: Fn(T) -> DataPatternValue,
{
    let shape = if values.len() == 1 {
        Vec::new()
    } else {
        vec![values.len() as u64]
    };
    (dtype, shape, values.into_iter().map(map).collect())
}

fn netcdf_attribute_value(
    value: &NcAttrValue,
) -> Result<(DataPatternType, Vec<u64>, Vec<DataPatternValue>), String> {
    Ok(match value {
        NcAttrValue::Bytes(values) => {
            scalar_or_array(values.clone(), DataPatternType::I8, DataPatternValue::I8)
        }
        NcAttrValue::UBytes(values) => {
            scalar_or_array(values.clone(), DataPatternType::U8, DataPatternValue::U8)
        }
        NcAttrValue::Shorts(values) => {
            scalar_or_array(values.clone(), DataPatternType::I16, DataPatternValue::I16)
        }
        NcAttrValue::UShorts(values) => {
            scalar_or_array(values.clone(), DataPatternType::U16, DataPatternValue::U16)
        }
        NcAttrValue::Ints(values) => {
            scalar_or_array(values.clone(), DataPatternType::I32, DataPatternValue::I32)
        }
        NcAttrValue::UInts(values) => {
            scalar_or_array(values.clone(), DataPatternType::U32, DataPatternValue::U32)
        }
        NcAttrValue::Int64s(values) => {
            scalar_or_array(values.clone(), DataPatternType::I64, DataPatternValue::I64)
        }
        NcAttrValue::UInt64s(values) => {
            scalar_or_array(values.clone(), DataPatternType::U64, DataPatternValue::U64)
        }
        NcAttrValue::Floats(values) => {
            scalar_or_array(values.clone(), DataPatternType::F32, DataPatternValue::F32)
        }
        NcAttrValue::Doubles(values) => {
            scalar_or_array(values.clone(), DataPatternType::F64, DataPatternValue::F64)
        }
        NcAttrValue::Chars(value) => (
            DataPatternType::Str,
            Vec::new(),
            vec![DataPatternValue::Str(value.clone())],
        ),
        NcAttrValue::Strings(values) if values.is_empty() => (
            DataPatternType::Str,
            Vec::new(),
            vec![DataPatternValue::Str(String::new())],
        ),
        NcAttrValue::Strings(values) => {
            scalar_or_array(values.clone(), DataPatternType::Str, DataPatternValue::Str)
        }
    })
}

fn display_group_path(path: &[String]) -> String {
    if path.is_empty() {
        "/".into()
    } else {
        format!("/{}", path.join("/"))
    }
}

fn joined_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdf5_metno::{
        types::{FixedAscii, FixedUnicode},
        File as H5File,
    };
    use std::{
        path::PathBuf,
        str::FromStr,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn hdf5_path(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "h5jive-dipl-data-pattern-{name}-{}-{stamp}.h5",
            std::process::id()
        ))
    }

    #[test]
    fn hdf5_extraction_records_primitive_values_attributes_and_shapes() {
        let path = hdf5_path("hdf5");
        {
            let file = H5File::create(&path).unwrap();
            let group = file.create_group("entry").unwrap();
            let dataset = group
                .new_dataset::<f32>()
                .shape([2, 2])
                .create("temperature")
                .unwrap();
            dataset.write_raw(&[1.0_f32, 2.0, 3.0, 4.0]).unwrap();
            dataset
                .new_attr::<i16>()
                .create("quality")
                .unwrap()
                .write_scalar(&7)
                .unwrap();
        }

        let pattern = extract_dipl_data_pattern(
            &path,
            DataPatternOptions {
                include_dataset_values: true,
                ..DataPatternOptions::default()
            },
        )
        .unwrap();
        assert_eq!(pattern.format, DataPatternFormat::Hdf5);
        assert_eq!(pattern.root.groups.len(), 1);
        let entry = &pattern.root.groups[0];
        assert_eq!(entry.name, "entry");
        let dataset = &entry.group.datasets[0];
        assert_eq!(dataset.name, "temperature");
        assert_eq!(dataset.dtype, DataPatternType::F32);
        assert_eq!(dataset.shape, vec![2, 2]);
        assert_eq!(dataset.value.as_ref().unwrap().len(), 4);
        assert_eq!(dataset.attributes[0].name, "quality");
        assert_eq!(
            dataset.attributes[0].value,
            Some(vec![DataPatternValue::I16(7)])
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn zero_length_hdf5_datasets_and_attributes_are_exported_without_payload() {
        let path = hdf5_path("zero-length");
        {
            let file = H5File::create(&path).unwrap();
            let dataset = file
                .new_dataset::<f32>()
                .shape([0, 3])
                .create("empty")
                .unwrap();
            dataset
                .new_attr::<i16>()
                .shape([0])
                .create("empty_attr")
                .unwrap();
        }

        let pattern = extract_dipl_data_pattern(
            &path,
            DataPatternOptions {
                include_dataset_values: true,
                include_attribute_values: true,
                ..DataPatternOptions::default()
            },
        )
        .unwrap();
        let dataset = &pattern.root.datasets[0];
        assert_eq!(dataset.name, "empty");
        assert_eq!(dataset.shape, vec![0, 3]);
        assert_eq!(dataset.value, None);
        assert_eq!(dataset.attributes[0].shape, vec![0]);
        assert_eq!(dataset.attributes[0].value, None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn empty_netcdf_string_attribute_is_an_empty_scalar() {
        let (dtype, shape, values) =
            netcdf_attribute_value(&NcAttrValue::Strings(Vec::new())).unwrap();
        assert_eq!(dtype, DataPatternType::Str);
        assert!(shape.is_empty());
        assert_eq!(values, vec![DataPatternValue::Str(String::new())]);
    }

    #[test]
    fn unrepresentable_hdf5_types_fail_explicitly() {
        #[repr(C)]
        #[derive(Clone, Copy, hdf5_metno::H5Type)]
        struct Particle {
            id: u64,
            mass: f32,
        }

        let path = hdf5_path("compound");
        let file = H5File::create(&path).unwrap();
        file.new_dataset::<Particle>()
            .shape([2])
            .create("particles")
            .unwrap();
        drop(file);
        let error = extract_dipl_data_pattern(&path, DataPatternOptions::default()).unwrap_err();
        assert!(error.contains("unsupported HDF5 datatype"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn fixed_width_strings_are_exported_as_values() {
        let path = hdf5_path("fixed-strings");
        {
            let file = H5File::create(&path).unwrap();
            let labels = file
                .new_dataset::<FixedAscii<8>>()
                .shape([2])
                .create("labels")
                .unwrap();
            labels
                .write_raw(&[
                    FixedAscii::<8>::from_ascii("north").unwrap(),
                    FixedAscii::<8>::from_ascii("south").unwrap(),
                ])
                .unwrap();
            let names = file
                .new_dataset::<FixedUnicode<8>>()
                .shape([1])
                .create("names")
                .unwrap();
            names
                .write_raw(&[FixedUnicode::<8>::from_str("café").unwrap()])
                .unwrap();
            labels
                .new_attr::<FixedAscii<8>>()
                .create("units")
                .unwrap()
                .write_scalar(&FixedAscii::<8>::from_ascii("label").unwrap())
                .unwrap();
        }

        let pattern = extract_dipl_data_pattern(
            &path,
            DataPatternOptions {
                include_dataset_values: true,
                ..DataPatternOptions::default()
            },
        )
        .unwrap();
        let labels = &pattern.root.datasets[0];
        assert_eq!(
            labels.value,
            Some(vec![
                DataPatternValue::Str("north".into()),
                DataPatternValue::Str("south".into()),
            ])
        );
        let names = &pattern.root.datasets[1];
        assert_eq!(
            names.value,
            Some(vec![DataPatternValue::Str("café".into())])
        );
        assert_eq!(
            labels.attributes[0].value,
            Some(vec![DataPatternValue::Str("label".into())])
        );
        std::fs::remove_file(path).unwrap();
    }
}
