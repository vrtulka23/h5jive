//! Reusable bounded NetCDF geographic inspection, coverage, and export.
use super::{
    display_path, geographic_coordinate_role, select_geographic_axes, CoordinateCandidate, File,
    Geolocation, GeolocationRule, ScanDirection, ScanDirectionClass, ScanFilter, StagedOutput,
};
use netcdf::{self, AttributeValue as Attr, Variable};
use std::path::{Path, PathBuf};
mod dependencies;
mod mosaic;
mod native;
mod provenance;
mod series;
use mosaic::*;
use native::*;
use series::*;

#[derive(Clone, Copy, Debug)]
pub struct SubsetBounds {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}
impl SubsetBounds {
    pub fn valid(self) -> bool {
        [self.west, self.south, self.east, self.north]
            .iter()
            .all(|x| x.is_finite())
            && (-180.0..=180.0).contains(&self.west)
            && (-180.0..=180.0).contains(&self.east)
            && (-90.0..=90.0).contains(&self.south)
            && (-90.0..=90.0).contains(&self.north)
            && self.west != self.east
            && self.south < self.north
    }
    fn longitude(self, x: f64) -> f64 {
        let x = (x + 180.0).rem_euclid(360.0) - 180.0;
        if self.east == 180.0 && x == -180.0 {
            180.0
        } else {
            x
        }
    }
    pub fn contains(self, lat: f64, lon: f64) -> bool {
        if !lat.is_finite() || !lon.is_finite() {
            return false;
        }
        let lon = self.longitude(lon);
        (self.south..=self.north).contains(&lat)
            && if self.west < self.east {
                (self.west..=self.east).contains(&lon)
            } else {
                lon >= self.west || lon <= self.east
            }
    }
    fn width(self) -> f64 {
        if self.west == -180.0 && self.east == 180.0 {
            360.0
        } else {
            (self.east - self.west).rem_euclid(360.0)
        }
    }
    fn offset(self, lon: f64) -> f64 {
        (self.longitude(lon) - self.west).rem_euclid(360.0)
    }
}

#[derive(Clone, Debug)]
pub struct SubsetVariable {
    pub path: String,
    pub shape: Vec<usize>,
    pub latitude: String,
    pub longitude: String,
    pub latitude_bounds: Option<String>,
    pub longitude_bounds: Option<String>,
    pub regular_grid: bool,
    pub deduce_bounds: bool,
    pub time: Option<String>,
    pub scan: Option<ScanDirection>,
}
fn spatial_shape(choice: &SubsetVariable) -> (usize, usize) {
    let axes = if choice.shape.len() == 4 {
        &choice.shape[1..3]
    } else {
        &choice.shape[choice.shape.len() - 2..]
    };
    (axes[0], axes[1])
}
fn coordinate_layout(shape: &[usize], latitude: &[usize], longitude: &[usize]) -> Option<bool> {
    let (rows, cols) = if shape.len() == 4 {
        (shape[1], shape[2])
    } else {
        (shape[shape.len() - 2], shape[shape.len() - 1])
    };
    if latitude == [rows] && longitude == [cols] {
        Some(true)
    } else if latitude == [rows, cols] && longitude == [rows, cols] {
        Some(false)
    } else if shape.len() >= 3
        && (latitude == [shape[0], rows, cols] || latitude == [1, rows, cols])
        && (longitude == [shape[0], rows, cols] || longitude == [1, rows, cols])
    {
        Some(false)
    } else {
        None
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubsetMode {
    Native,
    TimeSeries,
    Mosaic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MosaicMethod {
    Mean,
    Newest,
    Oldest,
    Minimum,
    Maximum,
}
impl MosaicMethod {
    fn label(self) -> &'static str {
        match self {
            Self::Mean => "mean",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
            Self::Minimum => "minimum",
            Self::Maximum => "maximum",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MosaicSampling {
    FootprintOverlap,
    Center,
}
impl Default for MosaicSampling {
    fn default() -> Self {
        Self::FootprintOverlap
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MosaicLimits {
    pub max_cells: usize,
    pub max_values: usize,
}
impl Default for MosaicLimits {
    fn default() -> Self {
        Self {
            max_cells: 8_000_000,
            max_values: 32_000_000,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MosaicChannelRange {
    pub start: usize,
    pub count: usize,
}
#[derive(Clone, Debug)]
pub struct SubsetRequest {
    pub products: Vec<PathBuf>,
    pub variables: Vec<SubsetVariable>,
    pub bounds: SubsetBounds,
    pub from_date: String,
    pub through_date: String,
    pub mode: SubsetMode,
    /// Optional NetCDF group for a combined time series; empty writes at the root.
    pub series_group: String,
    /// Leading dimension name when the source has no CF time coordinate.
    pub series_dimension: String,
    pub mosaic_method: MosaicMethod,
    /// How source pixels are mapped onto the target grid.
    pub mosaic_sampling: MosaicSampling,
    /// Pixel scan-direction filter applied to every export mode and preview.
    pub scan_filter: ScanFilter,
    pub resolution: f64,
    pub output: PathBuf,
    pub geolocation_rules: Vec<GeolocationRule>,
}
#[derive(Clone, Debug)]
pub struct CoveragePreview {
    pub width: usize,
    pub height: usize,
    pub counts: Vec<u16>,
    pub products: usize,
    pub sampled_points: usize,
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn numeric(v: &Variable<'_>) -> bool {
    matches!(
        v.vartype(),
        netcdf::types::NcVariableType::Float(_) | netcdf::types::NcVariableType::Int(_)
    )
}
fn attr_string(v: &Variable<'_>, name: &str) -> String {
    match v.attribute_value(name).and_then(Result::ok) {
        Some(Attr::Str(s)) => s,
        _ => String::new(),
    }
}
fn numeric_attribute(v: &Variable<'_>, name: &str) -> Vec<f64> {
    crate::numeric::netcdf_attribute(v, name)
}

/// Shared unpacking for all exported coordinates. Missingness is evaluated
/// before transformation, including NetCDF default fills and validity limits.
fn physical_values<E>(variable: &Variable<'_>, extents: E) -> Result<Vec<f64>, String>
where
    E: TryInto<netcdf::Extents>,
    E::Error: Into<netcdf::Error>,
{
    let metadata = crate::numeric::NumericMetadata::from_netcdf(variable)?;
    macro_rules! integers {
        ($ty:ty) => {{
            use crate::numeric::integer::{Integer, IntegerValidity};
            let validity = IntegerValidity::<$ty>::from_netcdf(variable)?;
            return variable.get_values::<$ty, _>(extents).map_err(err)?.into_iter().map(|value| {
                if validity.is_missing(value) { Ok(f64::NAN) }
                else {
                    let value = value.exact_f64().ok_or_else(|| format!("{} contains 64-bit integers that cannot be represented exactly by physical double export", variable.name()))?;
                    Ok(metadata.decode_valid(value, crate::ValueEncoding::Physical))
                }
            }).collect();
        }};
    }
    match variable.vartype() {
        netcdf::types::NcVariableType::Int(netcdf::types::IntType::I64) => integers!(i64),
        netcdf::types::NcVariableType::Int(netcdf::types::IntType::U64) => integers!(u64),
        _ => {}
    }
    let mut values = variable.get_values::<f64, _>(extents).map_err(err)?;
    for value in &mut values {
        *value = metadata.physical_value(*value).unwrap_or(f64::NAN);
    }
    Ok(values)
}
fn attr_number(v: &Variable<'_>, name: &str) -> Option<f64> {
    numeric_attribute(v, name).first().copied()
}
fn all_variables(file: &netcdf::File) -> Result<Vec<String>, String> {
    fn visit(group: &netcdf::Group<'_>, prefix: &str, paths: &mut Vec<String>) {
        for v in group.variables() {
            paths.push(format!("{prefix}{}", v.name()));
        }
        for sub in group.groups() {
            let path = format!("{prefix}{}/", sub.name());
            visit(&sub, &path, paths);
        }
    }
    let mut paths = file.variables().map(|v| v.name()).collect::<Vec<_>>();
    for group in file.groups().map_err(err)? {
        let prefix = format!("{}/", group.name());
        visit(&group, &prefix, &mut paths);
    }
    Ok(paths)
}
fn coordinate_role(path: &str, v: &Variable<'_>) -> Option<super::CoordinateRole> {
    geographic_coordinate_role(
        path,
        &attr_string(v, "standard_name"),
        &attr_string(v, "units"),
    )
}
/// Find numeric fields with regular latitude/longitude axes or native 2D swath coordinates.
pub fn inspect_subset_product(path: &Path) -> Result<Vec<SubsetVariable>, String> {
    inspect_subset_product_with_rules(path, &[])
}

/// Prefer generic NetCDF/CF discovery; DIPL rules fill nonstandard layouts.
pub fn inspect_subset_product_with_rules(
    path: &Path,
    rules: &[GeolocationRule],
) -> Result<Vec<SubsetVariable>, String> {
    let file = netcdf::open(path).map_err(err)?;
    let reader = File::open(path).ok();
    let root_attributes = reader
        .as_ref()
        .and_then(|reader| reader.attributes("/").ok())
        .unwrap_or_default();
    let paths = all_variables(&file)?;
    let coords = paths
        .iter()
        .filter_map(|path| {
            let v = file.variable(path)?;
            numeric(&v).then(|| {
                coordinate_role(path, &v).map(|role| CoordinateCandidate {
                    path: path.clone(),
                    role,
                    shape: v.dimensions().iter().map(|d| d.len()).collect(),
                })
            })?
        })
        .collect::<Vec<_>>();
    let mut candidates = Vec::new();
    for path in &paths {
        let Some(v) = file.variable(path) else {
            continue;
        };
        if !numeric(&v) || coordinate_role(path, &v).is_some() {
            continue;
        }
        let shape = v.dimensions().iter().map(|d| d.len()).collect::<Vec<_>>();
        if !(2..=4).contains(&shape.len()) || shape.iter().any(|&x| x == 0) {
            continue;
        }
        let preferred = reader.as_ref().and_then(|reader| {
            let dataset_path = format!("/{}", path.trim_start_matches('/'));
            reader
                .geolocation_with_rules(&dataset_path, rules)
                .ok()
                .flatten()
        });
        let scan = preferred
            .as_ref()
            .and_then(|geo| geo.scan_direction.clone());
        let latitude_bounds = preferred
            .as_ref()
            .and_then(|geo| geo.latitude_bounds.clone());
        let longitude_bounds = preferred
            .as_ref()
            .and_then(|geo| geo.longitude_bounds.clone());
        let deduce_bounds = preferred.as_ref().is_some_and(|geo| geo.deduce_bounds);
        let preferred_candidates = preferred.as_ref().and_then(|geo| {
            let latitude = geo.latitude.trim_start_matches('/');
            let longitude = geo.longitude.trim_start_matches('/');
            let lat = file.variable(latitude)?;
            let lon = file.variable(longitude)?;
            if !numeric(&lat) || !numeric(&lon) {
                return None;
            }
            Some((
                CoordinateCandidate {
                    path: latitude.to_owned(),
                    role: super::CoordinateRole::Latitude,
                    shape: lat.dimensions().iter().map(|d| d.len()).collect(),
                },
                CoordinateCandidate {
                    path: longitude.to_owned(),
                    role: super::CoordinateRole::Longitude,
                    shape: lon.dimensions().iter().map(|d| d.len()).collect(),
                },
            ))
        });
        let preferred = preferred_candidates.as_ref().map(|(lat, lon)| (lat, lon));
        let axes = preferred_candidates
            .as_ref()
            .and_then(|(lat, lon)| {
                coordinate_layout(&shape, &lat.shape, &lon.shape).map(|regular_grid| {
                    super::GeographicAxes {
                        latitude: lat.path.clone(),
                        longitude: lon.path.clone(),
                        regular_grid,
                    }
                })
            })
            .or_else(|| {
                if shape.len() == 4 {
                    select_geographic_axes(path, &shape[1..3], preferred, &coords)
                } else {
                    select_geographic_axes(path, &shape, preferred, &coords)
                }
            });
        if let Some(axes) = axes {
            let time = if shape.len() >= 3 {
                let dim = v.dimensions()[0].name();
                let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
                let group = parent.rsplit('/').next().unwrap_or("");
                let configured = reader.as_ref().and_then(|reader| {
                    rules
                        .iter()
                        .find(|rule| {
                            rule.observation_group == group
                                && rule.matches(&reader.name, &root_attributes)
                        })
                        .map(|rule| rule.time_coordinate.trim())
                        .filter(|name| !name.is_empty())
                });
                let find_time = |name: &str| {
                    paths
                        .iter()
                        .filter(|candidate| candidate.rsplit('/').next() == Some(name))
                        .filter(|candidate| {
                            file.variable(candidate).is_some_and(|time| {
                                numeric(&time)
                                    && time.dimensions().len() == 1
                                    && time.dimensions()[0].name() == dim
                            })
                        })
                        .min_by_key(|candidate| {
                            candidate.rsplit_once('/').map_or("", |(scope, _)| scope) != parent
                        })
                        .cloned()
                };
                let declared = attr_string(&v, "coordinates");
                let cf_time = declared
                    .split_whitespace()
                    .filter_map(|name| {
                        crate::cf::resolve_reference(path, name, |p| {
                            file.variable(p.trim_start_matches('/')).is_some()
                        })
                        .ok()
                    })
                    .chain(find_time(&dim).into_iter())
                    .find(|candidate| {
                        file.variable(candidate.trim_start_matches('/'))
                            .is_some_and(|time| {
                                numeric(&time)
                                    && time.dimensions().len() == 1
                                    && time.dimensions()[0].name() == dim
                                    && (attr_string(&time, "standard_name") == "time"
                                        || attr_string(&time, "axis") == "T"
                                        || attr_string(&time, "units").contains(" since "))
                            })
                    })
                    .map(|path| path.trim_start_matches('/').to_owned());
                cf_time
                    .or_else(|| configured.and_then(|name| find_time(name)))
                    .or_else(|| find_time(&dim))
            } else {
                None
            };
            candidates.push(SubsetVariable {
                path: path.clone(),
                shape,
                latitude: axes.latitude,
                longitude: axes.longitude,
                latitude_bounds,
                longitude_bounds,
                regular_grid: axes.regular_grid,
                deduce_bounds,
                time,
                scan,
            });
        }
    }
    Ok(candidates)
}
fn value(v: &Variable<'_>, index: &[usize]) -> Result<f64, String> {
    let data = physical_values(v, (index.to_vec(), vec![1; index.len()]))?;
    data.into_iter()
        .next()
        .ok_or_else(|| "Empty coordinate read".into())
}
fn row_coords(
    file: &netcdf::File,
    choice: &SubsetVariable,
    row: usize,
    col: usize,
    len: usize,
) -> Result<(Vec<f64>, Vec<f64>), String> {
    let lat = file
        .variable(&choice.latitude)
        .ok_or("Latitude variable missing")?;
    let lon = file
        .variable(&choice.longitude)
        .ok_or("Longitude variable missing")?;
    if [&lat, &lon].iter().any(|coordinate| {
        coordinate.dimensions().len() == 3 && coordinate.dimensions()[0].len() > 1
    }) {
        return Err("Time-varying latitude/longitude coordinates are not supported by this export or coverage preview; split the product into static-coordinate samples first".into());
    }
    if choice.regular_grid {
        let latitude = value(&lat, &[row])?;
        let longitudes = physical_values(&lon, (vec![col], vec![len]))?;
        Ok((vec![latitude; len], longitudes))
    } else {
        let read = |coordinate: &Variable<'_>| {
            let (start, count) = if coordinate.dimensions().len() == 3 {
                (vec![0, row, col], vec![1, 1, len])
            } else {
                (vec![row, col], vec![1, len])
            };
            physical_values(coordinate, (start, count))
        };
        Ok((read(&lat)?, read(&lon)?))
    }
}
fn scan_row(
    file: &netcdf::File,
    scan: &ScanDirection,
    time: usize,
    row: usize,
    col: usize,
    len: usize,
) -> Result<Vec<ScanDirectionClass>, String> {
    if scan.constant.is_some() || scan.path.is_empty() {
        return Ok(vec![scan.classify(f64::NAN, None); len]);
    }
    let variable = file
        .variable(scan.path.trim_start_matches('/'))
        .ok_or_else(|| format!("Scan direction variable {} is missing", scan.path))?;
    let fill = attr_number(&variable, "_FillValue");
    let (start, count) = match variable.dimensions().len() {
        4 => (vec![time, row, col, 0], vec![1, 1, len, 1]),
        3 => (vec![time, row, col], vec![1, 1, len]),
        _ => (vec![row, col], vec![1, len]),
    };
    let values = variable.get_values::<f64, _>((start, count)).map_err(err)?;
    Ok(values
        .into_iter()
        .map(|value| scan.classify(value, fill))
        .collect())
}
fn scan_row_allowed(
    file: &netcdf::File,
    scan: Option<&ScanDirection>,
    filter: ScanFilter,
    time: usize,
    row: usize,
    col: usize,
    len: usize,
) -> Result<Option<Vec<bool>>, String> {
    if filter == ScanFilter::Both {
        return Ok(None);
    }
    let Some(scan) = scan else {
        return Ok(None);
    };
    Ok(Some(
        scan_row(file, scan, time, row, col, len)?
            .into_iter()
            .map(|direction| filter.allows(Some(direction)))
            .collect(),
    ))
}
fn data_row(
    v: &Variable<'_>,
    choice: &SubsetVariable,
    time: usize,
    row: usize,
    col: usize,
    len: usize,
) -> Result<Vec<f64>, String> {
    data_row_channels(
        v,
        choice,
        time,
        row,
        col,
        len,
        0,
        choice.shape.get(3).copied().unwrap_or(1),
    )
}
fn data_row_channels(
    v: &Variable<'_>,
    choice: &SubsetVariable,
    time: usize,
    row: usize,
    col: usize,
    len: usize,
    channel_start: usize,
    channel_count: usize,
) -> Result<Vec<f64>, String> {
    let (start, count) = if choice.shape.len() == 4 {
        (
            vec![time, row, col, channel_start],
            vec![1, 1, len, channel_count],
        )
    } else if choice.shape.len() == 3 {
        (vec![time, row, col], vec![1, 1, len])
    } else {
        (vec![row, col], vec![1, len])
    };
    physical_values(v, (start, count))
}
fn same_choice(file: &netcdf::File, choice: &SubsetVariable) -> Result<SubsetVariable, String> {
    let v = file
        .variable(&choice.path)
        .ok_or_else(|| format!("{} is missing", choice.path))?;
    let shape = v.dimensions().iter().map(|d| d.len()).collect::<Vec<_>>();
    if shape.len() != choice.shape.len() || shape.iter().any(|&n| n == 0) {
        return Err(format!("{} has incompatible shape {shape:?}", choice.path));
    }
    let latitude = file
        .variable(&choice.latitude)
        .ok_or("Latitude coordinate missing")?;
    let longitude = file
        .variable(&choice.longitude)
        .ok_or("Longitude coordinate missing")?;
    let lat = latitude
        .dimensions()
        .iter()
        .map(|d| d.len())
        .collect::<Vec<_>>();
    let lon = longitude
        .dimensions()
        .iter()
        .map(|d| d.len())
        .collect::<Vec<_>>();
    if coordinate_layout(&shape, &lat, &lon) != Some(choice.regular_grid) {
        return Err(format!(
            "Coordinates for {} have incompatible shape",
            choice.path
        ));
    }
    let mut adjusted = choice.clone();
    adjusted.shape = shape;
    Ok(adjusted)
}
/// Low cost combined map preview; each product contributes once per sampled map cell.
pub fn preview_subset_coverage(
    products: &[PathBuf],
    choice: &SubsetVariable,
    max_points: usize,
) -> Result<CoveragePreview, String> {
    preview_subset_coverage_with_filter(products, choice, max_points, ScanFilter::Both)
}
/// Combined map coverage with an additional forward/backward scan filter.
pub fn preview_subset_coverage_with_filter(
    products: &[PathBuf],
    choice: &SubsetVariable,
    max_points: usize,
    scan_filter: ScanFilter,
) -> Result<CoveragePreview, String> {
    let (width, height) = (360, 180);
    let mut counts = vec![0_u16; width * height];
    let mut sampled_points = 0;
    for product in products {
        let file = netcdf::open(product).map_err(err)?;
        let choice = same_choice(&file, choice)?;
        let (rows, cols) = spatial_shape(&choice);
        let per_product = (max_points / products.len().max(1)).max(1);
        let stride = ((rows.saturating_mul(cols) / per_product).max(1) as f64)
            .sqrt()
            .ceil() as usize;
        let mut seen = vec![false; width * height];
        for row in (0..rows).step_by(stride.max(1)) {
            for chunk in (0..cols).step_by(4096) {
                let len = (cols - chunk).min(4096);
                let (lats, lons) = row_coords(&file, &choice, row, chunk, len)?;
                let allowed =
                    scan_row_allowed(&file, choice.scan.as_ref(), scan_filter, 0, row, chunk, len)?;
                for local in (0..len).step_by(stride.max(1)) {
                    if allowed.as_ref().is_some_and(|allowed| !allowed[local]) {
                        continue;
                    }
                    let lat = lats[local];
                    let lon = lons[local];
                    if !lat.is_finite() || !lon.is_finite() || !(-90.0..=90.0).contains(&lat) {
                        continue;
                    }
                    let x = (((lon + 180.0).rem_euclid(360.0)).floor() as usize).min(width - 1);
                    let y = ((90.0 - lat).floor().clamp(0.0, 179.0)) as usize;
                    seen[y * width + x] = true;
                    sampled_points += 1;
                }
            }
        }
        for (count, hit) in counts.iter_mut().zip(seen) {
            if hit {
                *count = count.saturating_add(1);
            }
        }
    }
    Ok(CoveragePreview {
        width,
        height,
        counts,
        products: products.len(),
        sampled_points,
    })
}
#[cfg(test)]
fn parse_origin_seconds(origin: &str) -> Option<f64> {
    crate::cf::time::CfTimeAxis::parse(&format!("seconds since {origin}"), "proleptic_gregorian")
        .ok()?
        .epoch_seconds(0.0)
        .ok()
}
fn time_window(
    file: &netcdf::File,
    choice: &SubsetVariable,
    from: &str,
    through: &str,
) -> Result<(usize, usize), String> {
    if choice.shape.len() == 2 {
        return Ok((0, 1));
    }
    let len = choice.shape[0];
    if len == 1 && choice.time.is_none() {
        return Ok((0, 1));
    }
    if from.trim().is_empty() && through.trim().is_empty() {
        return Ok((0, len));
    }
    let path = choice
        .time
        .as_ref()
        .ok_or("Time range requested, but no matching time coordinate was found")?;
    let v = file.variable(path).ok_or("Time coordinate missing")?;
    let axis = crate::cf::time::CfTimeAxis::parse(
        &attr_string(&v, "units"),
        &attr_string(&v, "calendar"),
    )?;
    let from_time = if from.trim().is_empty() {
        f64::NEG_INFINITY
    } else {
        axis.date_limit(from)?
    };
    let through_time = if through.trim().is_empty() {
        f64::INFINITY
    } else {
        axis.date_limit(through)? + 86400.0
    };
    if from_time >= through_time {
        return Err("Start date must not follow end date".into());
    }
    let mut first = None;
    let mut last = 0;
    for start in (0..len).step_by(4096) {
        let count = (len - start).min(4096);
        let times = physical_values(&v, (vec![start], vec![count]))?;
        for (offset, time) in times.into_iter().enumerate() {
            let i = start + offset;
            if !time.is_finite() {
                return Err("CF time coordinate contains missing values".into());
            }
            let time = axis.epoch_seconds(time)?;
            if time >= from_time && time < through_time {
                first.get_or_insert(i);
                last = i + 1;
            }
        }
    }
    first
        .map(|i| (i, last))
        .ok_or_else(|| "No time samples in requested date range".into())
}
struct ColumnRun {
    source: usize,
    output: usize,
    count: usize,
}
struct SpatialWindow {
    row_start: usize,
    row_end: usize,
    columns: Vec<ColumnRun>,
    width: usize,
}
fn spatial_window(
    file: &netcdf::File,
    choice: &SubsetVariable,
    bounds: SubsetBounds,
) -> Result<Option<SpatialWindow>, String> {
    let (rows, cols) = spatial_shape(choice);
    let mut r0 = rows;
    let mut r1 = 0;
    let mut c0 = cols;
    let mut c1 = 0;
    let mut selected_columns = vec![false; cols];
    for row in 0..rows {
        for col in (0..cols).step_by(4096) {
            let len = (cols - col).min(4096);
            let (lats, lons) = row_coords(file, choice, row, col, len)?;
            for i in 0..len {
                if bounds.contains(lats[i], lons[i]) {
                    r0 = r0.min(row);
                    r1 = r1.max(row + 1);
                    c0 = c0.min(col + i);
                    c1 = c1.max(col + i + 1);
                    selected_columns[col + i] = true;
                }
            }
        }
    }
    if r0 >= r1 || c0 >= c1 {
        return Ok(None);
    }
    let ordered = if choice.regular_grid {
        let longitude = physical_values(
            &file
                .variable(&choice.longitude)
                .ok_or("Longitude variable missing")?,
            ..,
        )?;
        let mut columns = (0..cols)
            .filter(|&index| selected_columns[index])
            .collect::<Vec<_>>();
        columns.sort_by(|&left, &right| {
            bounds
                .offset(longitude[left])
                .total_cmp(&bounds.offset(longitude[right]))
        });
        columns
    } else {
        (c0..c1).collect()
    };
    let width = ordered.len();
    let mut runs: Vec<ColumnRun> = Vec::new();
    for (output, source) in ordered.into_iter().enumerate() {
        if let Some(last) = runs.last_mut() {
            if last.source + last.count == source && last.output + last.count == output {
                last.count += 1;
                continue;
            }
        }
        runs.push(ColumnRun {
            source,
            output,
            count: 1,
        });
    }
    Ok(Some(SpatialWindow {
        row_start: r0,
        row_end: r1,
        columns: runs,
        width,
    }))
}
/// Exported numeric variables are doubles in physical space. Packing and
/// range attributes must describe that representation, never the source type.
fn is_placeholder_standard_name(value: &str) -> bool {
    let value = value.trim();
    value.is_empty() || value.eq_ignore_ascii_case("unknown")
}

fn attribute_has_placeholder_standard_name(value: &Attr) -> bool {
    match value {
        Attr::Str(value) => is_placeholder_standard_name(value),
        Attr::Strs(values) => values.len() == 1 && is_placeholder_standard_name(&values[0]),
        _ => false,
    }
}

fn copy_attrs(
    source: &Variable<'_>,
    target: &mut netcdf::VariableMut<'_>,
    skip: &[&str],
) -> Result<(), String> {
    let numeric = crate::numeric::NumericMetadata::read(|name| numeric_attribute(source, name))?;
    for attr in source.attributes() {
        let name = attr.name();
        if name == "standard_name"
            && attr
                .value()
                .is_ok_and(|value| attribute_has_placeholder_standard_name(&value))
        {
            continue;
        }
        if skip.contains(&name)
            || matches!(
                name,
                "_FillValue"
                    | "missing_value"
                    | "scale_factor"
                    | "add_offset"
                    | "valid_range"
                    | "valid_min"
                    | "valid_max"
                    | "actual_range"
                    | "_Unsigned"
                    | "_ChunkSizes"
                    | "_DeflateLevel"
                    | "_Shuffle"
                    | "_Endianness"
                    | "_Fletcher32"
                    | "_Storage"
                    | "_NoFill"
            )
        {
            continue;
        }
        if name == "flag_masks" {
            return Err(format!(
                "{} uses bit-mask flags, which require an integer-preserving export",
                source.name()
            ));
        }
        if name == "flag_values" {
            target
                .put_attribute(name, numeric_attribute(source, name))
                .map_err(err)?;
        } else {
            target
                .put_attribute(name, attr.value().map_err(err)?)
                .map_err(err)?;
        }
    }
    if !skip.contains(&"valid_range") {
        let (low, high) = numeric.physical_limits();
        match (low, high) {
            (Some(low), Some(high)) => {
                target
                    .put_attribute("valid_range", vec![low, high])
                    .map_err(err)?;
            }
            (Some(low), None) => {
                target.put_attribute("valid_min", low).map_err(err)?;
            }
            (None, Some(high)) => {
                target.put_attribute("valid_max", high).map_err(err)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn ensure_coordinate_metadata(
    target: &mut netcdf::VariableMut<'_>,
    role: crate::CoordinateRole,
) -> Result<(), String> {
    let (standard_name, units) = match role {
        crate::CoordinateRole::Latitude => ("latitude", "degrees_north"),
        crate::CoordinateRole::Longitude => ("longitude", "degrees_east"),
    };
    if attr_string(target, "standard_name").trim().is_empty() {
        target
            .put_attribute("standard_name", standard_name)
            .map_err(err)?;
    }
    if attr_string(target, "units").trim().is_empty() {
        target.put_attribute("units", units).map_err(err)?;
    }
    Ok(())
}
fn ensure_long_name(target: &mut netcdf::VariableMut<'_>, long_name: &str) -> Result<(), String> {
    if attr_string(target, "long_name").trim().is_empty() {
        target.put_attribute("long_name", long_name).map_err(err)?;
    }
    Ok(())
}
fn ensure_units(target: &mut netcdf::VariableMut<'_>, units: &str) -> Result<(), String> {
    if attr_string(target, "units").trim().is_empty() {
        target.put_attribute("units", units).map_err(err)?;
    }
    Ok(())
}
fn ensure_time_coordinate_metadata(target: &mut netcdf::VariableMut<'_>) -> Result<(), String> {
    if attr_string(target, "standard_name").trim().is_empty() {
        target.put_attribute("standard_name", "time").map_err(err)?;
    }
    if target.attribute("units_metadata").is_none() {
        let calendar = attr_string(target, "calendar").trim().to_ascii_lowercase();
        if matches!(
            calendar.as_str(),
            "" | "standard" | "gregorian" | "proleptic_gregorian" | "julian"
        ) {
            target
                .put_attribute("units_metadata", "leap_seconds: unknown")
                .map_err(err)?;
        }
    }
    Ok(())
}
fn netcdf_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
/// Write a new NetCDF-4 file using a temporary sibling, leaving existing files untouched.
pub fn export_subset(request: &SubsetRequest) -> Result<String, String> {
    export_subset_with_limits(request, MosaicLimits::default())
}

/// Export with explicit gridded-mosaic memory ceilings.
pub fn export_subset_with_limits(
    request: &SubsetRequest,
    limits: MosaicLimits,
) -> Result<String, String> {
    export_subset_with_options(request, limits, None)
}

/// Export with explicit mosaic limits and an optional spectral-channel window.
pub fn export_subset_with_options(
    request: &SubsetRequest,
    limits: MosaicLimits,
    channels: Option<MosaicChannelRange>,
) -> Result<String, String> {
    if !request.bounds.valid() {
        return Err("Invalid geographic bounds".into());
    }
    if request.products.is_empty() || request.variables.is_empty() {
        return Err("Select products and variables".into());
    }
    if request.output.exists() {
        return Err("Output file already exists".into());
    }
    let requested_variables = request.variables.clone();
    let expanded = dependencies::expand(request)?;
    let request = &expanded;
    let staged_output = StagedOutput::new(&request.output, "subset", "nc").map_err(err)?;
    let result = (|| {
        let mut out = netcdf::create(staged_output.path()).map_err(err)?;
        out.add_attribute("Conventions", crate::cf::TARGET_VERSION)
            .map_err(err)?;
        out.add_attribute("title", "H5Jive subset export")
            .map_err(err)?;
        out.add_attribute("geospatial_lat_min", request.bounds.south)
            .map_err(err)?;
        out.add_attribute("geospatial_lat_max", request.bounds.north)
            .map_err(err)?;
        out.add_attribute("geospatial_lon_min", request.bounds.west)
            .map_err(err)?;
        out.add_attribute("geospatial_lon_max", request.bounds.east)
            .map_err(err)?;
        let mut used = 0;
        match request.mode {
            SubsetMode::Native => {
                for (i, path) in request.products.iter().enumerate() {
                    let source = netcdf::open(path).map_err(err)?;
                    for attr in source.attributes() {
                        let key = format!("source_{i:04}_{}", attr.name());
                        if let Ok(value) = attr.value() {
                            let _ = out.add_attribute(&key, value);
                        }
                    }
                    if write_native_product(
                        &mut out,
                        &source,
                        path,
                        &request.variables,
                        &request.geolocation_rules,
                        request.scan_filter,
                        request.bounds,
                        &request.from_date,
                        &request.through_date,
                        i,
                    )? {
                        let source_file = display_path(path);
                        out.add_attribute(
                            &format!("product_{i:04}/source_file"),
                            source_file.as_str(),
                        )
                        .map_err(err)?;
                        used += 1;
                    }
                }
            }
            SubsetMode::TimeSeries => {
                used = write_time_series(&mut out, request)?;
            }
            SubsetMode::Mosaic => {
                used = write_mosaic(
                    &mut out,
                    &request.products,
                    &request.variables,
                    request.bounds,
                    &request.from_date,
                    &request.through_date,
                    request.resolution,
                    request.mosaic_method,
                    request.mosaic_sampling,
                    limits,
                    channels,
                    request.scan_filter,
                )?
            }
        }
        if used == 0 {
            return Err("No selected product has values inside the bounds and time range".into());
        }
        provenance::write(
            &mut out,
            request,
            &requested_variables,
            limits,
            channels,
            used,
        )?;
        let excluded = out
            .attribute("H5Jive_mosaic_excluded_invalid_footprints")
            .map(|a| a.value())
            .transpose()
            .map_err(err)?;
        let diagnostics = match excluded {
            Some(Attr::Ulonglong(n)) if n > 0 => {
                format!("; excluded {n} invalid footprints (details recorded in output metadata)")
            }
            _ => String::new(),
        };
        out.close().map_err(err)?;
        dependencies::validate(staged_output.path())?;
        staged_output.publish_new(&request.output).map_err(err)?;
        Ok(format!(
            "Exported {used} products to {}{diagnostics}",
            display_path(&request.output)
        ))
    })();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    static NEXT_DIRECTORY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    fn directory() -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = NEXT_DIRECTORY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "h5jive-subset-test-{}-{stamp}-{id}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }
    fn swath(path: &Path, rows: usize, start_lat: f64, value: f64) {
        let mut file = netcdf::create(path).unwrap();
        file.add_dimension("row", rows).unwrap();
        file.add_dimension("column", 2).unwrap();
        let lats = (0..rows)
            .flat_map(|r| [start_lat + r as f64; 2])
            .collect::<Vec<_>>();
        let lons = (0..rows).flat_map(|_| [0.0, 1.0]).collect::<Vec<_>>();
        file.add_variable::<f64>("latitude", &["row", "column"])
            .unwrap()
            .put_values(&lats, ..)
            .unwrap();
        file.add_variable::<f64>("longitude", &["row", "column"])
            .unwrap()
            .put_values(&lons, ..)
            .unwrap();
        file.variable_mut("latitude")
            .unwrap()
            .put_attribute("units", "degrees_north")
            .unwrap();
        file.variable_mut("longitude")
            .unwrap()
            .put_attribute("units", "degrees_east")
            .unwrap();
        let mut u = file.add_variable::<f32>("u10", &["row", "column"]).unwrap();
        u.put_attribute("units", "m s-1").unwrap();
        u.put_values(&vec![value as f32; rows * 2], ..).unwrap();
        file.close().unwrap();
    }
    fn series_grid(path: &Path, times: Option<&[f64]>, value: f32) {
        let mut file = netcdf::create(path).unwrap();
        file.add_dimension("lat", 2).unwrap();
        file.add_dimension("lon", 2).unwrap();
        file.add_variable::<f64>("lat", &["lat"])
            .unwrap()
            .put_values(&[50.0, 51.0], ..)
            .unwrap();
        file.add_variable::<f64>("lon", &["lon"])
            .unwrap()
            .put_values(&[0.0, 1.0], ..)
            .unwrap();
        if let Some(times) = times {
            file.add_dimension("time", times.len()).unwrap();
            let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
            time.put_attribute("units", "hours since 2024-01-01 00:00:00")
                .unwrap();
            time.put_values(times, ..).unwrap();
            file.add_variable::<f32>("u10", &["time", "lat", "lon"])
                .unwrap()
                .put_values(&vec![value; times.len() * 4], ..)
                .unwrap();
        } else {
            file.add_variable::<f32>("u10", &["lat", "lon"])
                .unwrap()
                .put_values(&vec![value; 4], ..)
                .unwrap();
        }
        file.close().unwrap();
    }
    fn footprint_grid(path: &Path, with_bounds: bool) {
        let mut file = netcdf::create(path).unwrap();
        if with_bounds {
            file.add_dimension("row", 2).unwrap();
            file.add_dimension("column", 2).unwrap();
            for (name, units, values) in [
                ("latitude", "degrees_north", [50.0, 50.0, 52.0, 52.0]),
                ("longitude", "degrees_east", [10.0, 12.0, 10.0, 12.0]),
            ] {
                let mut coordinate = file.add_variable::<f64>(name, &["row", "column"]).unwrap();
                coordinate.put_attribute("units", units).unwrap();
                coordinate.put_values(&values, ..).unwrap();
            }
            file.add_dimension("nv4", 4).unwrap();
            for (name, values) in [
                (
                    "latitude_bounds",
                    [
                        49.0, 49.0, 51.0, 51.0, 49.0, 49.0, 51.0, 51.0, 51.0, 51.0, 53.0, 53.0,
                        51.0, 51.0, 53.0, 53.0,
                    ],
                ),
                (
                    "longitude_bounds",
                    [
                        9.0, 11.0, 11.0, 9.0, 11.0, 13.0, 13.0, 11.0, 9.0, 11.0, 11.0, 9.0, 11.0,
                        13.0, 13.0, 11.0,
                    ],
                ),
            ] {
                file.add_variable::<f64>(name, &["row", "column", "nv4"])
                    .unwrap()
                    .put_values(&values, ..)
                    .unwrap();
            }
            file.add_variable::<f32>("u10", &["row", "column"])
                .unwrap()
                .put_values(&[1.0, 2.0, 3.0, 4.0], ..)
                .unwrap();
        } else {
            for (name, units, values) in [
                ("latitude", "degrees_north", [50.0, 52.0]),
                ("longitude", "degrees_east", [10.0, 12.0]),
            ] {
                file.add_dimension(name, 2).unwrap();
                let mut coordinate = file.add_variable::<f64>(name, &[name]).unwrap();
                coordinate.put_attribute("units", units).unwrap();
                coordinate.put_values(&values, ..).unwrap();
            }
            file.add_variable::<f32>("u10", &["latitude", "longitude"])
                .unwrap()
                .put_values(&[1.0, 2.0, 3.0, 4.0], ..)
                .unwrap();
        }
        file.close().unwrap();
    }

    #[test]
    fn configured_time_coordinate_can_differ_from_dimension_name() {
        let dir = directory();
        let input = dir.join("custom_time.nc");
        let output = dir.join("custom_time_series.nc");
        let mut file = netcdf::create(&input).unwrap();
        for (name, values) in [("lat", vec![50.0, 51.0]), ("lon", vec![0.0, 1.0])] {
            file.add_dimension(name, 2).unwrap();
            file.add_variable::<f64>(name, &[name])
                .unwrap()
                .put_values(&values, ..)
                .unwrap();
        }
        file.add_dimension("sample", 2).unwrap();
        let mut time = file
            .add_variable::<f64>("observation_time", &["sample"])
            .unwrap();
        time.put_attribute("units", "hours since 2024-01-01 00:00:00")
            .unwrap();
        time.put_values(&[0.0, 24.0], ..).unwrap();
        file.add_variable::<f32>("u10", &["sample", "lat", "lon"])
            .unwrap()
            .put_values(&vec![1.0; 8], ..)
            .unwrap();
        file.close().unwrap();

        assert!(inspect_subset_product(&input)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path == "u10")
            .unwrap()
            .time
            .is_none());
        let rule = GeolocationRule {
            file_glob: "custom_time.nc".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            observation_group: String::new(),
            coordinate_group: String::new(),
            latitude: "lat".into(),
            longitude: "lon".into(),
            latitude_bounds: String::new(),
            longitude_bounds: String::new(),
            time_coordinate: "observation_time".into(),
            scan_direction: None,
            ..Default::default()
        };
        let choice = inspect_subset_product_with_rules(&input, &[rule.clone()])
            .unwrap()
            .into_iter()
            .find(|choice| choice.path == "u10")
            .unwrap();
        assert_eq!(choice.time.as_deref(), Some("observation_time"));
        let mut request = request(vec![input], output.clone(), SubsetMode::TimeSeries);
        request.variables = vec![choice];
        request.geolocation_rules = vec![rule];
        export_subset(&request).unwrap();
        let file = netcdf::open(output).unwrap();
        assert_eq!(
            file.variable("u10").unwrap().dimensions()[0].name(),
            "sample"
        );
        assert_eq!(file.variable("sample").unwrap().len(), 2);
    }

    #[test]
    fn combined_time_series_sorts_products_and_reuses_cf_time() {
        let dir = directory();
        let later = dir.join("later.nc");
        let earlier = dir.join("earlier.nc");
        let output = dir.join("series.nc");
        series_grid(&later, Some(&[48.0, 72.0]), 2.0);
        series_grid(&earlier, Some(&[0.0, 1.0]), 1.0);
        let mut earlier_file = netcdf::append(&earlier).unwrap();
        earlier_file
            .variable_mut("time")
            .unwrap()
            .put_attribute("units", "days since 2024-01-01 00:00:00")
            .unwrap();
        earlier_file.close().unwrap();
        let mut request = request(
            vec![later.clone(), earlier.clone()],
            output.clone(),
            SubsetMode::TimeSeries,
        );
        request.series_group = "winds".into();
        export_subset(&request).unwrap();
        let file = netcdf::open(output).unwrap();
        let time = file.variable("winds/time").unwrap();
        let values = time.get_values::<f64, _>(..).unwrap();
        assert_eq!(values.len(), 4);
        assert_eq!(values[1] - values[0], 86400.0);
        assert_eq!(values[3] - values[2], 86400.0);
        assert_eq!(
            file.variable("winds/u10")
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap(),
            [vec![1.0; 8], vec![2.0; 8]].concat()
        );
        assert_eq!(
            file.variable("winds/source_product")
                .unwrap()
                .get_values::<i32, _>(..)
                .unwrap(),
            vec![1, 1, 0, 0]
        );
        drop(file);
        request.products = vec![later.clone(), later.clone()];
        request.output = dir.join("overlap.nc");
        assert!(export_subset(&request).unwrap_err().contains("overlap"));
        assert!(!request.output.exists());
        let mut earlier_file = netcdf::append(&earlier).unwrap();
        earlier_file
            .variable_mut("u10")
            .unwrap()
            .put_attribute("units", "K")
            .unwrap();
        earlier_file.close().unwrap();
        request.products = vec![later, earlier];
        request.output = dir.join("units.nc");
        assert!(export_subset(&request)
            .unwrap_err()
            .contains("different units"));
        assert!(!request.output.exists());
    }

    #[test]
    fn combined_series_without_time_uses_named_index_and_rejects_mismatched_grid() {
        let dir = directory();
        let a = dir.join("a.nc");
        let b = dir.join("b.nc");
        let output = dir.join("indexed.nc");
        series_grid(&a, None, 1.0);
        series_grid(&b, None, 2.0);
        let mut request = request(vec![a, b.clone()], output.clone(), SubsetMode::TimeSeries);
        request.series_dimension = "scene".into();
        export_subset(&request).unwrap();
        let file = netcdf::open(output).unwrap();
        assert_eq!(
            file.variable("u10")
                .unwrap()
                .dimensions()
                .iter()
                .map(|d| d.name())
                .collect::<Vec<_>>(),
            vec!["scene", "row", "column"]
        );
        assert_eq!(
            file.variable("scene")
                .unwrap()
                .get_values::<i64, _>(..)
                .unwrap(),
            vec![0, 1]
        );
        drop(file);
        let mut changed = netcdf::append(&b).unwrap();
        changed
            .variable_mut("lon")
            .unwrap()
            .put_value(2.0, [1])
            .unwrap();
        changed.close().unwrap();
        request.output = dir.join("invalid.nc");
        assert!(export_subset(&request)
            .unwrap_err()
            .contains("different cropped latitude/longitude grid"));
        assert!(!request.output.exists());
    }

    #[test]
    fn combined_era5_series_keeps_source_time_dimension_name() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc");
        let output = directory().join("era5_series.nc");
        let mut request = request(vec![input], output.clone(), SubsetMode::TimeSeries);
        request.bounds = SubsetBounds {
            west: 114.0,
            south: 21.0,
            east: 116.0,
            north: 24.0,
        };
        request.from_date = "2026-04-02".into();
        request.through_date = "2026-04-02".into();
        export_subset(&request).unwrap();
        let file = netcdf::open(output).unwrap();
        assert_eq!(
            file.variable("u10").unwrap().dimensions()[0].name(),
            "valid_time"
        );
        assert_eq!(file.variable("valid_time").unwrap().len(), 24);
    }
    fn request(paths: Vec<PathBuf>, output: PathBuf, mode: SubsetMode) -> SubsetRequest {
        let choices = inspect_subset_product(&paths[0]).unwrap();
        SubsetRequest {
            products: paths,
            variables: vec![choices.into_iter().find(|v| v.path == "u10").unwrap()],
            bounds: SubsetBounds {
                west: -0.5,
                south: 50.0,
                east: 1.5,
                north: 53.0,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode,
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            series_group: String::new(),
            series_dimension: "product".into(),
            resolution: 1.0,
            output,
            geolocation_rules: Vec::new(),
        }
    }
    fn footprint_request(
        input: &Path,
        variable: SubsetVariable,
        output: PathBuf,
        sampling: MosaicSampling,
    ) -> SubsetRequest {
        let mut request = request(vec![input.to_path_buf()], output, SubsetMode::Mosaic);
        request.variables = vec![variable];
        request.bounds = SubsetBounds {
            west: 9.0,
            south: 49.0,
            east: 13.0,
            north: 53.0,
        };
        request.from_date = String::new();
        request.through_date = String::new();
        request.resolution = 0.5;
        request.mosaic_sampling = sampling;
        request
    }
    fn populated_cells(request: &SubsetRequest) -> usize {
        export_subset(request).unwrap();
        let file = netcdf::open(&request.output).unwrap();
        file.variable("u10_count")
            .unwrap()
            .get_values::<u32, _>(..)
            .unwrap()
            .into_iter()
            .filter(|&count| count > 0)
            .count()
    }
    #[test]
    fn combined_series_normalizes_different_packing_to_physical_values() {
        for regular in [true, false] {
            let dir = directory();
            let a = dir.join("a.nc");
            let b = dir.join("b.nc");
            if regular {
                series_grid(&a, Some(&[0.0]), 10.0);
                series_grid(&b, Some(&[24.0]), 100.0);
            } else {
                swath(&a, 2, 50.0, 10.0);
                swath(&b, 2, 50.0, 100.0);
            }
            for (path, scale) in [(&a, 0.1), (&b, 0.01)] {
                let mut file = netcdf::append(path).unwrap();
                file.variable_mut("u10")
                    .unwrap()
                    .put_attribute("scale_factor", scale)
                    .unwrap();
                file.close().unwrap();
            }
            for (case, scale, offset, expected) in [
                ("scale", 0.01, 0.0, 1.0),
                ("offset", 0.1, 1.0, 11.0),
                ("matching", 0.1, 0.0, 10.0),
            ] {
                let mut file = netcdf::append(&b).unwrap();
                let mut variable = file.variable_mut("u10").unwrap();
                variable.put_attribute("scale_factor", scale).unwrap();
                variable.put_attribute("add_offset", offset).unwrap();
                file.close().unwrap();
                let request = request(
                    vec![a.clone(), b.clone()],
                    dir.join(format!("{case}.nc")),
                    SubsetMode::TimeSeries,
                );
                export_subset(&request).unwrap();
                let file = netcdf::open(&request.output).unwrap();
                let variable = file.variable("u10").unwrap();
                assert!(variable.attribute("scale_factor").is_none());
                assert!(variable.attribute("add_offset").is_none());
                assert_eq!(
                    variable.get_values::<f64, _>(..).unwrap(),
                    [vec![1.0; 4], vec![expected; 4]].concat()
                );
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn moving_coordinates_are_rejected_without_publishing_mislocated_samples() {
        let dir = directory();
        let input = dir.join("moving.nc");
        {
            let mut file = netcdf::create(&input).unwrap();
            for (name, len) in [("time", 2), ("row", 1), ("column", 1)] {
                file.add_dimension(name, len).unwrap();
            }
            let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
            time.put_attribute("units", "hours since 2024-01-01")
                .unwrap();
            time.put_values(&[0.0, 24.0], ..).unwrap();
            for (name, units, values) in [
                ("latitude", "degrees_north", [51.0, 0.0]),
                ("longitude", "degrees_east", [0.0, 50.0]),
            ] {
                let mut coordinate = file
                    .add_variable::<f64>(name, &["time", "row", "column"])
                    .unwrap();
                coordinate.put_attribute("units", units).unwrap();
                coordinate.put_values(&values, ..).unwrap();
            }
            let mut variable = file
                .add_variable::<f64>("u10", &["time", "row", "column"])
                .unwrap();
            variable
                .put_attribute("coordinates", "latitude longitude")
                .unwrap();
            variable.put_values(&[10.0, 20.0], ..).unwrap();
            file.close().unwrap();
        }
        for mode in [
            SubsetMode::Native,
            SubsetMode::TimeSeries,
            SubsetMode::Mosaic,
        ] {
            let request = request(vec![input.clone()], dir.join(format!("{mode:?}.nc")), mode);
            let error = export_subset(&request).unwrap_err();
            assert!(error.contains("coordinates"), "{mode:?}: {error}");
            assert!(!request.output.exists());
        }
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "Staged output must be cleaned up"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn native_keeps_different_swath_shapes_and_coordinates() {
        let dir = directory();
        let a = dir.join("a.nc");
        let b = dir.join("b.nc");
        let output = dir.join("native.nc");
        swath(&a, 2, 50.0, 2.0);
        swath(&b, 3, 51.0, 6.0);
        let request = request(vec![a, b], output.clone(), SubsetMode::Native);
        let preview =
            preview_subset_coverage(&request.products, &request.variables[0], 1000).unwrap();
        assert_eq!(preview.products, 2);
        assert!(preview.counts.iter().any(|&n| n == 2));
        export_subset(&request).unwrap();
        let file = netcdf::open(&output).unwrap();
        let first = file.variable("product_0000/u10").unwrap();
        let second = file.variable("product_0001/u10").unwrap();
        assert_eq!(
            first
                .dimensions()
                .iter()
                .map(|d| d.len())
                .collect::<Vec<_>>(),
            vec![2, 2]
        );
        assert_eq!(
            second
                .dimensions()
                .iter()
                .map(|d| d.len())
                .collect::<Vec<_>>(),
            vec![3, 2]
        );
        assert_eq!(second.get_values::<f64, _>(..).unwrap(), vec![6.0; 6]);
        assert_eq!(
            first.attribute_value("units").unwrap().unwrap(),
            Attr::Str("m s-1".into())
        );
        assert!(file
            .group("product_0001")
            .unwrap()
            .unwrap()
            .attribute("source_file")
            .is_some());
        assert_eq!(
            file.variable("product_0001/latitude")
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap(),
            vec![51.0, 51.0, 52.0, 52.0, 53.0, 53.0]
        );
        assert!(export_subset(&request).is_err());
    }
    #[test]
    fn mosaic_averages_overlap_and_counts_samples() {
        let dir = directory();
        let a = dir.join("a.nc");
        let b = dir.join("b.nc");
        let output = dir.join("mosaic.nc");
        swath(&a, 2, 50.0, 2.0);
        swath(&b, 2, 51.0, 6.0);
        let request = request(vec![a, b], output.clone(), SubsetMode::Mosaic);
        export_subset(&request).unwrap();
        let file = netcdf::open(output).unwrap();
        let means = file
            .variable("u10")
            .unwrap()
            .get_values::<f64, _>(..)
            .unwrap();
        let counts = file
            .variable("u10_count")
            .unwrap()
            .get_values::<u32, _>(..)
            .unwrap();
        assert!(means.iter().any(|&x| x == 4.0));
        assert!(counts.iter().any(|&x| x == 2));
    }
    #[test]
    fn footprint_overlap_is_default_and_uses_explicit_corner_bounds() {
        assert_eq!(MosaicSampling::default(), MosaicSampling::FootprintOverlap);
        let dir = directory();
        let input = dir.join("corners.nc");
        footprint_grid(&input, true);
        let variable = inspect_subset_product(&input)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path == "u10")
            .unwrap();
        assert!(variable.latitude_bounds.is_some());
        assert!(variable.longitude_bounds.is_some());
        let centers = footprint_request(
            &input,
            variable.clone(),
            dir.join("centers.nc"),
            MosaicSampling::Center,
        );
        let overlap = footprint_request(
            &input,
            variable,
            dir.join("overlap.nc"),
            MosaicSampling::FootprintOverlap,
        );
        let center_cells = populated_cells(&centers);
        let overlap_cells = populated_cells(&overlap);
        assert!(center_cells > 0);
        assert!(
            overlap_cells > center_cells,
            "footprint overlap should fill more cells ({overlap_cells}) than centers ({center_cells})"
        );
    }
    #[test]
    fn footprint_overlap_uses_deduced_regular_grid_bounds() {
        let dir = directory();
        let input = dir.join("deduced.nc");
        footprint_grid(&input, false);
        let rule = GeolocationRule {
            file_glob: "deduced.nc".into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            deduce_bounds: true,
            ..Default::default()
        };
        let variable = inspect_subset_product_with_rules(&input, std::slice::from_ref(&rule))
            .unwrap()
            .into_iter()
            .find(|choice| choice.path == "u10")
            .unwrap();
        assert!(variable.regular_grid);
        assert!(variable.deduce_bounds);
        let centers = footprint_request(
            &input,
            variable.clone(),
            dir.join("deduced_centers.nc"),
            MosaicSampling::Center,
        );
        let overlap = footprint_request(
            &input,
            variable,
            dir.join("deduced_overlap.nc"),
            MosaicSampling::FootprintOverlap,
        );
        let center_cells = populated_cells(&centers);
        let overlap_cells = populated_cells(&overlap);
        assert!(center_cells > 0);
        assert!(
            overlap_cells > center_cells,
            "deduced footprints should fill more cells ({overlap_cells}) than centers ({center_cells})"
        );
    }
    #[test]
    fn mosaic_limits_are_configurable() {
        let dir = directory();
        let input = dir.join("input.nc");
        swath(&input, 2, 50.0, 2.0);
        let request = request(vec![input], dir.join("limited.nc"), SubsetMode::Mosaic);
        let cells_error = export_subset_with_limits(
            &request,
            MosaicLimits {
                max_cells: 1,
                max_values: 100,
            },
        )
        .unwrap_err();
        assert!(cells_error.contains("mosaic_max_cells"), "{cells_error}");
        let values_error = export_subset_with_limits(
            &request,
            MosaicLimits {
                max_cells: 100,
                max_values: 1,
            },
        )
        .unwrap_err();
        assert!(values_error.contains("mosaic_max_values"), "{values_error}");
        assert!(!request.output.exists());
    }
    #[test]
    fn mosaic_methods_choose_expected_overlapping_values() {
        let dir = directory();
        let old = dir.join("old.nc");
        let new = dir.join("new.nc");
        swath(&old, 2, 50.0, 2.0);
        swath(&new, 2, 50.0, 6.0);
        for (method, expected) in [
            (MosaicMethod::Mean, 4.0),
            (MosaicMethod::Newest, 6.0),
            (MosaicMethod::Oldest, 2.0),
            (MosaicMethod::Minimum, 2.0),
            (MosaicMethod::Maximum, 6.0),
        ] {
            let output = dir.join(format!("{}.nc", method.label()));
            let mut request = request(
                vec![old.clone(), new.clone()],
                output.clone(),
                SubsetMode::Mosaic,
            );
            request.mosaic_method = method;
            export_subset(&request).unwrap();
            let file = netcdf::open(output).unwrap();
            let values = file
                .variable("u10")
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap();
            let counts = file
                .variable("u10_count")
                .unwrap()
                .get_values::<u32, _>(..)
                .unwrap();
            assert_eq!(values[0], expected, "{method:?}");
            assert_eq!(counts[0], 2, "{method:?}");
            assert_eq!(
                file.attribute("mosaic_method").unwrap().value().unwrap(),
                Attr::Str(method.label().into())
            );
        }
    }
    #[test]
    fn temporal_mosaic_uses_cf_time_values_instead_of_array_order() {
        let dir = directory();
        let input = dir.join("unsorted_time.nc");
        let mut file = netcdf::create(&input).unwrap();
        for (name, len) in [("time", 2), ("latitude", 2), ("longitude", 2)] {
            file.add_dimension(name, len).unwrap();
        }
        file.add_variable::<f64>("latitude", &["latitude"])
            .unwrap()
            .put_values(&[50.0, 51.0], ..)
            .unwrap();
        file.variable_mut("latitude")
            .unwrap()
            .put_attribute("units", "degrees_north")
            .unwrap();
        file.add_variable::<f64>("longitude", &["longitude"])
            .unwrap()
            .put_values(&[0.0, 1.0], ..)
            .unwrap();
        file.variable_mut("longitude")
            .unwrap()
            .put_attribute("units", "degrees_east")
            .unwrap();
        let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
        time.put_attribute("units", "hours since 2024-01-01 00:00:00")
            .unwrap();
        time.put_values(&[24.0, 0.0], ..).unwrap();
        file.add_variable::<f32>("u10", &["time", "latitude", "longitude"])
            .unwrap()
            .put_values(
                &[6.0; 4].into_iter().chain([2.0; 4]).collect::<Vec<_>>(),
                ..,
            )
            .unwrap();
        file.close().unwrap();
        for (method, expected) in [(MosaicMethod::Newest, 6.0), (MosaicMethod::Oldest, 2.0)] {
            let output = dir.join(format!("{}.nc", method.label()));
            let mut request = request(vec![input.clone()], output.clone(), SubsetMode::Mosaic);
            request.mosaic_method = method;
            export_subset(&request).unwrap();
            let file = netcdf::open(output).unwrap();
            assert_eq!(
                file.variable("u10")
                    .unwrap()
                    .get_value::<f64, _>([0, 0])
                    .unwrap(),
                expected
            );
            assert_eq!(
                file.variable("u10_count")
                    .unwrap()
                    .get_value::<u32, _>([0, 0])
                    .unwrap(),
                2
            );
        }
    }
    #[test]
    fn regular_grid_crops_cf_time() {
        let dir = directory();
        let input = dir.join("grid.nc");
        let output = dir.join("one_week.nc");
        let mut file = netcdf::create(&input).unwrap();
        for (name, len) in [("time", 4), ("lat", 2), ("lon", 2)] {
            file.add_dimension(name, len).unwrap();
        }
        file.add_variable::<f64>("lat", &["lat"])
            .unwrap()
            .put_values(&[50.0, 51.0], ..)
            .unwrap();
        file.add_variable::<f64>("lon", &["lon"])
            .unwrap()
            .put_values(&[0.0, 1.0], ..)
            .unwrap();
        let mut t = file.add_variable::<f64>("time", &["time"]).unwrap();
        t.put_attribute("units", "hours since 2024-01-01 00:00:00")
            .unwrap();
        t.put_values(&[0.0, 24.0, 48.0, 72.0], ..).unwrap();
        file.add_variable::<f32>("u10", &["time", "lat", "lon"])
            .unwrap()
            .put_values(&(0..16).map(|x| x as f32).collect::<Vec<_>>(), ..)
            .unwrap();
        file.close().unwrap();
        let mut request = request(vec![input], output.clone(), SubsetMode::Native);
        request.from_date = "2024-01-02".into();
        request.through_date = "2024-01-03".into();
        export_subset(&request).unwrap();
        let out = netcdf::open(output).unwrap();
        let u = out.variable("product_0000/u10").unwrap();
        assert_eq!(
            u.dimensions().iter().map(|d| d.len()).collect::<Vec<_>>(),
            vec![2, 2, 2]
        );
        assert_eq!(
            u.get_values::<f64, _>(..).unwrap(),
            (4..12).map(|x| x as f64).collect::<Vec<_>>()
        );
    }
    #[test]
    fn regular_grid_wraps_longitude_without_exporting_empty_columns() {
        let dir = directory();
        let input = dir.join("wrapped.nc");
        let output = dir.join("north_sea.nc");
        let mut file = netcdf::create(&input).unwrap();
        file.add_dimension("latitude", 2).unwrap();
        file.add_dimension("longitude", 10).unwrap();
        file.add_variable::<f64>("latitude", &["latitude"])
            .unwrap()
            .put_values(&[55.0, 56.0], ..)
            .unwrap();
        file.variable_mut("latitude")
            .unwrap()
            .put_attribute("units", "degrees_north")
            .unwrap();
        file.add_variable::<f64>("longitude", &["longitude"])
            .unwrap()
            .put_values(
                &[0.0, 1.0, 2.0, 3.0, 4.0, 355.0, 356.0, 357.0, 358.0, 359.0],
                ..,
            )
            .unwrap();
        file.variable_mut("longitude")
            .unwrap()
            .put_attribute("units", "degrees_east")
            .unwrap();
        file.add_variable::<f32>("u10", &["latitude", "longitude"])
            .unwrap()
            .put_values(&(0..20).map(|i| i as f32).collect::<Vec<_>>(), ..)
            .unwrap();
        file.close().unwrap();
        let variable = inspect_subset_product(&input)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path == "u10")
            .unwrap();
        export_subset(&SubsetRequest {
            products: vec![input],
            variables: vec![variable],
            bounds: SubsetBounds {
                west: -2.0,
                south: 54.0,
                east: 2.0,
                north: 57.0,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode: SubsetMode::Native,
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            series_group: String::new(),
            series_dimension: "product".into(),
            resolution: 1.0,
            output: output.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let result = netcdf::open(output).unwrap();
        assert_eq!(
            result
                .variable("product_0000/longitude")
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap(),
            [-2.0, -1.0, 0.0, 1.0, 2.0]
        );
        assert_eq!(
            result
                .variable("product_0000/u10")
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap(),
            [8.0, 9.0, 0.0, 1.0, 2.0, 18.0, 19.0, 10.0, 11.0, 12.0]
        );
    }
    #[test]
    fn era5_example_crops_week_and_wind_components() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc");
        let output_dir = directory();
        let output = output_dir.join("wind_week.nc");
        let choices = inspect_subset_product(&input).unwrap();
        let variables = ["u10", "v10"]
            .iter()
            .map(|name| {
                choices
                    .iter()
                    .find(|choice| choice.path == *name)
                    .unwrap()
                    .clone()
            })
            .collect();
        export_subset(&SubsetRequest {
            products: vec![input.clone()],
            variables,
            bounds: SubsetBounds {
                west: 114.0,
                south: 21.0,
                east: 116.0,
                north: 24.0,
            },
            from_date: "2026-04-02".into(),
            through_date: "2026-04-08".into(),
            mode: SubsetMode::Native,
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            series_group: String::new(),
            series_dimension: "product".into(),
            resolution: 0.25,
            output: output.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let original = netcdf::open(input).unwrap();
        let subset = netcdf::open(&output).unwrap();
        for (source_name, output_name, start, count) in [
            ("valid_time", "time", vec![24], vec![168]),
            ("latitude", "latitude", vec![4], vec![13]),
            ("longitude", "longitude", vec![4], vec![9]),
        ] {
            let source = original
                .variable(source_name)
                .unwrap()
                .get_values::<f64, _>((start, count))
                .unwrap();
            let exported = subset
                .variable(&format!("product_0000/{output_name}"))
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap();
            assert_eq!(exported, source, "{output_name} coordinate differs");
        }
        for name in ["u10", "v10"] {
            let source = original
                .variable(name)
                .unwrap()
                .get_values::<f64, _>((vec![24, 4, 4], vec![168, 13, 9]))
                .unwrap();
            let exported = subset
                .variable(&format!("product_0000/{name}"))
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap();
            assert_eq!(exported, source, "{name} values differ");
        }
        subset.close().unwrap();
        std::fs::remove_file(output).unwrap();
        std::fs::remove_dir(output_dir).unwrap();
    }
    #[test]
    fn gome2_four_dimensional_radiance_exports_all_channels() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let output_dir = directory();
        let output = output_dir.join("gome2_channels.nc");
        let variable = inspect_subset_product(&input)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path.ends_with("/OBSERVATIONS/radiance"))
            .expect("GOME-2 radiance should be discoverable");
        assert_eq!(variable.shape, vec![1, 625, 32, 64]);
        let preview = preview_subset_coverage(&[input.clone()], &variable, 1_000).unwrap();
        assert!(preview.sampled_points > 0);
        export_subset(&SubsetRequest {
            products: vec![input.clone()],
            variables: vec![variable.clone()],
            bounds: SubsetBounds {
                west: -180.0,
                south: -90.0,
                east: 180.0,
                north: 90.0,
            },
            from_date: "2013-01-06".into(),
            through_date: "2013-01-06".into(),
            mode: SubsetMode::Native,
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            series_group: String::new(),
            series_dimension: "product".into(),
            resolution: 1.0,
            output: output.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let source = netcdf::open(input).unwrap();
        let result = netcdf::open(&output).unwrap();
        let window = spatial_window(
            &source,
            &variable,
            SubsetBounds {
                west: -180.0,
                south: -90.0,
                east: 180.0,
                north: 90.0,
            },
        )
        .unwrap()
        .unwrap();
        let (r0, r1) = (window.row_start, window.row_end);
        assert_eq!(window.columns.len(), 1);
        let run = &window.columns[0];
        let (c0, c1) = (run.source, run.source + run.count);
        let original = source
            .variable(&variable.path)
            .unwrap()
            .get_values::<f64, _>((vec![0, r0, c0, 0], vec![1, r1 - r0, c1 - c0, 64]))
            .unwrap();
        let exported = result
            .variable("product_0000/radiance")
            .unwrap()
            .get_values::<f64, _>(..)
            .unwrap();
        assert_eq!(exported.len(), (r1 - r0) * (c1 - c0) * 64);
        let mut compared = 0;
        for (source, output) in original.into_iter().zip(exported) {
            if output.is_finite() {
                assert_eq!(source, output);
                compared += 1;
            }
        }
        assert!(compared > 1_000);
        result.close().unwrap();
        std::fs::remove_file(output).unwrap();
        std::fs::remove_dir(output_dir).unwrap();
    }
    #[test]
    fn gome2_radiance_combines_as_a_geolocated_swath_series() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let output = directory().join("gome2_series.nc");
        let variable = inspect_subset_product(&input)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path.ends_with("/OBSERVATIONS/radiance"))
            .unwrap();
        let request = SubsetRequest {
            products: vec![input],
            variables: vec![variable],
            bounds: SubsetBounds {
                west: -180.0,
                south: -90.0,
                east: 180.0,
                north: 90.0,
            },
            from_date: "2013-01-06".into(),
            through_date: "2013-01-06".into(),
            mode: SubsetMode::TimeSeries,
            series_group: "swaths".into(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.clone(),
            geolocation_rules: Vec::new(),
        };
        export_subset(&request).unwrap();
        let result = netcdf::open(output).unwrap();
        let radiance = result.variable("swaths/radiance").unwrap();
        assert_eq!(radiance.dimensions().len(), 4);
        assert_eq!(radiance.dimensions()[3].len(), 64);
        assert_eq!(
            result
                .variable("swaths/latitude")
                .unwrap()
                .dimensions()
                .len(),
            3
        );
        assert!(radiance
            .get_values::<f64, _>(..)
            .unwrap()
            .iter()
            .any(|value| value.is_finite()));
        assert!(result.variable("swaths/row_count").is_some());
    }
    #[test]
    fn swath_series_pads_different_scan_lengths_with_missing_coordinates() {
        let dir = directory();
        let a = dir.join("short.nc");
        let b = dir.join("long.nc");
        let output = dir.join("swaths.nc");
        swath(&a, 2, 50.0, 1.0);
        swath(&b, 3, 50.0, 2.0);
        let mut request = request(vec![a, b], output.clone(), SubsetMode::TimeSeries);
        request.series_dimension = "swath".into();
        export_subset(&request).unwrap();
        let file = netcdf::open(output).unwrap();
        assert_eq!(
            file.variable("u10")
                .unwrap()
                .dimensions()
                .iter()
                .map(|d| d.len())
                .collect::<Vec<_>>(),
            vec![2, 3, 2]
        );
        assert_eq!(
            file.variable("row_count")
                .unwrap()
                .get_values::<i32, _>(..)
                .unwrap(),
            vec![2, 3]
        );
        let latitude = file
            .variable("latitude")
            .unwrap()
            .get_values::<f64, _>(..)
            .unwrap();
        assert!(latitude[4].is_nan() && latitude[5].is_nan());
        assert!(latitude[6..].iter().all(|value| value.is_finite()));
    }
    #[test]
    fn gome2_mosaic_keeps_separate_channel_values_and_counts() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let source = netcdf::open(&input).unwrap();
        let variable = inspect_subset_product(&input)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path.ends_with("/OBSERVATIONS/radiance"))
            .unwrap();
        let (latitude, longitude) = (0..625)
            .find_map(|row| {
                let (latitudes, longitudes) = row_coords(&source, &variable, row, 0, 32).ok()?;
                let radiance = source.variable(&variable.path)?;
                let values = data_row(&radiance, &variable, 0, row, 0, 32).ok()?;
                latitudes.into_iter().zip(longitudes).enumerate().find_map(
                    |(column, (lat, lon))| {
                        let value = values[column * 64];
                        (lat.is_finite()
                            && lon.is_finite()
                            && lat.abs() < 85.0
                            && lon.abs() < 175.0
                            && value.is_finite()
                            && value < 1.0e30)
                            .then_some((lat, lon))
                    },
                )
            })
            .unwrap();
        let output_dir = directory();
        let output = output_dir.join("gome2_mosaic.nc");
        export_subset(&SubsetRequest {
            products: vec![input],
            variables: vec![variable],
            bounds: SubsetBounds {
                west: longitude - 1.0,
                south: latitude - 1.0,
                east: longitude + 1.0,
                north: latitude + 1.0,
            },
            from_date: "2013-01-06".into(),
            through_date: "2013-01-06".into(),
            mode: SubsetMode::Mosaic,
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            series_group: String::new(),
            series_dimension: "product".into(),
            resolution: 0.5,
            output: output.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let result = netcdf::open(&output).unwrap();
        let radiance = result.variable("radiance").unwrap();
        assert_eq!(radiance.dimensions().last().unwrap().len(), 64);
        let values = radiance.get_values::<f64, _>(..).unwrap();
        let counts = result
            .variable("radiance_count")
            .unwrap()
            .get_values::<u32, _>(..)
            .unwrap();
        assert_eq!(values.len(), counts.len());
        assert!(counts.iter().any(|&count| count > 0));
        assert!(values
            .iter()
            .zip(counts)
            .all(|(&value, count)| count == 0 || value.is_finite()));
        result.close().unwrap();
        std::fs::remove_file(output).unwrap();
        std::fs::remove_dir(output_dir).unwrap();
    }
    #[test]
    fn gome2_mosaic_exports_only_the_selected_channel_range() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let source = netcdf::open(&input).unwrap();
        let variable = inspect_subset_product(&input)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path.ends_with("/OBSERVATIONS/radiance"))
            .unwrap();
        let (latitude, longitude) = (0..625)
            .find_map(|row| {
                let (latitudes, longitudes) = row_coords(&source, &variable, row, 0, 32).ok()?;
                let radiance = source.variable(&variable.path)?;
                let values = data_row(&radiance, &variable, 0, row, 0, 32).ok()?;
                latitudes.into_iter().zip(longitudes).enumerate().find_map(
                    |(column, (lat, lon))| {
                        let values = &values[column * 64..(column + 1) * 64];
                        (lat.is_finite()
                            && lon.is_finite()
                            && lat.abs() < 85.0
                            && lon.abs() < 175.0
                            && values[3].is_finite()
                            && values[4].is_finite()
                            && values[3] < 1.0e30
                            && values[4] < 1.0e30)
                            .then_some((lat, lon))
                    },
                )
            })
            .unwrap();
        let output_dir = directory();
        let output = output_dir.join("gome2_channel_range.nc");
        let request = SubsetRequest {
            products: vec![input],
            variables: vec![variable],
            bounds: SubsetBounds {
                west: longitude - 1.0,
                south: latitude - 1.0,
                east: longitude + 1.0,
                north: latitude + 1.0,
            },
            from_date: "2013-01-06".into(),
            through_date: "2013-01-06".into(),
            mode: SubsetMode::Mosaic,
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            series_group: String::new(),
            series_dimension: "product".into(),
            resolution: 0.5,
            output: output.clone(),
            geolocation_rules: Vec::new(),
        };
        let error = export_subset_with_options(
            &request,
            MosaicLimits::default(),
            Some(MosaicChannelRange {
                start: 63,
                count: 2,
            }),
        )
        .unwrap_err();
        assert!(error.contains("has 64 channels"), "{error}");
        export_subset_with_options(
            &request,
            MosaicLimits::default(),
            Some(MosaicChannelRange { start: 3, count: 2 }),
        )
        .unwrap();
        let result = netcdf::open(&output).unwrap();
        assert_eq!(
            result
                .variable("radiance")
                .unwrap()
                .dimensions()
                .last()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            result
                .variable("channel_0")
                .unwrap()
                .get_values::<i64, _>(..)
                .unwrap(),
            vec![3, 4]
        );
        result.close().unwrap();
        std::fs::remove_file(output).unwrap();
        std::fs::remove_dir(output_dir).unwrap();
    }
    #[test]
    fn gome2_mosaic_respects_scan_direction_filter() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let rule = GeolocationRule {
            file_glob: "*_gome.nc".into(),
            observation_group: "OBSERVATIONS".into(),
            coordinate_group: "GEODATA".into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: "latitude_bounds".into(),
            longitude_bounds: "longitude_bounds".into(),
            scan_direction: Some(crate::ScanDirectionRule {
                group: "coordinate".into(),
                variable: "scan_direction".into(),
                forward_values: vec![1],
                backward_values: vec![2],
                forward_groups: Vec::new(),
                backward_groups: Vec::new(),
                default_filter: ScanFilter::Forward,
            }),
            ..Default::default()
        };
        let variable = inspect_subset_product_with_rules(&input, std::slice::from_ref(&rule))
            .unwrap()
            .into_iter()
            .find(|choice| choice.path.ends_with("/OBSERVATIONS/radiance"))
            .expect("GOME-2 radiance should be discoverable");
        assert!(variable.scan.is_some());
        let output_dir = directory();
        let mut totals = [0_u64; 3];
        for (index, filter) in [ScanFilter::Both, ScanFilter::Forward, ScanFilter::Backward]
            .into_iter()
            .enumerate()
        {
            let output = output_dir.join(format!("gome2_scan_{index}.nc"));
            let request = SubsetRequest {
                products: vec![input.clone()],
                variables: vec![variable.clone()],
                bounds: SubsetBounds {
                    west: -180.0,
                    south: -90.0,
                    east: 180.0,
                    north: 90.0,
                },
                from_date: "2013-01-06".into(),
                through_date: "2013-01-06".into(),
                mode: SubsetMode::Mosaic,
                mosaic_method: MosaicMethod::Mean,
                mosaic_sampling: MosaicSampling::Center,
                scan_filter: filter,
                series_group: String::new(),
                series_dimension: "product".into(),
                resolution: 1.0,
                output: output.clone(),
                geolocation_rules: vec![rule.clone()],
            };
            export_subset_with_options(
                &request,
                MosaicLimits::default(),
                Some(MosaicChannelRange { start: 0, count: 1 }),
            )
            .unwrap();
            let result = netcdf::open(&output).unwrap();
            totals[index] = result
                .variable("radiance_count")
                .unwrap()
                .get_values::<u32, _>(..)
                .unwrap()
                .into_iter()
                .map(u64::from)
                .sum();
            result.close().unwrap();
            std::fs::remove_file(output).unwrap();
        }
        assert!(totals[0] > totals[1], "scan counts: {totals:?}");
        assert!(totals[0] > totals[2], "scan counts: {totals:?}");
        assert!(totals[1] > 0, "scan counts: {totals:?}");
        assert!(totals[2] > 0, "scan counts: {totals:?}");
        std::fs::remove_dir(output_dir).unwrap();
    }
    #[test]
    fn bounds_include_dateline_and_full_world() {
        let b = SubsetBounds {
            west: 170.0,
            south: -5.0,
            east: -170.0,
            north: 5.0,
        };
        assert!(b.contains(0.0, 179.0));
        assert!(b.contains(0.0, -179.0));
        assert!(!b.contains(0.0, 0.0));
        let world = SubsetBounds {
            west: -180.0,
            south: -90.0,
            east: 180.0,
            north: 90.0,
        };
        assert_eq!(world.width(), 360.0);
        assert!(world.contains(0.0, 0.0));
        assert_eq!(
            parse_origin_seconds("2024-01-01 12:00:00"),
            parse_origin_seconds("2024-01-01").map(|s| s + 43200.0)
        );
        assert!(parse_origin_seconds("2024-02-31 00:00:00").is_none());
    }
}
