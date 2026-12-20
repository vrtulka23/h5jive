use super::*;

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

impl File {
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
        for source in sources {
            if source.contains(MARKER) || self.is_derived_coordinate(&source) {
                continue;
            }
            let wavelengths = self.spectral_wavelengths(&source).ok().flatten();
            let source_shape = match self.dataset_info(&source) {
                Ok(info) => info.shape,
                Err(_) => continue,
            };
            let mut matched_rgb = false;
            if let Some(wavelengths) = wavelengths.as_deref() {
                for preset in &defaults.rgb_presets {
                    if let Some(bands) = match_rgb_preset(preset, wavelengths, defaults.tolerance) {
                        matched_rgb = true;
                        if let Ok(recipe) =
                            DerivedRecipe::rgb_named(source.clone(), preset.label(), bands)
                        {
                            let _ = self.add_derived_view(recipe);
                        }
                    }
                }
            }
            if !matched_rgb
                && matches!(self.format, FileFormat::Envi | FileFormat::GeoTiff)
                && source_shape.first() == Some(&3)
            {
                let _ = self.add_derived_view(DerivedRecipe::rgb(source.clone(), [0, 1, 2]));
            }
            if defaults.normalized_difference {
                if let Some((positive, negative)) = wavelengths
                    .as_deref()
                    .and_then(|values| {
                        nearest_spectral_band(values, defaults.nir_wavelength, defaults.tolerance)
                            .zip(nearest_spectral_band(
                                values,
                                defaults.red_wavelength,
                                defaults.tolerance,
                            ))
                    })
                    .filter(|(positive, negative)| positive != negative)
                {
                    let _ = self.add_derived_view(DerivedRecipe::normalized_difference(
                        source, positive, negative,
                    ));
                }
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
