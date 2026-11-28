//! Typed attribute inspection and edits, with NetCDF conventions kept in the backend.

use crate::{geographic_coordinate_role, File, Kind, WritableFile};
use hdf5_metno::{
    types::{FloatSize, IntSize, TypeDescriptor, VarLenArray, VarLenAscii, VarLenUnicode},
    Attribute as H5Attribute, File as H5File, Location, ObjectReference1, ReferencedObject,
};
use netcdf::{
    types::{FloatType, IntType, NcVariableType},
    AttributeValue as NcValue,
};
use std::{path::Path, str::FromStr};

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
}

#[derive(Clone, Debug)]
pub struct MetadataAttribute {
    pub name: String,
    pub value: String,
    pub kind: MetadataKind,
    pub editable: bool,
    pub read_only_reason: Option<String>,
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
    /// Value read when the edit was staged; None means the attribute must not exist.
    pub expected: Option<String>,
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
    let kind = h5_kind(&descriptor);
    let scalar = attr.ndim() == 0;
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
            MetadataKind::Text if matches!(descriptor, TypeDescriptor::VarLenAscii) => {
                read!(VarLenAscii)
            }
            MetadataKind::Text => read!(VarLenUnicode),
            MetadataKind::Other => format!("<{descriptor}; shape {:?}>", attr.shape()),
        }
    } else {
        format!("<{descriptor}; shape {:?}>", attr.shape())
    };
    Ok(MetadataAttribute {
        name,
        value,
        kind,
        editable: scalar && kind != MetadataKind::Other,
        read_only_reason: (!scalar || kind == MetadataKind::Other)
            .then(|| "This attribute has an array or unsupported HDF5 type.".into()),
    })
}

fn netcdf_kind(value: &NcValue) -> (MetadataKind, String) {
    macro_rules! scalar {
        ($value:expr, $kind:expr) => {
            ($kind, $value.to_string())
        };
    }
    match value {
        NcValue::Schar(v) => scalar!(v, MetadataKind::I8),
        NcValue::Uchar(v) => scalar!(v, MetadataKind::U8),
        NcValue::Short(v) => scalar!(v, MetadataKind::I16),
        NcValue::Ushort(v) => scalar!(v, MetadataKind::U16),
        NcValue::Int(v) => scalar!(v, MetadataKind::I32),
        NcValue::Uint(v) => scalar!(v, MetadataKind::U32),
        NcValue::Longlong(v) => scalar!(v, MetadataKind::I64),
        NcValue::Ulonglong(v) => scalar!(v, MetadataKind::U64),
        NcValue::Float(v) => scalar!(v, MetadataKind::F32),
        NcValue::Double(v) => scalar!(v, MetadataKind::F64),
        NcValue::Str(v) => (MetadataKind::Text, v.clone()),
        _ => (MetadataKind::Other, "<array attribute>".into()),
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
        let (kind, value) = netcdf_kind(&attr.value().map_err(|e| e.to_string())?);
        result.push(MetadataAttribute {
            name,
            value,
            kind,
            editable: kind != MetadataKind::Other,
            read_only_reason: (kind == MetadataKind::Other)
                .then(|| "This attribute has an array or unsupported NetCDF type.".into()),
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

pub fn inspect_metadata(file_path: &Path, object_path: &str) -> Result<MetadataSnapshot, String> {
    let (format, attributes, dataset_kind) = if let Ok(h5) = H5File::open(file_path) {
        if h5.attr("_NCProperties").is_ok() {
            let nc = netcdf::open(file_path).map_err(|e| e.to_string())?;
            let (mut attributes, kind) = netcdf_attributes(&nc, object_path)?;
            attributes.extend(hidden_netcdf4_attributes(&h5, object_path, &attributes)?);
            attributes.sort_by(|a, b| a.name.cmp(&b.name));
            (MetadataFormat::Netcdf4, attributes, kind)
        } else {
            let attributes = h5_location(&h5, object_path, |location| {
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
            (MetadataFormat::Hdf5, attributes, kind)
        }
    } else {
        let nc = netcdf::open(file_path).map_err(|e| e.to_string())?;
        let (attributes, kind) = netcdf_attributes(&nc, object_path)?;
        (MetadataFormat::NetcdfClassic, attributes, kind)
    };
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

fn write_h5(location: &Location, edit: &MetadataEdit) -> Result<(), String> {
    let existing = location.attr(&edit.name).ok();
    macro_rules! write {
        ($ty:ty, $value:expr) => {{
            let value: $ty = $value;
            if let Some(attr) = &existing {
                attr.write_scalar(&value).map_err(|e| e.to_string())?;
            } else {
                location
                    .new_attr::<$ty>()
                    .create(edit.name.as_str())
                    .and_then(|attr| attr.write_scalar(&value))
                    .map_err(|e| e.to_string())?;
            }
        }};
    }
    match parsed_value(edit.kind, &edit.value)? {
        NcValue::Schar(v) => write!(i8, v),
        NcValue::Uchar(v) => write!(u8, v),
        NcValue::Short(v) => write!(i16, v),
        NcValue::Ushort(v) => write!(u16, v),
        NcValue::Int(v) => write!(i32, v),
        NcValue::Uint(v) => write!(u32, v),
        NcValue::Longlong(v) => write!(i64, v),
        NcValue::Ulonglong(v) => write!(u64, v),
        NcValue::Float(v) => write!(f32, v),
        NcValue::Double(v) => write!(f64, v),
        NcValue::Str(v) => {
            if let Some(attr) = &existing {
                match attr
                    .dtype()
                    .and_then(|d| d.to_descriptor())
                    .map_err(|e| e.to_string())?
                {
                    TypeDescriptor::VarLenAscii => write!(
                        VarLenAscii,
                        VarLenAscii::from_ascii(&v).map_err(|e| e.to_string())?
                    ),
                    _ => write!(
                        VarLenUnicode,
                        VarLenUnicode::from_str(&v).map_err(|e| e.to_string())?
                    ),
                }
            } else {
                write!(
                    VarLenUnicode,
                    VarLenUnicode::from_str(&v).map_err(|e| e.to_string())?
                );
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

pub fn validate_metadata_edit(
    file_path: &Path,
    object_path: &str,
    edit: &MetadataEdit,
) -> Result<(), String> {
    if edit.name.is_empty() || edit.name.contains('/') || edit.name.contains('\0') {
        return Err("Attribute name must be nonempty and contain no slash".into());
    }
    let snapshot = inspect_metadata(file_path, object_path)?;
    let current = snapshot
        .attributes
        .iter()
        .find(|attr| attr.name == edit.name);
    if current.map(|attr| attr.value.as_str()) != edit.expected.as_deref() {
        return Err("Attribute changed on disk; reload metadata before applying".into());
    }
    if current.is_some_and(|attr| !attr.editable || attr.kind != edit.kind) {
        return Err(current
            .and_then(|attribute| attribute.read_only_reason.clone())
            .unwrap_or_else(|| "Existing attribute type cannot be changed in place".into()));
    }
    parsed_value(edit.kind, &edit.value)?;
    if snapshot.format != MetadataFormat::Hdf5 {
        if matches!(
            edit.name.as_str(),
            "DIMENSION_LIST" | "REFERENCE_LIST" | "CLASS" | "NAME" | "_NCProperties"
        ) || edit.name.starts_with("_Netcdf4")
        {
            return Err("NetCDF manages this HDF5 attribute internally".into());
        }
        if matches!(
            edit.name.as_str(),
            "scale_factor"
                | "add_offset"
                | "missing_value"
                | "bounds"
                | "grid_mapping"
                | "axis"
                | "calendar"
        ) {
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
        if edit.name == "_FillValue" {
            if snapshot.dataset_kind != Some(edit.kind) {
                return Err("_FillValue must have the dataset's numeric type".into());
            }
            return Err("NetCDF cannot change _FillValue after the variable has been created; create a new file with the desired fill value".into());
        }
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
            let value = parsed_value(edit.kind, &edit.value)?;
            if object_path == "/" {
                file.add_attribute(&edit.name, value)
                    .map_err(|e| e.to_string())?;
            } else if let Some(mut variable) =
                file.variable_mut(object_path.trim_start_matches('/'))
            {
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
            if format == MetadataFormat::NetcdfClassic {
                file.enddef().map_err(|e| e.to_string())?;
            }
            file.sync().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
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
    fn hdf5_fill_marker_keeps_the_dataset_numeric_type() {
        let file_path = path("hdf5_fill");
        let file = H5File::create(&file_path).unwrap();
        file.new_dataset::<i16>()
            .shape([2])
            .create("values")
            .unwrap();
        drop(file);
        let edit = MetadataEdit {
            name: "_FillValue".into(),
            value: "-99".into(),
            kind: MetadataKind::I16,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let file = H5File::open(&file_path).unwrap();
        assert_eq!(
            file.dataset("values")
                .unwrap()
                .attr("_FillValue")
                .unwrap()
                .read_scalar::<i16>()
                .unwrap(),
            -99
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
            expected: Some("lat lon".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &invalid).is_err());
        let wrong_axis = MetadataEdit {
            name: "coordinates".into(),
            value: "lat longitude_wrong".into(),
            kind: MetadataKind::Text,
            expected: Some("lat lon".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong_axis).is_err());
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
    fn netcdf_fill_value_requires_the_exact_dataset_type() {
        let file_path = path("fill");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("sample", 2).unwrap();
        file.add_variable::<i16>("values", &["sample"]).unwrap();
        drop(file);
        let wrong = MetadataEdit {
            name: "_FillValue".into(),
            value: "-9".into(),
            kind: MetadataKind::F64,
            expected: None,
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong)
            .unwrap_err()
            .contains("numeric type"));
        let right = MetadataEdit {
            kind: MetadataKind::I16,
            ..wrong
        };
        assert!(validate_metadata_edit(&file_path, "/values", &right)
            .unwrap_err()
            .contains("cannot change _FillValue"));
        let file = netcdf::open(&file_path).unwrap();
        assert_ne!(
            file.variable("values")
                .unwrap()
                .fill_value::<i16>()
                .unwrap(),
            Some(-9)
        );
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }
}
