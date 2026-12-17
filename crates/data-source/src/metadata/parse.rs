use super::*;

pub fn parsed_value(kind: MetadataKind, text: &str) -> Result<NcValue, String> {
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

pub fn array_items(text: &str) -> Result<Vec<&str>, String> {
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

pub fn parsed_values(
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

pub fn parsed_markers(kind: MetadataKind, text: &str, array: bool) -> Result<Vec<NcValue>, String> {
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
