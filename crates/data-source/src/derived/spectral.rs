use super::*;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct SpectralDefaults {
    pub rgb_presets: Vec<RgbPreset>,
    pub normalized_difference: bool,
    pub red_wavelength: f64,
    pub nir_wavelength: f64,
    pub tolerance: f64,
}

pub fn nearest_spectral_band(wavelengths: &[f64], target: f64, tolerance: f64) -> Option<usize> {
    if !target.is_finite() || !tolerance.is_finite() || tolerance < 0.0 {
        return None;
    }
    wavelengths
        .iter()
        .enumerate()
        .filter(|(_, wavelength)| wavelength.is_finite() && **wavelength > 0.0)
        .min_by(|(_, a), (_, b)| (*a - target).abs().total_cmp(&(*b - target).abs()))
        .filter(|(_, value)| (**value - target).abs() <= tolerance)
        .map(|(index, _)| index)
}

fn match_rgb_preset(preset: &RgbPreset, wavelengths: &[f64], tolerance: f64) -> Option<[usize; 3]> {
    let [red, green, blue] = preset.wavelengths();
    Some([
        nearest_spectral_band(wavelengths, red, tolerance)?,
        nearest_spectral_band(wavelengths, green, tolerance)?,
        nearest_spectral_band(wavelengths, blue, tolerance)?,
    ])
}

fn nearest_normalized_difference_pair(
    wavelengths: &[f64],
    defaults: &SpectralDefaults,
) -> Option<(usize, usize)> {
    let positive = nearest_spectral_band(wavelengths, defaults.nir_wavelength, defaults.tolerance)?;
    let negative = nearest_spectral_band(wavelengths, defaults.red_wavelength, defaults.tolerance)?;
    (positive != negative).then_some((positive, negative))
}

struct SpectralCube {
    source: String,
    shape: [usize; 3],
    wavelengths: Vec<f64>,
}

#[derive(Clone, Debug)]
pub(crate) struct SpatialSignature {
    rows: usize,
    cols: usize,
    cross_source_registration: bool,
    geolocation: Option<GeolocationSignature>,
    coordinates: Option<CoordinatesSignature>,
    parent: String,
    grandparent: Option<String>,
}

impl SpatialSignature {
    fn compatible(&self, file: &File, other: &Self) -> bool {
        if self.rows != other.rows
            || self.cols != other.cols
            || !self.cross_source_registration
            || !other.cross_source_registration
        {
            return false;
        }
        match (&self.geolocation, &other.geolocation) {
            (Some(left), Some(right)) => left.compatible(file, right),
            (None, None) => self.coordinates_compatible(file, other),
            _ => false,
        }
    }

    fn coordinates_compatible(&self, file: &File, other: &Self) -> bool {
        let (Some(left), Some(right)) = (&self.coordinates, &other.coordinates) else {
            return false;
        };
        if !left
            .axes
            .iter()
            .zip(&right.axes)
            .all(|(left, right)| axis_compatible(file, left, right))
        {
            return false;
        }
        let no_variables = left.axes.iter().all(|axis| axis.variable.is_none())
            && right.axes.iter().all(|axis| axis.variable.is_none());
        if no_variables {
            self.parent == other.parent
                || self
                    .grandparent
                    .as_deref()
                    .zip(other.grandparent.as_deref())
                    .is_some_and(|(left, right)| left == right && left != "/")
        } else {
            true
        }
    }
}

#[derive(Clone, Debug)]
enum GeolocationSignature {
    Geographic {
        latitude: String,
        longitude: String,
    },
    Projected {
        crs: ProjectedCrs,
        x_metres: f64,
        y_metres: f64,
        x: String,
        y: String,
    },
}

impl GeolocationSignature {
    fn compatible(&self, file: &File, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Geographic {
                    latitude: left_latitude,
                    longitude: left_longitude,
                },
                Self::Geographic {
                    latitude: right_latitude,
                    longitude: right_longitude,
                },
            ) => {
                same_coordinate_array(file, left_latitude, right_latitude)
                    && same_coordinate_array(file, left_longitude, right_longitude)
            }
            (
                Self::Projected {
                    crs: left_crs,
                    x_metres: left_x_metres,
                    y_metres: left_y_metres,
                    x: left_x,
                    y: left_y,
                },
                Self::Projected {
                    crs: right_crs,
                    x_metres: right_x_metres,
                    y_metres: right_y_metres,
                    x: right_x,
                    y: right_y,
                },
            ) => {
                left_crs == right_crs
                    && close(*left_x_metres, *right_x_metres)
                    && close(*left_y_metres, *right_y_metres)
                    && same_coordinate_array(file, left_x, right_x)
                    && same_coordinate_array(file, left_y, right_y)
            }

            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
struct CoordinatesSignature {
    axes: [AxisSignature; 2],
}

#[derive(Clone, Debug)]
struct AxisSignature {
    name: String,
    length: usize,
    variable: Option<String>,
    first: Option<f64>,
    last: Option<f64>,
}

fn axis_compatible(file: &File, left: &AxisSignature, right: &AxisSignature) -> bool {
    if left.length != right.length {
        return false;
    }
    match (&left.variable, &right.variable) {
        (Some(left), Some(right)) if left == right => true,
        (Some(left), Some(right)) => same_coordinate_array(file, left, right),
        (None, None) => {
            let names_match = left.name.eq_ignore_ascii_case(&right.name)
                || (left.name.starts_with("Dimension ") && right.name.starts_with("Dimension "));
            if !names_match {
                return false;
            }
            match (left.first, left.last, right.first, right.last) {
                (Some(left_first), Some(left_last), Some(right_first), Some(right_last)) => {
                    close(left_first, right_first) && close(left_last, right_last)
                }
                (None, None, None, None) => true,
                _ => false,
            }
        }
        _ => false,
    }
}

impl File {
    pub(crate) fn spatial_signature(&self, source: &str, shape: &[usize]) -> SpatialSignature {
        if let Some(signature) = self.spatial_signatures.borrow().get(source) {
            return signature.clone();
        }
        let signature = compute_spatial_signature(self, source, shape);
        self.spatial_signatures
            .borrow_mut()
            .insert(source.to_owned(), signature.clone());
        signature
    }

    pub(crate) fn spatially_compatible(
        &self,
        left: &str,
        left_shape: &[usize],
        right: &str,
        right_shape: &[usize],
    ) -> bool {
        let key = if left <= right {
            (left.to_owned(), right.to_owned())
        } else {
            (right.to_owned(), left.to_owned())
        };
        if let Some(&compatible) = self.spatial_compatibility.borrow().get(&key) {
            return compatible;
        }
        let compatible = self
            .spatial_signature(left, left_shape)
            .compatible(self, &self.spatial_signature(right, right_shape));
        self.spatial_compatibility
            .borrow_mut()
            .insert(key, compatible);
        compatible
    }

    pub fn add_spectral_views(&mut self, defaults: SpectralDefaults) -> Result<()> {
        fn cubes(entry: &Entry, paths: &mut Vec<String>) {
            if matches!(
                &entry.kind,
                Kind::Dataset { shape, numeric: true } if shape.len() == 3 && !shape.contains(&0)
            ) {
                paths.push(entry.path.clone());
            }
            for child in &entry.children {
                cubes(child, paths);
            }
        }
        if !defaults.red_wavelength.is_finite()
            || defaults.red_wavelength <= 0.0
            || !defaults.nir_wavelength.is_finite()
            || defaults.nir_wavelength <= 0.0
            || !defaults.tolerance.is_finite()
            || defaults.tolerance < 0.0
            || defaults.rgb_presets.iter().any(|preset| {
                preset
                    .wavelengths()
                    .iter()
                    .any(|value| !value.is_finite() || *value <= 0.0)
            })
        {
            return Err(error("Invalid spectral preset wavelengths or tolerance"));
        }
        let mut sources = Vec::new();
        cubes(&self.tree, &mut sources);
        let mut spectral_cubes = Vec::new();
        let mut fallback_sources = Vec::new();
        for source in sources {
            if source.contains(MARKER) || self.is_derived_coordinate(&source) {
                continue;
            }
            let Ok(info) = self.dataset_info(&source) else {
                continue;
            };
            if !info.numeric || info.shape.len() != 3 || info.shape.contains(&0) {
                continue;
            }
            let shape = [info.shape[0], info.shape[1], info.shape[2]];
            if matches!(self.format, FileFormat::Envi | FileFormat::GeoTiff) && shape[0] == 3 {
                fallback_sources.push(source.clone());
            }
            if let Some(wavelengths) = self.spectral_wavelengths(&source).ok().flatten() {
                if wavelengths.len() == shape[0] {
                    spectral_cubes.push(SpectralCube {
                        source,
                        shape,
                        wavelengths,
                    });
                }
            }
        }
        let mut groups: Vec<Vec<SpectralCube>> = Vec::new();
        for cube in spectral_cubes {
            let target = groups.iter().position(|group| {
                group.iter().all(|existing| {
                    self.spatially_compatible(
                        &existing.source,
                        &existing.shape,
                        &cube.source,
                        &cube.shape,
                    )
                })
            });
            if let Some(index) = target {
                groups[index].push(cube);
            } else {
                groups.push(vec![cube]);
            }
        }

        let mut rgb_matched_sources = HashSet::new();
        for group in groups {
            if group.len() == 1 {
                let cube = &group[0];
                let mut matched_rgb = false;
                for preset in &defaults.rgb_presets {
                    if let Some(bands) =
                        match_rgb_preset(preset, &cube.wavelengths, defaults.tolerance)
                    {
                        matched_rgb = true;
                        if let Ok(recipe) =
                            DerivedRecipe::rgb_named(cube.source.clone(), preset.label(), bands)
                        {
                            let _ = self.add_derived_view(recipe);
                        }
                    }
                }
                if matched_rgb {
                    rgb_matched_sources.insert(cube.source.clone());
                }
                if defaults.normalized_difference {
                    if let Some((positive, negative)) =
                        nearest_normalized_difference_pair(&cube.wavelengths, &defaults)
                    {
                        let _ = self.add_derived_view(DerivedRecipe::normalized_difference(
                            cube.source.clone(),
                            positive,
                            negative,
                        ));
                    }
                }
            } else {
                let recipes = product_rgb_recipes(&group, &defaults);
                if !recipes.is_empty() {
                    for cube in &group {
                        rgb_matched_sources.insert(cube.source.clone());
                    }
                }
                for recipe in recipes {
                    let _ = self.add_derived_view(recipe);
                }
                if defaults.normalized_difference {
                    if let Some(recipe) = product_normalized_difference_recipe(&group, &defaults) {
                        let _ = self.add_derived_view(recipe);
                    }
                }
            }
        }
        for source in fallback_sources {
            if !rgb_matched_sources.contains(&source) {
                let _ = self.add_derived_view(DerivedRecipe::rgb(source, [0, 1, 2]));
            }
        }
        Ok(())
    }

    /// Band-center wavelengths in nm, only for a leading spectral coordinate.
    pub fn spectral_wavelengths(&self, source: &str) -> Result<Option<Vec<f64>>> {
        let info = self.dataset_info(source)?;
        if info.shape.len() != 3 {
            return Ok(None);
        }
        let axes = self.coordinate_axes(source)?;
        let Some(axis) = axes.first() else {
            return Ok(None);
        };
        let Some(path) = axis.variable.as_deref() else {
            return Ok(None);
        };
        let factor = match axis
            .units
            .as_deref()
            .map(str::trim)
            .map(str::to_lowercase)
            .as_deref()
        {
            Some("nm" | "nanometer" | "nanometers" | "nanometre" | "nanometres") => 1.0,
            Some(
                "um" | "µm" | "μm" | "micrometer" | "micrometers" | "micrometre" | "micrometres",
            ) => 1000.0,
            _ => return Ok(None),
        };
        let variable_shape = self.dataset_info(path)?.shape;
        let (start, count) = if variable_shape.len() == 2 {
            (vec![0, 0], vec![1, info.shape[0]])
        } else {
            (vec![0], vec![info.shape[0]])
        };
        let region =
            self.masked_region_with_encoding(path, &start, &count, ValueEncoding::Physical)?;
        if region
            .data
            .iter()
            .enumerate()
            .any(|(index, value)| region.is_missing(index) || !value.is_finite() || *value <= 0.0)
        {
            return Ok(None);
        }
        Ok(Some(
            region
                .data
                .into_iter()
                .map(|value| value * factor)
                .collect(),
        ))
    }
}

fn product_rgb_recipes(group: &[SpectralCube], defaults: &SpectralDefaults) -> Vec<DerivedRecipe> {
    let combined = combined_bands(group);
    let mut recipes = Vec::new();
    for preset in &defaults.rgb_presets {
        let channels = group
            .iter()
            .find_map(|cube| {
                match_rgb_preset(preset, &cube.wavelengths, defaults.tolerance)
                    .map(|bands| single_source_channels(&cube.source, bands))
            })
            .or_else(|| {
                match_rgb_preset(preset, &combined.0, defaults.tolerance).map(|indices| {
                    std::array::from_fn(|channel| {
                        let (source, band) = combined.1[indices[channel]];
                        (source.to_owned(), band)
                    })
                })
            });
        if let Some([red, green, blue]) = channels {
            if let Ok(recipe) = DerivedRecipe::rgb_product(
                preset.label(),
                [(&red.0, red.1), (&green.0, green.1), (&blue.0, blue.1)],
            ) {
                recipes.push(recipe);
            }
        }
    }
    recipes
}

fn product_normalized_difference_recipe(
    group: &[SpectralCube],
    defaults: &SpectralDefaults,
) -> Option<DerivedRecipe> {
    if let Some((cube, (positive, negative))) = group.iter().find_map(|cube| {
        nearest_normalized_difference_pair(&cube.wavelengths, defaults).map(|pair| (cube, pair))
    }) {
        return DerivedRecipe::normalized_difference_product(
            cube.source.clone(),
            positive,
            cube.source.clone(),
            negative,
        )
        .ok();
    }
    let combined = combined_bands(group);
    let positive = nearest_spectral_band(&combined.0, defaults.nir_wavelength, defaults.tolerance)?;
    let negative = nearest_spectral_band(&combined.0, defaults.red_wavelength, defaults.tolerance)?;
    let (positive_source, positive_band) = combined.1[positive];
    let (negative_source, negative_band) = combined.1[negative];
    if (positive_source, positive_band) == (negative_source, negative_band) {
        return None;
    }
    DerivedRecipe::normalized_difference_product(
        positive_source,
        positive_band,
        negative_source,
        negative_band,
    )
    .ok()
}

fn combined_bands(group: &[SpectralCube]) -> (Vec<f64>, Vec<(&str, usize)>) {
    let mut wavelengths = Vec::new();
    let mut bands = Vec::new();
    for cube in group {
        for (band, &wavelength) in cube.wavelengths.iter().enumerate() {
            wavelengths.push(wavelength);
            bands.push((cube.source.as_str(), band));
        }
    }
    (wavelengths, bands)
}

fn single_source_channels(source: &str, bands: [usize; 3]) -> [(String, usize); 3] {
    std::array::from_fn(|index| (source.to_owned(), bands[index]))
}

fn compute_spatial_signature(file: &File, source: &str, shape: &[usize]) -> SpatialSignature {
    let rows = shape.get(1).copied().unwrap_or(0);
    let cols = shape.get(2).copied().unwrap_or(0);
    let parent = parent_path(source).to_owned();
    let grandparent = (parent != "/").then(|| parent_path(&parent).to_owned());
    let geolocation = file.geolocation(source).ok().flatten().and_then(|geo| {
        if let Some(projected) = geo.projected {
            Some(GeolocationSignature::Projected {
                crs: projected.crs,
                x_metres: projected.x_metres_per_unit,
                y_metres: projected.y_metres_per_unit,
                x: projected.x,
                y: projected.y,
            })
        } else {
            Some(GeolocationSignature::Geographic {
                latitude: geo.latitude,
                longitude: geo.longitude,
            })
        }
    });
    let coordinates = file.coordinate_axes(source).ok().and_then(|axes| {
        (axes.len() >= 3).then(|| CoordinatesSignature {
            axes: [axis_signature(&axes[1]), axis_signature(&axes[2])],
        })
    });
    SpatialSignature {
        rows,
        cols,
        cross_source_registration: file.spatial_grid_allows_collocation(source),
        geolocation,
        coordinates,
        parent,
        grandparent,
    }
}

fn parent_path(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => parent,
        _ => "/",
    }
}

fn axis_signature(axis: &CoordinateAxis) -> AxisSignature {
    AxisSignature {
        name: axis.name.clone(),
        length: axis.length,
        variable: axis.variable.clone(),
        first: axis.first,
        last: axis.last,
    }
}

/// Shared coordinate identity is sufficient. Distinct arrays must agree over
/// their full domain, including validity, rather than at a few sample points.
fn same_coordinate_array(file: &File, left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let Ok(left_info) = file.dataset_info(left) else {
        return false;
    };
    let Ok(right_info) = file.dataset_info(right) else {
        return false;
    };
    let normalized = |shape: &[usize]| match shape {
        [1, length] => vec![*length],
        _ => shape.to_vec(),
    };
    let shape = normalized(&left_info.shape);
    if shape != normalized(&right_info.shape)
        || shape.is_empty()
        || shape.len() > 2
        || shape.contains(&0)
    {
        return false;
    }
    let Some(total) = shape
        .iter()
        .try_fold(1_usize, |n, &length| n.checked_mul(length))
    else {
        return false;
    };
    // Internal bounded-I/O invariant, below the backend region ceiling.
    const TILE_VALUES: usize = 65_536;
    let mut offset = 0;
    while offset < total {
        let (start, count) = if shape.len() == 1 {
            (vec![offset], vec![(total - offset).min(TILE_VALUES)])
        } else {
            let columns = shape[1];
            let row = offset / columns;
            let column = offset % columns;
            if column == 0 && columns <= TILE_VALUES {
                (
                    vec![row, 0],
                    vec![(shape[0] - row).min(TILE_VALUES / columns), columns],
                )
            } else {
                (
                    vec![row, column],
                    vec![1, (columns - column).min(TILE_VALUES)],
                )
            }
        };
        let read = |path: &str, native_shape: &[usize]| {
            let (mut start, mut count) = (start.clone(), count.clone());
            if native_shape.len() == 2 && shape.len() == 1 {
                start.insert(0, 0);
                count.insert(0, 1);
            }
            file.masked_region_with_encoding(path, &start, &count, ValueEncoding::Physical)
        };
        let (Ok(a), Ok(b)) = (read(left, &left_info.shape), read(right, &right_info.shape)) else {
            return false;
        };
        for (index, (&a_value, &b_value)) in a.data.iter().zip(&b.data).enumerate() {
            let a_valid = !a.is_missing(index) && a_value.is_finite();
            let b_valid = !b.is_missing(index) && b_value.is_finite();
            if a_valid != b_valid || (a_valid && !close(a_value, b_value)) {
                return false;
            }
        }
        offset += count.iter().product::<usize>();
    }
    true
}

fn close(left: f64, right: f64) -> bool {
    if !left.is_finite() || !right.is_finite() {
        return false;
    }
    let scale = left.abs().max(right.abs()).max(1.0);
    (left - right).abs() <= 1e-6 * scale
}
