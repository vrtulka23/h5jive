//! ENVI header syntax, declared metadata, and format-specific defaults.
use super::samples::datatype_for;
use crate::{
    raster::{RasterFillValue, RasterGeoreference},
    DataError, NumericPacking,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interleave {
    Bsq,
    Bil,
    Bip,
}

impl Interleave {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Bsq => "bsq",
            Self::Bil => "bil",
            Self::Bip => "bip",
        }
    }
}

#[derive(Clone)]
pub(crate) struct EnviHeader {
    pub(crate) samples: usize,
    pub(crate) lines: usize,
    pub(crate) bands: usize,
    pub(crate) data_type: u8,
    pub(crate) element_size: usize,
    pub(crate) datatype: &'static str,
    pub(crate) interleave: Interleave,
    pub(crate) byte_order: u8,
    pub(crate) header_offset: usize,
    pub(crate) map_info: Option<String>,
    pub(crate) coordinate_system: Option<String>,
    pub(crate) band_names: Vec<String>,
    pub(crate) data_ignore_value: Option<RasterFillValue>,
    pub(crate) data_gain_values: Vec<f64>,
    pub(crate) data_offset_values: Vec<f64>,
    pub(crate) wavelengths: Vec<f64>,
    pub(crate) fwhm: Vec<f64>,
    pub(crate) wavelength_units: Option<String>,
}

impl EnviHeader {
    pub(crate) fn georeference(&self) -> Option<RasterGeoreference> {
        self.map_info.as_deref().and_then(|map_info| {
            RasterGeoreference::from_envi_map_info(map_info, self.coordinate_system.as_deref())
        })
    }

    pub(crate) fn band_packing(&self) -> Option<Vec<NumericPacking>> {
        if self.data_gain_values.is_empty() && self.data_offset_values.is_empty() {
            return None;
        }
        let packings = (0..self.bands)
            .map(|band| NumericPacking {
                scale_factor: self.data_gain_values.get(band).copied().unwrap_or(1.0),
                add_offset: self.data_offset_values.get(band).copied().unwrap_or(0.0),
            })
            .collect::<Vec<_>>();
        packings
            .iter()
            .any(|packing| !packing.is_identity())
            .then_some(packings)
    }
}
pub(crate) fn parse_header(text: &str, source: &str) -> Result<EnviHeader, DataError> {
    parse_header_with_default_units(text, source, "um")
}

pub(crate) fn parse_header_with_default_units(
    text: &str,
    source: &str,
    default_units: &str,
) -> Result<EnviHeader, DataError> {
    let mut samples = 0_usize;
    let mut lines = 0_usize;
    let mut bands = 1_usize;
    let mut data_type = 0_u8;
    let mut byte_order = 0_u8;
    let mut header_offset = 0_usize;
    let mut interleave = Interleave::Bsq;
    let mut ignore_value = None;
    let mut wavelength_units = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().trim_matches('"');
            let parse_usize = |key: &str| {
                value
                    .parse::<usize>()
                    .map_err(|_| DataError(format!("Invalid ENVI {key} value in {source}")))
            };
            match key.as_str() {
                "samples" => samples = parse_usize("samples")?,
                "lines" => lines = parse_usize("lines")?,
                "bands" => bands = parse_usize("bands")?,
                "data type" => {
                    data_type = value.parse::<u8>().map_err(|_| {
                        DataError(format!("Invalid ENVI data type value in {source}"))
                    })?
                }
                "byte order" => {
                    byte_order = value.parse::<u8>().map_err(|_| {
                        DataError(format!("Invalid ENVI byte order value in {source}"))
                    })?
                }
                "header offset" => header_offset = parse_usize("header offset")?,
                "interleave" => {
                    interleave = match value.trim().to_ascii_lowercase().as_str() {
                        "bsq" => Interleave::Bsq,
                        "bil" => Interleave::Bil,
                        "bip" => Interleave::Bip,
                        other => {
                            return Err(DataError(format!(
                                "Unsupported ENVI interleave '{other}' in {source}"
                            )))
                        }
                    }
                }
                "data ignore value" => {
                    ignore_value = value
                        .trim_matches(|character| character == '{' || character == '}')
                        .split(|character: char| character == ',' || character.is_whitespace())
                        .find_map(RasterFillValue::parse)
                }
                "wavelength units" => wavelength_units = Some(value.trim().to_owned()),
                _ => {}
            }
        }
    }
    if samples == 0 || lines == 0 || bands == 0 {
        return Err(DataError(format!("Invalid ENVI header: {source}")));
    }
    if byte_order > 1 {
        return Err(DataError(format!(
            "Unsupported ENVI byte order {byte_order} in {source}"
        )));
    }
    let (datatype, element_size) = datatype_for(data_type).ok_or_else(|| {
        DataError(format!(
            "Unsupported ENVI data type {data_type} in {source}"
        ))
    })?;
    if data_type == 4 {
        if let Some(fill) = &mut ignore_value {
            fill.normalize_float(32);
        }
    }
    let map_info = braced_value(text, "map info");
    let coordinate_system = braced_value(text, "coordinate system string");
    let band_names = braced_value(text, "band names")
        .map(|value| {
            value
                .split(',')
                .map(|part| part.trim().trim_matches('"').to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut wavelengths = braced_value(text, "wavelength")
        .map(|value| parse_number_list(&value))
        .unwrap_or_default();
    let mut fwhm = braced_value(text, "fwhm")
        .map(|value| parse_number_list(&value))
        .unwrap_or_default();
    if wavelengths.len() != bands {
        wavelengths.clear();
        fwhm.clear();
    }
    if fwhm.len() != bands {
        fwhm.clear();
    }
    let data_gain_values = parse_band_values(text, "data gain values", bands, source)?;
    let data_offset_values = parse_band_values(text, "data offset values", bands, source)?;
    let wavelength_units = if wavelengths.is_empty() {
        None
    } else {
        match wavelength_units {
            Some(value) => normalize_wavelength_units(&value),
            None => Some(default_units.into()),
        }
    };
    Ok(EnviHeader {
        samples,
        lines,
        bands,
        data_type,
        element_size,
        datatype,
        interleave,
        byte_order,
        header_offset,
        map_info,
        coordinate_system,
        band_names,
        data_ignore_value: ignore_value,
        data_gain_values,
        data_offset_values,
        wavelengths,
        fwhm,
        wavelength_units,
    })
}

fn parse_band_values(
    text: &str,
    key: &str,
    bands: usize,
    source: &str,
) -> Result<Vec<f64>, DataError> {
    let Some(value) = braced_value(text, key) else {
        return Ok(Vec::new());
    };
    let values = parse_number_list(&value);
    if values.len() != bands || values.iter().any(|value| !value.is_finite()) {
        return Err(DataError(format!(
            "Invalid ENVI {key}: expected {bands} finite values in {source}"
        )));
    }
    Ok(values)
}

fn parse_number_list(value: &str) -> Vec<f64> {
    value
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .collect()
}

fn normalize_wavelength_units(value: &str) -> Option<String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "micrometers" | "micrometer" | "um" | "µm" => Some("um".into()),
        "nanometers" | "nanometer" | "nm" => Some("nm".into()),
        "unknown" | "" => None,
        other => Some(other.to_owned()),
    }
}

fn braced_value(text: &str, key: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let needle = key.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(relative) = lower[offset..].find(&needle) {
        let start = offset + relative;
        let before_ok = start == 0
            || lower.as_bytes()[start - 1].is_ascii_whitespace()
            || lower.as_bytes()[start - 1] == b'\n';
        if before_ok {
            let after = start + needle.len();
            let rest = text[after..].trim_start();
            if let Some(after_eq) = rest.strip_prefix('=') {
                let after_eq = after_eq.trim_start();
                if !after_eq.starts_with('{') {
                    offset = start + needle.len();
                    continue;
                }
                let mut depth = 0_u32;
                for (index, byte) in after_eq.bytes().enumerate() {
                    match byte {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(after_eq[1..index].trim().to_owned());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        offset = start + needle.len();
    }
    None
}
