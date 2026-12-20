use super::*;

#[derive(Clone, Copy, Debug)]
pub struct SpectralDefaults {
    pub wavelengths: [f64; 4],
    pub tolerance: f64,
    pub normalized_difference: bool,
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
        if defaults
            .wavelengths
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
            || !defaults.tolerance.is_finite()
            || defaults.tolerance < 0.0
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
            let matched: Vec<_> = defaults
                .wavelengths
                .iter()
                .map(|&target| {
                    wavelengths.as_ref().and_then(|values| {
                        nearest_spectral_band(values, target, defaults.tolerance)
                    })
                })
                .collect();
            let source_shape = match self.dataset_info(&source) {
                Ok(info) => info.shape,
                Err(_) => continue,
            };
            let rgb = matched[0]
                .zip(matched[1])
                .zip(matched[2])
                .map(|((red, green), blue)| [red, green, blue])
                .or_else(|| {
                    (matches!(self.format, FileFormat::Envi | FileFormat::GeoTiff)
                        && source_shape.first() == Some(&3))
                    .then_some([0, 1, 2])
                });
            if let Some(bands) = rgb {
                let _ = self.add_derived_view(DerivedRecipe::rgb(source.clone(), bands));
            }
            if defaults.normalized_difference {
                if let Some((positive, negative)) = matched[3]
                    .zip(matched[0])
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
