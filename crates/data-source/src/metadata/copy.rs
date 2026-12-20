use super::*;

pub struct H5AttributeValues<T> {
    scalar: bool,
    values: Vec<T>,
    shape: Vec<usize>,
}

pub enum H5AttributeData {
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

pub fn read_h5_attribute_data(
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

pub fn write_h5_attribute_data(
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

pub fn copy_h5_attribute(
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

pub fn netcdf_attribute_value(
    file: &netcdf::File,
    object_path: &str,
    name: &str,
) -> Option<NcValue> {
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

pub fn put_netcdf_attribute_value(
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

pub fn copy_netcdf_attribute(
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
