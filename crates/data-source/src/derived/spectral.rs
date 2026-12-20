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
    signature: Option<SpatialSignature>,
}

#[derive(Clone, Debug)]
pub(crate) struct SpatialSignature {
    rows: usize,
    cols: usize,
    geolocation: Option<GeolocationSignature>,
    coordinates: Option<CoordinatesSignature>,
    parent: String,
    grandparent: Option<String>,
}

impl SpatialSignature {
    pub(crate) fn compatible(&self, other: &Self) -> bool {
        if self.rows != other.rows || self.cols != other.cols {
            return false;
        }
        match (&self.geolocation, &other.geolocation) {
            (Some(left), Some(right)) => left.compatible(right),
            (None, None) => self.coordinates_compatible(other),
            _ => false,
        }
    }

    fn coordinates_compatible(&self, other: &Self) -> bool {
        let (Some(left), Some(right)) = (&self.coordinates, &other.coordinates) else {
            return false;
        };
        if !left
            .axes
            .iter()
            .zip(&right.axes)
            .all(|(left, right)| axis_compatible(left, right))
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
        samples: Option<Vec<(f64, f64)>>,
    },
    Projected {
        crs: ProjectedCrs,
        x_metres: f64,
        y_metres: f64,
        x: String,
        y: String,
        x_samples: Option<Vec<f64>>,
        y_samples: Option<Vec<f64>>,
    },
}

impl GeolocationSignature {
    fn compatible(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Geographic {
                    latitude: left_latitude,
                    longitude: left_longitude,
                    samples: left_samples,
                },
                Self::Geographic {
                    latitude: right_latitude,
                    longitude: right_longitude,
                    samples: right_samples,
                },
            ) => match (left_samples, right_samples) {
                (Some(left), Some(right)) => same_pairs(left, right),
                _ => left_latitude == right_latitude && left_longitude == right_longitude,
            },
            (
                Self::Projected {
                    crs: left_crs,
                    x_metres: left_x_metres,
                    y_metres: left_y_metres,
                    x: left_x,
                    y: left_y,
                    x_samples: left_x_samples,
                    y_samples: left_y_samples,
                },
                Self::Projected {
                    crs: right_crs,
                    x_metres: right_x_metres,
                    y_metres: right_y_metres,
                    x: right_x,
                    y: right_y,
                    x_samples: right_x_samples,
                    y_samples: right_y_samples,
                },
            ) => {
                left_crs == right_crs
                    && close(*left_x_metres, *right_x_metres)
                    && close(*left_y_metres, *right_y_metres)
                    && match (
                        left_x_samples,
                        right_x_samples,
                        left_y_samples,
                        right_y_samples,
                    ) {
                        (Some(left_x), Some(right_x), Some(left_y), Some(right_y)) => {
                            same_floats(left_x, right_x) && same_floats(left_y, right_y)
                        }
                        _ => left_x == right_x && left_y == right_y,
                    }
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
    samples: Option<Vec<f64>>,
}

fn axis_compatible(left: &AxisSignature, right: &AxisSignature) -> bool {
    if left.length != right.length {
        return false;
    }
    match (&left.variable, &right.variable) {
        (Some(left), Some(right)) if left == right => true,
        (Some(_), Some(_)) => match (&left.samples, &right.samples) {
            (Some(left), Some(right)) => same_floats(left, right),
            _ => false,
        },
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
                        signature: None,
                    });
                }
            }
        }
        if spectral_cubes.len() > 1 {
            for cube in &mut spectral_cubes {
                cube.signature = Some(self.spatial_signature(&cube.source, &cube.shape));
            }
        }
        let mut groups: Vec<Vec<SpectralCube>> = Vec::new();
        for cube in spectral_cubes {
            let target = cube.signature.as_ref().and_then(|signature| {
                groups.iter().position(|group| {
                    group.iter().all(|existing| {
                        existing
                            .signature
                            .as_ref()
                            .is_some_and(|other| other.compatible(signature))
                    })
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
                x_samples: sample_vector(file, &projected.x),
                y_samples: sample_vector(file, &projected.y),
                x: projected.x,
                y: projected.y,
            })
        } else {
            Some(GeolocationSignature::Geographic {
                samples: sample_geographic_pairs(file, &geo.latitude, &geo.longitude, rows, cols),
                latitude: geo.latitude,
                longitude: geo.longitude,
            })
        }
    });
    let coordinates = file.coordinate_axes(source).ok().and_then(|axes| {
        (axes.len() >= 3).then(|| CoordinatesSignature {
            axes: [
                axis_signature(file, &axes[1]),
                axis_signature(file, &axes[2]),
            ],
        })
    });
    SpatialSignature {
        rows,
        cols,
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

fn axis_signature(file: &File, axis: &CoordinateAxis) -> AxisSignature {
    AxisSignature {
        name: axis.name.clone(),
        length: axis.length,
        variable: axis.variable.clone(),
        first: axis.first,
        last: axis.last,
        samples: axis
            .variable
            .as_deref()
            .and_then(|path| sample_axis(file, path, axis.length)),
    }
}

fn sample_vector(file: &File, path: &str) -> Option<Vec<f64>> {
    let info = file.dataset_info(path).ok()?;
    let length = match info.shape.as_slice() {
        [length] | [1, length] => *length,
        _ => return None,
    };
    sample_axis(file, path, length)
}

fn sample_axis(file: &File, path: &str, length: usize) -> Option<Vec<f64>> {
    if length == 0 {
        return None;
    }
    let shape = file.dataset_info(path).ok()?.shape;
    let rank = match shape.as_slice() {
        [size] if *size == length => 1,
        [1, size] if *size == length => 2,
        _ => return None,
    };
    let mut values = Vec::with_capacity(3);
    for index in [0, length / 2, length - 1] {
        let (start, count) = if rank == 2 {
            (vec![0, index], vec![1, 1])
        } else {
            (vec![index], vec![1])
        };
        let region = file
            .region_with_encoding(path, &start, &count, ValueEncoding::Physical)
            .ok()?;
        let value = *region.data.first()?;
        if !value.is_finite() {
            return None;
        }
        values.push(value);
    }
    Some(values)
}

fn sample_geographic_pairs(
    file: &File,
    latitude: &str,
    longitude: &str,
    rows: usize,
    cols: usize,
) -> Option<Vec<(f64, f64)>> {
    if rows == 0 || cols == 0 {
        return None;
    }
    let latitude_shape = file.dataset_info(latitude).ok()?.shape;
    let longitude_shape = file.dataset_info(longitude).ok()?.shape;
    if latitude_shape.as_slice() == [rows] && longitude_shape.as_slice() == [cols] {
        let latitudes = sample_axis(file, latitude, rows)?;
        let longitudes = sample_axis(file, longitude, cols)?;
        return Some(latitudes.into_iter().zip(longitudes).collect());
    }
    if latitude_shape.as_slice() == [rows, cols] && longitude_shape.as_slice() == [rows, cols] {
        let positions = [
            (0, 0),
            (0, cols - 1),
            (rows / 2, cols / 2),
            (rows - 1, 0),
            (rows - 1, cols - 1),
        ];
        let mut pairs = Vec::with_capacity(positions.len());
        for (row, column) in positions {
            pairs.push((
                read_cell(file, latitude, row, column)?,
                read_cell(file, longitude, row, column)?,
            ));
        }
        return Some(pairs);
    }
    None
}

fn read_cell(file: &File, path: &str, row: usize, column: usize) -> Option<f64> {
    let region = file
        .region_with_encoding(path, &[row, column], &[1, 1], ValueEncoding::Physical)
        .ok()?;
    let value = *region.data.first()?;
    value.is_finite().then_some(value)
}

fn close(left: f64, right: f64) -> bool {
    if !left.is_finite() || !right.is_finite() {
        return false;
    }
    let scale = left.abs().max(right.abs()).max(1.0);
    (left - right).abs() <= 1e-6 * scale
}

fn same_floats(left: &[f64], right: &[f64]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(&a, &b)| close(a, b))
}

fn same_pairs(left: &[(f64, f64)], right: &[(f64, f64)]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(&(a, b), &(c, d))| close(a, c) && close(b, d))
}
