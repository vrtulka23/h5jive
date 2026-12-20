use super::*;

pub fn write_h5(location: &Location, edit: &MetadataEdit) -> Result<(), String> {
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
