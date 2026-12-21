//! TIFF tag value conversion shared by georeferencing and sample metadata.
use std::io::{Read, Seek};
use tiff::{
    decoder::{ifd::Value as TiffValue, Decoder},
    tags::Tag,
};

pub(super) fn u16_tag<R: Read + Seek>(decoder: &mut Decoder<R>, tag: Tag) -> Vec<u16> {
    decoder
        .find_tag(tag)
        .ok()
        .flatten()
        .map(value_list)
        .map(|values| {
            values
                .iter()
                .filter_map(value_as_u64)
                .filter_map(|value| u16::try_from(value).ok())
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn f64_tag<R: Read + Seek>(decoder: &mut Decoder<R>, tag: Tag) -> Option<Vec<f64>> {
    let value = decoder.find_tag(tag).ok().flatten()?;
    let values: Vec<f64> = value_list(value).iter().filter_map(value_as_f64).collect();
    (!values.is_empty()).then_some(values)
}

fn value_list(value: TiffValue) -> Vec<TiffValue> {
    match value {
        TiffValue::List(values) => values,
        other => vec![other],
    }
}

fn value_as_u64(value: &TiffValue) -> Option<u64> {
    match value {
        TiffValue::Byte(value) => Some(u64::from(*value)),
        TiffValue::Short(value) => Some(u64::from(*value)),
        TiffValue::Unsigned(value) => Some(u64::from(*value)),
        TiffValue::UnsignedBig(value) => Some(*value),
        TiffValue::SignedByte(value) => u64::try_from(*value).ok(),
        TiffValue::SignedShort(value) => u64::try_from(*value).ok(),
        TiffValue::Signed(value) => u64::try_from(*value).ok(),
        TiffValue::SignedBig(value) => u64::try_from(*value).ok(),
        TiffValue::Float(value) => (*value >= 0.0).then_some(*value as u64),
        TiffValue::Double(value) => (*value >= 0.0).then_some(*value as u64),
        _ => None,
    }
}

pub(super) fn value_as_f64(value: &TiffValue) -> Option<f64> {
    match value {
        TiffValue::Byte(value) => Some(f64::from(*value)),
        TiffValue::Short(value) => Some(f64::from(*value)),
        TiffValue::Unsigned(value) => Some(f64::from(*value)),
        TiffValue::UnsignedBig(value) => Some(*value as f64),
        TiffValue::SignedByte(value) => Some(f64::from(*value)),
        TiffValue::SignedShort(value) => Some(f64::from(*value)),
        TiffValue::Signed(value) => Some(f64::from(*value)),
        TiffValue::SignedBig(value) => Some(*value as f64),
        TiffValue::Float(value) => Some(f64::from(*value)),
        TiffValue::Double(value) => Some(*value),
        TiffValue::Rational(numerator, denominator) if *denominator != 0 => {
            Some(f64::from(*numerator) / f64::from(*denominator))
        }
        TiffValue::SRational(numerator, denominator) if *denominator != 0 => {
            Some(f64::from(*numerator) / f64::from(*denominator))
        }
        TiffValue::Ascii(text) => text
            .trim_matches(|character: char| character == '\0' || character.is_whitespace())
            .parse::<f64>()
            .ok(),
        _ => None,
    }
}
