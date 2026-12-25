//! Strict physical comparison admission shared by readers and dataset operations.
use crate::{File, ValueEncoding};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComparisonMode {
    #[default]
    Physical,
    Index,
}
impl ComparisonMode {
    pub fn key(self) -> &'static str {
        match self {
            Self::Physical => "physical",
            Self::Index => "index",
        }
    }
    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "physical" => Some(Self::Physical),
            "index" => Some(Self::Index),
            _ => None,
        }
    }
}

fn attributes(file: &File, path: &str) -> Result<BTreeMap<String, String>, String> {
    Ok(file
        .attributes(path)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|a| (a.name, a.value.trim().to_owned()))
        .collect())
}
fn attr<'a>(attributes: &'a BTreeMap<String, String>, name: &str) -> &'a str {
    attributes.get(name).map_or("", String::as_str)
}

/// No conversion, coordinate tolerance, reordering, or interpolation is inferred.
/// Missing/unsupported metadata requires an explicitly selected index operation.
pub fn validate_physical_comparison(
    left: &File,
    left_path: &str,
    right: &File,
    right_path: &str,
    ratio: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<String, String> {
    let a = attributes(left, left_path)?;
    let b = attributes(right, right_path)?;
    let units = attr(&a, "units");
    if units.is_empty() || units != attr(&b, "units") {
        return Err("Physical comparison requires identical explicit units; unit conversion is not implemented. Select index comparison for deliberate array arithmetic".into());
    }
    if units != "1" && scinumtools3::puq::Quantity::from_value(1.0, units).is_err() {
        return Err(format!("Physical comparison cannot interpret units {units:?}; select index comparison for deliberate array arithmetic"));
    }
    let quantity = attr(&a, "standard_name");
    if quantity.is_empty()
        || quantity.eq_ignore_ascii_case("unknown")
        || quantity != attr(&b, "standard_name")
    {
        return Err("Physical comparison requires matching nonempty standard_name quantity identifiers; select index comparison when quantity equivalence is unverified".into());
    }
    for key in ["cell_methods", "cell_measures", "units_metadata"] {
        if attr(&a, key) != attr(&b, key) {
            return Err(format!("Physical comparison requires matching {key}"));
        }
    }
    if ratio && units != "1" {
        // Same affine scale is insufficient to establish a meaningful ratio.
        let kelvin = scinumtools3::puq::Quantity::from_value(0.0, units)
            .and_then(|q| q.convert("K"))
            .and_then(|q| q.get_value());
        if kelvin.is_ok_and(|zero| zero != 0.0) {
            return Err("Physical ratios of affine temperature scales require conversion to absolute temperature; conversion is not implemented".into());
        }
        if attr(&a, "units_metadata").contains("unknown") {
            return Err("Temperature ratio semantics are unknown".into());
        }
    }
    validate_physical_alignment(left, left_path, right, right_path, cancelled)?;
    Ok(if ratio { "1".into() } else { units.into() })
}

pub(crate) fn validate_physical_alignment(
    left: &File,
    left_path: &str,
    right: &File,
    right_path: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let a = left.dataset_info(left_path).map_err(|e| e.to_string())?;
    let b = right.dataset_info(right_path).map_err(|e| e.to_string())?;
    if a.shape != b.shape {
        return Err("Physical comparison requires equal shapes and axis order".into());
    }
    let ag = left.geolocation(left_path).map_err(|e| e.to_string())?;
    let bg = right.geolocation(right_path).map_err(|e| e.to_string())?;
    match (&ag, &bg) {
        (Some(a), Some(b)) => match (&a.projected, &b.projected) {
            (Some(a), Some(b))
                if a.crs == b.crs
                    && a.x_axis == b.x_axis
                    && a.y_axis == b.y_axis
                    && a.x_metres_per_unit == b.x_metres_per_unit
                    && a.y_metres_per_unit == b.y_metres_per_unit =>
            {
                same_coordinate(left, &a.x, right, &b.x, cancelled)?;
                same_coordinate(left, &a.y, right, &b.y, cancelled)?;
            }
            (None, None) => {
                same_coordinate(left, &a.latitude, right, &b.latitude, cancelled)?;
                same_coordinate(left, &a.longitude, right, &b.longitude, cancelled)?;
            }
            _ => {
                return Err(
                    "Physical comparison requires identical supported geographic references".into(),
                )
            }
        },
        (None, None) => {
            if !attr(&attributes(left, left_path)?, "grid_mapping").is_empty()
                || !attr(&attributes(right, right_path)?, "grid_mapping").is_empty()
            {
                return Err("Physical comparison cannot establish the declared CRS".into());
            }
        }
        _ => return Err("Physical comparison has unmatched geolocation metadata".into()),
    }
    let axes = left.coordinate_axes(left_path).map_err(|e| e.to_string())?;
    let other = right
        .coordinate_axes(right_path)
        .map_err(|e| e.to_string())?;
    for (index, (a, b)) in axes.iter().zip(&other).enumerate() {
        match (&a.variable,&b.variable) {
            (Some(a),Some(b)) => same_coordinate(left,a,right,b,cancelled)?,
            (None,None) if ag.is_some() && index >= axes.len().saturating_sub(2) => {},
            _ => return Err(format!("Physical comparison cannot verify coordinate values for axis {index}; select index comparison")),
        }
    }
    Ok(())
}

fn same_coordinate(
    left: &File,
    a: &str,
    right: &File,
    b: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let ai = left.dataset_info(a).map_err(|e| e.to_string())?;
    let bi = right.dataset_info(b).map_err(|e| e.to_string())?;
    if ai.shape != bi.shape {
        return Err("Physical coordinate shapes or axis order differ".into());
    }
    let aa = attributes(left, a)?;
    let ba = attributes(right, b)?;
    for key in ["units", "standard_name", "axis", "positive"] {
        if attr(&aa, key) != attr(&ba, key) {
            return Err(format!(
                "Physical coordinates differ in {key}; coordinate conversion is not implemented"
            ));
        }
    }
    if attr(&aa, "units").is_empty() {
        return Err("Physical coordinates require explicit units".into());
    }
    let units = attr(&aa, "units");
    if !units.contains(" since ")
        && units != "1"
        && crate::cf::geographic_units(units).is_none()
        && scinumtools3::puq::Quantity::from_value(1.0, units).is_err()
    {
        return Err(
            "Physical comparison cannot interpret coordinate units; select index comparison".into(),
        );
    }
    if attr(&aa, "units").contains(" since ") {
        let axis = crate::cf::time::CfTimeAxis::parse(attr(&aa, "units"), attr(&aa, "calendar"))?;
        let other = crate::cf::time::CfTimeAxis::parse(attr(&ba, "units"), attr(&ba, "calendar"))?;
        if axis.calendar() != other.calendar() {
            return Err("Physical coordinate calendars differ".into());
        }
    } else if attr(&aa, "calendar") != attr(&ba, "calendar") {
        return Err("Physical coordinate calendars differ".into());
    }
    crate::traversal::for_each_tile(
        &ai.shape,
        4096,
        "Coordinate size overflow",
        |start, count| {
            if cancelled() {
                return Err("Comparison cancelled".into());
            }
            let a = left
                .cf_region_with_encoding(a, start, count, ValueEncoding::Physical)
                .map_err(|e| e.to_string())?;
            let b = right
                .cf_region_with_encoding(b, start, count, ValueEncoding::Physical)
                .map_err(|e| e.to_string())?;
            for (((a, b), am), bm) in a
                .values
                .into_iter()
                .zip(b.values)
                .zip(a.missing)
                .zip(b.missing)
            {
                if am || bm || !a.is_finite() || !b.is_finite() || a != b {
                    return Err("Physical coordinate values/order differ or contain missing observations; no alignment or resampling is performed".into());
                }
            }
            Ok(true)
        },
    )
}
