//! ENVI interleave indexing and bounded native sample decoding.
use super::header::{EnviHeader, Interleave};
use crate::{DataError, Region, REGION_VALUE_LIMIT};

impl EnviHeader {
    fn data_index(&self, band: usize, line: usize, sample: usize) -> usize {
        match self.interleave {
            Interleave::Bsq => (band * self.lines + line) * self.samples + sample,
            Interleave::Bil => (line * self.bands + band) * self.samples + sample,
            Interleave::Bip => (line * self.samples + sample) * self.bands + band,
        }
    }

    pub(crate) fn expected_byte_len(&self) -> Result<usize, DataError> {
        self.samples
            .checked_mul(self.lines)
            .and_then(|n| n.checked_mul(self.bands))
            .and_then(|n| n.checked_mul(self.element_size))
            .and_then(|n| n.checked_add(self.header_offset))
            .ok_or_else(|| DataError("ENVI dataset byte size overflow".into()))
    }
    /// Decode a bounded three-axis cube region without losing exact nodata masks.
    /// Both standalone ENVI rasters and EnMAP archive members use this path.
    pub(crate) fn read_cube_region(
        &self,
        bytes: &[u8],
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        let shape = [self.bands, self.lines, self.samples];
        if start.len() != 3
            || count.len() != 3
            || count.contains(&0)
            || start
                .iter()
                .zip(count)
                .zip(shape)
                .any(|((&first, &length), total)| first >= total || length > total - first)
        {
            return Err(DataError("Invalid ENVI cube region bounds".into()));
        }
        let total = count
            .iter()
            .try_fold(1_usize, |n, &length| n.checked_mul(length))
            .ok_or_else(|| DataError("ENVI region size overflow".into()))?;
        if total > REGION_VALUE_LIMIT {
            return Err(DataError(format!(
                "ENVI region exceeds {REGION_VALUE_LIMIT} values"
            )));
        }
        let [band_start, line_start, sample_start] = [start[0], start[1], start[2]];
        let [band_count, line_count, sample_count] = [count[0], count[1], count[2]];
        let mut data = Vec::with_capacity(total);
        let mut missing = (matches!(self.data_type, 14 | 15) && self.data_ignore_value.is_some())
            .then(|| Vec::with_capacity(total));
        for band in band_start..band_start + band_count {
            for line in line_start..line_start + line_count {
                for sample in sample_start..sample_start + sample_count {
                    let index = self.data_index(band, line, sample);
                    let offset = self.header_offset + index * self.element_size;
                    let end = offset + self.element_size;
                    let bytes = bytes
                        .get(offset..end)
                        .ok_or_else(|| DataError("ENVI data file is truncated".into()))?;
                    if let Some(mask) = &mut missing {
                        let marker = self.data_ignore_value.as_ref().unwrap().integer;
                        let value = read_wide_integer(bytes, self.data_type, self.byte_order);
                        mask.push(marker.is_some() && marker == value);
                    }
                    data.push(
                        read_scalar(bytes, self.data_type, self.byte_order).ok_or_else(|| {
                            DataError(format!("Unsupported ENVI data type {}", self.data_type))
                        })?,
                    );
                }
            }
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value: self.data_ignore_value.as_ref().map(|fill| fill.value),
            missing,
        })
    }
}

pub(super) fn datatype_for(data_type: u8) -> Option<(&'static str, usize)> {
    match data_type {
        1 => Some(("uint8", 1)),
        2 => Some(("int16", 2)),
        3 => Some(("int32", 4)),
        4 => Some(("float32", 4)),
        5 => Some(("float64", 8)),
        12 => Some(("uint16", 2)),
        13 => Some(("uint32", 4)),
        14 => Some(("int64", 8)),
        15 => Some(("uint64", 8)),
        _ => None,
    }
}

fn read_scalar(bytes: &[u8], data_type: u8, byte_order: u8) -> Option<f64> {
    let little = byte_order == 0;
    match data_type {
        1 => Some(bytes.first().copied()? as f64),
        2 => Some(if little {
            i16::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            i16::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        3 => Some(if little {
            i32::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            i32::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        4 => {
            let bits = if little {
                u32::from_le_bytes(bytes.try_into().ok()?)
            } else {
                u32::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(f32::from_bits(bits) as f64)
        }
        5 => {
            let bits = if little {
                u64::from_le_bytes(bytes.try_into().ok()?)
            } else {
                u64::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(f64::from_bits(bits))
        }
        12 => Some(if little {
            u16::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            u16::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        13 => Some(if little {
            u32::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            u32::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        14 | 15 => read_wide_integer(bytes, data_type, byte_order).map(|value| value as f64),
        _ => None,
    }
}

fn read_wide_integer(bytes: &[u8], data_type: u8, byte_order: u8) -> Option<i128> {
    let bytes = bytes.try_into().ok()?;
    match (data_type, byte_order) {
        (14, 0) => Some(i128::from(i64::from_le_bytes(bytes))),
        (14, 1) => Some(i128::from(i64::from_be_bytes(bytes))),
        (15, 0) => Some(i128::from(u64::from_le_bytes(bytes))),
        (15, 1) => Some(i128::from(u64::from_be_bytes(bytes))),
        _ => None,
    }
}
