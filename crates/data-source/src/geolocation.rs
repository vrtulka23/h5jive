//! Discover CF-style auxiliary latitude and longitude variables for a dataset.
use super::*;
use crate::satellite::{satellite_variable_shape_supported, SatelliteGeometry, SatelliteRule};

#[derive(Debug, Clone, PartialEq)]
pub struct Geolocation {
    pub latitude: String,
    pub longitude: String,
    pub latitude_bounds: Option<String>,
    pub longitude_bounds: Option<String>,
    pub projected: Option<ProjectedGeolocation>,
    pub scan_direction: Option<ScanDirection>,
    pub satellite: Option<SatelliteGeometry>,
    pub deduce_bounds: bool,
    pub default_time: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectedGeolocation {
    pub x: String,
    pub y: String,
    /// Actual dataset dimensions occupied by the two spatial coordinates.
    pub x_axis: usize,
    pub y_axis: usize,
    pub x_bounds: Option<String>,
    pub y_bounds: Option<String>,
    pub crs: ProjectedCrs,
    pub x_metres_per_unit: f64,
    pub y_metres_per_unit: f64,
}

impl ProjectedGeolocation {
    /// Convert source-axis values to longitude/latitude using their declared units.
    pub fn inverse(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        self.crs
            .inverse(x * self.x_metres_per_unit, y * self.y_metres_per_unit)
    }

    /// Convert longitude/latitude degrees to source-axis values using their declared units.
    pub fn forward(&self, longitude: f64, latitude: f64) -> Option<(f64, f64)> {
        if self.x_metres_per_unit == 0.0 || self.y_metres_per_unit == 0.0 {
            return None;
        }
        let (x, y) = self.crs.forward(longitude, latitude)?;
        Some((x / self.x_metres_per_unit, y / self.y_metres_per_unit))
    }
}

impl Geolocation {
    pub fn is_projected(&self) -> bool {
        self.projected.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinateRole {
    Latitude,
    Longitude,
}

#[derive(Debug, Clone)]
pub struct CoordinateCandidate {
    pub path: String,
    pub role: CoordinateRole,
    pub shape: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeographicAxes {
    pub latitude: String,
    pub longitude: String,
    pub regular_grid: bool,
}

/// Dataset dimension indexes for the spatial grid: latitude/northing rows and
/// longitude/easting columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpatialAxes {
    pub row_axis: usize,
    pub column_axis: usize,
}

impl SpatialAxes {
    fn new(row_axis: usize, column_axis: usize) -> Option<Self> {
        (row_axis != column_axis).then_some(Self {
            row_axis,
            column_axis,
        })
    }
}

/// Classify a coordinate using CF metadata and common variable names.
pub fn geographic_coordinate_role(
    name: &str,
    standard_name: &str,
    units: &str,
) -> Option<CoordinateRole> {
    let basename = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    let standard_name = standard_name.to_ascii_lowercase();
    if matches!(
        standard_name.as_str(),
        "grid_latitude" | "grid_longitude" | "projection_x_coordinate" | "projection_y_coordinate"
    ) {
        return None;
    }
    if let Some(role) = crate::cf::geographic_units(units) {
        return Some(role);
    }
    if matches!(basename.as_str(), "lat" | "latitude" | "nav_lat")
        || basename.contains("latitude")
        || standard_name == "latitude"
    {
        Some(CoordinateRole::Latitude)
    } else if matches!(basename.as_str(), "lon" | "longitude" | "nav_lon")
        || basename.contains("longitude")
        || standard_name == "longitude"
    {
        Some(CoordinateRole::Longitude)
    } else {
        None
    }
}

/// Match 1D regular axes or 2D swath coordinates to an observation shape.
pub fn select_geographic_axes(
    path: &str,
    shape: &[usize],
    preferred: Option<(&CoordinateCandidate, &CoordinateCandidate)>,
    candidates: &[CoordinateCandidate],
) -> Option<GeographicAxes> {
    if shape.len() < 2 {
        return None;
    }
    let rows = shape[shape.len() - 2];
    let columns = shape[shape.len() - 1];
    let valid = |latitude: &[usize], longitude: &[usize]| {
        if latitude == [rows] && longitude == [columns] {
            Some(true)
        } else if latitude == [rows, columns] && longitude == [rows, columns] {
            Some(false)
        } else {
            None
        }
    };
    let preferred_axes = preferred.and_then(|(latitude, longitude)| {
        Some(GeographicAxes {
            latitude: latitude.path.clone(),
            longitude: longitude.path.clone(),
            regular_grid: valid(&latitude.shape, &longitude.shape)?,
        })
    });
    if preferred_axes.is_some() {
        return preferred_axes;
    }
    let mut selected: Option<(GeographicAxes, bool)> = None;
    for latitude in candidates
        .iter()
        .filter(|c| c.role == CoordinateRole::Latitude)
    {
        for longitude in candidates
            .iter()
            .filter(|c| c.role == CoordinateRole::Longitude)
        {
            let Some(regular_grid) = valid(&latitude.shape, &longitude.shape) else {
                continue;
            };
            let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
            let in_scope = |coordinate: &str| {
                if parent.is_empty() {
                    !coordinate.contains('/')
                } else {
                    coordinate.starts_with(&format!("{parent}/"))
                }
            };
            let shared = in_scope(&latitude.path) && in_scope(&longitude.path);
            if selected
                .as_ref()
                .is_none_or(|(_, previous_shared)| shared && !previous_shared)
            {
                selected = Some((
                    GeographicAxes {
                        latitude: latitude.path.clone(),
                        longitude: longitude.path.clone(),
                        regular_grid,
                    },
                    shared,
                ));
            }
        }
    }
    selected.map(|(axes, _)| axes)
}

/// One per-pixel variable that distinguishes forward and backward scans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanDirection {
    pub path: String,
    pub constant: Option<ScanDirectionClass>,
    pub forward_values: Vec<i64>,
    pub backward_values: Vec<i64>,
    pub default_filter: ScanFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanDirectionClass {
    Forward,
    Backward,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanFilter {
    Both,
    Forward,
    Backward,
}

impl ScanFilter {
    pub fn allows(self, direction: Option<ScanDirectionClass>) -> bool {
        match self {
            Self::Both => true,
            Self::Forward => direction.is_none() || direction == Some(ScanDirectionClass::Forward),
            Self::Backward => {
                direction.is_none() || direction == Some(ScanDirectionClass::Backward)
            }
        }
    }
}

#[cfg(test)]
mod scan_filter_tests {
    use super::{ScanDirectionClass, ScanFilter};

    #[test]
    fn datasets_without_scan_flags_remain_visible() {
        assert!(ScanFilter::Forward.allows(None));
        assert!(ScanFilter::Backward.allows(None));
        assert!(!ScanFilter::Forward.allows(Some(ScanDirectionClass::Backward)));
        assert!(!ScanFilter::Backward.allows(Some(ScanDirectionClass::Forward)));
    }
}

impl ScanDirection {
    pub fn classify(&self, value: f64, fill: Option<f64>) -> ScanDirectionClass {
        if let Some(direction) = self.constant {
            return direction;
        }
        if !value.is_finite() || fill == Some(value) || value.fract() != 0.0 {
            return ScanDirectionClass::Other;
        }
        if self.forward_values.iter().any(|&code| code as f64 == value) {
            ScanDirectionClass::Forward
        } else if self
            .backward_values
            .iter()
            .any(|&code| code as f64 == value)
        {
            ScanDirectionClass::Backward
        } else {
            ScanDirectionClass::Other
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScanDirectionRule {
    pub group: String,
    pub variable: String,
    pub forward_values: Vec<i64>,
    pub backward_values: Vec<i64>,
    pub forward_groups: Vec<String>,
    pub backward_groups: Vec<String>,
    pub default_filter: ScanFilter,
}

#[derive(Debug, Clone, Default)]
pub struct GeolocationRule {
    pub file_glob: String,
    pub platform: String,
    pub sensor: String,
    pub product_type: String,
    pub observation_group: String,
    pub coordinate_group: String,
    pub latitude: String,
    pub longitude: String,
    pub latitude_bounds: String,
    pub longitude_bounds: String,
    pub time_coordinate: String,
    pub scan_direction: Option<ScanDirectionRule>,
    pub satellite: Option<SatelliteRule>,
    pub deduce_bounds: bool,
    pub default_time: usize,
}

impl File {
    pub fn geolocation_with_rules(
        &self,
        path: &str,
        rules: &[GeolocationRule],
    ) -> Result<Option<Geolocation>> {
        if let Some(recipe) = self.derived_recipe(path) {
            let plan = self.derived_plan(&recipe)?;
            return self
                .derived_geolocation(&plan, self.geolocation_with_rules(recipe.source(), rules)?);
        }
        let standard = self.geolocation(path)?;
        let shape = self.dataset_info(path)?.shape;
        let root_attributes = self.attributes("/").unwrap_or_default();
        let matching_options = rules
            .iter()
            .find(|rule| rule.matches(&self.name, &root_attributes));
        let standard = standard.map(|mut geolocation| {
            if let Some(rule) = matching_options {
                geolocation.deduce_bounds = rule.deduce_bounds;
                geolocation.default_time = rule.default_time;
            }
            geolocation
        });
        let Some(parent) = path.rsplit_once('/').map(|(parent, _)| parent) else {
            return Ok(standard);
        };
        let Some((base, group)) = parent.rsplit_once('/') else {
            return Ok(standard);
        };
        for rule in rules {
            if group != rule.observation_group || !rule.matches(&self.name, &root_attributes) {
                continue;
            }
            let scan_direction = rule.scan_direction.as_ref().and_then(|config| {
                let ancestors = base.split('/');
                let direction = ancestors.clone().find_map(|part| {
                    if config.forward_groups.iter().any(|name| name == part) {
                        Some(ScanDirectionClass::Forward)
                    } else if config.backward_groups.iter().any(|name| name == part) {
                        Some(ScanDirectionClass::Backward)
                    } else {
                        None
                    }
                });
                if let Some(direction) = direction {
                    return Some(ScanDirection {
                        path: String::new(),
                        constant: Some(direction),
                        forward_values: vec![1],
                        backward_values: vec![2],
                        default_filter: config.default_filter,
                    });
                }
                if config.variable.is_empty() {
                    return None;
                }
                let group = match config.group.as_str() {
                    "observation" => &rule.observation_group,
                    "coordinate" => &rule.coordinate_group,
                    _ => &config.group,
                };
                let path = format!("{base}/{group}/{}", config.variable);
                self.dataset_info(&path)
                    .ok()
                    .filter(|info| info.numeric && compatible_shape(&info.shape, &shape))?;
                Some(ScanDirection {
                    path,
                    constant: None,
                    forward_values: config.forward_values.clone(),
                    backward_values: config.backward_values.clone(),
                    default_filter: config.default_filter,
                })
            });
            if let Some(mut geolocation) = standard.clone() {
                geolocation.scan_direction = scan_direction;
                geolocation.satellite = resolve_satellite_geometry(
                    self,
                    rule,
                    &base,
                    &shape,
                    &geolocation.latitude,
                    &geolocation.longitude,
                );
                geolocation.deduce_bounds = rule.deduce_bounds;
                geolocation.default_time = rule.default_time;
                return Ok(Some(geolocation));
            }
            let coordinate_path = |name: &str| format!("{base}/{}/{name}", rule.coordinate_group);
            let latitude = coordinate_path(&rule.latitude);
            let longitude = coordinate_path(&rule.longitude);
            let valid_coordinate = |candidate: &str| {
                self.dataset_info(candidate)
                    .ok()
                    .is_some_and(|info| info.numeric && compatible_shape(&info.shape, &shape))
            };
            if !valid_coordinate(&latitude) || !valid_coordinate(&longitude) {
                continue;
            }
            let bounds = |name: &str, coordinate: &str| {
                let candidate = coordinate_path(name);
                let coordinate_shape = self.dataset_info(coordinate).ok()?.shape;
                let info = self.dataset_info(&candidate).ok()?;
                (info.numeric
                    && info.shape.len() == coordinate_shape.len() + 1
                    && info.shape.starts_with(&coordinate_shape)
                    && info.shape.last() == Some(&4))
                .then_some(candidate)
            };
            return Ok(Some(Geolocation {
                latitude_bounds: bounds(&rule.latitude_bounds, &latitude),
                longitude_bounds: bounds(&rule.longitude_bounds, &longitude),
                satellite: resolve_satellite_geometry(
                    self, rule, &base, &shape, &latitude, &longitude,
                ),
                latitude,
                longitude,
                projected: None,
                scan_direction,
                deduce_bounds: rule.deduce_bounds,
                default_time: rule.default_time,
            }));
        }
        Ok(standard)
    }

    pub fn geolocation(&self, path: &str) -> Result<Option<Geolocation>> {
        if let Some(recipe) = self.derived_recipe(path) {
            let plan = self.derived_plan(&recipe)?;
            return self.derived_geolocation(&plan, self.geolocation(recipe.source())?);
        }
        let shape = self.dataset_info(path)?.shape;
        if !matches!(shape.len(), 2..=4) {
            return Ok(None);
        }
        let attributes = self.attributes(path)?;
        let mut names: Vec<String> = attributes
            .iter()
            .find(|attribute| attribute.name == "coordinates")
            .map(|attribute| {
                attribute
                    .value
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_else(|| {
                ["latitude", "longitude", "lat", "lon"]
                    .map(str::to_owned)
                    .into()
            });
        // NUG dimension coordinates need no coordinates attribute. Their names
        // are arbitrary; identify scientific roles from their own CF metadata.
        names.extend(
            self.coordinate_axes(path)?
                .into_iter()
                .filter_map(|axis| axis.variable),
        );
        let mut latitude = None;
        let mut longitude = None;
        for name in names {
            let Some(candidate) = resolve_variable(self, path, &name) else {
                continue;
            };
            let Ok(info) = self.dataset_info(&candidate) else {
                continue;
            };
            if !info.numeric || !compatible_shape(&info.shape, &shape) {
                continue;
            }
            let role = coordinate_role(&name, &self.attributes(&candidate).unwrap_or_default());
            match role {
                Some("latitude") if latitude.is_none() => latitude = Some(candidate),
                Some("longitude") if longitude.is_none() => longitude = Some(candidate),
                _ => {}
            }
        }
        if let Some((latitude, longitude)) = latitude.zip(longitude) {
            // Coordinate variables are not observations to plot on the map.
            if latitude.trim_start_matches('/') == path.trim_start_matches('/')
                || longitude.trim_start_matches('/') == path.trim_start_matches('/')
            {
                return Ok(None);
            }
            let bounds = |coordinate: &str, fallback_name: &str| {
                let bounds_name = self
                    .attributes(coordinate)
                    .ok()?
                    .into_iter()
                    .find(|attribute| attribute.name == "bounds")
                    .map(|attribute| attribute.value.trim().to_owned());
                let candidate = bounds_name
                    .and_then(|name| resolve_variable(self, coordinate, &name))
                    .or_else(|| resolve_variable(self, coordinate, fallback_name))?;
                let coordinate_shape = self.dataset_info(coordinate).ok()?.shape;
                let bounds_info = self.dataset_info(&candidate).ok()?;
                (bounds_info.numeric
                    && bounds_info.shape.starts_with(&coordinate_shape)
                    && bounds_info.shape.get(coordinate_shape.len()) == Some(&4)
                    && bounds_info.shape.len() == coordinate_shape.len() + 1)
                    .then_some(candidate)
            };
            return Ok(Some(Geolocation {
                latitude_bounds: bounds(&latitude, "latitude_bounds"),
                longitude_bounds: bounds(&longitude, "longitude_bounds"),
                latitude,
                longitude,
                projected: None,
                scan_direction: self.scan_direction_from_attributes(path, &attributes, &shape),
                satellite: None,
                deduce_bounds: false,
                default_time: 0,
            }));
        }
        self.projected_geolocation(path, &shape, &attributes)
    }

    /// Discover the spatial row and column dimensions from projected or
    /// geographic coordinate metadata. This is presentation metadata used to
    /// choose initial table and 2D-slice axes; it does not alter stored data.
    pub fn spatial_axes(&self, path: &str) -> Result<Option<SpatialAxes>> {
        let shape = self.dataset_info(path)?.shape;
        if shape.len() < 2 {
            return Ok(None);
        }
        let axes = self.coordinate_axes(path)?;
        let geolocation = self.geolocation(path)?;
        Ok(discover_spatial_axes(
            self,
            &shape,
            &axes,
            geolocation.as_ref(),
        ))
    }

    /// Discover coordinate variables associated with a dataset in addition to
    /// its dimension axes, including CF auxiliary latitude/longitude grids,
    /// bounds, grid-mapping variables, and raster-derived coordinates.
    pub fn auxiliary_coordinates(&self, path: &str) -> Result<Vec<AuxiliaryCoordinate>> {
        let data_attributes = self.attributes(path).unwrap_or_default();
        let geolocation = self.geolocation(path).ok().flatten();
        let dataset_crs = geolocation
            .as_ref()
            .and_then(|geolocation| {
                geolocation
                    .projected
                    .as_ref()
                    .map(|projected| projected.crs.name.clone())
            })
            .or_else(|| attribute_text(&data_attributes, &["crs"]).map(str::to_owned))
            .or_else(|| crs_label_from_attributes(&data_attributes));
        let geographic_crs = dataset_crs
            .as_deref()
            .filter(|label| is_geographic_crs_label(label));
        let mut coordinates = Vec::new();
        if let Some(geolocation) = &geolocation {
            push_auxiliary_coordinate(
                self,
                &mut coordinates,
                path,
                &geolocation.latitude,
                "latitude",
                geographic_crs,
            );
            push_auxiliary_coordinate(
                self,
                &mut coordinates,
                path,
                &geolocation.longitude,
                "longitude",
                geographic_crs,
            );
            if let Some(bounds) = &geolocation.latitude_bounds {
                push_auxiliary_coordinate(
                    self,
                    &mut coordinates,
                    path,
                    bounds,
                    "latitude_bounds",
                    geographic_crs,
                );
            }
            if let Some(bounds) = &geolocation.longitude_bounds {
                push_auxiliary_coordinate(
                    self,
                    &mut coordinates,
                    path,
                    bounds,
                    "longitude_bounds",
                    geographic_crs,
                );
            }
            if let Some(projected) = &geolocation.projected {
                let crs = Some(projected.crs.name.as_str());
                push_auxiliary_coordinate(
                    self,
                    &mut coordinates,
                    path,
                    &projected.x,
                    "projected_x",
                    crs,
                );
                push_auxiliary_coordinate(
                    self,
                    &mut coordinates,
                    path,
                    &projected.y,
                    "projected_y",
                    crs,
                );
                if let Some(bounds) = &projected.x_bounds {
                    push_auxiliary_coordinate(
                        self,
                        &mut coordinates,
                        path,
                        bounds,
                        "projected_x_bounds",
                        crs,
                    );
                }
                if let Some(bounds) = &projected.y_bounds {
                    push_auxiliary_coordinate(
                        self,
                        &mut coordinates,
                        path,
                        bounds,
                        "projected_y_bounds",
                        crs,
                    );
                }
            }
        }
        if let Some(coordinates_attribute) = attribute_text(&data_attributes, &["coordinates"]) {
            for name in coordinates_attribute.split_whitespace() {
                let Some(candidate) = resolve_variable(self, path, name) else {
                    continue;
                };
                let attributes = self.attributes(&candidate).unwrap_or_default();
                let role = coordinate_role(&candidate, &attributes).unwrap_or("auxiliary");
                let crs = matches!(role, "latitude" | "longitude")
                    .then_some(geographic_crs)
                    .flatten();
                push_auxiliary_coordinate(self, &mut coordinates, path, &candidate, role, crs);
            }
        }
        if let Some(grid_mapping) = attribute_text(&data_attributes, &["grid_mapping"]) {
            if let Some(name) = grid_mapping
                .split(|character: char| character == ':' || character.is_whitespace())
                .find(|part| !part.is_empty())
            {
                if let Some(candidate) = resolve_variable(self, path, name) {
                    let mapping_attributes = self.attributes(&candidate).unwrap_or_default();
                    let crs = dataset_crs
                        .clone()
                        .or_else(|| crs_label_from_attributes(&mapping_attributes));
                    push_auxiliary_coordinate(
                        self,
                        &mut coordinates,
                        path,
                        &candidate,
                        "grid_mapping",
                        crs.as_deref(),
                    );
                }
            }
        }
        for axis in self.coordinate_axes(path).unwrap_or_default() {
            let Some(candidate) = axis.variable else {
                continue;
            };
            if candidate == path {
                continue;
            }
            let attributes = self.attributes(&candidate).unwrap_or_default();
            let Some(role) = projected_coordinate_role(&candidate, &attributes) else {
                continue;
            };
            let role = match role {
                ProjectedAxis::X => "projected_x",
                ProjectedAxis::Y => "projected_y",
            };
            push_auxiliary_coordinate(
                self,
                &mut coordinates,
                path,
                &candidate,
                role,
                dataset_crs.as_deref(),
            );
        }
        let pending_bounds = coordinates
            .iter()
            .filter_map(|coordinate| {
                let bounds = coordinate.bounds.clone()?;
                let role = match coordinate.role.as_str() {
                    "latitude" => "latitude_bounds",
                    "longitude" => "longitude_bounds",
                    "projected_x" => "projected_x_bounds",
                    "projected_y" => "projected_y_bounds",
                    _ => "bounds",
                };
                Some((bounds, role.to_owned(), coordinate.crs.clone()))
            })
            .collect::<Vec<_>>();
        for (bounds, role, crs) in pending_bounds {
            push_auxiliary_coordinate(self, &mut coordinates, path, &bounds, &role, crs.as_deref());
        }
        Ok(coordinates)
    }

    fn scan_direction_from_attributes(
        &self,
        path: &str,
        attributes: &[AttributeValue],
        shape: &[usize],
    ) -> Option<ScanDirection> {
        let attribute = |name: &str| {
            attributes
                .iter()
                .find(|attribute| attribute.name == name)
                .map(|attribute| attribute.value.as_str())
        };
        attribute("scan_direction")
            .and_then(|name| resolve_variable(self, path, name))
            .filter(|scan| {
                self.dataset_info(scan)
                    .ok()
                    .is_some_and(|info| info.numeric && compatible_shape(&info.shape, shape))
            })
            .map(|scan| {
                let codes = |key: &str| {
                    attribute(key)
                        .unwrap_or("")
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter_map(|code| code.parse::<i64>().ok())
                        .collect::<Vec<_>>()
                };
                ScanDirection {
                    path: scan,
                    constant: None,
                    forward_values: codes("scan_forward_values"),
                    backward_values: codes("scan_backward_values"),
                    default_filter: match attribute("scan_default_filter") {
                        Some("forward") => ScanFilter::Forward,
                        Some("backward") => ScanFilter::Backward,
                        _ => ScanFilter::Both,
                    },
                }
            })
    }

    fn projected_geolocation(
        &self,
        path: &str,
        shape: &[usize],
        attributes: &[AttributeValue],
    ) -> Result<Option<Geolocation>> {
        let Some(grid_mapping) = attribute_text(attributes, &["grid_mapping"]) else {
            return Ok(None);
        };
        let mapping_name = grid_mapping
            .split(|character: char| character == ':' || character.is_whitespace())
            .next()
            .unwrap_or("");
        if mapping_name.is_empty() {
            return Ok(None);
        }
        let Some(mapping_path) = resolve_variable(self, path, mapping_name) else {
            return Ok(None);
        };
        let mapping_attributes = self.attributes(&mapping_path).unwrap_or_default();
        let Some((_rows, _columns)) = spatial_dimensions(shape) else {
            return Ok(None);
        };
        let mut candidates = Vec::new();
        if let Some(coordinates) = attribute_text(attributes, &["coordinates"]) {
            for name in coordinates.split_whitespace() {
                if let Some(candidate) = resolve_variable(self, path, name) {
                    if !candidates.contains(&candidate) {
                        candidates.push(candidate);
                    }
                }
            }
        }
        for axis in self.coordinate_axes(path).unwrap_or_default() {
            if let Some(variable) = axis.variable {
                if !candidates.contains(&variable) {
                    candidates.push(variable);
                }
            }
        }
        let mut x_axis = None;
        let mut y_axis = None;
        for candidate in candidates {
            if candidate.trim_start_matches('/') == path.trim_start_matches('/') {
                continue;
            }
            let Ok(info) = self.dataset_info(&candidate) else {
                continue;
            };
            if !info.numeric {
                continue;
            }
            let Some(role) = projected_coordinate_role(
                &candidate,
                &self.attributes(&candidate).unwrap_or_default(),
            ) else {
                continue;
            };
            let Some(axis) = self.projected_coordinate_axis(path, &candidate, shape)? else {
                continue;
            };
            // These are the spatial positions supported by the map plane
            // reader. Other layouts must not be reinterpreted by length.
            let first = usize::from(shape.len() >= 3);
            if axis != first && axis != first + 1 {
                continue;
            }
            match role {
                ProjectedAxis::X => x_axis = Some((candidate, axis)),
                ProjectedAxis::Y => y_axis = Some((candidate, axis)),
            }
        }
        let (Some((x, x_axis)), Some((y, y_axis))) = (x_axis, y_axis) else {
            return Ok(None);
        };
        if x_axis == y_axis {
            return Ok(None);
        }
        let x_bounds = self.projected_coordinate_bounds(&x)?;
        let y_bounds = self.projected_coordinate_bounds(&y)?;
        let axis_scale = |path: &str| {
            let attributes = self.attributes(path).ok()?;
            match attribute_text(&attributes, &["units"])? {
                "m" | "meter" | "meters" | "metre" | "metres" => Some(1.0),
                "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => Some(1000.0),
                _ => None,
            }
        };
        let (Some(x_metres_per_unit), Some(y_metres_per_unit)) = (axis_scale(&x), axis_scale(&y))
        else {
            return Ok(None);
        };
        let Some(crs) = projected_crs_from_attributes(
            &mapping_attributes,
            x_metres_per_unit,
            y_metres_per_unit,
        ) else {
            return Ok(None);
        };
        Ok(Some(Geolocation {
            latitude: String::new(),
            longitude: String::new(),
            latitude_bounds: None,
            longitude_bounds: None,
            projected: Some(ProjectedGeolocation {
                x,
                y,
                x_axis,
                y_axis,
                x_bounds,
                y_bounds,
                crs,
                x_metres_per_unit,
                y_metres_per_unit,
            }),
            scan_direction: self.scan_direction_from_attributes(path, attributes, shape),
            satellite: None,
            deduce_bounds: false,
            default_time: 0,
        }))
    }

    fn projected_coordinate_axis(
        &self,
        data: &str,
        coordinate: &str,
        shape: &[usize],
    ) -> Result<Option<usize>> {
        let data = format!("/{}", data.trim_start_matches('/'));
        let data = data.as_str();
        if self.netcdf_metadata.is_some() || matches!(self.inner, Backend::ClassicNetcdf(_)) {
            let dimensions = cf::dimensions::variable_dimensions(
                &self.source_path,
                &[data.to_owned(), coordinate.to_owned()],
            )
            .map_err(error)?;
            let coordinate_dimensions = &dimensions[coordinate];
            // CF projected dimension coordinates are one-dimensional.
            return Ok((coordinate_dimensions.len() == 1)
                .then(|| {
                    dimensions[data]
                        .iter()
                        .position(|id| *id == coordinate_dimensions[0])
                })
                .flatten());
        }
        if let Backend::Hdf5(file) = &self.inner {
            let dataset = file.dataset(data).map_err(error)?;
            let coord = file.dataset(coordinate).map_err(error)?;
            if let Ok(references) = dataset
                .attr("DIMENSION_LIST")
                .and_then(|attribute| attribute.read_raw::<VarLenArray<ObjectReference1>>())
            {
                let identity = coord.loc_info().map_err(error)?;
                return Ok(references.iter().position(|references| {
                    references.as_slice().iter().any(|reference| {
                        matches!(dataset.dereference(reference), Ok(ReferencedObject::Dataset(scale))
                            if scale.loc_info().is_ok_and(|info| info.fileno == identity.fileno && info.token == identity.token))
                    })
                }));
            }
        }
        // Plain HDF5 can declare dimension names without H5DS scales. If no
        // declaration exists, admit only an unambiguous spatial length.
        let axes = self.coordinate_axes(data)?;
        let named = axes
            .iter()
            .enumerate()
            .filter(|(_, axis)| axis.variable.as_deref() == Some(coordinate))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if named.len() == 1 {
            return Ok(Some(named[0]));
        }
        let info = self.dataset_info(coordinate)?;
        let length = match info.shape.as_slice() {
            [length] | [1, length] => *length,
            _ => return Ok(None),
        };
        let first = usize::from(shape.len() >= 3);
        let matching = (first..=first + 1)
            .filter(|&axis| shape[axis] == length)
            .collect::<Vec<_>>();
        Ok((matching.len() == 1).then(|| matching[0]))
    }

    fn projected_coordinate_bounds(&self, coordinate: &str) -> Result<Option<String>> {
        let attributes = self.attributes(coordinate)?;
        let Some(name) = attribute_text(&attributes, &["bounds"]) else {
            return Ok(None);
        };
        let bounds = resolve_variable(self, coordinate, name).ok_or_else(|| {
            error(format!(
                "Projected coordinate {coordinate} has unresolved bounds {name}"
            ))
        })?;
        let info = self.dataset_info(&bounds)?;
        let mut expected = self.dataset_info(coordinate)?.shape;
        expected.push(2);
        if !info.numeric || info.shape != expected {
            return Err(error(format!(
                "Projected bounds {bounds} must be numeric with shape {expected:?}"
            )));
        }
        if self.netcdf_metadata.is_some() || matches!(self.inner, Backend::ClassicNetcdf(_)) {
            let dimensions = cf::dimensions::variable_dimensions(
                &self.source_path,
                &[coordinate.to_owned(), bounds.clone()],
            )
            .map_err(error)?;
            if dimensions[&bounds][..dimensions[coordinate].len()] != dimensions[coordinate] {
                return Err(error(format!(
                    "Projected bounds {bounds} do not share the coordinate's dimensions"
                )));
            }
        }
        Ok(Some(bounds))
    }
}

impl GeolocationRule {
    pub(crate) fn matches(&self, filename: &str, attributes: &[AttributeValue]) -> bool {
        let mut matched = 0;
        for (name, pattern) in [
            ("platform", &self.platform),
            ("sensor", &self.sensor),
            ("product_type", &self.product_type),
        ] {
            if pattern.is_empty() {
                continue;
            }
            if let Some(attribute) = attributes.iter().find(|attribute| attribute.name == name) {
                if !glob_matches(pattern, &attribute.value) {
                    return false;
                }
                matched += 1;
            }
        }
        matched >= 2 || glob_matches(&self.file_glob, filename)
    }
}

fn resolve_variable(file: &File, source: &str, name: &str) -> Option<String> {
    crate::cf::resolve_reference(source, name, |candidate| {
        file.dataset_info(candidate).is_ok()
    })
    .ok()
    .or_else(|| {
        // Legacy, non-CF layout fallback kept distinct from scoped CF lookup.
        let candidate = format!("/coordinates/{name}");
        (!name.contains('/') && file.dataset_info(&candidate).is_ok()).then_some(candidate)
    })
}

fn satellite_group<'a>(rule: &'a GeolocationRule, group: &'a str) -> &'a str {
    match group.trim() {
        "observation" => rule.observation_group.as_str(),
        "coordinate" => rule.coordinate_group.as_str(),
        group => group,
    }
}

fn join_dataset_path(base: &str, group: &str, name: &str) -> String {
    let mut parts = Vec::new();
    for part in [base, group, name] {
        let part = part.trim_matches('/');
        if !part.is_empty() {
            parts.push(part);
        }
    }
    format!("/{}", parts.join("/"))
}

fn resolve_satellite_geometry(
    file: &File,
    rule: &GeolocationRule,
    base: &str,
    observation_shape: &[usize],
    pixel_latitude: &str,
    pixel_longitude: &str,
) -> Option<SatelliteGeometry> {
    let config = rule.satellite.as_ref()?;
    if !config.is_configured() {
        return None;
    }
    let group = satellite_group(rule, &config.group);
    let time_group = satellite_group(rule, &config.time_group);
    let sample_index = config.angle_sample_index;
    let resolve = |group: &str, name: &str, angle: bool| -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let path = join_dataset_path(base, group, name);
        let info = file.dataset_info(&path).ok()?;
        (info.numeric
            && satellite_variable_shape_supported(
                &info.shape,
                observation_shape,
                angle,
                sample_index,
            ))
        .then_some(path)
    };
    let delta_time = resolve(time_group, &config.delta_time, false)?;
    let subsatellite_latitude = resolve(group, &config.subsatellite_latitude, false)?;
    let subsatellite_longitude = resolve(group, &config.subsatellite_longitude, false)?;
    let altitude = resolve(group, &config.altitude, false)?;
    let optional = |name: &str| resolve(group, name, true);
    let attribute = |name: &str| {
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_owned())
    };
    Some(SatelliteGeometry {
        pixel_latitude: pixel_latitude.to_owned(),
        pixel_longitude: pixel_longitude.to_owned(),
        delta_time,
        subsatellite_latitude,
        subsatellite_longitude,
        altitude,
        scanner_angle: optional(&config.scanner_angle),
        solar_zenith_angle: optional(&config.solar_zenith_angle),
        solar_azimuth_angle: optional(&config.solar_azimuth_angle),
        satellite_zenith_angle: optional(&config.satellite_zenith_angle),
        satellite_azimuth_angle: optional(&config.satellite_azimuth_angle),
        angle_sample_index: sample_index,
        time_reference_attribute: attribute(&config.time_reference_attribute),
        coverage_start_attribute: attribute(&config.coverage_start_attribute),
        coverage_end_attribute: attribute(&config.coverage_end_attribute),
    })
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let pattern = pattern.as_bytes();
    let value = value.as_bytes();
    let mut previous = vec![false; value.len() + 1];
    previous[0] = true;
    for &part in pattern {
        let mut current = vec![false; value.len() + 1];
        if part == b'*' {
            current[0] = previous[0];
            for index in 1..=value.len() {
                current[index] = previous[index] || current[index - 1];
            }
        } else {
            for index in 1..=value.len() {
                current[index] = previous[index - 1] && (part == b'?' || part == value[index - 1]);
            }
        }
        previous = current;
    }
    previous[value.len()]
}

fn compatible_shape(coordinate: &[usize], values: &[usize]) -> bool {
    (coordinate.len() == 1
        && values.len() >= 2
        && (coordinate[0] == values[if values.len() == 2 { 0 } else { 1 }]
            || coordinate[0] == values[if values.len() == 2 { 1 } else { 2 }]))
        || coordinate == values
        || (values.len() == 3 && coordinate == &values[1..])
        || (values.len() == 4 && (coordinate == &values[..3] || coordinate == &values[1..3]))
}

fn coordinate_role<'a>(name: &str, attributes: &[AttributeValue]) -> Option<&'a str> {
    let standard_name = attributes
        .iter()
        .find(|attribute| attribute.name == "standard_name")
        .map(|attribute| attribute.value.to_ascii_lowercase());
    let units = attributes
        .iter()
        .find(|attribute| attribute.name == "units")
        .map(|attribute| attribute.value.to_ascii_lowercase());
    match geographic_coordinate_role(
        name,
        standard_name.as_deref().unwrap_or(""),
        units.as_deref().unwrap_or(""),
    ) {
        Some(CoordinateRole::Latitude) => Some("latitude"),
        Some(CoordinateRole::Longitude) => Some("longitude"),
        None => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectedAxis {
    X,
    Y,
}

fn attribute_text<'a>(attributes: &'a [AttributeValue], names: &[&str]) -> Option<&'a str> {
    attributes
        .iter()
        .find(|attribute| {
            names
                .iter()
                .any(|name| attribute.name.eq_ignore_ascii_case(name))
        })
        .map(|attribute| attribute.value.trim())
        .filter(|value| !value.is_empty())
}

fn attribute_number(attributes: &[AttributeValue], names: &[&str]) -> Option<f64> {
    let attribute = attributes.iter().find(|attribute| {
        names
            .iter()
            .any(|name| attribute.name.eq_ignore_ascii_case(name))
    })?;
    attribute
        .float_values
        .as_ref()
        .and_then(|values| (values.len() == 1).then_some(values[0]))
        .or_else(|| attribute.value.trim().parse::<f64>().ok())
}

fn spatial_dimensions(shape: &[usize]) -> Option<(usize, usize)> {
    match shape {
        [rows, columns] => Some((*rows, *columns)),
        [_, rows, columns] => Some((*rows, *columns)),
        [_, rows, columns, _] => Some((*rows, *columns)),
        _ => None,
    }
}

fn projected_coordinate_role(path: &str, attributes: &[AttributeValue]) -> Option<ProjectedAxis> {
    let standard_name = attribute_text(attributes, &["standard_name"])
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        standard_name.as_str(),
        "projection_x_coordinate" | "x_coordinate" | "easting"
    ) {
        return Some(ProjectedAxis::X);
    }
    if matches!(
        standard_name.as_str(),
        "projection_y_coordinate" | "y_coordinate" | "northing"
    ) {
        return Some(ProjectedAxis::Y);
    }
    let axis = attribute_text(attributes, &["axis"])
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if axis == "X" {
        return Some(ProjectedAxis::X);
    }
    if axis == "Y" {
        return Some(ProjectedAxis::Y);
    }
    let basename = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    match basename.as_str() {
        "easting" | "eastings" | "x" | "x_coordinate" | "projection_x" | "proj_x" => {
            Some(ProjectedAxis::X)
        }
        "northing" | "northings" | "y" | "y_coordinate" | "projection_y" | "proj_y" => {
            Some(ProjectedAxis::Y)
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpatialAxisRole {
    Row,
    Column,
}

impl From<CoordinateRole> for SpatialAxisRole {
    fn from(role: CoordinateRole) -> Self {
        match role {
            CoordinateRole::Latitude => Self::Row,
            CoordinateRole::Longitude => Self::Column,
        }
    }
}

impl From<ProjectedAxis> for SpatialAxisRole {
    fn from(role: ProjectedAxis) -> Self {
        match role {
            ProjectedAxis::Y => Self::Row,
            ProjectedAxis::X => Self::Column,
        }
    }
}

fn discover_spatial_axes(
    file: &File,
    shape: &[usize],
    axes: &[CoordinateAxis],
    geolocation: Option<&Geolocation>,
) -> Option<SpatialAxes> {
    if let Some(geolocation) = geolocation {
        if let Some(projected) = &geolocation.projected {
            if let Some(spatial) = SpatialAxes::new(projected.y_axis, projected.x_axis)
                .and_then(|spatial| spatial_axes_in_bounds(shape.len(), spatial))
            {
                return Some(spatial);
            }
        }
        if let (Some(latitude), Some(longitude)) = (
            normalized_coordinate_path(&geolocation.latitude),
            normalized_coordinate_path(&geolocation.longitude),
        ) {
            let row = axes.iter().position(|axis| {
                axis.variable
                    .as_deref()
                    .and_then(normalized_coordinate_path)
                    == Some(latitude)
            });
            let column = axes.iter().position(|axis| {
                axis.variable
                    .as_deref()
                    .and_then(normalized_coordinate_path)
                    == Some(longitude)
            });
            if let Some(spatial) = row
                .zip(column)
                .and_then(|(row, column)| SpatialAxes::new(row, column))
                .and_then(|spatial| spatial_axes_in_bounds(shape.len(), spatial))
            {
                return Some(spatial);
            }
        }
    }
    if let Some(spatial) =
        spatial_axes_from_axis_metadata(file, axes, shape.len(), geolocation.is_some())
    {
        return Some(spatial);
    }
    geolocation
        .and_then(|geolocation| spatial_axes_from_geographic_shapes(file, axes, shape, geolocation))
}

fn normalized_coordinate_path(path: &str) -> Option<&str> {
    let path = path.trim().trim_start_matches('/');
    (!path.is_empty()).then_some(path)
}

fn spatial_axes_in_bounds(rank: usize, axes: SpatialAxes) -> Option<SpatialAxes> {
    (axes.row_axis < rank && axes.column_axis < rank).then_some(axes)
}

fn spatial_axes_from_axis_metadata(
    file: &File,
    axes: &[CoordinateAxis],
    rank: usize,
    allow_generic_xy: bool,
) -> Option<SpatialAxes> {
    let mut row: Option<(usize, u8)> = None;
    let mut column: Option<(usize, u8)> = None;
    for (index, axis) in axes.iter().enumerate().take(rank) {
        let attributes = axis
            .variable
            .as_deref()
            .and_then(|variable| file.attributes(variable).ok())
            .unwrap_or_default();
        let Some((role, priority)) = spatial_axis_role(axis, &attributes, allow_generic_xy) else {
            continue;
        };
        let slot = match role {
            SpatialAxisRole::Row => &mut row,
            SpatialAxisRole::Column => &mut column,
        };
        if slot.is_none_or(|(_, current)| priority < current) {
            *slot = Some((index, priority));
        }
    }
    row.zip(column)
        .and_then(|((row, _), (column, _))| SpatialAxes::new(row, column))
        .and_then(|spatial| spatial_axes_in_bounds(rank, spatial))
}

fn spatial_axis_role(
    axis: &CoordinateAxis,
    attributes: &[AttributeValue],
    allow_generic_xy: bool,
) -> Option<(SpatialAxisRole, u8)> {
    let standard_name = attribute_text(attributes, &["standard_name"]).unwrap_or("");
    let units = attribute_text(attributes, &["units"])
        .or(axis.units.as_deref())
        .unwrap_or("");
    let mut best: Option<(SpatialAxisRole, u8)> = None;
    let mut consider = |role: SpatialAxisRole, priority: u8| {
        if best.is_none_or(|(_, current)| priority < current) {
            best = Some((role, priority));
        }
    };
    if let Some(variable) = axis.variable.as_deref() {
        if let Some(role) = geographic_coordinate_role(variable, standard_name, units) {
            consider(role.into(), 0);
        }
        if let Some(role) = projected_axis_from_metadata(variable, attributes) {
            consider(role.into(), 1);
        }
        if let Some((role, priority)) = projected_axis_from_name(variable, allow_generic_xy) {
            consider(role.into(), priority);
        }
    }
    if let Some(role) = geographic_coordinate_role(&axis.name, "", units) {
        consider(role.into(), 0);
    }
    if let Some((role, priority)) = projected_axis_from_name(&axis.name, allow_generic_xy) {
        consider(role.into(), priority);
    }
    best
}

fn projected_axis_from_metadata(
    path: &str,
    attributes: &[AttributeValue],
) -> Option<ProjectedAxis> {
    let standard_name = attribute_text(attributes, &["standard_name"])
        .unwrap_or("")
        .to_ascii_lowercase();
    let axis = attribute_text(attributes, &["axis"])
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let explicit_metadata = matches!(
        standard_name.as_str(),
        "projection_x_coordinate"
            | "x_coordinate"
            | "easting"
            | "projection_y_coordinate"
            | "y_coordinate"
            | "northing"
    ) || matches!(axis.as_str(), "X" | "Y");
    if explicit_metadata {
        return projected_coordinate_role(path, attributes);
    }
    let basename = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    match basename.as_str() {
        "easting" | "eastings" | "x_coordinate" | "projection_x" | "proj_x" => {
            Some(ProjectedAxis::X)
        }
        "northing" | "northings" | "y_coordinate" | "projection_y" | "proj_y" => {
            Some(ProjectedAxis::Y)
        }
        _ => None,
    }
}

fn projected_axis_from_name(path: &str, allow_generic_xy: bool) -> Option<(ProjectedAxis, u8)> {
    let basename = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    match basename.as_str() {
        "easting" | "eastings" | "x_coordinate" | "projection_x" | "proj_x" => {
            Some((ProjectedAxis::X, 1))
        }
        "northing" | "northings" | "y_coordinate" | "projection_y" | "proj_y" => {
            Some((ProjectedAxis::Y, 1))
        }
        "x" if allow_generic_xy => Some((ProjectedAxis::X, 2)),
        "y" if allow_generic_xy => Some((ProjectedAxis::Y, 2)),
        _ => None,
    }
}

fn spatial_axes_from_geographic_shapes(
    file: &File,
    axes: &[CoordinateAxis],
    shape: &[usize],
    geolocation: &Geolocation,
) -> Option<SpatialAxes> {
    let latitude_shape = file
        .dataset_info(&geolocation.latitude)
        .ok()
        .map(|info| info.shape)?;
    let longitude_shape = file
        .dataset_info(&geolocation.longitude)
        .ok()
        .map(|info| info.shape)?;
    let preferred = default_spatial_pair(shape.len());
    let latitude_pair = spatial_pair_for_coordinate(shape, &latitude_shape, preferred);
    let longitude_pair = spatial_pair_for_coordinate(shape, &longitude_shape, preferred);
    let spatial = match (latitude_pair, longitude_pair) {
        (Some(latitude), Some(longitude)) => (latitude == longitude).then_some(latitude),
        (Some(latitude), None) => Some(latitude),
        (None, Some(longitude)) => Some(longitude),
        (None, None) => None,
    };
    if let Some((row, column)) = spatial {
        return SpatialAxes::new(row, column)
            .and_then(|spatial| spatial_axes_in_bounds(shape.len(), spatial));
    }
    let row = one_dimensional_coordinate_axis(axes, &latitude_shape)?;
    let column = one_dimensional_coordinate_axis(axes, &longitude_shape)?;
    SpatialAxes::new(row, column).and_then(|spatial| spatial_axes_in_bounds(shape.len(), spatial))
}

fn default_spatial_pair(rank: usize) -> Option<(usize, usize)> {
    match rank {
        2 => Some((0, 1)),
        3 | 4 => Some((1, 2)),
        _ => None,
    }
}

fn spatial_pair_for_coordinate(
    shape: &[usize],
    coordinate_shape: &[usize],
    preferred: Option<(usize, usize)>,
) -> Option<(usize, usize)> {
    if coordinate_shape.len() < 2 || coordinate_shape.len() > shape.len() {
        return None;
    }
    let candidates: Vec<(usize, usize)> = shape
        .windows(coordinate_shape.len())
        .enumerate()
        .filter(|(_, window)| *window == coordinate_shape)
        .map(|(start, _)| {
            (
                start + coordinate_shape.len() - 2,
                start + coordinate_shape.len() - 1,
            )
        })
        .collect();
    if let Some(preferred) = preferred.filter(|preferred| candidates.contains(preferred)) {
        return Some(preferred);
    }
    (candidates.len() == 1).then_some(candidates[0])
}

fn one_dimensional_coordinate_axis(
    axes: &[CoordinateAxis],
    coordinate_shape: &[usize],
) -> Option<usize> {
    let [length] = coordinate_shape else {
        return None;
    };
    let mut matches = axes
        .iter()
        .enumerate()
        .filter(|(_, axis)| axis.length == *length)
        .map(|(index, _)| index);
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn projected_crs_from_attributes(
    attributes: &[AttributeValue],
    x_metres_per_unit: f64,
    y_metres_per_unit: f64,
) -> Option<ProjectedCrs> {
    for key in ["crs_wkt", "spatial_ref", "wkt"] {
        if let Some(wkt) = attribute_text(attributes, &[key]) {
            // An unsupported WKT must not fall through to a different CRS.
            return ProjectedCrs::from_wkt(wkt);
        }
    }
    for (key, accepted) in [
        (
            "horizontal_datum_name",
            crate::crs::is_wgs84_datum as fn(&str) -> bool,
        ),
        ("reference_ellipsoid_name", crate::crs::is_wgs84_name),
        ("geographic_crs_name", crate::crs::is_wgs84_name),
    ] {
        if attribute_text(attributes, &[key]).is_some_and(|value| !accepted(value)) {
            return None;
        }
    }
    if attribute_text(attributes, &["prime_meridian_name"])
        .is_some_and(|value| !value.eq_ignore_ascii_case("Greenwich"))
        || attribute_number(attributes, &["longitude_of_prime_meridian"])
            .is_some_and(|value| value != 0.0)
        || attribute_text(attributes, &["earth_radius"]).is_some()
    {
        return None;
    }
    let grid_mapping_name = attribute_text(attributes, &["grid_mapping_name"])?;
    if crate::crs::normalize_identifier(grid_mapping_name) != "transverse_mercator" {
        return None;
    }
    let epsg = attribute_number(attributes, &["epsg", "epsg_code"]).and_then(|value| {
        (value.is_finite() && value >= 0.0 && value.fract() == 0.0).then_some(value as u32)
    });
    let utm_defaults = epsg
        .and_then(crate::crs::epsg_utm)
        .map(|(zone, north)| crate::crs::utm_parameters(zone, north));
    let latitude_of_origin = attribute_number(
        attributes,
        &[
            "latitude_of_origin",
            "latitude_of_natural_origin",
            "latitude_of_projection_origin",
        ],
    )
    .or_else(|| utm_defaults.map(|parameters| parameters.latitude_of_origin))
    .unwrap_or(0.0);
    let central_meridian = attribute_number(
        attributes,
        &[
            "longitude_of_central_meridian",
            "longitude_of_natural_origin",
            "longitude_of_projection_origin",
            "central_meridian",
        ],
    )
    .or_else(|| utm_defaults.map(|parameters| parameters.central_meridian))?;
    let scale_factor = attribute_number(
        attributes,
        &[
            "scale_factor_at_central_meridian",
            "scale_factor_at_natural_origin",
            "scale_factor",
        ],
    )
    .or_else(|| utm_defaults.map(|parameters| parameters.scale_factor))
    .unwrap_or(1.0);
    let false_easting = attribute_number(attributes, &["false_easting"])
        .map(|value| value * x_metres_per_unit)
        .or_else(|| utm_defaults.map(|parameters| parameters.false_easting))
        .unwrap_or(0.0);
    let false_northing = attribute_number(attributes, &["false_northing"])
        .map(|value| value * y_metres_per_unit)
        .or_else(|| utm_defaults.map(|parameters| parameters.false_northing))
        .unwrap_or(0.0);
    let semi_major_axis =
        attribute_number(attributes, &["semi_major_axis"]).unwrap_or(WGS84_SEMI_MAJOR_AXIS);
    let inverse_flattening =
        attribute_number(attributes, &["inverse_flattening"]).unwrap_or(WGS84_INVERSE_FLATTENING);
    let ellipsoid = Ellipsoid {
        semi_major_axis,
        inverse_flattening,
    };
    let wgs84_minor = WGS84_SEMI_MAJOR_AXIS * (1.0 - 1.0 / WGS84_INVERSE_FLATTENING);
    if !ellipsoid.is_wgs84()
        || attribute_number(attributes, &["semi_minor_axis"])
            .is_some_and(|value| !value.is_finite() || (value - wgs84_minor).abs() > 1e-6)
    {
        return None;
    }
    if ![
        latitude_of_origin,
        central_meridian,
        scale_factor,
        false_easting,
        false_northing,
        semi_major_axis,
        inverse_flattening,
    ]
    .into_iter()
    .all(f64::is_finite)
        || scale_factor == 0.0
    {
        return None;
    }
    Some(ProjectedCrs::transverse_mercator(
        "Transverse Mercator",
        epsg,
        ellipsoid,
        TransverseMercator {
            latitude_of_origin,
            central_meridian,
            scale_factor,
            false_easting,
            false_northing,
        },
    ))
}

fn crs_label_from_attributes(attributes: &[AttributeValue]) -> Option<String> {
    for key in ["crs_wkt", "spatial_ref", "wkt"] {
        if let Some(wkt) = attribute_text(attributes, &[key]) {
            if let Some(crs) = ProjectedCrs::from_wkt(wkt) {
                return Some(crs.name);
            }
        }
    }
    attribute_text(attributes, &["crs"]).map(str::to_owned)
}

fn is_geographic_crs_label(label: &str) -> bool {
    let label = label.to_ascii_lowercase();
    label.contains("geographic") || label.contains("lat/lon") || label.contains("geodetic")
}

fn push_auxiliary_coordinate(
    file: &File,
    coordinates: &mut Vec<AuxiliaryCoordinate>,
    data_path: &str,
    coordinate_path: &str,
    role: &str,
    crs: Option<&str>,
) {
    if coordinate_path.is_empty() || coordinate_path == data_path {
        return;
    }
    if let Some(existing) = coordinates
        .iter_mut()
        .find(|coordinate| coordinate.path == coordinate_path)
    {
        if existing.role == "auxiliary" && role != "auxiliary" {
            existing.role = role.to_owned();
            existing.crs = crs.map(str::to_owned);
        }
        return;
    }
    let Ok(info) = file.dataset_info(coordinate_path) else {
        return;
    };
    let attributes = file.attributes(coordinate_path).unwrap_or_default();
    let bounds = attribute_text(&attributes, &["bounds"]).map(|name| {
        resolve_variable(file, coordinate_path, name).unwrap_or_else(|| name.to_owned())
    });
    coordinates.push(AuxiliaryCoordinate {
        name: coordinate_path
            .rsplit('/')
            .next()
            .unwrap_or(coordinate_path)
            .to_owned(),
        path: coordinate_path.to_owned(),
        is_derived: file.is_derived_coordinate(coordinate_path),
        role: role.to_owned(),
        shape: info.shape,
        units: attribute_text(&attributes, &["units"]).map(str::to_owned),
        standard_name: attribute_text(&attributes, &["standard_name"]).map(str::to_owned),
        long_name: attribute_text(&attributes, &["long_name"]).map(str::to_owned),
        bounds,
        crs: crs.map(str::to_owned),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_swath_coordinates_win_over_regular_axis_names() {
        let latitude = CoordinateCandidate {
            path: "navigation/y".into(),
            role: CoordinateRole::Latitude,
            shape: vec![3, 4],
        };
        let longitude = CoordinateCandidate {
            path: "navigation/x".into(),
            role: CoordinateRole::Longitude,
            shape: vec![3, 4],
        };
        let regular = [
            CoordinateCandidate {
                path: "lat".into(),
                role: CoordinateRole::Latitude,
                shape: vec![3],
            },
            CoordinateCandidate {
                path: "lon".into(),
                role: CoordinateRole::Longitude,
                shape: vec![4],
            },
        ];
        let axes = select_geographic_axes(
            "observations/temperature",
            &[3, 4],
            Some((&latitude, &longitude)),
            &regular,
        )
        .unwrap();
        assert_eq!(axes.latitude, "navigation/y");
        assert_eq!(axes.longitude, "navigation/x");
        assert!(!axes.regular_grid);
        assert!(
            select_geographic_axes("temperature", &[3, 4], None, &regular)
                .unwrap()
                .regular_grid
        );
    }

    #[test]
    fn auxiliary_coordinates_may_share_all_axes_or_only_spatial_axes() {
        assert!(compatible_shape(&[8, 32, 48], &[8, 32, 48]));
        assert!(compatible_shape(&[32, 48], &[8, 32, 48]));
        assert!(!compatible_shape(&[8, 32], &[8, 32, 48]));
        assert!(compatible_shape(&[32], &[32, 48]));
        assert!(compatible_shape(&[48], &[8, 32, 48]));
        assert!(compatible_shape(&[32], &[1, 32, 48, 64]));
        assert!(compatible_shape(&[1, 219, 3], &[1, 219, 3, 1024]));
        assert!(compatible_shape(&[219, 3], &[1, 219, 3, 1024]));
        assert!(!compatible_shape(&[219, 1024], &[1, 219, 3, 1024]));
    }

    #[test]
    fn filename_glob_matches_only_selected_products() {
        assert!(glob_matches(
            "ER2_RPRO_GOM_L1B*.nc",
            "ER2_RPRO_GOM_L1B_foo.nc"
        ));
        assert!(!glob_matches("ER2_RPRO_GOM_L1B*.nc", "SCI_L1B_foo.nc"));
    }

    #[test]
    fn gome_l1b_rule_finds_sibling_geodata_when_fixture_is_available() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../PROPOSALS/ER2_RPRO_GOM_L1B____20090606T091303_20090606T093454_73866_02_051000_20171108T192200.nc",
        );
        if !fixture.exists() {
            return;
        }
        let file = File::open(&fixture).unwrap();
        let path = "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance";
        let rule = GeolocationRule {
            file_glob: "ER2_RPRO_GOM_L1B*.nc".into(),
            platform: "ERS-2".into(),
            sensor: "GOME".into(),
            product_type: "GOM_L1B___".into(),
            observation_group: "OBSERVATIONS".into(),
            coordinate_group: "GEODATA".into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: "latitude_bounds".into(),
            longitude_bounds: "longitude_bounds".into(),
            time_coordinate: String::new(),
            scan_direction: None,
            ..Default::default()
        };
        let geo = file.geolocation_with_rules(path, &[rule]).unwrap().unwrap();
        assert_eq!(geo.latitude, "/MODE_NADIR/BAND_3/GEODATA/latitude");
        assert_eq!(geo.longitude, "/MODE_NADIR/BAND_3/GEODATA/longitude");
        assert_eq!(
            geo.latitude_bounds.as_deref(),
            Some("/MODE_NADIR/BAND_3/GEODATA/latitude_bounds")
        );
        assert_eq!(
            geo.longitude_bounds.as_deref(),
            Some("/MODE_NADIR/BAND_3/GEODATA/longitude_bounds")
        );
        let axes = file.coordinate_axes(path).unwrap();
        assert_eq!(
            axes.iter()
                .map(|axis| axis.name.as_str())
                .collect::<Vec<_>>(),
            ["time", "scanline", "ground_pixel", "spectral_channel"]
        );
        assert_eq!(
            axes[0].variable.as_deref(),
            Some("/MODE_NADIR/BAND_3/OBSERVATIONS/time")
        );
        assert_eq!(
            axes[1].variable.as_deref(),
            Some("/MODE_NADIR/BAND_3/OBSERVATIONS/scanline")
        );
        assert_eq!(axes[1].last, Some(218.0));
        assert!(axes[2].variable.is_none());
        assert!(axes[3].variable.is_none());
    }

    #[test]
    fn format_metadata_takes_priority_over_filename() {
        let rule = GeolocationRule {
            file_glob: "*_gome.nc".into(),
            platform: "MetOp M0?".into(),
            sensor: "GOME-2".into(),
            product_type: "GO2_L1B___".into(),
            observation_group: "OBSERVATIONS".into(),
            coordinate_group: "GEODATA".into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: "latitude_bounds".into(),
            longitude_bounds: "longitude_bounds".into(),
            time_coordinate: String::new(),
            scan_direction: None,
            ..Default::default()
        };
        let attrs = |platform: &str, product_type: &str| {
            vec![
                AttributeValue {
                    name: "platform".into(),
                    value: platform.into(),
                    float_values: None,
                },
                AttributeValue {
                    name: "sensor".into(),
                    value: "GOME-2".into(),
                    float_values: None,
                },
                AttributeValue {
                    name: "product_type".into(),
                    value: product_type.into(),
                    float_values: None,
                },
            ]
        };
        assert!(rule.matches("other_name.nc", &attrs("MetOp M02", "GO2_L1B___")));
        assert!(rule.matches("other_name.nc", &attrs("MetOp M01", "GO2_L1B___")));
        assert!(rule.matches("other_name.nc", &attrs("MetOp M03", "GO2_L1B___")));
        assert!(!rule.matches("20130101_gome.nc", &attrs("MetOp M99", "GO2_L1B___")));
        assert!(!rule.matches("20130101_gome.nc", &attrs("MetOp M02", "OTHER")));
        let mut partial = attrs("MetOp M02", "GO2_L1B___");
        partial.remove(0);
        assert!(rule.matches("other_name.nc", &partial));
        partial.remove(0);
        assert!(!rule.matches("other_name.nc", &partial));
        assert!(rule.matches("20130101_gome.nc", &[]));
        assert!(!rule.matches("other_name.nc", &[]));

        let filename_rule = GeolocationRule {
            file_glob: "*.L2*.nc".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            ..rule
        };
        assert!(filename_rule.matches("A2025001000000.L2_OC.nc", &attrs("Aqua", "L2_OC")));
        assert!(!filename_rule.matches("other_name.nc", &attrs("Aqua", "L2_OC")));
    }
}
