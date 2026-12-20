//! Shared affine georeferencing and synthetic coordinate reads for raster backends.
use super::numeric::NumericMetadata;
use super::{AttributeValue, DataError, DatasetInfo, Entry, Kind, Region};
use crate::crs::{normalize_longitude, ProjectedCrs};

/// Keep the original marker alongside its display approximation. Integer
/// missingness must be decided before converting stored samples to f64.
#[derive(Clone, Debug)]
pub(crate) struct RasterFillValue {
    pub(crate) text: String,
    pub(crate) value: f64,
    pub(crate) integer: Option<i128>,
}

impl RasterFillValue {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        Some(Self {
            text: text.to_owned(),
            value: text.parse().ok()?,
            integer: decimal_integer(text),
        })
    }

    /// Round floating markers to the stored sample precision before comparing
    /// them with decoded samples. Keep the source text for metadata display.
    pub(crate) fn normalize_float(&mut self, bits: u16) {
        let value = match bits {
            16 => half::f16::from_f64(self.value).to_f64(),
            32 => self
                .text
                .parse::<f32>()
                .map(f64::from)
                .unwrap_or(self.value),
            _ => self.value,
        };
        // A finite marker outside the storage range cannot match an infinity.
        if !self.value.is_finite() || value.is_finite() {
            self.value = value;
        }
    }
}

// Parse integer-valued decimal/scientific notation without a floating-point
// intermediate (including markers such as 18446744073709551615.0).
fn decimal_integer(text: &str) -> Option<i128> {
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
        None => (text, 0),
    };
    let negative = mantissa.starts_with('-');
    let mantissa = mantissa.trim_start_matches(['-', '+']);
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut digits = format!("{whole}{fraction}");
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let shift = exponent.checked_sub(i32::try_from(fraction.len()).ok()?)?;
    if shift < 0 {
        let removed = usize::try_from(shift.unsigned_abs()).ok()?;
        if removed > digits.len() {
            return digits.bytes().all(|c| c == b'0').then_some(0);
        }
        let keep = digits.len() - removed;
        if !digits[keep..].bytes().all(|c| c == b'0') {
            return None;
        }
        digits.truncate(keep);
    }
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Some(0);
    }
    let signed = if negative {
        format!("-{digits}")
    } else {
        digits.to_owned()
    };
    let integer = signed.parse::<i128>().ok()?;
    integer.checked_mul(10_i128.checked_pow(shift.max(0) as u32)?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoordinateRole {
    Latitude,
    Longitude,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectedAxisRole {
    Easting,
    Northing,
}

#[derive(Clone, Debug)]
pub(crate) struct ProjectedAxisValues {
    pub(crate) easting: Vec<f64>,
    pub(crate) northing: Vec<f64>,
}

#[derive(Clone, Debug)]
pub(crate) enum RasterCrs {
    Geographic,
    Projected(ProjectedCrs),
}

#[derive(Clone, Debug)]
pub(crate) struct RasterGeoreference {
    // Model coordinates: x = xx * sample + xy * line + x0, y = yx * sample + yy * line + y0.
    xx: f64,
    xy: f64,
    x0: f64,
    yx: f64,
    yy: f64,
    y0: f64,
    pixel_is_point: bool,
    crs: RasterCrs,
}

impl RasterGeoreference {
    pub(crate) fn new_affine(
        xx: f64,
        xy: f64,
        x0: f64,
        yx: f64,
        yy: f64,
        y0: f64,
        pixel_is_point: bool,
        crs: RasterCrs,
    ) -> Option<Self> {
        if ![xx, xy, x0, yx, yy, y0]
            .iter()
            .all(|value| value.is_finite())
            || (xx * yy - xy * yx).abs() <= f64::EPSILON
        {
            return None;
        }
        Some(Self {
            xx,
            xy,
            x0,
            yx,
            yy,
            y0,
            pixel_is_point,
            crs,
        })
    }

    /// Build a georeference from an ENVI `map info` header value.
    ///
    /// ENVI reference pixels are one-based and identify the pixel whose upper-left
    /// corner has the supplied map coordinates.
    pub(crate) fn from_envi_map_info(
        map_info: &str,
        coordinate_system: Option<&str>,
    ) -> Option<Self> {
        let parts: Vec<&str> = map_info.split(',').map(str::trim).collect();
        let projection = parts.first()?.to_ascii_lowercase();
        if projection == "arbitrary" {
            return None;
        }
        let standard_utm =
            projection == "utm" && parts.get(1).is_some_and(|part| part.parse::<f64>().is_ok());
        let metadata_start = if projection == "utm" {
            if standard_utm {
                9
            } else {
                8
            }
        } else {
            7
        };
        // Unsupported metadata must not become a plausible WGS 84 map. The
        // optional datum/units default to WGS 84 and metres/degrees only when
        // absent; declared alternatives require a transformation we do not do.
        for token in parts.iter().skip(metadata_start) {
            if let Some((key, value)) = token.split_once('=') {
                match key.trim().to_ascii_lowercase().as_str() {
                    "rotation" if value.trim().parse::<f64>().ok()? != 0.0 => return None,
                    "units" => {
                        let units = value.trim().to_ascii_lowercase();
                        let supported = if projection.starts_with("geographic") {
                            matches!(units.as_str(), "degree" | "degrees")
                        } else {
                            matches!(
                                units.as_str(),
                                "m" | "meter" | "meters" | "metre" | "metres"
                            )
                        };
                        if !supported {
                            return None;
                        }
                    }
                    _ => {}
                }
            } else if !token.is_empty() && !crate::crs::is_wgs84_datum(token) {
                return None;
            }
        }
        let (ref_x, ref_y, map_x, map_y, x_size, y_size, crs) = if projection == "utm" {
            let (zone, north, values_start) = if standard_utm {
                let zone_token = parts.get(7)?;
                let hemisphere_token = parts.get(8).copied();
                let (zone, north) = utm_zone_and_hemisphere(zone_token, hemisphere_token)?;
                (zone, north, 1_usize)
            } else {
                let (zone, north) = utm_zone_and_hemisphere(parts.get(1)?, None)?;
                (zone, north, 2_usize)
            };
            let ref_x = parts.get(values_start)?.parse::<f64>().ok()?;
            let ref_y = parts.get(values_start + 1)?.parse::<f64>().ok()?;
            let map_x = parts.get(values_start + 2)?.parse::<f64>().ok()?;
            let map_y = parts.get(values_start + 3)?.parse::<f64>().ok()?;
            let x_size = parts.get(values_start + 4)?.parse::<f64>().ok()?;
            let y_size = parts.get(values_start + 5)?.parse::<f64>().ok()?;
            (
                ref_x,
                ref_y,
                map_x,
                map_y,
                x_size,
                y_size,
                RasterCrs::Projected(ProjectedCrs::wgs84_utm(zone, north)?),
            )
        } else if projection.starts_with("geographic") {
            if parts.len() < 7 {
                return None;
            }
            (
                parts.get(1)?.parse::<f64>().ok()?,
                parts.get(2)?.parse::<f64>().ok()?,
                parts.get(3)?.parse::<f64>().ok()?,
                parts.get(4)?.parse::<f64>().ok()?,
                parts.get(5)?.parse::<f64>().ok()?,
                parts.get(6)?.parse::<f64>().ok()?,
                RasterCrs::Geographic,
            )
        } else {
            if parts.len() < 7 {
                return None;
            }
            let crs = coordinate_system.and_then(ProjectedCrs::from_wkt)?;
            let parse = |index: usize| parts.get(index)?.parse::<f64>().ok();
            (
                parse(1)?,
                parse(2)?,
                parse(3)?,
                parse(4)?,
                parse(5)?,
                parse(6)?,
                RasterCrs::Projected(crs),
            )
        };
        // A declared WKT is also authoritative for datum and units, including
        // when the map-info projection name already looks familiar.
        if let Some(wkt) = coordinate_system {
            match &crs {
                RasterCrs::Geographic => {
                    if !crate::crs::is_wgs84_geographic_wkt(wkt) {
                        return None;
                    }
                }
                RasterCrs::Projected(crs) => {
                    let declared = ProjectedCrs::from_wkt(wkt)?;
                    if declared.ellipsoid != crs.ellipsoid || declared.method != crs.method {
                        return None;
                    }
                }
            }
        }
        if !x_size.is_finite() || !y_size.is_finite() || x_size <= 0.0 || y_size <= 0.0 {
            return None;
        }
        let x0 = map_x - (ref_x - 1.0) * x_size;
        let y0 = map_y + (ref_y - 1.0) * y_size;
        Self::new_affine(x_size, 0.0, x0, 0.0, -y_size, y0, false, crs)
    }

    pub(crate) fn crs_label(&self) -> String {
        match &self.crs {
            RasterCrs::Geographic => "WGS 84 geographic".into(),
            RasterCrs::Projected(crs) => crs.name.clone(),
        }
    }

    pub(crate) fn is_projected(&self) -> bool {
        matches!(self.crs, RasterCrs::Projected(_))
    }

    /// Derive one-dimensional easting/northing axes for an axis-aligned
    /// projected grid. Rotated or sheared affine transforms cannot be
    /// represented by independent 1D axes and return `None`.
    pub(crate) fn projected_axes(
        &self,
        lines: usize,
        samples: usize,
    ) -> Option<ProjectedAxisValues> {
        if !self.is_projected() || self.xy != 0.0 || self.yx != 0.0 {
            return None;
        }
        let half = if self.pixel_is_point { 0.0 } else { 0.5 };
        let easting = (0..samples)
            .map(|sample| self.xx * (sample as f64 + half) + self.x0)
            .collect();
        let northing = (0..lines)
            .map(|line| self.yy * (line as f64 + half) + self.y0)
            .collect();
        Some(ProjectedAxisValues { easting, northing })
    }

    fn to_lat_lon(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        match &self.crs {
            RasterCrs::Geographic => {
                (y.is_finite() && (-90.0..=90.0).contains(&y)).then(|| (y, normalize_longitude(x)))
            }
            RasterCrs::Projected(crs) => {
                let (longitude, latitude) = crs.inverse(x, y)?;
                (latitude.is_finite()
                    && (-90.0..=90.0).contains(&latitude)
                    && longitude.is_finite())
                .then(|| (latitude, normalize_longitude(longitude)))
            }
        }
    }

    pub(crate) fn pixel_center(&self, line: usize, sample: usize) -> Option<(f64, f64)> {
        let half = if self.pixel_is_point { 0.0 } else { 0.5 };
        let sample = sample as f64 + half;
        let line = line as f64 + half;
        let x = self.xx * sample + self.xy * line + self.x0;
        let y = self.yx * sample + self.yy * line + self.y0;
        self.to_lat_lon(x, y)
    }

    pub(crate) fn pixel_corner(
        &self,
        line: usize,
        sample: usize,
        corner: usize,
    ) -> Option<(f64, f64)> {
        if corner > 3 {
            return None;
        }
        let corner_x = usize::from(corner == 1 || corner == 2) as f64;
        let corner_y = usize::from(corner == 2 || corner == 3) as f64;
        let point_shift = if self.pixel_is_point { 0.5 } else { 0.0 };
        let sample = sample as f64 + corner_x - point_shift;
        let line = line as f64 + corner_y - point_shift;
        let x = self.xx * sample + self.xy * line + self.x0;
        let y = self.yx * sample + self.yy * line + self.y0;
        self.to_lat_lon(x, y)
    }
}

fn utm_zone_and_hemisphere(zone_token: &str, hemisphere_token: Option<&str>) -> Option<(u8, bool)> {
    let zone = zone_token
        .split(|character: char| !character.is_ascii_digit())
        .find(|part| !part.is_empty())?
        .parse::<u8>()
        .ok()?;
    let mut north = !zone_token.to_ascii_uppercase().contains('S')
        && !zone_token.to_ascii_uppercase().ends_with('S');
    if let Some(hemisphere) = hemisphere_token {
        let upper = hemisphere.to_ascii_uppercase();
        if upper.contains("SOUTH") || upper.split_whitespace().any(|part| part == "S") {
            north = false;
        } else if upper.contains("NORTH") || upper.split_whitespace().any(|part| part == "N") {
            north = true;
        }
    }
    Some((zone, north))
}

pub(crate) fn attribute(name: &str, value: String) -> AttributeValue {
    AttributeValue {
        name: name.to_owned(),
        value,
        float_values: None,
    }
}

pub(crate) fn coordinate_attributes(
    bounds_path: &str,
    role: CoordinateRole,
) -> Vec<AttributeValue> {
    match role {
        CoordinateRole::Latitude => vec![
            attribute("standard_name", "latitude".into()),
            attribute("units", "degrees_north".into()),
            attribute("bounds", bounds_path.to_owned()),
        ],
        CoordinateRole::Longitude => vec![
            attribute("standard_name", "longitude".into()),
            attribute("units", "degrees_east".into()),
            attribute("bounds", bounds_path.to_owned()),
        ],
    }
}

pub(crate) fn coordinate_bounds_attributes(role: CoordinateRole) -> Vec<AttributeValue> {
    match role {
        CoordinateRole::Latitude => vec![
            attribute("standard_name", "latitude_bounds".into()),
            attribute("units", "degrees_north".into()),
        ],
        CoordinateRole::Longitude => vec![
            attribute("standard_name", "longitude_bounds".into()),
            attribute("units", "degrees_east".into()),
        ],
    }
}

pub(crate) fn projected_axis_attributes(role: ProjectedAxisRole) -> Vec<AttributeValue> {
    match role {
        ProjectedAxisRole::Easting => vec![
            attribute("standard_name", "projection_x_coordinate".into()),
            attribute("long_name", "easting".into()),
            attribute("units", "m".into()),
            attribute("axis", "X".into()),
        ],
        ProjectedAxisRole::Northing => vec![
            attribute("standard_name", "projection_y_coordinate".into()),
            attribute("long_name", "northing".into()),
            attribute("units", "m".into()),
            attribute("axis", "Y".into()),
        ],
    }
}

pub(crate) fn wavelength_attributes(units: Option<&str>) -> Vec<AttributeValue> {
    let mut attributes = vec![
        attribute(
            "standard_name",
            "sensor_band_central_radiation_wavelength".into(),
        ),
        attribute("long_name", "wavelength".into()),
    ];
    if let Some(units) = units.map(str::trim).filter(|units| !units.is_empty()) {
        attributes.push(attribute("units", units.to_owned()));
    }
    attributes
}

pub(crate) fn fwhm_attributes(units: Option<&str>) -> Vec<AttributeValue> {
    let mut attributes = vec![attribute("long_name", "full width at half maximum".into())];
    if let Some(units) = units.map(str::trim).filter(|units| !units.is_empty()) {
        attributes.push(attribute("units", units.to_owned()));
    }
    attributes
}

pub(crate) fn vector_dataset_info(length: usize) -> DatasetInfo {
    let elements = length as u128;
    DatasetInfo {
        shape: vec![length],
        elements,
        byte_size: elements * 8,
        datatype: "float64".into(),
        numeric: true,
        storage_layout: "Contiguous".into(),
        chunk_shape: None,
        compression: "None".into(),
        stored_byte_size: None,
    }
}

pub(crate) fn vector_entry(name: &str, path: String, length: usize) -> Entry {
    Entry {
        name: name.to_owned(),
        path,
        kind: Kind::Dataset {
            shape: vec![length],
            numeric: true,
        },
        is_dimension_scale: false,
        children: Vec::new(),
    }
}

pub(crate) fn wavelength_entry(
    group_path: &str,
    bands: usize,
    wavelengths: &[f64],
) -> Option<Entry> {
    (bands > 0 && wavelengths.len() == bands)
        .then(|| vector_entry("wavelength", format!("{group_path}/wavelength"), bands))
}

pub(crate) fn fwhm_entry(group_path: &str, bands: usize, fwhm: &[f64]) -> Option<Entry> {
    (bands > 0 && fwhm.len() == bands)
        .then(|| vector_entry("fwhm", format!("{group_path}/fwhm"), bands))
}

pub(crate) fn projected_axis_entries(
    group_path: &str,
    axes: Option<&ProjectedAxisValues>,
) -> Vec<Entry> {
    let Some(axes) = axes else {
        return Vec::new();
    };
    vec![
        vector_entry(
            "northing",
            format!("{group_path}/northing"),
            axes.northing.len(),
        ),
        vector_entry(
            "easting",
            format!("{group_path}/easting"),
            axes.easting.len(),
        ),
    ]
}

pub(crate) fn read_vector_region(
    values: &[f64],
    start: &[usize],
    count: &[usize],
) -> Result<Region, DataError> {
    if start.len() != 1 || count.len() != 1 {
        return Err(DataError(
            "Coordinate vector region must have one dimension".into(),
        ));
    }
    if start[0] >= values.len() || count[0] > values.len() - start[0] {
        return Err(DataError("Coordinate vector region exceeds bounds".into()));
    }
    Ok(Region {
        data: values[start[0]..start[0] + count[0]].to_vec(),
        shape: count.to_vec(),
        fill_value: None,
        missing: None,
    })
}

pub(crate) fn vector_values(values: &[f64], limit: usize) -> Result<Region, DataError> {
    if values.len() > limit {
        return Err(DataError(format!(
            "dataset has {} values; limit is {limit}",
            values.len()
        )));
    }
    Ok(Region {
        data: values.to_vec(),
        shape: vec![values.len()],
        fill_value: None,
        missing: None,
    })
}

pub(crate) fn coordinate_dataset_info(lines: usize, samples: usize) -> DatasetInfo {
    let elements = lines as u128 * samples as u128;
    DatasetInfo {
        shape: vec![lines, samples],
        elements,
        byte_size: elements * 8,
        datatype: "float64".into(),
        numeric: true,
        storage_layout: "Contiguous".into(),
        chunk_shape: None,
        compression: "None".into(),
        stored_byte_size: None,
    }
}

pub(crate) fn coordinate_bounds_dataset_info(lines: usize, samples: usize) -> DatasetInfo {
    let elements = lines as u128 * samples as u128 * 4;
    DatasetInfo {
        shape: vec![lines, samples, 4],
        elements,
        byte_size: elements * 8,
        datatype: "float64".into(),
        numeric: true,
        storage_layout: "Contiguous".into(),
        chunk_shape: None,
        compression: "None".into(),
        stored_byte_size: None,
    }
}

pub(crate) fn read_coordinate_region(
    georef: &RasterGeoreference,
    lines: usize,
    samples: usize,
    role: CoordinateRole,
    start: &[usize],
    count: &[usize],
) -> Result<Region, DataError> {
    if start.len() != 2 || count.len() != 2 {
        return Err(DataError(
            "Raster coordinate region must have two dimensions".into(),
        ));
    }
    if start[0] >= lines || count[0] > lines - start[0] {
        return Err(DataError("Raster coordinate region exceeds bounds".into()));
    }
    if start[1] >= samples || count[1] > samples - start[1] {
        return Err(DataError("Raster coordinate region exceeds bounds".into()));
    }
    let mut data = Vec::with_capacity(count[0] * count[1]);
    for line in start[0]..start[0] + count[0] {
        for sample in start[1]..start[1] + count[1] {
            let (latitude, longitude) = georef.pixel_center(line, sample).ok_or_else(|| {
                DataError("Raster coordinate is outside the supported CRS domain".into())
            })?;
            data.push(match role {
                CoordinateRole::Latitude => latitude,
                CoordinateRole::Longitude => longitude,
            });
        }
    }
    Ok(Region {
        data,
        shape: count.to_vec(),
        fill_value: None,
        missing: None,
    })
}

pub(crate) fn read_coordinate_bounds_region(
    georef: &RasterGeoreference,
    lines: usize,
    samples: usize,
    role: CoordinateRole,
    start: &[usize],
    count: &[usize],
) -> Result<Region, DataError> {
    if start.len() != 3 || count.len() != 3 {
        return Err(DataError(
            "Raster coordinate bounds region must have three dimensions".into(),
        ));
    }
    if start[0] >= lines || count[0] > lines - start[0] {
        return Err(DataError("Raster bounds region exceeds line bounds".into()));
    }
    if start[1] >= samples || count[1] > samples - start[1] {
        return Err(DataError(
            "Raster bounds region exceeds sample bounds".into(),
        ));
    }
    if start[2] >= 4 || count[2] > 4 - start[2] {
        return Err(DataError(
            "Raster bounds region exceeds corner bounds".into(),
        ));
    }
    let mut data = Vec::with_capacity(count[0] * count[1] * count[2]);
    for line in start[0]..start[0] + count[0] {
        for sample in start[1]..start[1] + count[1] {
            for corner in start[2]..start[2] + count[2] {
                let (latitude, longitude) =
                    georef.pixel_corner(line, sample, corner).ok_or_else(|| {
                        DataError("Raster coordinate is outside the supported CRS domain".into())
                    })?;
                data.push(match role {
                    CoordinateRole::Latitude => latitude,
                    CoordinateRole::Longitude => longitude,
                });
            }
        }
    }
    Ok(Region {
        data,
        shape: count.to_vec(),
        fill_value: None,
        missing: None,
    })
}

pub(crate) fn coordinate_entries(group_path: &str, lines: usize, samples: usize) -> Vec<Entry> {
    [
        (
            "latitude",
            format!("{group_path}/latitude"),
            vec![lines, samples],
        ),
        (
            "longitude",
            format!("{group_path}/longitude"),
            vec![lines, samples],
        ),
        (
            "latitude_bounds",
            format!("{group_path}/latitude_bounds"),
            vec![lines, samples, 4],
        ),
        (
            "longitude_bounds",
            format!("{group_path}/longitude_bounds"),
            vec![lines, samples, 4],
        ),
    ]
    .into_iter()
    .map(|(name, path, shape)| Entry {
        name: name.to_owned(),
        path,
        kind: Kind::Dataset {
            shape,
            numeric: true,
        },
        is_dimension_scale: false,
        children: Vec::new(),
    })
    .collect()
}

/// Group path used for coordinate and spectral arrays reconstructed from
/// raster metadata rather than stored as native dataset arrays.
pub(crate) fn derived_path(group_path: &str) -> String {
    format!("{group_path}/derived")
}

pub(crate) fn derived_group(group_path: &str, children: Vec<Entry>) -> Option<Entry> {
    if children.is_empty() {
        return None;
    }
    Some(Entry {
        name: "Derived".into(),
        path: derived_path(group_path),
        kind: Kind::Group,
        is_dimension_scale: false,
        children,
    })
}

pub(crate) fn numeric_metadata_for_fill(
    fill_value: Option<f64>,
) -> Result<NumericMetadata, DataError> {
    let fill = fill_value.into_iter().collect::<Vec<_>>();
    NumericMetadata::read(|name| {
        if name == "_FillValue" {
            fill.clone()
        } else {
            Vec::new()
        }
    })
    .map_err(DataError)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envi_utm_map_info_reads_coordinates() {
        let grid = RasterGeoreference::from_envi_map_info(
            "UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84",
            None,
        )
        .unwrap();
        let (latitude, longitude) = grid.pixel_center(0, 0).unwrap();
        assert!((50.0..54.0).contains(&latitude), "{latitude}");
        assert!((4.0..8.0).contains(&longitude), "{longitude}");
    }

    #[test]
    fn envi_utm_map_info_with_zone_in_second_field_reads_coordinates() {
        let grid = RasterGeoreference::from_envi_map_info(
            "UTM, Zone 32 North, 1, 1, 315705, 5942535, 30, 30, WGS-84, units=Meters",
            None,
        )
        .unwrap();
        let (latitude, longitude) = grid.pixel_center(0, 0).unwrap();
        assert!((50.0..54.0).contains(&latitude), "{latitude}");
        assert!((4.0..8.0).contains(&longitude), "{longitude}");
    }

    #[test]
    fn geographic_lat_lon_map_info_reads_center_and_corners() {
        let grid = RasterGeoreference::from_envi_map_info(
            "Geographic Lat/Lon, 1, 1, -10.0, 50.0, 0.1, 0.2, WGS-84, units=Degrees",
            None,
        )
        .unwrap();
        assert_pair(grid.pixel_center(0, 0).unwrap(), 49.9, -9.95);
        assert_pair(grid.pixel_corner(0, 0, 0).unwrap(), 50.0, -10.0);
        assert_pair(grid.pixel_corner(0, 0, 1).unwrap(), 50.0, -9.9);
        assert_pair(grid.pixel_corner(0, 0, 2).unwrap(), 49.8, -9.9);
        assert_pair(grid.pixel_corner(0, 0, 3).unwrap(), 49.8, -10.0);
    }

    #[test]
    fn envi_reference_pixel_offsets_the_raster_origin() {
        let grid = RasterGeoreference::from_envi_map_info(
            "Geographic Lat/Lon, 2, 3, -10.0, 50.0, 0.1, 0.2, WGS-84, units=Degrees",
            None,
        )
        .unwrap();
        assert_pair(grid.pixel_center(0, 0).unwrap(), 50.3, -10.05);
        assert_pair(grid.pixel_corner(2, 1, 0).unwrap(), 50.0, -10.0);
    }

    fn assert_pair(actual: (f64, f64), latitude: f64, longitude: f64) {
        assert!((actual.0 - latitude).abs() < 1e-12, "{actual:?}");
        assert!((actual.1 - longitude).abs() < 1e-12, "{actual:?}");
    }
}
