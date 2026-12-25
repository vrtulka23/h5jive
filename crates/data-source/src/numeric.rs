//! Numeric metadata shared by backend reads and derived exports.
use crate::{NumericPacking, Region, ValueEncoding};
pub(crate) mod accumulation;
pub(crate) mod integer;

pub(crate) struct NumericMetadata {
    pub(crate) packing: Option<NumericPacking>,
    band_packing: Option<Vec<NumericPacking>>,
    markers: Vec<f64>,
    valid_min: Option<f64>,
    valid_max: Option<f64>,
    explicit_fill: Option<f64>,
}

/// Storage type is needed for NUG's implicit validity limits. Plain HDF5
/// datasets do not acquire NetCDF default fills merely by having this type.
#[derive(Clone, Copy)]
pub(crate) enum NumericType {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
}

impl NumericType {
    pub(crate) fn from_reader(value: &netcdf_reader::NcType) -> Option<Self> {
        use netcdf_reader::NcType as T;
        Some(match value {
            T::Byte => Self::I8,
            T::Short => Self::I16,
            T::Int => Self::I32,
            T::Int64 => Self::I64,
            T::UByte => Self::U8,
            T::UShort => Self::U16,
            T::UInt => Self::U32,
            T::UInt64 => Self::U64,
            T::Float => Self::F32,
            T::Double => Self::F64,
            _ => return None,
        })
    }
    pub(crate) fn from_netcdf(value: &netcdf::types::NcVariableType) -> Option<Self> {
        use netcdf::types::{FloatType as F, IntType as I, NcVariableType as T};
        Some(match value {
            T::Int(I::I8) => Self::I8,
            T::Int(I::I16) => Self::I16,
            T::Int(I::I32) => Self::I32,
            T::Int(I::I64) => Self::I64,
            T::Int(I::U8) => Self::U8,
            T::Int(I::U16) => Self::U16,
            T::Int(I::U32) => Self::U32,
            T::Int(I::U64) => Self::U64,
            T::Float(F::F32) => Self::F32,
            T::Float(F::F64) => Self::F64,
            _ => return None,
        })
    }

    pub(crate) fn from_hdf5(value: &hdf5_metno::types::TypeDescriptor) -> Option<Self> {
        use hdf5_metno::types::{FloatSize as F, IntSize as I, TypeDescriptor as T};
        Some(match value {
            T::Integer(I::U1) => Self::I8,
            T::Integer(I::U2) => Self::I16,
            T::Integer(I::U4) => Self::I32,
            T::Integer(I::U8) => Self::I64,
            T::Unsigned(I::U1) => Self::U8,
            T::Unsigned(I::U2) => Self::U16,
            T::Unsigned(I::U4) => Self::U32,
            T::Unsigned(I::U8) => Self::U64,
            T::Float(F::U4) => Self::F32,
            T::Float(F::U8) => Self::F64,
            _ => return None,
        })
    }
}

impl NumericMetadata {
    pub(crate) fn fill_marker(&self) -> Option<f64> {
        self.markers
            .iter()
            .copied()
            .find(|value| value.is_finite())
            .or(self.explicit_fill)
            .or_else(|| (self.valid_min.is_some() || self.valid_max.is_some()).then_some(f64::NAN))
    }
    pub(crate) fn read(mut attribute: impl FnMut(&str) -> Vec<f64>) -> Result<Self, String> {
        let scalar = |name: &str, values: Vec<f64>| -> Result<Option<f64>, String> {
            match values.as_slice() {
                [] => Ok(None),
                [value] if !value.is_nan() => Ok(Some(*value)),
                _ => Err(format!("CF {name} must be a scalar numeric attribute")),
            }
        };
        let scale_factor = scalar("scale_factor", attribute("scale_factor"))?.unwrap_or(1.0);
        let add_offset = scalar("add_offset", attribute("add_offset"))?.unwrap_or(0.0);
        if !scale_factor.is_finite() || !add_offset.is_finite() {
            return Err("CF packing attributes must be finite".into());
        }
        let packing = NumericPacking {
            scale_factor,
            add_offset,
        };
        let mut markers = attribute("_FillValue");
        if markers.len() > 1 {
            return Err("CF _FillValue must be scalar".into());
        }
        let explicit_fill = markers.first().copied();
        markers.extend(attribute("missing_value"));
        let range = attribute("valid_range");
        let mut valid_min = scalar("valid_min", attribute("valid_min"))?;
        let mut valid_max = scalar("valid_max", attribute("valid_max"))?;
        if !range.is_empty() {
            if valid_min.is_some() || valid_max.is_some() {
                return Err("CF valid_range cannot coexist with valid_min or valid_max".into());
            }
            match range.as_slice() {
                [low, high] if !low.is_nan() && !high.is_nan() && low <= high => {
                    valid_min = Some(*low);
                    valid_max = Some(*high);
                }
                _ => return Err("CF valid_range must contain two ordered numeric values".into()),
            }
        }
        if valid_min
            .zip(valid_max)
            .is_some_and(|(low, high)| low > high)
        {
            return Err("CF valid_min must not exceed valid_max".into());
        }
        Ok(Self {
            packing: (!packing.is_identity()).then_some(packing),
            band_packing: None,
            markers,
            valid_min,
            valid_max,
            explicit_fill,
        })
    }

    pub(crate) fn set_band_packing(&mut self, packings: Vec<NumericPacking>) {
        if let Some(first) = packings
            .iter()
            .copied()
            .find(|packing| !packing.is_identity())
        {
            self.packing.get_or_insert(first);
            self.band_packing = Some(packings);
        }
    }

    pub(crate) fn has_band_packing(&self) -> bool {
        self.band_packing.is_some()
    }

    fn packing_for_band(&self, band: usize) -> Option<NumericPacking> {
        self.band_packing
            .as_ref()
            .and_then(|packings| packings.get(band).copied())
            .or(self.packing)
    }

    pub(crate) fn from_netcdf(variable: &netcdf::Variable<'_>) -> Result<Self, String> {
        let metadata = Self::read(|name| netcdf_attribute(variable, name))?;
        Ok(
            if let Some(kind) = NumericType::from_netcdf(&variable.vartype()) {
                metadata.with_netcdf_defaults(kind)
            } else {
                metadata
            },
        )
    }

    /// NUG Appendix A: derive validity only if no explicit limit is supplied.
    /// Two representable floating-point steps separate the fill and limit.
    pub(crate) fn with_netcdf_defaults(mut self, kind: NumericType) -> Self {
        use NumericType::*;
        // The signed-byte exception permits every byte when no fill is declared.
        if matches!(kind, I8) && self.explicit_fill.is_none() {
            return self;
        }
        let fill = self.explicit_fill.unwrap_or(match kind {
            I8 => -127.0,
            I16 => -32767.0,
            I32 => -2147483647.0,
            I64 => -9223372036854775806_i64 as f64,
            U8 => 255.0,
            U16 => 65535.0,
            U32 => 4294967295.0,
            U64 => 18446744073709551614_u64 as f64,
            F32 => f64::from(netcdf_sys::NC_FILL_FLOAT),
            F64 => netcdf_sys::NC_FILL_DOUBLE,
        });
        if self.explicit_fill.is_none() {
            self.markers.push(fill);
        }
        if self.valid_min.is_none() && self.valid_max.is_none() && fill.is_finite() {
            let positive = fill > 0.0;
            let limit = match kind {
                F32 if positive => f64::from((fill as f32).next_down().next_down()),
                F32 => f64::from((fill as f32).next_up().next_up()),
                F64 if positive => fill.next_down().next_down(),
                F64 => fill.next_up().next_up(),
                _ if positive => fill - 1.0,
                _ => fill + 1.0,
            };
            if positive {
                self.valid_max = Some(limit);
            } else {
                self.valid_min = Some(limit);
            }
        }
        self
    }

    pub(crate) fn physical_limits(&self) -> (Option<f64>, Option<f64>) {
        let decode = |value| self.packing.map_or(value, |packing| packing.decode(value));
        if self
            .packing
            .is_some_and(|packing| packing.scale_factor < 0.0)
        {
            (self.valid_max.map(decode), self.valid_min.map(decode))
        } else {
            (self.valid_min.map(decode), self.valid_max.map(decode))
        }
    }

    pub(crate) fn is_missing(&self, value: f64) -> bool {
        self.markers
            .iter()
            .any(|marker| *marker == value || marker.is_nan() && value.is_nan())
            || self.valid_min.is_some_and(|low| value < low)
            || self.valid_max.is_some_and(|high| value > high)
    }

    pub(crate) fn decode(&self, value: f64, encoding: ValueEncoding) -> f64 {
        self.decode_at(value, 0, encoding)
    }

    pub(crate) fn decode_at(&self, value: f64, band: usize, encoding: ValueEncoding) -> f64 {
        if encoding == ValueEncoding::Physical && value.is_finite() && !self.is_missing(value) {
            self.packing_for_band(band)
                .map_or(value, |packing| packing.decode(value))
        } else {
            value
        }
    }

    pub(crate) fn decode_valid(&self, value: f64, encoding: ValueEncoding) -> f64 {
        self.decode_valid_at(value, 0, encoding)
    }

    pub(crate) fn decode_valid_at(&self, value: f64, band: usize, encoding: ValueEncoding) -> f64 {
        if encoding == ValueEncoding::Physical && value.is_finite() {
            self.packing_for_band(band)
                .map_or(value, |packing| packing.decode(value))
        } else {
            value
        }
    }

    /// Valid derived values exclude every stored marker, before applying packing.
    pub(crate) fn physical_value(&self, stored: f64) -> Option<f64> {
        if !stored.is_finite() || self.is_missing(stored) {
            return None;
        }
        let value = self.decode(stored, ValueEncoding::Physical);
        value.is_finite().then_some(value)
    }

    pub(crate) fn apply(
        &self,
        region: &mut Region,
        start: &[usize],
        encoding: ValueEncoding,
        mask: bool,
    ) {
        if mask {
            region.fill_value = region
                .fill_value
                .filter(|value| value.is_finite())
                .or_else(|| self.markers.iter().copied().find(|value| value.is_finite()))
                .or(region.fill_value)
                .or_else(|| {
                    (self.valid_min.is_some() || self.valid_max.is_some()).then_some(f64::NAN)
                });
        }
        let band_stride = (self.band_packing.is_some() && region.shape.len() == 3)
            .then(|| region.shape[1].saturating_mul(region.shape[2]).max(1));
        let band_start = start.first().copied().unwrap_or(0);
        for (index, value) in region.data.iter_mut().enumerate() {
            let band = band_stride.map_or(0, |stride| band_start + index / stride);
            if mask && value.is_finite() && self.is_missing(*value) {
                if let Some(fill) = region.fill_value {
                    *value = fill;
                }
            } else {
                *value = self.decode_at(*value, band, encoding);
            }
        }
    }
}

pub(crate) fn netcdf_attribute(variable: &netcdf::Variable<'_>, name: &str) -> Vec<f64> {
    use netcdf::AttributeValue::*;
    macro_rules! numbers {
        ($values:expr) => {
            $values.into_iter().map(|value| value as f64).collect()
        };
    }
    match variable.attribute_value(name).and_then(Result::ok) {
        Some(Uchar(x)) => vec![f64::from(x)],
        Some(Uchars(x)) => numbers!(x),
        Some(Schar(x)) => vec![f64::from(x)],
        Some(Schars(x)) => numbers!(x),
        Some(Ushort(x)) => vec![f64::from(x)],
        Some(Ushorts(x)) => numbers!(x),
        Some(Short(x)) => vec![f64::from(x)],
        Some(Shorts(x)) => numbers!(x),
        Some(Uint(x)) => vec![f64::from(x)],
        Some(Uints(x)) => numbers!(x),
        Some(Int(x)) => vec![f64::from(x)],
        Some(Ints(x)) => numbers!(x),
        Some(Ulonglong(x)) => vec![x as f64],
        Some(Ulonglongs(x)) => numbers!(x),
        Some(Longlong(x)) => vec![x as f64],
        Some(Longlongs(x)) => numbers!(x),
        Some(Float(x)) => vec![f64::from(x)],
        Some(Floats(x)) => numbers!(x),
        Some(Double(x)) => vec![x],
        Some(Doubles(x)) => x,
        _ => Vec::new(),
    }
}
