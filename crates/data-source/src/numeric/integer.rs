//! Integer validity must be evaluated before lossy f64 conversion.
pub(crate) trait Integer: Copy + PartialEq + PartialOrd {
    const DEFAULT_FILL: Self;
    fn adjacent(self, increment: bool) -> Option<Self>;
    fn positive(self) -> bool;
    fn from_attribute(value: netcdf::AttributeValue) -> Result<Vec<Self>, String>;
    fn exact_f64(self) -> Option<f64>;
}

impl Integer for i64 {
    const DEFAULT_FILL: Self = -9223372036854775806;
    fn adjacent(self, increment: bool) -> Option<Self> {
        if increment {
            self.checked_add(1)
        } else {
            self.checked_sub(1)
        }
    }
    fn positive(self) -> bool {
        self > 0
    }
    fn from_attribute(value: netcdf::AttributeValue) -> Result<Vec<Self>, String> {
        match value {
            netcdf::AttributeValue::Longlong(value) => Ok(vec![value]),
            netcdf::AttributeValue::Longlongs(values) => Ok(values),
            _ => Err("CF integer validity attributes must match the variable's type".into()),
        }
    }
    fn exact_f64(self) -> Option<f64> {
        let value = self as f64;
        ((value as i128) == i128::from(self)).then_some(value)
    }
}

impl Integer for u64 {
    const DEFAULT_FILL: Self = 18446744073709551614;
    fn adjacent(self, increment: bool) -> Option<Self> {
        if increment {
            self.checked_add(1)
        } else {
            self.checked_sub(1)
        }
    }
    fn positive(self) -> bool {
        self > 0
    }
    fn from_attribute(value: netcdf::AttributeValue) -> Result<Vec<Self>, String> {
        match value {
            netcdf::AttributeValue::Ulonglong(value) => Ok(vec![value]),
            netcdf::AttributeValue::Ulonglongs(values) => Ok(values),
            _ => Err("CF integer validity attributes must match the variable's type".into()),
        }
    }
    fn exact_f64(self) -> Option<f64> {
        let value = self as f64;
        ((value as i128) == i128::from(self)).then_some(value)
    }
}

pub(crate) struct IntegerValidity<T> {
    markers: Vec<T>,
    low: Option<T>,
    high: Option<T>,
}

impl<T: Integer> IntegerValidity<T> {
    pub(crate) fn from_netcdf(variable: &netcdf::Variable<'_>) -> Result<Self, String> {
        let mut attributes = std::collections::BTreeMap::new();
        for name in [
            "_FillValue",
            "missing_value",
            "valid_min",
            "valid_max",
            "valid_range",
        ] {
            if let Some(value) = variable.attribute_value(name) {
                attributes.insert(name, T::from_attribute(value.map_err(|e| e.to_string())?)?);
            }
        }
        Self::read(|name| attributes.remove(name).unwrap_or_default(), true)
    }
    pub(crate) fn read(
        mut attribute: impl FnMut(&str) -> Vec<T>,
        netcdf: bool,
    ) -> Result<Self, String> {
        let mut markers = attribute("_FillValue");
        if markers.len() > 1 {
            return Err("CF _FillValue must be scalar".into());
        }
        let fill = markers
            .first()
            .copied()
            .or(netcdf.then_some(T::DEFAULT_FILL));
        if markers.is_empty() && netcdf {
            markers.push(T::DEFAULT_FILL);
        }
        markers.extend(attribute("missing_value"));
        let scalar = |name, values: Vec<T>| match values.as_slice() {
            [] => Ok(None),
            [value] => Ok(Some(*value)),
            _ => Err(format!("CF {name} must be scalar")),
        };
        let mut low = scalar("valid_min", attribute("valid_min"))?;
        let mut high = scalar("valid_max", attribute("valid_max"))?;
        let range = attribute("valid_range");
        if !range.is_empty() {
            if low.is_some() || high.is_some() {
                return Err("CF valid_range cannot coexist with valid_min or valid_max".into());
            }
            match range.as_slice() {
                [a, b] if a <= b => {
                    low = Some(*a);
                    high = Some(*b);
                }
                _ => return Err("CF valid_range must contain two ordered integers".into()),
            }
        }
        if low.zip(high).is_some_and(|(a, b)| a > b) {
            return Err("CF valid_min must not exceed valid_max".into());
        }
        if netcdf && low.is_none() && high.is_none() {
            if let Some(fill) = fill {
                if fill.positive() {
                    high = fill.adjacent(false);
                } else {
                    low = fill.adjacent(true);
                }
            }
        }
        Ok(Self { markers, low, high })
    }

    pub(crate) fn is_missing(&self, value: T) -> bool {
        self.markers.contains(&value)
            || self.low.is_some_and(|low| value < low)
            || self.high.is_some_and(|high| value > high)
    }
}
