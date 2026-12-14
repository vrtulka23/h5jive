//! Typed attribute inspection and edits, with NetCDF conventions kept in the backend.

use crate::{geographic_coordinate_role, same_file, File, Kind, WritableFile};
use hdf5_metno::{
    types::{
        FixedAscii, FixedUnicode, FloatSize, IntSize, TypeDescriptor, VarLenArray, VarLenAscii,
        VarLenUnicode,
    },
    Attribute as H5Attribute, Dataset as H5Dataset, File as H5File, H5Type, Hyperslab, Location,
    ObjectReference1, ReferencedObject, SliceOrIndex,
};
use ndarray::{ArrayD, IxDyn};
use netcdf::{
    types::{FloatType, IntType, NcTypeDescriptor, NcVariableType},
    AttributeValue as NcValue,
};
use std::{
    ffi::{CStr, CString},
    path::Path,
    str::FromStr,
};

const FILL_CHUNK: usize = 4096;
const MAX_FIXED_STRING_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataFormat {
    Hdf5,
    Netcdf4,
    NetcdfClassic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataKind {
    Text,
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
    Other,
}

impl MetadataKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::I8 => "i8",
            Self::U8 => "u8",
            Self::I16 => "i16",
            Self::U16 => "u16",
            Self::I32 => "i32",
            Self::U32 => "u32",
            Self::I64 => "i64",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Other => "Other",
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::I8
                | Self::U8
                | Self::I16
                | Self::U16
                | Self::I32
                | Self::U32
                | Self::I64
                | Self::U64
                | Self::F32
                | Self::F64
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataAttribute {
    pub name: String,
    pub value: String,
    pub kind: MetadataKind,
    /// Empty for scalar attributes and the original dimensions for array attributes.
    pub shape: Vec<usize>,
    /// Stored byte capacity for scalar fixed-length HDF5 text attributes.
    pub fixed_string: Option<FixedString>,
    pub editable: bool,
    pub read_only_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedString {
    pub length: usize,
    pub ascii: bool,
}

impl FixedString {
    pub fn encoding_label(self) -> &'static str {
        if self.ascii {
            "ASCII"
        } else {
            "Unicode"
        }
    }

    pub fn validate_value(self, value: &str) -> Result<(), String> {
        if value.contains('\0') {
            return Err("Text attributes cannot contain NUL characters".into());
        }
        let bytes = value.len();
        if bytes > self.length {
            return Err(format!(
                "Value is {bytes} bytes, but this fixed-length {} attribute holds at most {} bytes",
                self.encoding_label(),
                self.length
            ));
        }
        if self.ascii && !value.is_ascii() {
            return Err("This fixed-length attribute only accepts ASCII text".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct MetadataSnapshot {
    pub format: MetadataFormat,
    pub attributes: Vec<MetadataAttribute>,
    pub dataset_kind: Option<MetadataKind>,
    pub latitude_candidates: Vec<String>,
    pub longitude_candidates: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MetadataEdit {
    pub name: String,
    pub value: String,
    pub kind: MetadataKind,
    /// Whether this edit writes a one-dimensional array. Existing arrays keep their shape.
    pub array: bool,
    /// Value read when the edit was created; None means the attribute must not exist.
    pub expected: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MetadataDelete {
    pub name: String,
    /// Value read when the delete was requested; protects against stale metadata.
    pub expected: String,
}

fn shape_len(shape: &[usize]) -> Result<usize, String> {
    shape.iter().try_fold(1usize, |total, &size| {
        total
            .checked_mul(size)
            .ok_or_else(|| "Attribute shape is too large".to_owned())
    })
}

fn format_array<T: std::fmt::Display>(values: &[T]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn format_string_array(values: &[String]) -> String {
    let mut formatted = String::from("[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            formatted.push_str(", ");
        }
        formatted.push('"');
        for character in value.chars() {
            match character {
                '\\' => formatted.push_str("\\\\"),
                '"' => formatted.push_str("\\\""),
                '\n' => formatted.push_str("\\n"),
                '\r' => formatted.push_str("\\r"),
                '\t' => formatted.push_str("\\t"),
                character if character.is_control() => {
                    formatted.push_str(&format!("\\u{:04x}", character as u32));
                }
                character => formatted.push(character),
            }
        }
        formatted.push('"');
    }
    formatted.push(']');
    formatted
}

fn parsed_string_array(text: &str, expected_len: Option<usize>) -> Result<Vec<String>, String> {
    let body = text.trim();
    if !(body.starts_with('[') && body.ends_with(']')) {
        return Err(
            "Text array values must be double-quoted and enclosed in brackets, for example [\"alpha\", \"beta\"]"
                .into(),
        );
    }
    let mut characters = body[1..body.len() - 1].chars().peekable();
    let mut values = Vec::new();
    loop {
        while characters
            .peek()
            .is_some_and(|character| character.is_whitespace())
        {
            characters.next();
        }
        if characters.peek().is_none() {
            break;
        }
        if !values.is_empty() {
            if characters.next() != Some(',') {
                return Err("Text array values must be separated by commas".into());
            }
            while characters
                .peek()
                .is_some_and(|character| character.is_whitespace())
            {
                characters.next();
            }
            if characters.peek().is_none() {
                return Err("Text array values cannot end with a comma".into());
            }
        }
        if characters.next() != Some('"') {
            return Err("Each text array value must be double-quoted".into());
        }
        let mut value = String::new();
        let mut closed = false;
        while let Some(character) = characters.next() {
            match character {
                '"' => {
                    closed = true;
                    break;
                }
                '\\' => match characters.next() {
                    Some('\\') => value.push('\\'),
                    Some('"') => value.push('"'),
                    Some('n') => value.push('\n'),
                    Some('r') => value.push('\r'),
                    Some('t') => value.push('\t'),
                    Some('u') => {
                        let mut code = 0_u32;
                        for _ in 0..4 {
                            let digit = characters
                                .next()
                                .and_then(|character| character.to_digit(16))
                                .ok_or_else(|| "Invalid \\u escape in text array".to_owned())?;
                            code = code * 16 + digit;
                        }
                        value
                            .push(char::from_u32(code).ok_or_else(|| {
                                "Invalid Unicode escape in text array".to_owned()
                            })?);
                    }
                    Some(character) => {
                        return Err(format!("Unsupported text array escape \\{character}"));
                    }
                    None => return Err("Unterminated text array escape".into()),
                },
                character => value.push(character),
            }
        }
        if !closed {
            return Err("Unterminated text array value".into());
        }
        values.push(value);
    }
    if values.is_empty() {
        return Err("Text array values cannot be empty".into());
    }
    if let Some(expected_len) = expected_len {
        if values.len() != expected_len {
            return Err(format!(
                "Expected {expected_len} array values, found {}",
                values.len()
            ));
        }
    }
    Ok(values)
}

fn h5_location<T>(
    file: &H5File,
    path: &str,
    visit: impl FnOnce(&Location) -> Result<T, String>,
) -> Result<T, String> {
    if let Ok(group) = file.group(path) {
        visit(&group)
    } else {
        let dataset = file.dataset(path).map_err(|e| e.to_string())?;
        visit(&dataset)
    }
}

fn h5_kind(descriptor: &TypeDescriptor) -> MetadataKind {
    match descriptor {
        TypeDescriptor::Integer(IntSize::U1) => MetadataKind::I8,
        TypeDescriptor::Integer(IntSize::U2) => MetadataKind::I16,
        TypeDescriptor::Integer(IntSize::U4) => MetadataKind::I32,
        TypeDescriptor::Integer(IntSize::U8) => MetadataKind::I64,
        TypeDescriptor::Unsigned(IntSize::U1) => MetadataKind::U8,
        TypeDescriptor::Unsigned(IntSize::U2) => MetadataKind::U16,
        TypeDescriptor::Unsigned(IntSize::U4) => MetadataKind::U32,
        TypeDescriptor::Unsigned(IntSize::U8) => MetadataKind::U64,
        TypeDescriptor::Float(FloatSize::U4) => MetadataKind::F32,
        TypeDescriptor::Float(FloatSize::U8) => MetadataKind::F64,
        TypeDescriptor::VarLenAscii | TypeDescriptor::VarLenUnicode => MetadataKind::Text,
        _ => MetadataKind::Other,
    }
}

fn h5_attribute(name: String, attr: H5Attribute) -> Result<MetadataAttribute, String> {
    let descriptor = attr
        .dtype()
        .and_then(|d| d.to_descriptor())
        .map_err(|e| e.to_string())?;
    let shape = attr.shape();
    let scalar = shape.is_empty();
    let fixed_string = if scalar {
        match &descriptor {
            TypeDescriptor::FixedAscii(length) if *length <= MAX_FIXED_STRING_BYTES => {
                Some(FixedString {
                    length: *length,
                    ascii: true,
                })
            }
            TypeDescriptor::FixedUnicode(length) if *length <= MAX_FIXED_STRING_BYTES => {
                Some(FixedString {
                    length: *length,
                    ascii: false,
                })
            }
            _ => None,
        }
    } else {
        None
    };
    let kind = if fixed_string.is_some() {
        MetadataKind::Text
    } else {
        h5_kind(&descriptor)
    };
    let value = if scalar {
        macro_rules! read {
            ($ty:ty) => {
                attr.read_scalar::<$ty>()
                    .map(|v| v.to_string())
                    .map_err(|e| e.to_string())?
            };
        }
        match kind {
            MetadataKind::I8 => read!(i8),
            MetadataKind::U8 => read!(u8),
            MetadataKind::I16 => read!(i16),
            MetadataKind::U16 => read!(u16),
            MetadataKind::I32 => read!(i32),
            MetadataKind::U32 => read!(u32),
            MetadataKind::I64 => read!(i64),
            MetadataKind::U64 => read!(u64),
            MetadataKind::F32 => read!(f32),
            MetadataKind::F64 => read!(f64),
            MetadataKind::Text if fixed_string.is_some_and(|fixed| fixed.ascii) => {
                read!(FixedAscii<MAX_FIXED_STRING_BYTES>)
            }
            MetadataKind::Text if fixed_string.is_some() => {
                read!(FixedUnicode<MAX_FIXED_STRING_BYTES>)
            }
            MetadataKind::Text if matches!(descriptor, TypeDescriptor::VarLenAscii) => {
                read!(VarLenAscii)
            }
            MetadataKind::Text => read!(VarLenUnicode),
            MetadataKind::Other => format!("<{descriptor}; shape {:?}>", attr.shape()),
        }
    } else if kind.is_numeric() {
        macro_rules! read_array {
            ($ty:ty) => {
                format_array(&attr.read_raw::<$ty>().map_err(|error| error.to_string())?)
            };
        }
        match kind {
            MetadataKind::I8 => read_array!(i8),
            MetadataKind::U8 => read_array!(u8),
            MetadataKind::I16 => read_array!(i16),
            MetadataKind::U16 => read_array!(u16),
            MetadataKind::I32 => read_array!(i32),
            MetadataKind::U32 => read_array!(u32),
            MetadataKind::I64 => read_array!(i64),
            MetadataKind::U64 => read_array!(u64),
            MetadataKind::F32 => read_array!(f32),
            MetadataKind::F64 => read_array!(f64),
            _ => unreachable!(),
        }
    } else if kind == MetadataKind::Text {
        let values = if matches!(descriptor, TypeDescriptor::VarLenAscii) {
            attr.read_raw::<VarLenAscii>()
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>()
        } else {
            attr.read_raw::<VarLenUnicode>()
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>()
        };
        format_string_array(&values)
    } else {
        format!("<{descriptor}; shape {shape:?}>")
    };
    let read_only_reason = if kind == MetadataKind::Other {
        Some("This attribute has an unsupported HDF5 type.".into())
    } else {
        None
    };
    Ok(MetadataAttribute {
        name,
        value,
        kind,
        shape,
        fixed_string,
        editable: read_only_reason.is_none(),
        read_only_reason,
    })
}

fn netcdf_value(value: &NcValue) -> (MetadataKind, String, Vec<usize>) {
    macro_rules! scalar {
        ($value:expr, $kind:expr) => {
            ($kind, $value.to_string(), vec![])
        };
    }
    macro_rules! array {
        ($value:expr, $kind:expr) => {
            ($kind, format_array($value), vec![$value.len()])
        };
    }
    match value {
        NcValue::Schar(v) => scalar!(v, MetadataKind::I8),
        NcValue::Schars(v) => array!(v, MetadataKind::I8),
        NcValue::Uchar(v) => scalar!(v, MetadataKind::U8),
        NcValue::Uchars(v) => array!(v, MetadataKind::U8),
        NcValue::Short(v) => scalar!(v, MetadataKind::I16),
        NcValue::Shorts(v) => array!(v, MetadataKind::I16),
        NcValue::Ushort(v) => scalar!(v, MetadataKind::U16),
        NcValue::Ushorts(v) => array!(v, MetadataKind::U16),
        NcValue::Int(v) => scalar!(v, MetadataKind::I32),
        NcValue::Ints(v) => array!(v, MetadataKind::I32),
        NcValue::Uint(v) => scalar!(v, MetadataKind::U32),
        NcValue::Uints(v) => array!(v, MetadataKind::U32),
        NcValue::Longlong(v) => scalar!(v, MetadataKind::I64),
        NcValue::Longlongs(v) => array!(v, MetadataKind::I64),
        NcValue::Ulonglong(v) => scalar!(v, MetadataKind::U64),
        NcValue::Ulonglongs(v) => array!(v, MetadataKind::U64),
        NcValue::Float(v) => scalar!(v, MetadataKind::F32),
        NcValue::Floats(v) => array!(v, MetadataKind::F32),
        NcValue::Double(v) => scalar!(v, MetadataKind::F64),
        NcValue::Doubles(v) => array!(v, MetadataKind::F64),
        NcValue::Str(v) => (MetadataKind::Text, v.clone(), vec![]),
        NcValue::Strs(v) => (MetadataKind::Text, format_string_array(v), vec![v.len()]),
    }
}

fn netcdf_dataset_kind(kind: NcVariableType) -> Option<MetadataKind> {
    Some(match kind {
        NcVariableType::Int(IntType::I8) => MetadataKind::I8,
        NcVariableType::Int(IntType::U8) => MetadataKind::U8,
        NcVariableType::Int(IntType::I16) => MetadataKind::I16,
        NcVariableType::Int(IntType::U16) => MetadataKind::U16,
        NcVariableType::Int(IntType::I32) => MetadataKind::I32,
        NcVariableType::Int(IntType::U32) => MetadataKind::U32,
        NcVariableType::Int(IntType::I64) => MetadataKind::I64,
        NcVariableType::Int(IntType::U64) => MetadataKind::U64,
        NcVariableType::Float(FloatType::F32) => MetadataKind::F32,
        NcVariableType::Float(FloatType::F64) => MetadataKind::F64,
        _ => return None,
    })
}

fn collect_netcdf_attrs<'a>(
    attributes: impl Iterator<Item = netcdf::Attribute<'a>>,
) -> Result<Vec<MetadataAttribute>, String> {
    let mut result = Vec::new();
    for attr in attributes {
        let name = attr.name().to_owned();
        let (kind, value, shape) = netcdf_value(&attr.value().map_err(|e| e.to_string())?);
        let read_only_reason = if kind == MetadataKind::Other {
            Some("This attribute has an unsupported NetCDF type.".into())
        } else {
            None
        };
        result.push(MetadataAttribute {
            name,
            value,
            kind,
            shape,
            fixed_string: None,
            editable: read_only_reason.is_none(),
            read_only_reason,
        });
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

fn netcdf_attributes(
    file: &netcdf::File,
    path: &str,
) -> Result<(Vec<MetadataAttribute>, Option<MetadataKind>), String> {
    if path == "/" {
        Ok((collect_netcdf_attrs(file.attributes())?, None))
    } else if let Some(variable) = file.variable(path.trim_start_matches('/')) {
        Ok((
            collect_netcdf_attrs(variable.attributes())?,
            netcdf_dataset_kind(variable.vartype()),
        ))
    } else {
        let group = file
            .group(path.trim_start_matches('/'))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Metadata object {path} is no longer available"))?;
        Ok((collect_netcdf_attrs(group.attributes())?, None))
    }
}

fn hidden_netcdf4_attributes(
    file: &H5File,
    path: &str,
    visible: &[MetadataAttribute],
) -> Result<Vec<MetadataAttribute>, String> {
    h5_location(file, path, |location| {
        let mut hidden = Vec::new();
        for name in location.attr_names().map_err(|e| e.to_string())? {
            if visible.iter().any(|attribute| attribute.name == name) {
                continue;
            }
            let attribute = location.attr(&name).map_err(|e| e.to_string())?;
            let mut row = h5_attribute(name, attribute)?;
            if row.name == "DIMENSION_LIST" {
                if let Ok(dataset) = file.dataset(path) {
                    if let Ok(references) = dataset
                        .attr("DIMENSION_LIST")
                        .and_then(|attribute| attribute.read_raw::<VarLenArray<ObjectReference1>>())
                    {
                        let dimensions = references
                            .iter()
                            .map(|axis| {
                                axis.as_slice()
                                    .first()
                                    .and_then(|reference| dataset.dereference(reference).ok())
                                    .and_then(|object| match object {
                                        ReferencedObject::Dataset(scale) => Some(scale.name()),
                                        _ => None,
                                    })
                                    .unwrap_or_else(|| "<unresolved reference>".into())
                            })
                            .collect::<Vec<_>>();
                        row.value = format!("[{}]", dimensions.join(", "));
                    }
                }
            }
            row.editable = false;
            row.read_only_reason = Some(
                "This HDF5 attribute is hidden from the NetCDF attribute API. Changing it requires a dedicated low-level operation."
                    .into(),
            );
            hidden.push(row);
        }
        Ok(hidden)
    })
}

fn candidate_names(path: &Path, dataset_path: &str) -> (Vec<String>, Vec<String>) {
    let Ok(file) = File::open(path) else {
        return (vec![], vec![]);
    };
    let Ok(info) = file.dataset_info(dataset_path) else {
        return (vec![], vec![]);
    };
    let mut latitude = Vec::new();
    let mut longitude = Vec::new();
    fn visit(
        file: &File,
        entry: &crate::Entry,
        dataset_path: &str,
        shape: &[usize],
        latitude: &mut Vec<String>,
        longitude: &mut Vec<String>,
    ) {
        if entry.path != dataset_path
            && entry.path.rsplit_once('/').map(|(parent, _)| parent)
                == dataset_path.rsplit_once('/').map(|(parent, _)| parent)
            && matches!(entry.kind, Kind::Dataset { numeric: true, .. })
        {
            let candidate = entry.path.as_str();
            let name = candidate.rsplit('/').next().unwrap_or(candidate);
            let attrs = file.attributes(candidate).unwrap_or_default();
            let property = |key: &str| {
                attrs
                    .iter()
                    .find(|attr| attr.name == key)
                    .map_or("", |attr| attr.value.as_str())
            };
            let compatible = file.dataset_info(candidate).is_ok_and(|info| {
                info.shape == shape
                    || (shape.len() >= 2
                        && (info.shape == [shape[shape.len() - 2]]
                            || info.shape == [shape[shape.len() - 1]]
                            || info.shape == shape[shape.len() - 2..]))
            });
            if compatible {
                match geographic_coordinate_role(name, property("standard_name"), property("units"))
                {
                    Some(crate::CoordinateRole::Latitude) => latitude.push(candidate.to_owned()),
                    Some(crate::CoordinateRole::Longitude) => longitude.push(candidate.to_owned()),
                    None => {}
                }
            }
        }
        for child in &entry.children {
            visit(file, child, dataset_path, shape, latitude, longitude);
        }
    }
    visit(
        &file,
        &file.tree,
        dataset_path,
        &info.shape,
        &mut latitude,
        &mut longitude,
    );
    (latitude, longitude)
}

fn valid_netcdf_coordinate_pair(
    file_path: &Path,
    object_path: &str,
    latitude: &str,
    longitude: &str,
) -> Result<bool, String> {
    let file = netcdf::open(file_path).map_err(|e| e.to_string())?;
    let parent = object_path
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent);
    let candidate_path = |name: &str| format!("{parent}/{name}");
    let Some(data) = file.variable(object_path.trim_start_matches('/')) else {
        return Ok(false);
    };
    let Some(lat) = file.variable(candidate_path(latitude).trim_start_matches('/')) else {
        return Ok(false);
    };
    let Some(lon) = file.variable(candidate_path(longitude).trim_start_matches('/')) else {
        return Ok(false);
    };
    let data_dims = data
        .dimensions()
        .iter()
        .map(|d| d.name())
        .collect::<Vec<_>>();
    let lat_dims = lat
        .dimensions()
        .iter()
        .map(|d| d.name())
        .collect::<Vec<_>>();
    let lon_dims = lon
        .dimensions()
        .iter()
        .map(|d| d.name())
        .collect::<Vec<_>>();
    if lat_dims.is_empty() || lon_dims.is_empty() {
        return Ok(false);
    }
    if lat_dims.len() == 1 && lon_dims.len() == 1 {
        return Ok(data_dims
            .windows(2)
            .any(|pair| pair[0] == lat_dims[0] && pair[1] == lon_dims[0]));
    }
    Ok(lat_dims == lon_dims
        && data_dims
            .windows(lat_dims.len())
            .any(|dims| dims == lat_dims))
}

fn inspect_metadata_parts(
    h5: Option<&H5File>,
    nc: Option<&netcdf::File>,
    format: MetadataFormat,
    object_path: &str,
) -> Result<(Vec<MetadataAttribute>, Option<MetadataKind>), String> {
    match format {
        MetadataFormat::Netcdf4 => {
            let nc = nc.ok_or_else(|| "NetCDF file could not be opened".to_owned())?;
            let h5 = h5.ok_or_else(|| "NetCDF-4 HDF5 layer could not be opened".to_owned())?;
            let (mut attributes, kind) = netcdf_attributes(nc, object_path)?;
            attributes.extend(hidden_netcdf4_attributes(h5, object_path, &attributes)?);
            attributes.sort_by(|a, b| a.name.cmp(&b.name));
            Ok((attributes, kind))
        }
        MetadataFormat::Hdf5 => {
            let h5 = h5.ok_or_else(|| "HDF5 file could not be opened".to_owned())?;
            let attributes = h5_location(h5, object_path, |location| {
                let mut attributes = location
                    .attr_names()
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .map(|name| {
                        let attr = location.attr(&name).map_err(|e| e.to_string())?;
                        h5_attribute(name, attr)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                attributes.sort_by(|a, b| a.name.cmp(&b.name));
                Ok(attributes)
            })?;
            let kind = h5
                .dataset(object_path)
                .ok()
                .and_then(|d| d.dtype().ok())
                .and_then(|d| d.to_descriptor().ok())
                .map(|d| h5_kind(&d));
            Ok((attributes, kind))
        }
        MetadataFormat::NetcdfClassic => {
            let nc = nc.ok_or_else(|| "NetCDF file could not be opened".to_owned())?;
            netcdf_attributes(nc, object_path)
        }
    }
}

fn open_metadata_files(
    file_path: &Path,
) -> Result<(Option<H5File>, Option<netcdf::File>, MetadataFormat), String> {
    let h5 = H5File::open(file_path).ok();
    let format = h5.as_ref().map_or(MetadataFormat::NetcdfClassic, |file| {
        if file.attr("_NCProperties").is_ok() {
            MetadataFormat::Netcdf4
        } else {
            MetadataFormat::Hdf5
        }
    });
    let nc = if format == MetadataFormat::Hdf5 {
        None
    } else {
        Some(netcdf::open(file_path).map_err(|e| e.to_string())?)
    };
    Ok((h5, nc, format))
}

pub fn inspect_metadata(file_path: &Path, object_path: &str) -> Result<MetadataSnapshot, String> {
    let (h5, nc, format) = open_metadata_files(file_path)?;
    let (attributes, dataset_kind) =
        inspect_metadata_parts(h5.as_ref(), nc.as_ref(), format, object_path)?;
    let (latitude_candidates, longitude_candidates) = if dataset_kind.is_some() {
        candidate_names(file_path, object_path)
    } else {
        (vec![], vec![])
    };
    Ok(MetadataSnapshot {
        format,
        attributes,
        dataset_kind,
        latitude_candidates,
        longitude_candidates,
    })
}

/// Inspect many objects while opening each file only once. Convention-specific
/// latitude/longitude candidates are omitted because callers use this compact
/// snapshot for path comparison rather than metadata editing.
pub fn inspect_metadata_batch(
    file_path: &Path,
    object_paths: &[String],
) -> Vec<(String, Result<MetadataSnapshot, String>)> {
    let files = open_metadata_files(file_path);
    object_paths
        .iter()
        .map(|object_path| {
            let result = files
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(h5, nc, format)| {
                    let (attributes, dataset_kind) =
                        inspect_metadata_parts(h5.as_ref(), nc.as_ref(), *format, object_path)?;
                    Ok(MetadataSnapshot {
                        format: *format,
                        attributes,
                        dataset_kind,
                        latitude_candidates: Vec::new(),
                        longitude_candidates: Vec::new(),
                    })
                });
            (object_path.clone(), result)
        })
        .collect()
}

fn parsed_value(kind: MetadataKind, text: &str) -> Result<NcValue, String> {
    let text = text.trim();
    macro_rules! parsed {
        ($ty:ty, $variant:ident) => {
            NcValue::$variant(
                text.parse::<$ty>()
                    .map_err(|_| format!("Expected a {} value", kind.label()))?,
            )
        };
    }
    Ok(match kind {
        MetadataKind::Text => NcValue::Str(text.to_owned()),
        MetadataKind::I8 => parsed!(i8, Schar),
        MetadataKind::U8 => parsed!(u8, Uchar),
        MetadataKind::I16 => parsed!(i16, Short),
        MetadataKind::U16 => parsed!(u16, Ushort),
        MetadataKind::I32 => parsed!(i32, Int),
        MetadataKind::U32 => parsed!(u32, Uint),
        MetadataKind::I64 => parsed!(i64, Longlong),
        MetadataKind::U64 => parsed!(u64, Ulonglong),
        MetadataKind::F32 => parsed!(f32, Float),
        MetadataKind::F64 => parsed!(f64, Double),
        MetadataKind::Other => return Err("This attribute type is read-only".into()),
    })
}

fn array_items(text: &str) -> Result<Vec<&str>, String> {
    let mut body = text.trim();
    let bracketed = body.starts_with('[') || body.ends_with(']');
    if bracketed {
        if !(body.starts_with('[') && body.ends_with(']')) {
            return Err("Array values must be enclosed by matching brackets".into());
        }
        body = &body[1..body.len() - 1];
    }
    let body = body.trim();
    if body.is_empty() {
        return Err("Array values cannot be empty".into());
    }
    let items = if body.contains(',') {
        body.split(',').map(str::trim).collect::<Vec<_>>()
    } else {
        body.split_whitespace().collect::<Vec<_>>()
    };
    if items.iter().any(|item| item.is_empty()) {
        return Err("Array values must be separated by commas without empty items".into());
    }
    Ok(items)
}

fn parsed_values(
    kind: MetadataKind,
    text: &str,
    array: bool,
    expected_len: Option<usize>,
) -> Result<NcValue, String> {
    if !array {
        return parsed_value(kind, text);
    }
    if kind == MetadataKind::Text {
        return Ok(NcValue::Strs(parsed_string_array(text, expected_len)?));
    }
    let items = array_items(text)?;
    if let Some(expected_len) = expected_len {
        if items.len() != expected_len {
            return Err(format!(
                "Expected {expected_len} array values, found {}",
                items.len()
            ));
        }
    }
    macro_rules! parsed {
        ($ty:ty, $variant:ident) => {
            NcValue::$variant(
                items
                    .iter()
                    .map(|item| {
                        item.parse::<$ty>()
                            .map_err(|_| format!("Expected {} array values", kind.label()))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        };
    }
    Ok(match kind {
        MetadataKind::I8 => parsed!(i8, Schars),
        MetadataKind::U8 => parsed!(u8, Uchars),
        MetadataKind::I16 => parsed!(i16, Shorts),
        MetadataKind::U16 => parsed!(u16, Ushorts),
        MetadataKind::I32 => parsed!(i32, Ints),
        MetadataKind::U32 => parsed!(u32, Uints),
        MetadataKind::I64 => parsed!(i64, Longlongs),
        MetadataKind::U64 => parsed!(u64, Ulonglongs),
        MetadataKind::F32 => parsed!(f32, Floats),
        MetadataKind::F64 => parsed!(f64, Doubles),
        MetadataKind::Text => unreachable!(),
        MetadataKind::Other => return Err("This attribute type is read-only".into()),
    })
}

fn parsed_markers(kind: MetadataKind, text: &str, array: bool) -> Result<Vec<NcValue>, String> {
    let value = parsed_values(kind, text, array, None)?;
    Ok(match value {
        NcValue::Schar(value) => vec![NcValue::Schar(value)],
        NcValue::Schars(values) => values.into_iter().map(NcValue::Schar).collect(),
        NcValue::Uchar(value) => vec![NcValue::Uchar(value)],
        NcValue::Uchars(values) => values.into_iter().map(NcValue::Uchar).collect(),
        NcValue::Short(value) => vec![NcValue::Short(value)],
        NcValue::Shorts(values) => values.into_iter().map(NcValue::Short).collect(),
        NcValue::Ushort(value) => vec![NcValue::Ushort(value)],
        NcValue::Ushorts(values) => values.into_iter().map(NcValue::Ushort).collect(),
        NcValue::Int(value) => vec![NcValue::Int(value)],
        NcValue::Ints(values) => values.into_iter().map(NcValue::Int).collect(),
        NcValue::Uint(value) => vec![NcValue::Uint(value)],
        NcValue::Uints(values) => values.into_iter().map(NcValue::Uint).collect(),
        NcValue::Longlong(value) => vec![NcValue::Longlong(value)],
        NcValue::Longlongs(values) => values.into_iter().map(NcValue::Longlong).collect(),
        NcValue::Ulonglong(value) => vec![NcValue::Ulonglong(value)],
        NcValue::Ulonglongs(values) => values.into_iter().map(NcValue::Ulonglong).collect(),
        NcValue::Float(value) => vec![NcValue::Float(value)],
        NcValue::Floats(values) => values.into_iter().map(NcValue::Float).collect(),
        NcValue::Double(value) => vec![NcValue::Double(value)],
        NcValue::Doubles(values) => values.into_iter().map(NcValue::Double).collect(),
        NcValue::Str(_) | NcValue::Strs(_) => {
            return Err("Missing markers must be numeric values".into())
        }
    })
}

fn write_h5(location: &Location, edit: &MetadataEdit) -> Result<(), String> {
    let existing = location.attr(&edit.name).ok();
    macro_rules! write_scalar {
        ($ty:ty, $value:expr) => {{
            let value: $ty = $value;
            if let Some(attr) = &existing {
                if attr.ndim() == 0 {
                    attr.write_scalar(&value).map_err(|e| e.to_string())?;
                } else if attr.shape() == [1] {
                    attr.write_raw(&[value]).map_err(|e| e.to_string())?;
                } else {
                    return Err("Only scalar attributes can be edited".into());
                }
            } else {
                location
                    .new_attr::<$ty>()
                    .create(edit.name.as_str())
                    .and_then(|attr| attr.write_scalar(&value))
                    .map_err(|e| e.to_string())?;
            }
        }};
    }
    macro_rules! write_array {
        ($ty:ty, $values:expr) => {{
            let values: Vec<$ty> = $values;
            if let Some(attr) = &existing {
                let shape = attr.shape();
                let expected = shape_len(&shape)?;
                if values.len() != expected {
                    return Err(format!(
                        "Expected {expected} array values for shape {shape:?}, found {}",
                        values.len()
                    ));
                }
                attr.write_raw(&values).map_err(|e| e.to_string())?;
            } else {
                location
                    .new_attr::<$ty>()
                    .shape([values.len()])
                    .create(edit.name.as_str())
                    .and_then(|attr| attr.write_raw(&values))
                    .map_err(|e| e.to_string())?;
            }
        }};
    }
    if edit.array {
        let expected = existing
            .as_ref()
            .map(|attr| shape_len(&attr.shape()))
            .transpose()?;
        match parsed_values(edit.kind, &edit.value, true, expected)? {
            NcValue::Schars(v) => write_array!(i8, v),
            NcValue::Uchars(v) => write_array!(u8, v),
            NcValue::Shorts(v) => write_array!(i16, v),
            NcValue::Ushorts(v) => write_array!(u16, v),
            NcValue::Ints(v) => write_array!(i32, v),
            NcValue::Uints(v) => write_array!(u32, v),
            NcValue::Longlongs(v) => write_array!(i64, v),
            NcValue::Ulonglongs(v) => write_array!(u64, v),
            NcValue::Floats(v) => write_array!(f32, v),
            NcValue::Doubles(v) => write_array!(f64, v),
            NcValue::Strs(values) => {
                let descriptor = existing
                    .as_ref()
                    .map(|attr| {
                        attr.dtype()
                            .and_then(|dtype| dtype.to_descriptor())
                            .map_err(|e| e.to_string())
                    })
                    .transpose()?;
                match descriptor {
                    Some(TypeDescriptor::VarLenAscii) => write_array!(
                        VarLenAscii,
                        values
                            .into_iter()
                            .map(|value| VarLenAscii::from_ascii(&value))
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| e.to_string())?
                    ),
                    Some(TypeDescriptor::VarLenUnicode) | None => write_array!(
                        VarLenUnicode,
                        values
                            .into_iter()
                            .map(|value| VarLenUnicode::from_str(&value))
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| e.to_string())?
                    ),
                    Some(_) => return Err("Only variable-length text arrays can be edited".into()),
                }
            }
            _ => unreachable!(),
        }
    } else {
        match parsed_values(edit.kind, &edit.value, false, None)? {
            NcValue::Schar(v) => write_scalar!(i8, v),
            NcValue::Uchar(v) => write_scalar!(u8, v),
            NcValue::Short(v) => write_scalar!(i16, v),
            NcValue::Ushort(v) => write_scalar!(u16, v),
            NcValue::Int(v) => write_scalar!(i32, v),
            NcValue::Uint(v) => write_scalar!(u32, v),
            NcValue::Longlong(v) => write_scalar!(i64, v),
            NcValue::Ulonglong(v) => write_scalar!(u64, v),
            NcValue::Float(v) => write_scalar!(f32, v),
            NcValue::Double(v) => write_scalar!(f64, v),
            NcValue::Str(v) => {
                if let Some(attr) = &existing {
                    match attr
                        .dtype()
                        .and_then(|d| d.to_descriptor())
                        .map_err(|e| e.to_string())?
                    {
                        TypeDescriptor::VarLenAscii => write_scalar!(
                            VarLenAscii,
                            VarLenAscii::from_ascii(&v).map_err(|e| e.to_string())?
                        ),
                        TypeDescriptor::FixedAscii(length) => {
                            FixedString {
                                length,
                                ascii: true,
                            }
                            .validate_value(&v)?;
                            write_scalar!(
                                FixedAscii<MAX_FIXED_STRING_BYTES>,
                                FixedAscii::<MAX_FIXED_STRING_BYTES>::from_ascii(&v)
                                    .map_err(|e| e.to_string())?
                            )
                        }
                        TypeDescriptor::FixedUnicode(length) => {
                            FixedString {
                                length,
                                ascii: false,
                            }
                            .validate_value(&v)?;
                            write_scalar!(
                                FixedUnicode<MAX_FIXED_STRING_BYTES>,
                                v.parse::<FixedUnicode<MAX_FIXED_STRING_BYTES>>()
                                    .map_err(|e| e.to_string())?
                            )
                        }
                        _ => write_scalar!(
                            VarLenUnicode,
                            VarLenUnicode::from_str(&v).map_err(|e| e.to_string())?
                        ),
                    }
                } else {
                    write_scalar!(
                        VarLenUnicode,
                        VarLenUnicode::from_str(&v).map_err(|e| e.to_string())?
                    );
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

fn rewrite_h5_marker_values<T: H5Type + Copy>(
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

fn rewrite_h5_markers(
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

fn rewrite_netcdf_marker_values<T: NcTypeDescriptor + Copy>(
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

fn rewrite_netcdf_markers(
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

fn validate_attribute_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains('/') || name.contains('\0') {
        Err("Attribute name must be nonempty and contain no slash".into())
    } else {
        Ok(())
    }
}

fn netcdf_protected_attribute(name: &str) -> bool {
    matches!(name, "scale_factor" | "add_offset" | "calendar")
}

pub fn validate_metadata_edit(
    file_path: &Path,
    object_path: &str,
    edit: &MetadataEdit,
) -> Result<(), String> {
    validate_attribute_name(&edit.name)?;
    let snapshot = inspect_metadata(file_path, object_path)?;
    let current = snapshot
        .attributes
        .iter()
        .find(|attr| attr.name == edit.name);
    if current.map(|attr| attr.value.as_str()) != edit.expected.as_deref() {
        return Err("Attribute changed on disk; reload metadata before applying".into());
    }
    if current.is_some_and(|attr| {
        !attr.editable || attr.kind != edit.kind || attr.shape.is_empty() == edit.array
    }) {
        return Err(current
            .and_then(|attribute| attribute.read_only_reason.clone())
            .unwrap_or_else(|| {
                "Existing attribute type or shape cannot be changed in place".into()
            }));
    }
    let expected_len = current
        .filter(|attr| !attr.shape.is_empty())
        .map(|attr| shape_len(&attr.shape))
        .transpose()?;
    let parsed = parsed_values(edit.kind, &edit.value, edit.array, expected_len)?;
    if let Some(fixed) = current.and_then(|attribute| attribute.fixed_string) {
        let NcValue::Str(value) = parsed else {
            return Err("Fixed-length text attributes require a scalar text value".into());
        };
        fixed.validate_value(&value)?;
    }
    if matches!(edit.name.as_str(), "_FillValue" | "missing_value") {
        if snapshot.dataset_kind.is_none() {
            return Err(format!("{} can only be edited on a dataset", edit.name));
        }
        if edit.name == "_FillValue" && edit.array {
            return Err("_FillValue must be a scalar attribute".into());
        }
        if !edit.kind.is_numeric() {
            return Err(format!("{} must be a numeric value", edit.name));
        }
        if snapshot.dataset_kind != Some(edit.kind) {
            return Err(format!(
                "{} must have the dataset's numeric type",
                edit.name
            ));
        }
    }
    if snapshot.format != MetadataFormat::Hdf5 {
        if matches!(
            edit.name.as_str(),
            "DIMENSION_LIST" | "REFERENCE_LIST" | "CLASS" | "NAME" | "_NCProperties"
        ) || edit.name.starts_with("_Netcdf4")
        {
            return Err("NetCDF manages this HDF5 attribute internally".into());
        }
        if netcdf_protected_attribute(&edit.name) {
            return Err("This NetCDF convention attribute needs a dedicated editor; use ordinary HDF5 mode only for raw edits".into());
        }
        if matches!(edit.name.as_str(), "units" | "standard_name")
            && (edit.kind != MetadataKind::Text || edit.value.trim().is_empty())
        {
            return Err("This NetCDF convention attribute requires nonempty text".into());
        }
        if edit.name == "coordinates" {
            let names = edit.value.split_whitespace().collect::<Vec<_>>();
            let lat = names
                .iter()
                .copied()
                .filter(|name| {
                    snapshot
                        .latitude_candidates
                        .iter()
                        .any(|p| p.rsplit('/').next() == Some(*name))
                })
                .collect::<Vec<_>>();
            let lon = names
                .iter()
                .copied()
                .filter(|name| {
                    snapshot
                        .longitude_candidates
                        .iter()
                        .any(|p| p.rsplit('/').next() == Some(*name))
                })
                .collect::<Vec<_>>();
            let parent = object_path
                .rsplit_once('/')
                .map_or("", |(parent, _)| parent);
            let nc = netcdf::open(file_path).map_err(|e| e.to_string())?;
            let valid = lat.len() == 1
                && lon.len() == 1
                && names.len() >= 2
                && names.iter().all(|name| {
                    nc.variable(format!("{parent}/{name}").trim_start_matches('/'))
                        .is_some()
                })
                && valid_netcdf_coordinate_pair(file_path, object_path, lat[0], lon[0])?;
            if !valid {
                return Err("Choose compatible latitude and longitude variables".into());
            }
            if edit.kind != MetadataKind::Text {
                return Err("coordinates must be text".into());
            }
        }
        if edit.name == "axis" {
            if edit.kind != MetadataKind::Text || edit.array {
                return Err("axis must be nonempty text".into());
            }
            if !matches!(edit.value.trim(), "X" | "Y" | "Z" | "T") {
                return Err("axis must be X, Y, Z, or T".into());
            }
        }
        if matches!(edit.name.as_str(), "bounds" | "grid_mapping") {
            if edit.kind != MetadataKind::Text || edit.array {
                return Err(format!("{} must name one variable", edit.name));
            }
            let names = edit.value.split_whitespace().collect::<Vec<_>>();
            if names.len() != 1 {
                return Err(format!("{} must name exactly one variable", edit.name));
            }
            let nc = netcdf::open(file_path).map_err(|e| e.to_string())?;
            let data = nc
                .variable(object_path.trim_start_matches('/'))
                .ok_or_else(|| format!("{} can only be edited on a variable", edit.name))?;
            let target_path = crate::cf::resolve_reference(object_path, names[0], |path| {
                nc.variable(path.trim_start_matches('/')).is_some()
            })?;
            let target = nc
                .variable(target_path.trim_start_matches('/'))
                .ok_or_else(|| format!("{} references missing variable {}", edit.name, names[0]))?;
            if edit.name == "bounds" {
                let data_dims = data
                    .dimensions()
                    .iter()
                    .map(netcdf::Dimension::len)
                    .collect::<Vec<_>>();
                let target_dims = target
                    .dimensions()
                    .iter()
                    .map(netcdf::Dimension::len)
                    .collect::<Vec<_>>();
                let identities = crate::cf::dimensions::variable_dimensions(
                    file_path,
                    &[object_path.to_owned(), target_path.clone()],
                )?;
                let source_ids = &identities[&format!("/{}", object_path.trim_start_matches('/'))];
                let target_ids = &identities[&target_path];
                let numeric = matches!(
                    target.vartype(),
                    netcdf::types::NcVariableType::Int(_) | netcdf::types::NcVariableType::Float(_)
                );
                let valid = numeric
                    && crate::cf::bounds_shape_valid(&data_dims, &target_dims)
                    && target_ids[..source_ids.len()] == *source_ids;
                if !valid {
                    return Err(
                        "bounds must be numeric, share the coordinate's dimension identities, and add two endpoints for a 1D coordinate or at least three vertices for a multidimensional coordinate"
                            .into(),
                    );
                }
            } else if !target.dimensions().is_empty() {
                return Err("grid_mapping must reference a scalar variable".into());
            }
        }
    }
    Ok(())
}

pub fn validate_metadata_delete(
    file_path: &Path,
    object_path: &str,
    deletion: &MetadataDelete,
) -> Result<(), String> {
    validate_attribute_name(&deletion.name)?;
    let snapshot = inspect_metadata(file_path, object_path)?;
    let current = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == deletion.name)
        .ok_or_else(|| "Attribute no longer exists; reload metadata before deleting".to_owned())?;
    if current.value != deletion.expected {
        return Err("Attribute changed on disk; reload metadata before deleting".into());
    }
    if !current.editable {
        return Err(current
            .read_only_reason
            .clone()
            .unwrap_or_else(|| "This attribute is read-only".into()));
    }
    if snapshot.format != MetadataFormat::Hdf5 && netcdf_protected_attribute(&deletion.name) {
        return Err("This NetCDF convention attribute needs a dedicated editor".into());
    }
    Ok(())
}

fn netcdf_status(code: i32, action: &str) -> Result<(), String> {
    if code == netcdf_sys::NC_NOERR {
        return Ok(());
    }
    let message = unsafe { CStr::from_ptr(netcdf_sys::nc_strerror(code)) };
    Err(format!("{action}: {}", message.to_string_lossy()))
}

fn delete_netcdf_attribute(
    file_path: &Path,
    object_path: &str,
    attribute_name: &str,
    classic: bool,
) -> Result<(), String> {
    let path = CString::new(
        file_path
            .to_str()
            .ok_or_else(|| "NetCDF file path is not valid UTF-8".to_owned())?,
    )
    .map_err(|e| e.to_string())?;
    let attribute = CString::new(attribute_name).map_err(|e| e.to_string())?;
    let mut segments = object_path
        .trim_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();
    let leaf = segments.pop();
    let groups = segments
        .into_iter()
        .map(CString::new)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let leaf = leaf
        .map(CString::new)
        .transpose()
        .map_err(|e| e.to_string())?;

    let _lock = netcdf_sys::libnetcdf_lock.lock();
    let mut ncid = 0;
    netcdf_status(
        unsafe { netcdf_sys::nc_open(path.as_ptr(), netcdf_sys::NC_WRITE, &mut ncid) },
        "Could not open NetCDF file for attribute deletion",
    )?;
    let result = (|| {
        let mut object_ncid = ncid;
        for group in groups {
            let mut group_ncid = 0;
            netcdf_status(
                unsafe { netcdf_sys::nc_inq_ncid(object_ncid, group.as_ptr(), &mut group_ncid) },
                "Could not locate NetCDF group",
            )?;
            object_ncid = group_ncid;
        }
        let varid = if let Some(leaf) = leaf {
            let mut varid = 0;
            if unsafe { netcdf_sys::nc_inq_varid(object_ncid, leaf.as_ptr(), &mut varid) }
                == netcdf_sys::NC_NOERR
            {
                varid
            } else {
                let mut group_ncid = 0;
                netcdf_status(
                    unsafe { netcdf_sys::nc_inq_ncid(object_ncid, leaf.as_ptr(), &mut group_ncid) },
                    "Could not locate NetCDF variable or group",
                )?;
                object_ncid = group_ncid;
                netcdf_sys::NC_GLOBAL
            }
        } else {
            netcdf_sys::NC_GLOBAL
        };
        if classic {
            netcdf_status(
                unsafe { netcdf_sys::nc_redef(ncid) },
                "Could not enter NetCDF define mode",
            )?;
        }
        netcdf_status(
            unsafe { netcdf_sys::nc_del_att(object_ncid, varid, attribute.as_ptr()) },
            "Could not delete NetCDF attribute",
        )?;
        if classic {
            netcdf_status(
                unsafe { netcdf_sys::nc_enddef(ncid) },
                "Could not leave NetCDF define mode",
            )?;
        }
        netcdf_status(
            unsafe { netcdf_sys::nc_sync(ncid) },
            "Could not sync NetCDF file",
        )
    })();
    let close = netcdf_status(
        unsafe { netcdf_sys::nc_close(ncid) },
        "Could not close NetCDF file",
    );
    result.and(close)
}

pub fn apply_metadata_delete(
    file_path: &Path,
    object_path: &str,
    deletion: &MetadataDelete,
) -> Result<(), String> {
    validate_metadata_delete(file_path, object_path, deletion)?;
    let format = inspect_metadata(file_path, object_path)?.format;
    match format {
        MetadataFormat::Hdf5 => {
            let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
            h5_location(&file, object_path, |location| {
                location
                    .delete_attr(&deletion.name)
                    .map_err(|e| e.to_string())
            })?;
            file.flush().map_err(|e| e.to_string())?;
        }
        MetadataFormat::Netcdf4 | MetadataFormat::NetcdfClassic => delete_netcdf_attribute(
            file_path,
            object_path,
            &deletion.name,
            format == MetadataFormat::NetcdfClassic,
        )?,
    }
    Ok(())
}

fn write_netcdf_attribute(
    file: &mut netcdf::FileMut,
    object_path: &str,
    edit: &MetadataEdit,
) -> Result<(), String> {
    let value = parsed_values(edit.kind, &edit.value, edit.array, None)?;
    if object_path == "/" {
        file.add_attribute(&edit.name, value)
            .map_err(|e| e.to_string())?;
    } else if let Some(mut variable) = file.variable_mut(object_path.trim_start_matches('/')) {
        variable
            .put_attribute(&edit.name, value)
            .map_err(|e| e.to_string())?;
    } else {
        let mut group = file
            .group_mut(object_path.trim_start_matches('/'))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Metadata group is no longer available".to_owned())?;
        group
            .add_attribute(&edit.name, value)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn apply_metadata_edit(
    file_path: &Path,
    object_path: &str,
    edit: &MetadataEdit,
) -> Result<(), String> {
    validate_metadata_edit(file_path, object_path, edit)?;
    let format = inspect_metadata(file_path, object_path)?.format;
    if matches!(edit.name.as_str(), "_FillValue" | "missing_value") {
        let old = edit
            .expected
            .as_deref()
            .map(|value| parsed_markers(edit.kind, value, edit.array))
            .transpose()?;
        let new = parsed_markers(edit.kind, &edit.value, edit.array)?;
        if old.as_ref().is_some_and(|old| old.len() != new.len()) {
            return Err("Missing marker and replacement counts must match".into());
        }
        match format {
            MetadataFormat::Hdf5 | MetadataFormat::Netcdf4 => {
                if format == MetadataFormat::Netcdf4 && edit.name == "missing_value" {
                    let mut file = netcdf::append(file_path).map_err(|e| e.to_string())?;
                    write_netcdf_attribute(&mut file, object_path, edit)?;
                    file.sync().map_err(|e| e.to_string())?;
                    drop(file);
                    if let Some(old) = old {
                        let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
                        let dataset = file.dataset(object_path).map_err(|e| e.to_string())?;
                        rewrite_h5_markers(&dataset, &old, &new)?;
                        file.flush().map_err(|e| e.to_string())?;
                    }
                } else {
                    let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
                    let dataset = file.dataset(object_path).map_err(|e| e.to_string())?;
                    write_h5(&dataset, edit)?;
                    if let Some(old) = old {
                        rewrite_h5_markers(&dataset, &old, &new)?;
                    }
                    file.flush().map_err(|e| e.to_string())?;
                }
            }
            MetadataFormat::NetcdfClassic => {
                let mut file = netcdf::append(file_path).map_err(|e| e.to_string())?;
                file.redef().map_err(|e| e.to_string())?;
                write_netcdf_attribute(&mut file, object_path, edit)?;
                file.enddef().map_err(|e| e.to_string())?;
                if let Some(old) = old {
                    rewrite_netcdf_markers(
                        &mut file,
                        object_path.trim_start_matches('/'),
                        &old,
                        &new,
                    )?;
                }
                file.sync().map_err(|e| e.to_string())?;
            }
        }
        return Ok(());
    }
    match format {
        MetadataFormat::Hdf5 => {
            let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
            h5_location(&file, object_path, |location| write_h5(location, edit))?;
            file.flush().map_err(|e| e.to_string())?;
        }
        MetadataFormat::Netcdf4 | MetadataFormat::NetcdfClassic => {
            let mut file = netcdf::append(file_path).map_err(|e| e.to_string())?;
            if format == MetadataFormat::NetcdfClassic {
                file.redef().map_err(|e| e.to_string())?;
            }
            write_netcdf_attribute(&mut file, object_path, edit)?;
            if format == MetadataFormat::NetcdfClassic {
                file.enddef().map_err(|e| e.to_string())?;
            }
            file.sync().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn attribute_snapshot_matches(current: &MetadataAttribute, expected: &MetadataAttribute) -> bool {
    current.value == expected.value
        && current.kind == expected.kind
        && current.shape == expected.shape
        && current.fixed_string == expected.fixed_string
        && current.editable == expected.editable
}

fn netcdf_managed_attribute(name: &str) -> bool {
    matches!(
        name,
        "DIMENSION_LIST"
            | "REFERENCE_LIST"
            | "CLASS"
            | "NAME"
            | "_NCProperties"
            | "coordinates"
            | "bounds"
            | "grid_mapping"
            | "axis"
    ) || name.starts_with("_Netcdf4")
}

pub fn attribute_copy_restriction(
    format: MetadataFormat,
    attribute: &MetadataAttribute,
) -> Option<String> {
    if !attribute.editable {
        return Some(
            attribute
                .read_only_reason
                .clone()
                .unwrap_or_else(|| "This attribute type cannot be copied safely.".into()),
        );
    }
    if matches!(attribute.name.as_str(), "_FillValue" | "missing_value") {
        return Some(format!(
            "{} is not copied individually because changing it can rewrite dataset values. Use whole-object replacement instead.",
            attribute.name
        ));
    }
    if attribute.fixed_string.is_some() {
        return Some(
            "Fixed-length text attributes can be edited but are not copied individually yet."
                .into(),
        );
    }
    if format != MetadataFormat::Hdf5 {
        if netcdf_managed_attribute(&attribute.name) {
            return Some(
                "NetCDF manages this attribute or it references other variables; use the metadata editor instead."
                    .into(),
            );
        }
        if netcdf_protected_attribute(&attribute.name) {
            return Some(
                "This NetCDF convention attribute needs a dedicated editor and is not copied individually."
                    .into(),
            );
        }
        if matches!(attribute.name.as_str(), "units" | "standard_name")
            && (attribute.kind != MetadataKind::Text || attribute.value.trim().is_empty())
        {
            return Some(format!(
                "{} requires nonempty text in NetCDF files.",
                attribute.name
            ));
        }
    }
    None
}

struct H5AttributeValues<T> {
    scalar: bool,
    values: Vec<T>,
    shape: Vec<usize>,
}

enum H5AttributeData {
    I8(H5AttributeValues<i8>),
    U8(H5AttributeValues<u8>),
    I16(H5AttributeValues<i16>),
    U16(H5AttributeValues<u16>),
    I32(H5AttributeValues<i32>),
    U32(H5AttributeValues<u32>),
    I64(H5AttributeValues<i64>),
    U64(H5AttributeValues<u64>),
    F32(H5AttributeValues<f32>),
    F64(H5AttributeValues<f64>),
    Ascii(H5AttributeValues<VarLenAscii>),
    Unicode(H5AttributeValues<VarLenUnicode>),
}

fn read_h5_attribute_data(
    attr: &H5Attribute,
    kind: MetadataKind,
) -> Result<H5AttributeData, String> {
    let shape = attr.shape();
    let scalar = shape.is_empty();
    macro_rules! read {
        ($variant:ident, $ty:ty) => {{
            let values = if scalar {
                vec![attr.read_scalar::<$ty>().map_err(|e| e.to_string())?]
            } else {
                attr.read_raw::<$ty>().map_err(|e| e.to_string())?
            };
            H5AttributeData::$variant(H5AttributeValues {
                scalar,
                values,
                shape,
            })
        }};
    }
    Ok(match kind {
        MetadataKind::I8 => read!(I8, i8),
        MetadataKind::U8 => read!(U8, u8),
        MetadataKind::I16 => read!(I16, i16),
        MetadataKind::U16 => read!(U16, u16),
        MetadataKind::I32 => read!(I32, i32),
        MetadataKind::U32 => read!(U32, u32),
        MetadataKind::I64 => read!(I64, i64),
        MetadataKind::U64 => read!(U64, u64),
        MetadataKind::F32 => read!(F32, f32),
        MetadataKind::F64 => read!(F64, f64),
        MetadataKind::Text => {
            let descriptor = attr
                .dtype()
                .and_then(|dtype| dtype.to_descriptor())
                .map_err(|e| e.to_string())?;
            match descriptor {
                TypeDescriptor::VarLenAscii => read!(Ascii, VarLenAscii),
                TypeDescriptor::VarLenUnicode => read!(Unicode, VarLenUnicode),
                _ => return Err("This text attribute type cannot be copied safely".into()),
            }
        }
        MetadataKind::Other => return Err("This attribute has an unsupported HDF5 type".into()),
    })
}

fn write_h5_attribute_data(
    location: &Location,
    name: &str,
    data: &H5AttributeData,
) -> Result<(), String> {
    macro_rules! write {
        ($values:expr, $ty:ty) => {{
            let values = $values;
            let created = if values.scalar {
                location
                    .new_attr::<$ty>()
                    .create(name)
                    .map_err(|e| e.to_string())?
            } else {
                location
                    .new_attr::<$ty>()
                    .shape(values.shape.clone())
                    .create(name)
                    .map_err(|e| e.to_string())?
            };
            let result = if values.scalar {
                created
                    .write_scalar(
                        values
                            .values
                            .first()
                            .ok_or_else(|| "Scalar attribute has no value".to_owned())?,
                    )
                    .map_err(|e| e.to_string())
            } else {
                created.write_raw(&values.values).map_err(|e| e.to_string())
            };
            if result.is_err() {
                let _ = location.delete_attr(name);
            }
            result
        }};
    }
    match data {
        H5AttributeData::I8(values) => write!(values, i8),
        H5AttributeData::U8(values) => write!(values, u8),
        H5AttributeData::I16(values) => write!(values, i16),
        H5AttributeData::U16(values) => write!(values, u16),
        H5AttributeData::I32(values) => write!(values, i32),
        H5AttributeData::U32(values) => write!(values, u32),
        H5AttributeData::I64(values) => write!(values, i64),
        H5AttributeData::U64(values) => write!(values, u64),
        H5AttributeData::F32(values) => write!(values, f32),
        H5AttributeData::F64(values) => write!(values, f64),
        H5AttributeData::Ascii(values) => write!(values, VarLenAscii),
        H5AttributeData::Unicode(values) => write!(values, VarLenUnicode),
    }
}

fn copy_h5_attribute(
    source_path: &Path,
    destination_path: &Path,
    object_path: &str,
    name: &str,
    kind: MetadataKind,
    destination_exists: bool,
) -> Result<(), String> {
    let source = H5File::open(source_path).map_err(|e| e.to_string())?;
    let destination = WritableFile::open(destination_path).map_err(|e| e.to_string())?;
    h5_location(&source, object_path, |source_location| {
        h5_location(&destination, object_path, |destination_location| {
            let current_exists = destination_location.attr(name).is_ok();
            if current_exists != destination_exists {
                return Err(
                    "Destination attribute changed on disk; reload metadata before copying".into(),
                );
            }
            let source_attribute = source_location.attr(name).map_err(|e| e.to_string())?;
            let source_data = read_h5_attribute_data(&source_attribute, kind)?;
            let old_data = if destination_exists {
                let old = destination_location.attr(name).map_err(|e| e.to_string())?;
                let old_kind = old
                    .dtype()
                    .and_then(|dtype| dtype.to_descriptor())
                    .map_err(|e| e.to_string())
                    .map(|descriptor| h5_kind(&descriptor))?;
                Some(read_h5_attribute_data(&old, old_kind)?)
            } else {
                None
            };
            if let Some(old) = &old_data {
                let _ = old;
                destination_location
                    .delete_attr(name)
                    .map_err(|e| e.to_string())?;
            }
            if let Err(error) = write_h5_attribute_data(destination_location, name, &source_data) {
                let _ = destination_location.delete_attr(name);
                if let Some(old) = old_data {
                    let _ = write_h5_attribute_data(destination_location, name, &old);
                }
                return Err(error);
            }
            Ok(())
        })
    })?;
    destination.flush().map_err(|e| e.to_string())
}

fn netcdf_attribute_value(file: &netcdf::File, object_path: &str, name: &str) -> Option<NcValue> {
    if object_path == "/" {
        file.attribute(name)
            .and_then(|attribute| attribute.value().ok())
    } else if let Some(variable) = file.variable(object_path.trim_start_matches('/')) {
        variable
            .attribute(name)
            .and_then(|attribute| attribute.value().ok())
    } else {
        let group = file.group(object_path.trim_start_matches('/')).ok()??;
        group
            .attribute(name)
            .and_then(|attribute| attribute.value().ok())
    }
}

fn put_netcdf_attribute_value(
    file: &mut netcdf::FileMut,
    object_path: &str,
    name: &str,
    value: NcValue,
) -> Result<(), String> {
    if object_path == "/" {
        file.add_attribute(name, value).map_err(|e| e.to_string())?;
    } else if let Some(mut variable) = file.variable_mut(object_path.trim_start_matches('/')) {
        variable
            .put_attribute(name, value)
            .map_err(|e| e.to_string())?;
    } else {
        let mut group = file
            .group_mut(object_path.trim_start_matches('/'))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Metadata group is no longer available".to_owned())?;
        group
            .add_attribute(name, value)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn copy_netcdf_attribute(
    source_path: &Path,
    destination_path: &Path,
    object_path: &str,
    name: &str,
    format: MetadataFormat,
    destination_exists: bool,
) -> Result<(), String> {
    let source = netcdf::open(source_path).map_err(|e| e.to_string())?;
    let value = netcdf_attribute_value(&source, object_path, name)
        .ok_or_else(|| format!("Source attribute {name} is no longer available"))?;
    drop(source);
    let mut destination = netcdf::append(destination_path).map_err(|e| e.to_string())?;
    let current_exists = netcdf_attribute_value(&destination, object_path, name).is_some();
    if current_exists != destination_exists {
        return Err("Destination attribute changed on disk; reload metadata before copying".into());
    }
    let old = if destination_exists {
        netcdf_attribute_value(&destination, object_path, name)
    } else {
        None
    };
    if format == MetadataFormat::NetcdfClassic {
        destination.redef().map_err(|e| e.to_string())?;
    }
    if let Err(error) =
        put_netcdf_attribute_value(&mut destination, object_path, name, value.clone())
    {
        if let Some(old) = old {
            let _ = put_netcdf_attribute_value(&mut destination, object_path, name, old);
        }
        if format == MetadataFormat::NetcdfClassic {
            let _ = destination.enddef();
        }
        return Err(error);
    }
    if format == MetadataFormat::NetcdfClassic {
        destination.enddef().map_err(|e| e.to_string())?;
    }
    destination.sync().map_err(|e| e.to_string())
}

/// Copy one attribute between existing objects without changing the destination object.
pub fn copy_metadata_attribute(
    source_path: &Path,
    destination_path: &Path,
    object_path: &str,
    name: &str,
    expected_source: &MetadataAttribute,
    expected_destination: Option<&MetadataAttribute>,
) -> Result<(), String> {
    validate_attribute_name(name)?;
    if expected_source.name != name
        || expected_destination.is_some_and(|attribute| attribute.name != name)
    {
        return Err("Attribute snapshot does not match the requested name".into());
    }
    if same_file(source_path, destination_path) {
        return Err("Source and destination must be different files".into());
    }
    let source = inspect_metadata(source_path, object_path)?;
    let destination = inspect_metadata(destination_path, object_path)?;
    let source_attribute = source
        .attributes
        .iter()
        .find(|attribute| attribute.name == name)
        .ok_or_else(|| format!("Source attribute {name} is no longer available"))?;
    if !attribute_snapshot_matches(source_attribute, expected_source) {
        return Err("Source attribute changed on disk; reload metadata before copying".into());
    }
    let destination_attribute = destination
        .attributes
        .iter()
        .find(|attribute| attribute.name == name);
    let destination_matches = match (destination_attribute, expected_destination) {
        (None, None) => true,
        (Some(current), Some(expected)) => attribute_snapshot_matches(current, expected),
        _ => false,
    };
    if !destination_matches {
        return Err("Destination attribute changed on disk; reload metadata before copying".into());
    }
    if let Some(reason) =
        attribute_copy_restriction(source.format, source_attribute).or_else(|| {
            destination_attribute
                .and_then(|attribute| attribute_copy_restriction(destination.format, attribute))
        })
    {
        return Err(reason);
    }
    match (source.format, destination.format) {
        (MetadataFormat::Hdf5, MetadataFormat::Hdf5) => copy_h5_attribute(
            source_path,
            destination_path,
            object_path,
            name,
            source_attribute.kind,
            destination_attribute.is_some(),
        ),
        (MetadataFormat::Netcdf4, MetadataFormat::Netcdf4)
        | (MetadataFormat::NetcdfClassic, MetadataFormat::NetcdfClassic) => copy_netcdf_attribute(
            source_path,
            destination_path,
            object_path,
            name,
            source.format,
            destination_attribute.is_some(),
        ),
        _ => Err("Attribute copying requires matching file formats".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "h5jive_metadata_{}_{}_{}.nc",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn hdf5_scalar_attribute_is_typed_and_checked_against_stale_value() {
        let file_path = path("hdf5");
        let file = H5File::create(&file_path).unwrap();
        file.new_dataset::<f64>()
            .shape([2])
            .create("values")
            .unwrap();
        file.dataset("values")
            .unwrap()
            .new_attr::<i16>()
            .create("quality")
            .unwrap()
            .write_scalar(&3)
            .unwrap();
        drop(file);
        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        assert_eq!(snapshot.format, MetadataFormat::Hdf5);
        let edit = MetadataEdit {
            name: "quality".into(),
            value: "7".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("3".into()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        assert_eq!(
            H5File::open(&file_path)
                .unwrap()
                .dataset("values")
                .unwrap()
                .attr("quality")
                .unwrap()
                .read_scalar::<i16>()
                .unwrap(),
            7
        );
        assert!(apply_metadata_edit(&file_path, "/values", &edit)
            .unwrap_err()
            .contains("changed on disk"));
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn hdf5_fixed_length_scalar_text_is_editable_and_length_checked() {
        let file_path = path("hdf5_fixed_text");
        let file = H5File::create(&file_path).unwrap();
        file.new_attr::<FixedAscii<8>>()
            .create("Conventions")
            .unwrap()
            .write_scalar(&FixedAscii::<8>::from_ascii("CF-1.6").unwrap())
            .unwrap();
        file.new_attr::<FixedUnicode<8>>()
            .create("title")
            .unwrap()
            .write_scalar(&FixedUnicode::<8>::from_str("café").unwrap())
            .unwrap();
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/").unwrap();
        let conventions = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "Conventions")
            .unwrap();
        assert_eq!(conventions.kind, MetadataKind::Text);
        assert_eq!(
            conventions.fixed_string,
            Some(FixedString {
                length: 8,
                ascii: true
            })
        );
        assert!(conventions.editable);
        let title = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "title")
            .unwrap();
        assert_eq!(
            title.fixed_string,
            Some(FixedString {
                length: 8,
                ascii: false
            })
        );

        let edit = MetadataEdit {
            name: "Conventions".into(),
            value: "CF-1.7".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some(conventions.value.clone()),
        };
        apply_metadata_edit(&file_path, "/", &edit).unwrap();

        let snapshot = inspect_metadata(&file_path, "/").unwrap();
        let conventions = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "Conventions")
            .unwrap();
        assert_eq!(conventions.value, "CF-1.7");
        let too_long = MetadataEdit {
            name: "Conventions".into(),
            value: "CF-1.7-TOO-LONG".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some(conventions.value.clone()),
        };
        let error = validate_metadata_edit(&file_path, "/", &too_long).unwrap_err();
        assert!(error.contains("at most 8 bytes"), "{error}");

        let title_edit = MetadataEdit {
            name: "title".into(),
            value: "café!".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some(title.value.clone()),
        };
        apply_metadata_edit(&file_path, "/", &title_edit).unwrap();
        let snapshot = inspect_metadata(&file_path, "/").unwrap();
        assert_eq!(
            snapshot
                .attributes
                .iter()
                .find(|attribute| attribute.name == "title")
                .unwrap()
                .value,
            "café!"
        );

        let file = H5File::open(&file_path).unwrap();
        let attribute = file.attr("Conventions").unwrap();
        assert_eq!(
            attribute.dtype().unwrap().to_descriptor().unwrap(),
            TypeDescriptor::FixedAscii(8)
        );
        drop(attribute);
        drop(file);
        let _ = std::fs::remove_file(file_path);
    }

    #[test]
    fn hdf5_attribute_copy_preserves_type_shape_and_unrelated_data() {
        let source_path = path("hdf5_attr_copy_source");
        let destination_path = path("hdf5_attr_copy_destination");
        let source = H5File::create(&source_path).unwrap();
        let destination = H5File::create(&destination_path).unwrap();
        for file in [&source, &destination] {
            file.new_dataset_builder()
                .with_data(&[1.0_f64, 2.0, 3.0])
                .create("values")
                .unwrap();
        }
        let source_dataset = source.dataset("values").unwrap();
        source_dataset
            .new_attr::<i16>()
            .shape([2, 2])
            .create("quality")
            .unwrap()
            .write_raw(&[1_i16, 2, 3, 4])
            .unwrap();
        source_dataset
            .new_attr::<VarLenUnicode>()
            .create("keep")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("source").unwrap())
            .unwrap();
        let destination_dataset = destination.dataset("values").unwrap();
        destination_dataset
            .new_attr::<f32>()
            .create("quality")
            .unwrap()
            .write_scalar(&9.0_f32)
            .unwrap();
        destination_dataset
            .new_attr::<VarLenUnicode>()
            .create("keep")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("destination").unwrap())
            .unwrap();
        drop((source_dataset, destination_dataset));
        drop((source, destination));

        let source_snapshot = inspect_metadata(&source_path, "/values").unwrap();
        let destination_snapshot = inspect_metadata(&destination_path, "/values").unwrap();
        let expected_source = source_snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "quality")
            .unwrap();
        let expected_destination = destination_snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "quality")
            .unwrap();
        copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "quality",
            expected_source,
            Some(expected_destination),
        )
        .unwrap();

        let file = H5File::open(&destination_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        let quality = dataset.attr("quality").unwrap();
        assert_eq!(quality.shape(), [2, 2]);
        assert_eq!(quality.read_raw::<i16>().unwrap(), [1, 2, 3, 4]);
        assert_eq!(dataset.read_raw::<f64>().unwrap(), [1.0, 2.0, 3.0]);
        assert_eq!(
            dataset
                .attr("keep")
                .unwrap()
                .read_scalar::<VarLenUnicode>()
                .unwrap()
                .as_str(),
            "destination"
        );
        drop(quality);
        drop((dataset, file));

        let destination_snapshot = inspect_metadata(&destination_path, "/values").unwrap();
        let expected_destination = destination_snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "quality")
            .unwrap();
        let stale = H5File::open_rw(&destination_path).unwrap();
        stale
            .dataset("values")
            .unwrap()
            .attr("quality")
            .unwrap()
            .write_raw(&[8_i16, 9, 10, 11])
            .unwrap();
        stale.flush().unwrap();
        drop(stale);
        let error = copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "quality",
            expected_source,
            Some(expected_destination),
        )
        .unwrap_err();
        assert!(error.contains("changed on disk"));
        let file = H5File::open(&destination_path).unwrap();
        assert_eq!(
            file.dataset("values")
                .unwrap()
                .attr("quality")
                .unwrap()
                .read_raw::<i16>()
                .unwrap(),
            [8, 9, 10, 11]
        );
        drop(file);
        std::fs::remove_file(source_path).unwrap();
        std::fs::remove_file(destination_path).unwrap();
    }

    #[test]
    fn hdf5_attribute_copy_creates_missing_attributes_and_rejects_same_file() {
        let source_path = path("hdf5_attr_create_source");
        let destination_path = path("hdf5_attr_create_destination");
        let source = H5File::create(&source_path).unwrap();
        let destination = H5File::create(&destination_path).unwrap();
        for file in [&source, &destination] {
            file.new_dataset_builder()
                .with_data(&[1_u8, 2])
                .create("values")
                .unwrap();
        }
        source
            .dataset("values")
            .unwrap()
            .new_attr::<u16>()
            .shape([2])
            .create("flags")
            .unwrap()
            .write_raw(&[4_u16, 5])
            .unwrap();
        destination
            .dataset("values")
            .unwrap()
            .new_attr::<i8>()
            .create("destination_only")
            .unwrap()
            .write_scalar(&-3)
            .unwrap();
        drop((source, destination));

        let expected = inspect_metadata(&source_path, "/values")
            .unwrap()
            .attributes
            .into_iter()
            .find(|attribute| attribute.name == "flags")
            .unwrap();
        copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "flags",
            &expected,
            None,
        )
        .unwrap();
        let copied = inspect_metadata(&destination_path, "/values").unwrap();
        let flags = copied
            .attributes
            .iter()
            .find(|attribute| attribute.name == "flags")
            .unwrap();
        assert_eq!(flags.kind, MetadataKind::U16);
        assert_eq!(flags.shape, [2]);
        assert_eq!(flags.value, "[4, 5]");
        let reverse_expected = inspect_metadata(&destination_path, "/values")
            .unwrap()
            .attributes
            .into_iter()
            .find(|attribute| attribute.name == "destination_only")
            .unwrap();
        copy_metadata_attribute(
            &destination_path,
            &source_path,
            "/values",
            "destination_only",
            &reverse_expected,
            None,
        )
        .unwrap();
        let reverse = inspect_metadata(&source_path, "/values").unwrap();
        let destination_only = reverse
            .attributes
            .iter()
            .find(|attribute| attribute.name == "destination_only")
            .unwrap();
        assert_eq!(destination_only.kind, MetadataKind::I8);
        assert_eq!(destination_only.value, "-3");
        assert!(copy_metadata_attribute(
            &source_path,
            &source_path,
            "/values",
            "flags",
            &expected,
            None,
        )
        .unwrap_err()
        .contains("different files"));

        let source = H5File::open_rw(&source_path).unwrap();
        source
            .dataset("values")
            .unwrap()
            .new_attr::<u8>()
            .create("read_only_probe")
            .unwrap()
            .write_scalar(&1)
            .unwrap();
        source.flush().unwrap();
        drop(source);
        let probe = inspect_metadata(&source_path, "/values")
            .unwrap()
            .attributes
            .into_iter()
            .find(|attribute| attribute.name == "read_only_probe")
            .unwrap();
        let mut permissions = std::fs::metadata(&destination_path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&destination_path, permissions.clone()).unwrap();
        assert!(copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "read_only_probe",
            &probe,
            None,
        )
        .unwrap_err()
        .contains("read-only"));
        permissions.set_readonly(false);
        std::fs::set_permissions(&destination_path, permissions).unwrap();
        assert!(inspect_metadata(&destination_path, "/values")
            .unwrap()
            .attributes
            .iter()
            .all(|attribute| attribute.name != "read_only_probe"));
        std::fs::remove_file(source_path).unwrap();
        std::fs::remove_file(destination_path).unwrap();
    }

    #[test]
    fn netcdf_attribute_copy_respects_protected_attributes() {
        fn check(classic: bool) {
            let source_path = path(if classic {
                "netcdf_attr_copy_classic_source"
            } else {
                "netcdf_attr_copy4_source"
            });
            let destination_path = path(if classic {
                "netcdf_attr_copy_classic_destination"
            } else {
                "netcdf_attr_copy4_destination"
            });
            for (path, description) in [
                (&source_path, Some("source description")),
                (&destination_path, None),
            ] {
                let options = if classic {
                    netcdf::Options::empty()
                } else {
                    netcdf::Options::NETCDF4
                };
                let mut file = netcdf::create_with(path, options).unwrap();
                file.add_dimension("sample", 2).unwrap();
                let mut variable = file.add_variable::<f32>("values", &["sample"]).unwrap();
                if let Some(description) = description {
                    variable.put_attribute("description", description).unwrap();
                }
                variable.put_attribute("scale_factor", 0.5_f32).unwrap();
                drop(variable);
                file.enddef().unwrap();
                let mut variable = file.variable_mut("values").unwrap();
                variable.put_values(&[1.0_f32, 2.0], ..).unwrap();
                drop(variable);
                drop(file);
            }
            let source_snapshot = inspect_metadata(&source_path, "/values").unwrap();
            let expected = source_snapshot
                .attributes
                .iter()
                .find(|attribute| attribute.name == "description")
                .unwrap();
            copy_metadata_attribute(
                &source_path,
                &destination_path,
                "/values",
                "description",
                expected,
                None,
            )
            .unwrap();
            let file = netcdf::open(&destination_path).unwrap();
            let variable = file.variable("values").unwrap();
            assert_eq!(
                variable.attribute_value("description").unwrap().unwrap(),
                NcValue::Str("source description".into())
            );
            assert_eq!(variable.get_values::<f32, _>(..).unwrap(), [1.0, 2.0]);
            drop(variable);
            drop(file);

            let protected = source_snapshot
                .attributes
                .iter()
                .find(|attribute| attribute.name == "scale_factor")
                .unwrap();
            assert!(copy_metadata_attribute(
                &source_path,
                &destination_path,
                "/values",
                "scale_factor",
                protected,
                source_snapshot
                    .attributes
                    .iter()
                    .find(|attribute| attribute.name == "scale_factor"),
            )
            .unwrap_err()
            .contains("dedicated editor"));
            std::fs::remove_file(source_path).unwrap();
            std::fs::remove_file(destination_path).unwrap();
        }
        check(true);
        check(false);
    }

    #[test]
    fn hdf5_attribute_delete_requires_the_current_value_and_removes_it() {
        let file_path = path("hdf5_delete");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<f64>()
            .shape([2])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("quality")
            .unwrap()
            .write_scalar(&3)
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("keep")
            .unwrap()
            .write_scalar(&4)
            .unwrap();
        drop(dataset);
        drop(file);

        let stale = MetadataDelete {
            name: "quality".into(),
            expected: "2".into(),
        };
        assert!(validate_metadata_delete(&file_path, "/values", &stale)
            .unwrap_err()
            .contains("changed on disk"));
        let deletion = MetadataDelete {
            name: "quality".into(),
            expected: "3".into(),
        };
        apply_metadata_delete(&file_path, "/values", &deletion).unwrap();

        let file = H5File::open(&file_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        assert!(dataset.attr("quality").is_err());
        assert_eq!(
            dataset.attr("keep").unwrap().read_scalar::<i16>().unwrap(),
            4
        );
        drop(dataset);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_attribute_delete_works_for_classic_and_netcdf4() {
        fn check(classic: bool) {
            let file_path = path(if classic {
                "netcdf_delete_classic"
            } else {
                "netcdf_delete4"
            });
            let mut file = netcdf::create_with(
                &file_path,
                if classic {
                    netcdf::Options::empty()
                } else {
                    netcdf::Options::NETCDF4
                },
            )
            .unwrap();
            file.add_dimension("sample", 2).unwrap();
            let mut variable = file.add_variable::<f32>("values", &["sample"]).unwrap();
            variable.put_attribute("description", "measured").unwrap();
            variable.put_attribute("keep", 7_i16).unwrap();
            variable.put_attribute("scale_factor", 0.5_f32).unwrap();
            drop(variable);
            drop(file);

            let snapshot = inspect_metadata(&file_path, "/values").unwrap();
            assert_eq!(
                snapshot.format,
                if classic {
                    MetadataFormat::NetcdfClassic
                } else {
                    MetadataFormat::Netcdf4
                }
            );
            let protected = MetadataDelete {
                name: "scale_factor".into(),
                expected: "0.5".into(),
            };
            assert!(validate_metadata_delete(&file_path, "/values", &protected).is_err());
            let deletion = MetadataDelete {
                name: "description".into(),
                expected: "measured".into(),
            };
            apply_metadata_delete(&file_path, "/values", &deletion).unwrap();

            let file = netcdf::open(&file_path).unwrap();
            let variable = file.variable("values").unwrap();
            assert!(variable.attribute_value("description").is_none());
            assert_eq!(
                variable.attribute_value("keep").unwrap().unwrap(),
                NcValue::Short(7)
            );
            drop(file);
            std::fs::remove_file(file_path).unwrap();
        }

        check(true);
        check(false);
    }

    #[test]
    fn hdf5_numeric_arrays_preserve_shape_and_support_creation() {
        let file_path = path("hdf5_array");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<f32>()
            .shape([2])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<i16>()
            .shape([2, 2])
            .create("limits")
            .unwrap()
            .write_raw(&[1_i16, 2, 3, 4])
            .unwrap();
        dataset
            .new_attr::<VarLenUnicode>()
            .shape([2])
            .create("labels")
            .unwrap()
            .write_raw(&[
                VarLenUnicode::from_str("alpha").unwrap(),
                VarLenUnicode::from_str("beta").unwrap(),
            ])
            .unwrap();
        drop(dataset);
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        let limits = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "limits")
            .unwrap();
        assert_eq!(limits.shape, vec![2, 2]);
        assert_eq!(limits.value, "[1, 2, 3, 4]");
        assert!(limits.editable);
        let labels = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "labels")
            .unwrap();
        assert_eq!(labels.shape, vec![2]);
        assert_eq!(labels.value, "[\"alpha\", \"beta\"]");
        assert!(labels.editable);

        let edit = MetadataEdit {
            name: "limits".into(),
            value: "[9, 8, 7, 6]".into(),
            kind: MetadataKind::I16,
            array: true,
            expected: Some(limits.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let labels_edit = MetadataEdit {
            name: "labels".into(),
            value: "[\"gamma, one\", \"delta\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: Some(labels.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &labels_edit).unwrap();
        let file = H5File::open(&file_path).unwrap();
        let limits = file.dataset("values").unwrap().attr("limits").unwrap();
        assert_eq!(limits.shape(), vec![2, 2]);
        assert_eq!(limits.read_raw::<i16>().unwrap(), vec![9, 8, 7, 6]);
        let labels = file.dataset("values").unwrap().attr("labels").unwrap();
        assert_eq!(labels.shape(), vec![2]);
        assert_eq!(
            labels
                .read_raw::<VarLenUnicode>()
                .unwrap()
                .into_iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>(),
            vec!["gamma, one", "delta"]
        );
        drop(labels);
        drop(limits);
        drop(file);

        let wrong_count = MetadataEdit {
            value: "[1, 2]".into(),
            expected: Some("[9, 8, 7, 6]".into()),
            ..edit
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong_count)
            .unwrap_err()
            .contains("Expected 4"));

        let new_array = MetadataEdit {
            name: "new_values".into(),
            value: "[5, 6, 7]".into(),
            kind: MetadataKind::I16,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_array).unwrap();
        let new_labels = MetadataEdit {
            name: "new_labels".into(),
            value: "[\"one\", \"two\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_labels).unwrap();
        let file = H5File::open(&file_path).unwrap();
        let created = file.dataset("values").unwrap().attr("new_values").unwrap();
        assert_eq!(created.shape(), vec![3]);
        assert_eq!(created.read_raw::<i16>().unwrap(), vec![5, 6, 7]);
        let created_labels = file.dataset("values").unwrap().attr("new_labels").unwrap();
        assert_eq!(created_labels.shape(), vec![2]);
        assert_eq!(
            created_labels
                .read_raw::<VarLenUnicode>()
                .unwrap()
                .into_iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>(),
            vec!["one", "two"]
        );
        drop(created_labels);
        drop(created);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_numeric_arrays_round_trip_and_create_new_attributes() {
        let file_path = path("netcdf_array");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("sample", 2).unwrap();
        let mut variable = file.add_variable::<f32>("values", &["sample"]).unwrap();
        variable
            .put_attribute("array_values", vec![1_i16, 2, 3])
            .unwrap();
        variable
            .put_attribute("array_labels", vec!["alpha".to_owned(), "beta".to_owned()])
            .unwrap();
        drop(variable);
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        let array_values = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "array_values")
            .unwrap();
        assert_eq!(array_values.shape, vec![3]);
        assert_eq!(array_values.value, "[1, 2, 3]");
        assert!(array_values.editable);
        let array_labels = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "array_labels")
            .unwrap();
        assert_eq!(array_labels.shape, vec![2]);
        assert_eq!(array_labels.value, "[\"alpha\", \"beta\"]");
        assert!(array_labels.editable);

        let edit = MetadataEdit {
            name: "array_values".into(),
            value: "[4, 5, 6]".into(),
            kind: MetadataKind::I16,
            array: true,
            expected: Some(array_values.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let labels_edit = MetadataEdit {
            name: "array_labels".into(),
            value: "[\"gamma, one\", \"delta\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: Some(array_labels.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &labels_edit).unwrap();
        let file = netcdf::open(&file_path).unwrap();
        assert!(matches!(
            file.variable("values")
                .unwrap()
                .attribute_value("array_values")
                .unwrap()
                .unwrap(),
            NcValue::Shorts(values) if values == vec![4, 5, 6]
        ));
        assert_eq!(
            file.variable("values")
                .unwrap()
                .attribute_value("array_labels")
                .unwrap()
                .unwrap(),
            NcValue::Strs(vec!["gamma, one".into(), "delta".into()])
        );
        drop(file);

        let wrong_count = MetadataEdit {
            value: "[1, 2]".into(),
            expected: Some("[4, 5, 6]".into()),
            ..edit
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong_count).is_err());

        let new_array = MetadataEdit {
            name: "new_array".into(),
            value: "1.5, 2.5".into(),
            kind: MetadataKind::F32,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_array).unwrap();
        let new_labels = MetadataEdit {
            name: "new_labels".into(),
            value: "[\"one\", \"two\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_labels).unwrap();
        let file = netcdf::open(&file_path).unwrap();
        assert!(matches!(
            file.variable("values")
                .unwrap()
                .attribute_value("new_array")
                .unwrap()
                .unwrap(),
            NcValue::Floats(values) if values == vec![1.5, 2.5]
        ));
        assert_eq!(
            file.variable("values")
                .unwrap()
                .attribute_value("new_labels")
                .unwrap()
                .unwrap(),
            NcValue::Strs(vec!["one".into(), "two".into()])
        );
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn text_arrays_use_quoted_values_and_round_trip_escapes() {
        let values = parsed_values(
            MetadataKind::Text,
            r#"["alpha", "a, b", "quote\"d", "back\\slash", "line\nbreak"]"#,
            true,
            Some(5),
        )
        .unwrap();
        assert_eq!(
            values,
            NcValue::Strs(vec![
                "alpha".into(),
                "a, b".into(),
                "quote\"d".into(),
                "back\\slash".into(),
                "line\nbreak".into(),
            ])
        );
        assert_eq!(
            format_string_array(&[
                "alpha".into(),
                "a, b".into(),
                "quote\"d".into(),
                "back\\slash".into(),
                "line\nbreak".into(),
            ]),
            r#"["alpha", "a, b", "quote\"d", "back\\slash", "line\nbreak"]"#
        );
        assert!(parsed_values(MetadataKind::Text, "[\"alpha\", beta]", true, None).is_err());
        assert!(parsed_values(MetadataKind::Text, "[\"alpha\",]", true, None).is_err());
        assert!(parsed_values(MetadataKind::Text, "[\"alpha\"]", true, Some(2)).is_err());
    }

    #[test]
    fn hdf5_fill_marker_keeps_the_dataset_numeric_type() {
        let file_path = path("hdf5_fill");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<i16>()
            .shape([4])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-1)
            .unwrap();
        dataset.write_raw(&[1_i16, -1, 2, -1]).unwrap();
        drop(dataset);
        drop(file);
        let edit = MetadataEdit {
            name: "_FillValue".into(),
            value: "-99".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("-1".into()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let file = H5File::open(&file_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        assert_eq!(
            dataset
                .attr("_FillValue")
                .unwrap()
                .read_scalar::<i16>()
                .unwrap(),
            -99
        );
        assert_eq!(dataset.read_raw::<i16>().unwrap(), vec![1, -99, 2, -99]);
        drop(dataset);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn hdf5_missing_markers_rewrite_as_one_mapping() {
        let file_path = path("hdf5_missing");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<f64>()
            .shape([4])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<f64>()
            .shape([2])
            .create("missing_value")
            .unwrap()
            .write_raw(&[-8888.0, -7777.0])
            .unwrap();
        dataset
            .write_raw(&[1.0_f64, -8888.0, -7777.0, 3.0])
            .unwrap();
        drop(dataset);
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        let missing = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "missing_value")
            .unwrap();
        assert_eq!(missing.value, "[-8888, -7777]");
        assert_eq!(missing.shape, vec![2]);
        assert!(missing.editable);
        let edit = MetadataEdit {
            name: "missing_value".into(),
            value: "[-7777, -8888]".into(),
            kind: MetadataKind::F64,
            array: true,
            expected: Some(missing.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();

        let file = H5File::open(&file_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        assert_eq!(
            dataset
                .attr("missing_value")
                .unwrap()
                .read_raw::<f64>()
                .unwrap(),
            vec![-7777.0, -8888.0]
        );
        assert_eq!(
            dataset.read_raw::<f64>().unwrap(),
            vec![1.0, -7777.0, -8888.0, 3.0]
        );
        drop(dataset);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_classic_missing_marker_rewrites_stored_values() {
        let file_path = path("missing_classic");
        let mut file = netcdf::create_with(&file_path, netcdf::Options::empty()).unwrap();
        file.add_dimension("sample", 4).unwrap();
        let mut variable = file.add_variable::<i16>("values", &["sample"]).unwrap();
        variable.put_attribute("missing_value", -1_i16).unwrap();
        drop(variable);
        file.enddef().unwrap();
        file.variable_mut("values")
            .unwrap()
            .put_values(&[1_i16, -1, 2, -1], ..)
            .unwrap();
        drop(file);

        let edit = MetadataEdit {
            name: "missing_value".into(),
            value: "-99".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("-1".into()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();

        let file = netcdf::open(&file_path).unwrap();
        let variable = file.variable("values").unwrap();
        assert!(matches!(
            variable.attribute_value("missing_value").unwrap().unwrap(),
            NcValue::Short(-99)
        ));
        assert_eq!(
            variable.get_values::<i16, _>(..).unwrap(),
            vec![1, -99, 2, -99]
        );
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_coordinates_accept_compatible_variables_and_reject_missing_ones() {
        let file_path = path("netcdf4");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("row", 2).unwrap();
        file.add_dimension("column", 3).unwrap();
        file.add_variable::<f32>("lat", &["row"]).unwrap();
        file.add_variable::<f32>("lon", &["column"]).unwrap();
        file.add_variable::<f32>("longitude_wrong", &["row"])
            .unwrap();
        file.add_variable::<f32>("values", &["row", "column"])
            .unwrap();
        drop(file);
        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        assert_eq!(snapshot.format, MetadataFormat::Netcdf4);
        let dimensions = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "DIMENSION_LIST")
            .unwrap();
        assert_eq!(dimensions.value, "[/row, /column]");
        assert!(!dimensions.editable);
        assert!(dimensions.read_only_reason.is_some());
        assert!(validate_metadata_edit(
            &file_path,
            "/values",
            &MetadataEdit {
                name: "DIMENSION_LIST".into(),
                value: "[/column, /row]".into(),
                kind: dimensions.kind,
                array: false,
                expected: Some(dimensions.value.clone()),
            }
        )
        .is_err());
        assert_eq!(snapshot.latitude_candidates, vec!["/lat"]);
        assert!(snapshot.longitude_candidates.contains(&"/lon".into()));
        let edit = MetadataEdit {
            name: "coordinates".into(),
            value: "lat lon".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let actual = netcdf::open(&file_path)
            .unwrap()
            .variable("values")
            .unwrap()
            .attribute_value("coordinates")
            .unwrap()
            .unwrap();
        assert!(matches!(actual, NcValue::Str(value) if value == "lat lon"));
        let invalid = MetadataEdit {
            name: "coordinates".into(),
            value: "bad lon".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some("lat lon".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &invalid).is_err());
        let wrong_axis = MetadataEdit {
            name: "coordinates".into(),
            value: "lat longitude_wrong".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some("lat lon".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong_axis).is_err());
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_reference_attributes_validate_targets_and_axis_codes() {
        let file_path = path("netcdf_references");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("row", 2).unwrap();
        file.add_dimension("column", 3).unwrap();
        file.add_dimension("nv", 2).unwrap();
        let mut latitude = file.add_variable::<f32>("lat", &["row"]).unwrap();
        latitude.put_values(&[50.0_f32, 51.0], ..).unwrap();
        drop(latitude);
        let mut bounds = file
            .add_variable::<f32>("lat_bnds", &["row", "nv"])
            .unwrap();
        bounds
            .put_values(&[49.0_f32, 49.5, 50.5, 51.5], ..)
            .unwrap();
        drop(bounds);
        let mut crs = file.add_variable::<i32>("crs", &[]).unwrap();
        crs.put_attribute("grid_mapping_name", "latitude_longitude")
            .unwrap();
        drop(crs);
        file.add_variable::<f32>("values", &["row", "column"])
            .unwrap();
        drop(file);

        let axis = MetadataEdit {
            name: "axis".into(),
            value: "Y".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        validate_metadata_edit(&file_path, "/lat", &axis).unwrap();
        assert!(validate_metadata_edit(
            &file_path,
            "/lat",
            &MetadataEdit {
                value: "Q".into(),
                ..axis
            }
        )
        .is_err());

        let bounds_edit = MetadataEdit {
            name: "bounds".into(),
            value: "lat_bnds".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        validate_metadata_edit(&file_path, "/lat", &bounds_edit).unwrap();
        assert!(validate_metadata_edit(
            &file_path,
            "/lat",
            &MetadataEdit {
                value: "missing_bounds".into(),
                ..bounds_edit
            }
        )
        .is_err());

        let grid_mapping = MetadataEdit {
            name: "grid_mapping".into(),
            value: "crs".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        validate_metadata_edit(&file_path, "/values", &grid_mapping).unwrap();
        assert!(validate_metadata_edit(
            &file_path,
            "/values",
            &MetadataEdit {
                value: "lat".into(),
                ..grid_mapping
            }
        )
        .is_err());
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn classic_netcdf_ordinary_attribute_uses_netcdf_api() {
        let file_path = path("classic");
        let mut file = netcdf::create_with(&file_path, netcdf::Options::empty()).unwrap();
        file.add_dimension("sample", 2).unwrap();
        file.add_variable::<f32>("values", &["sample"]).unwrap();
        drop(file);
        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        assert_eq!(snapshot.format, MetadataFormat::NetcdfClassic);
        let edit = MetadataEdit {
            name: "description".into(),
            value: "measured".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let actual = netcdf::open(&file_path)
            .unwrap()
            .variable("values")
            .unwrap()
            .attribute_value("description")
            .unwrap()
            .unwrap();
        assert!(matches!(actual, NcValue::Str(value) if value == "measured"));
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_fill_marker_rewrites_stored_values() {
        fn check(classic: bool) {
            let file_path = path(if classic {
                "fill_classic"
            } else {
                "fill_netcdf4"
            });
            let mut file = if classic {
                netcdf::create_with(&file_path, netcdf::Options::empty()).unwrap()
            } else {
                netcdf::create(&file_path).unwrap()
            };
            file.add_dimension("sample", 4).unwrap();
            let mut variable = file.add_variable::<i16>("values", &["sample"]).unwrap();
            variable.put_attribute("_FillValue", -1_i16).unwrap();
            drop(variable);
            if classic {
                file.enddef().unwrap();
            }
            file.variable_mut("values")
                .unwrap()
                .put_values(&[1_i16, -1, 2, -1], ..)
                .unwrap();
            drop(file);

            let edit = MetadataEdit {
                name: "_FillValue".into(),
                value: "-99".into(),
                kind: MetadataKind::I16,
                array: false,
                expected: Some("-1".into()),
            };
            apply_metadata_edit(&file_path, "/values", &edit).unwrap();

            let file = netcdf::open(&file_path).unwrap();
            let variable = file.variable("values").unwrap();
            let fill = variable.attribute_value("_FillValue").unwrap().unwrap();
            assert!(matches!(fill, NcValue::Short(-99)));
            assert_eq!(
                variable.get_values::<i16, _>(..).unwrap(),
                vec![1, -99, 2, -99]
            );
            drop(file);
            std::fs::remove_file(file_path).unwrap();
        }

        check(false);
        check(true);
    }

    #[test]
    fn netcdf_fill_marker_requires_the_exact_dataset_type() {
        let file_path = path("fill_type");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("sample", 2).unwrap();
        let mut variable = file.add_variable::<i16>("values", &["sample"]).unwrap();
        variable.put_attribute("_FillValue", -1_i16).unwrap();
        drop(variable);
        drop(file);
        let wrong = MetadataEdit {
            name: "_FillValue".into(),
            value: "-9".into(),
            kind: MetadataKind::F64,
            array: false,
            expected: Some("-1".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong).is_err());
        std::fs::remove_file(file_path).unwrap();
    }
}
