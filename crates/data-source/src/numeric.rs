//! Numeric metadata shared by backend reads and derived exports.
use crate::{NumericPacking, Region, ValueEncoding};

pub(crate) struct NumericMetadata {
    pub(crate) packing: Option<NumericPacking>,
    markers: Vec<f64>,
}

impl NumericMetadata {
    pub(crate) fn read(mut attribute: impl FnMut(&str) -> Vec<f64>) -> Self {
        let scale_factor = attribute("scale_factor").first().copied().unwrap_or(1.0);
        let add_offset = attribute("add_offset").first().copied().unwrap_or(0.0);
        let packing = NumericPacking {
            scale_factor,
            add_offset,
        };
        let mut markers = attribute("_FillValue");
        markers.extend(attribute("missing_value"));
        Self {
            packing: (!packing.is_identity()).then_some(packing),
            markers,
        }
    }

    pub(crate) fn decode(&self, value: f64, encoding: ValueEncoding) -> f64 {
        if encoding == ValueEncoding::Physical
            && value.is_finite()
            && !self.markers.contains(&value)
        {
            self.packing.map_or(value, |packing| packing.decode(value))
        } else {
            value
        }
    }

    /// Valid derived values exclude every stored marker, before applying packing.
    pub(crate) fn physical_value(&self, stored: f64) -> Option<f64> {
        if !stored.is_finite() || self.markers.contains(&stored) {
            return None;
        }
        let value = self.decode(stored, ValueEncoding::Physical);
        value.is_finite().then_some(value)
    }

    pub(crate) fn apply(&self, region: &mut Region, encoding: ValueEncoding, mask: bool) {
        if mask {
            region.fill_value = region
                .fill_value
                .filter(|value| value.is_finite())
                .or_else(|| self.markers.iter().copied().find(|value| value.is_finite()))
                .or(region.fill_value);
        }
        for value in &mut region.data {
            if mask && value.is_finite() && self.markers.contains(value) {
                if let Some(fill) = region.fill_value {
                    *value = fill;
                }
            } else {
                *value = self.decode(*value, encoding);
            }
        }
    }
}
