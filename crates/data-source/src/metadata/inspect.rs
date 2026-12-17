use super::*;

pub fn shape_len(shape: &[usize]) -> Result<usize, String> {
    shape.iter().try_fold(1usize, |total, &size| {
        total
            .checked_mul(size)
            .ok_or_else(|| "Attribute shape is too large".to_owned())
    })
}

pub fn format_array<T: std::fmt::Display>(values: &[T]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

pub fn format_string_array(values: &[String]) -> String {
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

pub fn parsed_string_array(text: &str, expected_len: Option<usize>) -> Result<Vec<String>, String> {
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

pub fn h5_location<T>(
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

pub fn h5_kind(descriptor: &TypeDescriptor) -> MetadataKind {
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

pub fn h5_attribute(name: String, attr: H5Attribute) -> Result<MetadataAttribute, String> {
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

pub fn netcdf_value(value: &NcValue) -> (MetadataKind, String, Vec<usize>) {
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

pub fn netcdf_dataset_kind(kind: NcVariableType) -> Option<MetadataKind> {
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

pub fn collect_netcdf_attrs<'a>(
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

pub fn netcdf_attributes(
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

pub fn hidden_netcdf4_attributes(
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

pub fn candidate_names(path: &Path, dataset_path: &str) -> (Vec<String>, Vec<String>) {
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

pub fn valid_netcdf_coordinate_pair(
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

pub fn inspect_metadata_parts(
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

pub fn open_metadata_files(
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
