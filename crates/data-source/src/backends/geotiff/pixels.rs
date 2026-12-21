//! Shared TIFF sample decoding, nodata masks, and bounded pixel reads.
use super::tags::value_as_f64;
use crate::raster::RasterFillValue;
use crate::{DataError, DatasetInfo, Region, REGION_VALUE_LIMIT};
use std::io::{Read, Seek};
use tiff::{
    decoder::{ifd::Value as TiffValue, Decoder, DecodingSampleType},
    tags::Tag,
};

#[derive(Clone, Copy)]
enum TiffSample {
    U8,
    U16,
    U32,
    U64,
    I8,
    I16,
    I32,
    I64,
    F16,
    F32,
    F64,
}

impl TiffSample {
    fn from_layout(sample: Option<DecodingSampleType>) -> Result<Self, DataError> {
        match sample {
            Some(DecodingSampleType::U8) => Ok(Self::U8),
            Some(DecodingSampleType::U16) => Ok(Self::U16),
            Some(DecodingSampleType::U32) => Ok(Self::U32),
            Some(DecodingSampleType::U64) => Ok(Self::U64),
            Some(DecodingSampleType::I8) => Ok(Self::I8),
            Some(DecodingSampleType::I16) => Ok(Self::I16),
            Some(DecodingSampleType::I32) => Ok(Self::I32),
            Some(DecodingSampleType::I64) => Ok(Self::I64),
            Some(DecodingSampleType::F16) => Ok(Self::F16),
            Some(DecodingSampleType::F32) => Ok(Self::F32),
            Some(DecodingSampleType::F64) => Ok(Self::F64),
            None => Err(DataError(
                "Unsupported TIFF sample format or bit depth".into(),
            )),
        }
    }

    fn datatype(self) -> &'static str {
        match self {
            Self::U8 => "uint8",
            Self::U16 => "uint16",
            Self::U32 => "uint32",
            Self::U64 => "uint64",
            Self::I8 => "int8",
            Self::I16 => "int16",
            Self::I32 => "int32",
            Self::I64 => "int64",
            Self::F16 => "float16",
            Self::F32 => "float32",
            Self::F64 => "float64",
        }
    }

    fn element_size(self) -> usize {
        match self {
            Self::U8 | Self::I8 => 1,
            Self::U16 | Self::I16 | Self::F16 => 2,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::U64 | Self::I64 | Self::F64 => 8,
        }
    }
}

pub(crate) struct TiffPixels {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) bands: usize,
    bytes: Vec<u8>,
    sample: TiffSample,
    planar: bool,
    pub(crate) datatype: &'static str,
    pub(crate) element_size: usize,
    pub(crate) compression: String,
    pub(crate) fill_value: Option<RasterFillValue>,
}

impl TiffPixels {
    pub(crate) fn decode<R: Read + Seek>(decoder: &mut Decoder<R>) -> Result<Self, DataError> {
        let (width, height) = decoder
            .dimensions()
            .map_err(|error| DataError(format!("Could not read TIFF dimensions: {error}")))?;
        let width = width as usize;
        let height = height as usize;
        if width == 0 || height == 0 {
            return Err(DataError("TIFF has invalid dimensions".into()));
        }
        let orientation = decoder
            .find_tag_unsigned::<u32>(Tag::Orientation)
            .ok()
            .flatten()
            .unwrap_or(1);
        if orientation != 1 {
            return Err(DataError(format!(
                "Unsupported TIFF orientation {orientation}; only top-left orientation is supported"
            )));
        }
        // The TIFF decoder normalizes WhiteIsZero for display, including a
        // lossy 1-value operation for floats. Such values cannot be exposed as
        // native scientific samples or compared with the stored nodata tag.
        if decoder
            .find_tag_unsigned::<u16>(Tag::PhotometricInterpretation)
            .map_err(|error| {
                DataError(format!(
                    "Could not read TIFF photometric interpretation: {error}"
                ))
            })?
            == Some(0)
        {
            return Err(DataError("Unsupported TIFF WhiteIsZero photometric interpretation: decoding would alter stored scientific values".into()));
        }
        let samples = decoder
            .find_tag_unsigned::<u16>(Tag::SamplesPerPixel)
            .ok()
            .flatten()
            .unwrap_or(1) as usize;
        if samples == 0 {
            return Err(DataError("TIFF has no samples per pixel".into()));
        }
        let planar = decoder
            .find_tag_unsigned::<u16>(Tag::PlanarConfiguration)
            .ok()
            .flatten()
            .unwrap_or(1);
        if planar != 1 && planar != 2 {
            return Err(DataError(format!(
                "Unsupported TIFF planar configuration {planar}"
            )));
        }
        let compression = compression_label(decoder);
        let mut fill_value = parse_gdal_nodata(decoder);

        let expected = width
            .checked_mul(height)
            .and_then(|value| value.checked_mul(samples))
            .ok_or_else(|| DataError("TIFF image size overflow".into()))?;
        let color = decoder
            .colortype()
            .map_err(|error| DataError(format!("Unsupported TIFF color type: {error}")))?;
        let bits = color.bit_depth();
        if !matches!(bits, 8 | 16 | 32 | 64) {
            return Err(DataError(format!(
                "Unsupported TIFF sample depth {bits}; only 8, 16, 32, and 64-bit samples are supported"
            )));
        }
        let layout = decoder
            .image_buffer_layout()
            .map_err(|error| DataError(format!("Could not read TIFF pixel layout: {error}")))?;
        let sample = TiffSample::from_layout(layout.sample_type)?;
        let element_size = sample.element_size();
        let planar = planar == 2 && samples > 1;
        let expected_planes = if planar { samples } else { 1 };
        if layout.planes != expected_planes {
            return Err(DataError(format!(
                "TIFF pixel layout has {} planes, expected {expected_planes}",
                layout.planes
            )));
        }
        let expected_row_bytes = if planar {
            width
                .checked_mul(element_size)
                .ok_or_else(|| DataError("TIFF row size overflow".into()))?
        } else {
            width
                .checked_mul(samples)
                .and_then(|value| value.checked_mul(element_size))
                .ok_or_else(|| DataError("TIFF row size overflow".into()))?
        };
        if layout.row_stride.map(|stride| stride.get()) != Some(expected_row_bytes) {
            return Err(DataError(
                "TIFF pixel layout is not a supported tightly packed sample layout".into(),
            ));
        }
        let expected_bytes = expected
            .checked_mul(element_size)
            .ok_or_else(|| DataError("TIFF byte size overflow".into()))?;
        if layout.complete_len != expected_bytes {
            return Err(DataError(format!(
                "TIFF pixel layout contains {} bytes, expected {expected_bytes}",
                layout.complete_len
            )));
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(expected_bytes).map_err(|_| {
            DataError(format!(
                "Could not allocate {expected_bytes} bytes for decoded TIFF pixels"
            ))
        })?;
        bytes.resize(expected_bytes, 0);
        decoder
            .read_image_bytes(&mut bytes)
            .map_err(|error| DataError(format!("Could not decode TIFF pixels: {error}")))?;
        if let Some(fill) = &mut fill_value {
            match sample {
                TiffSample::F16 => fill.normalize_float(16),
                TiffSample::F32 => fill.normalize_float(32),
                _ => {}
            }
        }
        Ok(Self {
            width,
            height,
            bands: samples,
            bytes,
            sample,
            planar,
            datatype: sample.datatype(),
            element_size,
            compression,
            fill_value,
        })
    }

    pub(crate) fn shape(&self) -> Vec<usize> {
        if self.bands == 1 {
            vec![self.height, self.width]
        } else {
            vec![self.bands, self.height, self.width]
        }
    }

    pub(crate) fn dataset_info(&self) -> Result<DatasetInfo, DataError> {
        let shape = self.shape();
        let elements = shape
            .iter()
            .try_fold(1_u128, |total, &length| total.checked_mul(length as u128))
            .ok_or_else(|| DataError("TIFF dataset element count overflow".into()))?;
        let byte_size = elements
            .checked_mul(self.element_size as u128)
            .ok_or_else(|| DataError("TIFF dataset byte size overflow".into()))?;
        Ok(DatasetInfo {
            shape,
            elements,
            byte_size,
            datatype: self.datatype.to_owned(),
            numeric: true,
            storage_layout: "Contiguous".into(),
            chunk_shape: None,
            compression: self.compression.clone(),
            stored_byte_size: None,
        })
    }

    pub(crate) fn read_region(
        &self,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        let shape = self.shape();
        if start.len() != shape.len() || count.len() != shape.len() || count.contains(&0) {
            return Err(DataError(format!(
                "TIFF region must have {} dimensions",
                shape.len()
            )));
        }
        if start
            .iter()
            .zip(count)
            .zip(&shape)
            .any(|((&first, &length), &total)| first >= total || length > total - first)
        {
            return Err(DataError("TIFF region exceeds dataset bounds".into()));
        }
        let total = count
            .iter()
            .try_fold(1_usize, |value, &length| value.checked_mul(length))
            .ok_or_else(|| DataError("TIFF region size overflow".into()))?;
        if total > REGION_VALUE_LIMIT {
            return Err(DataError(format!(
                "TIFF region exceeds {REGION_VALUE_LIMIT} values"
            )));
        }
        let (band_start, line_start, sample_start, band_count, line_count, sample_count) =
            if shape.len() == 2 {
                (0, start[0], start[1], 1, count[0], count[1])
            } else {
                (start[0], start[1], start[2], count[0], count[1], count[2])
            };
        let mut data = Vec::with_capacity(total);
        let mut missing = self
            .fill_value
            .as_ref()
            .filter(|_| matches!(self.sample, TiffSample::U64 | TiffSample::I64))
            .map(|_| Vec::with_capacity(total));
        for band in band_start..band_start + band_count {
            for line in line_start..line_start + line_count {
                for sample in sample_start..sample_start + sample_count {
                    let index = self.sample_index(band, line, sample);
                    data.push(self.sample_value(index));
                    if let (Some(fill), Some(mask)) = (&self.fill_value, &mut missing) {
                        mask.push(self.exact_integer_missing(index, fill));
                    }
                }
            }
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value: self.fill_value.as_ref().map(|fill| fill.value),
            missing,
        })
    }

    pub(crate) fn values(&self, limit: usize) -> Result<Region, DataError> {
        let shape = self.shape();
        let total = shape
            .iter()
            .try_fold(1_usize, |value, &length| value.checked_mul(length))
            .ok_or_else(|| DataError("TIFF dataset size overflow".into()))?;
        if total > limit {
            return Err(DataError(format!(
                "dataset has {total} values; limit is {limit}"
            )));
        }
        self.read_region(&vec![0; shape.len()], &shape)
    }

    #[cfg(test)]
    pub(crate) fn test_u8(width: usize, height: usize, bands: usize, bytes: Vec<u8>) -> Self {
        Self {
            width,
            height,
            bands,
            bytes,
            sample: TiffSample::U8,
            planar: bands > 1,
            datatype: "uint8",
            element_size: 1,
            compression: "None".into(),
            fill_value: None,
        }
    }

    fn sample_index(&self, band: usize, line: usize, sample: usize) -> usize {
        if self.planar {
            (band * self.height + line) * self.width + sample
        } else {
            (line * self.width + sample) * self.bands + band
        }
    }

    fn sample_bytes(&self, index: usize) -> &[u8] {
        let start = index * self.element_size;
        &self.bytes[start..start + self.element_size]
    }

    fn sample_value(&self, index: usize) -> f64 {
        let bytes = self.sample_bytes(index);
        match self.sample {
            TiffSample::U8 => f64::from(bytes[0]),
            TiffSample::U16 => f64::from(u16::from_ne_bytes(bytes.try_into().unwrap())),
            TiffSample::U32 => u32::from_ne_bytes(bytes.try_into().unwrap()) as f64,
            TiffSample::U64 => u64::from_ne_bytes(bytes.try_into().unwrap()) as f64,
            TiffSample::I8 => f64::from(bytes[0] as i8),
            TiffSample::I16 => f64::from(i16::from_ne_bytes(bytes.try_into().unwrap())),
            TiffSample::I32 => i32::from_ne_bytes(bytes.try_into().unwrap()) as f64,
            TiffSample::I64 => i64::from_ne_bytes(bytes.try_into().unwrap()) as f64,
            TiffSample::F16 => {
                half::f16::from_bits(u16::from_ne_bytes(bytes.try_into().unwrap())).to_f64()
            }
            TiffSample::F32 => f64::from(f32::from_ne_bytes(bytes.try_into().unwrap())),
            TiffSample::F64 => f64::from_ne_bytes(bytes.try_into().unwrap()),
        }
    }

    fn exact_integer_missing(&self, index: usize, fill: &RasterFillValue) -> bool {
        let bytes = self.sample_bytes(index);
        match self.sample {
            TiffSample::U64 => {
                fill.integer == Some(i128::from(u64::from_ne_bytes(bytes.try_into().unwrap())))
            }
            TiffSample::I64 => {
                fill.integer == Some(i128::from(i64::from_ne_bytes(bytes.try_into().unwrap())))
            }
            _ => false,
        }
    }
}

fn compression_label<R: Read + Seek>(decoder: &mut Decoder<R>) -> String {
    match decoder
        .find_tag_unsigned::<u16>(Tag::Compression)
        .ok()
        .flatten()
        .unwrap_or(1)
    {
        1 => "None",
        2 => "CCITT",
        5 => "LZW",
        6 | 7 => "JPEG",
        8 | 32946 => "Deflate",
        32773 => "PackBits",
        34925 => "LZMA",
        50000 => "ZSTD",
        50001 => "WebP",
        _ => "Other",
    }
    .to_owned()
}

fn parse_gdal_nodata<R: Read + Seek>(decoder: &mut Decoder<R>) -> Option<RasterFillValue> {
    let value = decoder.find_tag(Tag::GdalNodata).ok().flatten()?;
    match value {
        TiffValue::Ascii(text) => RasterFillValue::parse(&text),
        other => RasterFillValue::parse(&value_as_f64(&other)?.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tiff::decoder::Limits;

    fn write_u16_le(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32_le(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn ifd_entry(bytes: &mut [u8], offset: usize, tag: u16, kind: u16, count: u32, value: u32) {
        write_u16_le(bytes, offset, tag);
        write_u16_le(bytes, offset + 2, kind);
        write_u32_le(bytes, offset + 4, count);
        write_u32_le(bytes, offset + 8, value);
    }

    fn planar_rgb_tiff() -> Vec<u8> {
        let bands = 3_u16;
        let entries = 11_usize;
        let mut payload = 8_u32 + 2 + (entries * 12) as u32 + 4;
        let bits_offset = payload;
        payload += 2 * u32::from(bands);
        let formats_offset = payload;
        payload += 2 * u32::from(bands);
        let offsets_offset = payload;
        payload += 4 * u32::from(bands);
        let counts_offset = payload;
        payload += 4 * u32::from(bands);
        let pixel_offset = payload;
        let mut bytes = vec![0_u8; pixel_offset as usize + 12];
        bytes[0..2].copy_from_slice(b"II");
        write_u16_le(&mut bytes, 2, 42);
        write_u32_le(&mut bytes, 4, 8);
        write_u16_le(&mut bytes, 8, entries as u16);
        let entries_data = [
            (256, 3, 1, 2),
            (257, 3, 1, 2),
            (258, 3, u32::from(bands), bits_offset),
            (259, 3, 1, 1),
            (262, 3, 1, 1),
            (273, 4, u32::from(bands), offsets_offset),
            (277, 3, 1, u32::from(bands)),
            (278, 4, 1, 2),
            (279, 4, u32::from(bands), counts_offset),
            (284, 3, 1, 2),
            (339, 3, u32::from(bands), formats_offset),
        ];
        for (index, (tag, kind, count, value)) in entries_data.into_iter().enumerate() {
            ifd_entry(&mut bytes, 10 + index * 12, tag, kind, count, value);
        }
        write_u32_le(&mut bytes, 10 + entries * 12, 0);
        for band in 0..usize::from(bands) {
            write_u16_le(&mut bytes, bits_offset as usize + band * 2, 8);
            write_u16_le(&mut bytes, formats_offset as usize + band * 2, 1);
            let start = pixel_offset + (band * 4) as u32;
            write_u32_le(&mut bytes, offsets_offset as usize + band * 4, start);
            write_u32_le(&mut bytes, counts_offset as usize + band * 4, 4);
            let values = [1_u8, 2, 3, 4].map(|value| value + band as u8 * 4);
            bytes[start as usize..start as usize + 4].copy_from_slice(&values);
        }
        bytes
    }

    #[test]
    fn planar_multiband_decode_does_not_fall_back_to_first_plane_under_decoding_limit() {
        let mut limits = Limits::default();
        limits.decoding_buffer_size = 4;
        let mut decoder = Decoder::new(Cursor::new(planar_rgb_tiff()))
            .unwrap()
            .with_limits(limits);
        let pixels = TiffPixels::decode(&mut decoder).unwrap();
        assert_eq!(pixels.shape(), [3, 2, 2]);
        assert_eq!(
            pixels.values(12).unwrap().data,
            [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]
        );
    }
}
