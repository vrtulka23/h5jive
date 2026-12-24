//! Bounded, collocated channel reads for virtual RGB views.
use super::*;
use h5jive_data::{percentile, AttributeValue, DerivedRecipe};
use std::sync::Arc;

pub(crate) type RgbLimits = [(f64, f64); 3];

#[derive(Clone)]
pub(crate) struct RgbSamples {
    pub(crate) bounds: [usize; 4],
    pub(crate) grid: [usize; 2],
    pub(crate) values: Vec<[f64; 3]>,
    pub(crate) missing: Vec<bool>,
}

/// Immutable RGB composite view request captured from applied UI state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RgbRequest {
    pub(crate) selection: Selection,
    pub(crate) version: DatasetVersion,
    pub(crate) bounds: [usize; 4],
    pub(crate) grid: [usize; 2],
    pub(crate) max_cells: usize,
    pub(crate) display: RgbDisplayPreference,
    pub(crate) stretch_sample_budget: usize,
}

pub(crate) struct PreparedRgb {
    pub(crate) display: RgbDisplay,
    pub(crate) samples: RgbSamples,
    pub(crate) limits: RgbLimits,
}

impl RgbRequest {
    pub(crate) fn stretch_key(&self) -> RgbStretchSampleKey {
        RgbStretchSampleKey {
            version: self.version,
            path: self.selection.path.clone(),
            max_cells: self.stretch_sample_budget,
        }
    }

    pub(crate) fn should_cache_stretch_samples(
        &self,
        display: RgbDisplay,
        rows: usize,
        columns: usize,
    ) -> bool {
        display.stretch != RgbStretch::Fixed
            && self.bounds == [0, rows, 0, columns]
            && self.grid == fixed_sample_grid(rows, columns, self.stretch_sample_budget)
    }

    pub(crate) fn prepare(
        &self,
        file: &File,
        before_stretch_limits: impl FnOnce(&File, RgbDisplay, &RgbStretchSampleKey, &RgbSamples),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PreparedRgb, String> {
        if cancelled() {
            return Err("RGB loading cancelled".into());
        }
        let display = resolve_rgb_display(file, &self.selection.path, self.display);
        let samples = load_rgb_samples(
            file,
            &self.selection.path,
            self.bounds,
            self.grid,
            self.max_cells,
            cancelled,
        )?;
        let stretch_key = self.stretch_key();
        before_stretch_limits(file, display, &stretch_key, &samples);
        let limits = rgb_stretch_limits(file, display, stretch_key.clone(), cancelled)?;
        Ok(PreparedRgb {
            display,
            samples,
            limits,
        })
    }
}

pub(crate) fn resolve_rgb_display(
    file: &File,
    path: &str,
    preference: RgbDisplayPreference,
) -> RgbDisplay {
    let source = DerivedRecipe::from_path(path)
        .map(|recipe| recipe.source().to_owned())
        .unwrap_or_else(|| path.to_owned());
    let attributes = file.attributes(&source).unwrap_or_default();
    preference.resolve(attributes_declare_reflectance(&attributes))
}

pub(crate) fn attributes_declare_reflectance(attributes: &[AttributeValue]) -> bool {
    attributes.iter().any(|attribute| {
        let name = attribute.name.trim().to_ascii_lowercase();
        let value = attribute.value.trim().to_ascii_lowercase();
        match name.as_str() {
            "units" => {
                value.contains("reflectance")
                    || matches!(value.as_str(), "1" | "dimensionless" | "unitless")
            }
            "short_name" | "standard_name" | "long_name" | "data format" | "title" => {
                value.contains("reflectance")
            }
            _ => false,
        }
    })
}

pub(crate) fn load_rgb_samples(
    file: &File,
    path: &str,
    bounds: [usize; 4],
    grid: [usize; 2],
    max_cells: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<RgbSamples, String> {
    if cancelled() {
        return Err("RGB loading cancelled".into());
    }
    let shape = file.dataset_info(path).map_err(|e| e.to_string())?.shape;
    if shape.len() != 3 || shape[0] != 3 {
        return Err("RGB requires a three-channel recipe".into());
    }
    let total = grid[0]
        .checked_mul(grid[1])
        .ok_or("RGB sample size overflow")?;
    if total == 0 || total > max_cells {
        return Err("RGB sample budget exceeds the requested limit".into());
    }
    let mut values = vec![[0.0; 3]; total];
    let mut missing = vec![false; total];
    for channel in 0..3 {
        if cancelled() {
            return Err("RGB loading cancelled".into());
        }
        let slice = TableSlice {
            row_axis: Some(1),
            column_axis: 2,
            pinned: vec![channel, 0, 0],
        };
        let image = load_heatmap_overview_with_cancel(
            file,
            path,
            &shape,
            &slice,
            bounds,
            grid,
            h5jive_data::ValueEncoding::Physical,
            cancelled,
        )?;
        for i in 0..total {
            values[i][channel] = image.values[i];
            missing[i] |= image.specials[i].is_some();
        }
    }
    Ok(RgbSamples {
        bounds,
        grid,
        values,
        missing,
    })
}

pub(crate) fn validate_rgb_display(display: RgbDisplay) -> Result<(), String> {
    let percentiles_valid = (0.0..=100.0).contains(&display.lower_percentile)
        && (0.0..=100.0).contains(&display.upper_percentile)
        && display.lower_percentile < display.upper_percentile;
    let fixed_valid = display.fixed_lower.is_finite()
        && display.fixed_upper.is_finite()
        && display.fixed_lower < display.fixed_upper;
    let gamma_valid = display.gamma.is_finite() && (0.1..=5.0).contains(&display.gamma);
    if percentiles_valid && fixed_valid && gamma_valid {
        Ok(())
    } else {
        Err("Invalid RGB display settings".into())
    }
}

pub(crate) fn rgb_channel_limits(
    samples: &RgbSamples,
    display: RgbDisplay,
    cancelled: &dyn Fn() -> bool,
) -> Result<RgbLimits, String> {
    match display.stretch {
        RgbStretch::Fixed => Ok([(display.fixed_lower, display.fixed_upper); 3]),
        RgbStretch::PerChannelPercentile => {
            let mut limits = [(0.0, 0.0); 3];
            let mut valid = Vec::new();
            for channel in 0..3 {
                if cancelled() {
                    return Err("RGB rendering cancelled".into());
                }
                valid.clear();
                for (values, missing) in samples.values.iter().zip(&samples.missing) {
                    if !*missing {
                        valid.push(values[channel]);
                    }
                }
                valid.sort_unstable_by(f64::total_cmp);
                limits[channel] = (
                    percentile(&valid, display.lower_percentile / 100.0),
                    percentile(&valid, display.upper_percentile / 100.0),
                );
            }
            Ok(limits)
        }
        RgbStretch::SharedPercentile => {
            let mut valid = Vec::with_capacity(samples.values.len() * 3);
            for (index, (values, missing)) in
                samples.values.iter().zip(&samples.missing).enumerate()
            {
                if index % 65536 == 0 && cancelled() {
                    return Err("RGB rendering cancelled".into());
                }
                if !*missing {
                    valid.extend_from_slice(values);
                }
            }
            valid.sort_unstable_by(f64::total_cmp);
            let range = (
                percentile(&valid, display.lower_percentile / 100.0),
                percentile(&valid, display.upper_percentile / 100.0),
            );
            Ok([range; 3])
        }
    }
}

pub(crate) fn load_rgb_stretch_samples(
    file: &File,
    path: &str,
    max_cells: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<RgbSamples, String> {
    if cancelled() {
        return Err("RGB stretch loading cancelled".into());
    }
    let shape = file.dataset_info(path).map_err(|e| e.to_string())?.shape;
    if shape.len() != 3 || shape[0] != 3 {
        return Err("RGB requires a three-channel recipe".into());
    }
    let grid = fixed_sample_grid(shape[1], shape[2], max_cells);
    if grid.contains(&0) {
        return Err("RGB stretch sample budget is zero".into());
    }
    load_rgb_samples(
        file,
        path,
        [0, shape[1], 0, shape[2]],
        grid,
        max_cells,
        cancelled,
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RgbStretchSampleKey {
    pub(crate) version: DatasetVersion,
    pub(crate) path: String,
    pub(crate) max_cells: usize,
}

impl RgbStretchSampleKey {
    fn cache_key(&self) -> String {
        format!(
            "{}\0{}\0{:?}\0{}",
            self.path, self.version.revision, self.version.encoding, self.max_cells
        )
    }
}

fn rgb_stretch_samples(
    file: &File,
    key: &RgbStretchSampleKey,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<RgbSamples>, String> {
    file.shared_artifact("rgb-stretch", key.cache_key(), || {
        load_rgb_stretch_samples(file, &key.path, key.max_cells, cancelled)
            .map_err(h5jive_data::DataError)
    })
    .map_err(|error| error.to_string())
}

pub(crate) fn cache_rgb_stretch_samples(
    file: &File,
    key: &RgbStretchSampleKey,
    samples: &RgbSamples,
) -> Result<Arc<RgbSamples>, String> {
    file.shared_artifact("rgb-stretch", key.cache_key(), || Ok(samples.clone()))
        .map_err(|error| error.to_string())
}

pub(crate) fn rgb_stretch_limits(
    file: &File,
    display: RgbDisplay,
    key: RgbStretchSampleKey,
    cancelled: &dyn Fn() -> bool,
) -> Result<RgbLimits, String> {
    validate_rgb_display(display)?;
    if display.stretch == RgbStretch::Fixed {
        return Ok([(display.fixed_lower, display.fixed_upper); 3]);
    }
    let samples = rgb_stretch_samples(file, &key, cancelled)?;
    rgb_channel_limits(&samples, display, cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::{nearest_spectral_band, DerivedRecipe, DerivedSemantics};

    #[test]
    fn derived_rgb_map_preserves_channels_collocation_and_cancellation() {
        let dir =
            std::env::temp_dir().join(format!("h5jive-derived-rgb-map-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("colors.bsq");
        std::fs::write(
            dir.join("colors.hdr"),
            "ENVI\nsamples = 2\nlines = 2\nbands = 3\ndata type = 5\ndata ignore value = -999\nmap info = {Geographic Lat/Lon, 1, 1, 10, 45, 1, 1, WGS-84, units=Degrees}\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            [
                1.0_f64,
                2.0,
                3.0,
                -999.0,
                10.0,
                f64::NAN,
                30.0,
                40.0,
                100.0,
                200.0,
                300.0,
                400.0,
            ]
            .into_iter()
            .flat_map(f64::to_le_bytes)
            .collect::<Vec<_>>(),
        )
        .unwrap();
        let mut file = File::open(&path).unwrap();
        let rgb = file
            .add_derived_view(DerivedRecipe::rgb("/colors/data", [0, 1, 2]))
            .unwrap();
        assert_eq!(file.derived_semantics(&rgb), Some(DerivedSemantics::Rgb));
        assert_eq!(file.derived_component_count(&rgb).unwrap(), 3);
        let geo = file.geolocation(&rgb).unwrap().unwrap();
        let shape = file.dataset_info(&rgb).unwrap().shape;
        assert_eq!(shape, [3, 2, 2]);
        let request = MapLoadRequest::new(&rgb, &shape[1..], &geo, 4);
        let mapped = load_map_data_with_cancel(&file, &request, &|| false).unwrap();
        assert_eq!(mapped.points.len(), 4);
        assert_eq!(mapped.points[1].special, Some(SpecialValue::Nan));
        assert_eq!(mapped.points[3].special, Some(SpecialValue::Fill));
        let samples = mapped.rgb_samples.unwrap();
        assert_eq!(samples.values[0], [1.0, 10.0, 100.0]);
        assert_eq!(samples.values[2], [3.0, 30.0, 300.0]);
        assert_eq!(samples.missing, [false, true, false, true]);
        assert_eq!(samples.values[3], [-999.0; 3]);
        assert!(load_map_data_with_cancel(&file, &request, &|| true).is_err());
        drop(file);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn derived_rgb_map_aggregates_across_chunk_boundaries() {
        let dir =
            std::env::temp_dir().join(format!("h5jive-derived-rgb-chunks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chunks.bsq");
        std::fs::write(
            dir.join("chunks.hdr"),
            "ENVI\nsamples = 2\nlines = 600\nbands = 3\ndata type = 2\ninterleave = bsq\nbyte order = 0\nmap info = {Geographic Lat/Lon, 1, 1, 10, 45, 0.001, 0.001, WGS-84, units=Degrees}\n",
        )
        .unwrap();
        let mut bytes = Vec::with_capacity(600 * 2 * 3 * 2);
        for band in 0..3_i16 {
            for row in 0..600_i16 {
                for column in 0..2_i16 {
                    let value = band * 10_000 + row * 2 + column + 1;
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
        std::fs::write(&path, bytes).unwrap();
        let mut file = File::open(&path).unwrap();
        let rgb = file
            .add_derived_view(DerivedRecipe::rgb("/chunks/data", [0, 1, 2]))
            .unwrap();
        let geo = file.geolocation(&rgb).unwrap().unwrap();
        let shape = file.dataset_info(&rgb).unwrap().shape;
        let request = MapLoadRequest::new(&rgb, &shape[1..], &geo, 4);
        let mapped = load_map_data_with_cancel(&file, &request, &|| false).unwrap();
        assert!(mapped.aggregated);
        assert_eq!(
            mapped
                .points
                .iter()
                .map(|point| point.value)
                .collect::<Vec<_>>(),
            [300.0, 301.0, 900.0, 901.0]
        );
        let samples = mapped.rgb_samples.unwrap();
        assert_eq!(
            samples.values,
            [
                [300.0, 10_300.0, 20_300.0],
                [301.0, 10_301.0, 20_301.0],
                [900.0, 10_900.0, 20_900.0],
                [901.0, 10_901.0, 20_901.0],
            ]
        );
        assert_eq!(samples.missing, [false; 4]);
        drop(file);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wavelength_selection_honors_units_ready_centers_and_tolerance() {
        let wavelengths = [479.1, 569.2, 658.3, 847.4, f64::NAN];
        assert_eq!(nearest_spectral_band(&wavelengths, 658.0, 1.0), Some(2));
        assert_eq!(nearest_spectral_band(&wavelengths, 847.0, 1.0), Some(3));
        assert_eq!(nearest_spectral_band(&wavelengths, 1000.0, 30.0), None);
        assert_eq!(nearest_spectral_band(&[], 658.0, 30.0), None);
    }

    #[test]
    fn rgb_samples_are_collocated_bounded_and_cancellable() {
        let dir = std::env::temp_dir().join(format!("h5jive-rgb-samples-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rgb.bsq");
        std::fs::write(dir.join("rgb.hdr"),"ENVI\nsamples = 3\nlines = 2\nbands = 3\ndata type = 2\nbyte order = 0\ndata ignore value = -999\n").unwrap();
        std::fs::write(
            &path,
            [
                1_i16, 2, 3, 4, 5, -999, 11, 12, 13, 14, 15, 16, 21, 22, 23, 24, 25, 26,
            ]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>(),
        )
        .unwrap();
        let file = File::open(&path).unwrap();
        let recipe = DerivedRecipe::rgb("/rgb/data", [0, 1, 2]);
        let samples =
            load_rgb_samples(&file, &recipe.path(), [0, 2, 0, 3], [1, 2], 2, &|| false).unwrap();
        assert_eq!(samples.values.len(), 2);
        assert_eq!(samples.values[0], [4.0, 14.0, 24.0]);
        assert_eq!(samples.missing, [false, true]);
        assert_eq!(samples.values[1], [-999.0; 3]);
        assert!(
            load_rgb_samples(&file, &recipe.path(), [0, 2, 0, 3], [2, 3], 2, &|| false).is_err()
        );
        assert!(
            load_rgb_samples(&file, &recipe.path(), [0, 2, 0, 3], [1, 2], 2, &|| true).is_err()
        );
        drop(file);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rgb_display_auto_uses_reflectance_metadata_and_explicit_overrides() {
        let attribute = |name: &str, value: &str| AttributeValue {
            name: name.into(),
            value: value.into(),
            float_values: None,
        };
        assert!(attributes_declare_reflectance(&[attribute(
            "short_name",
            "surface_reflectance"
        )]));
        assert!(attributes_declare_reflectance(&[attribute(
            "units",
            "dimensionless"
        )]));
        assert!(!attributes_declare_reflectance(&[
            attribute("units", "W/m^2/sr/nm"),
            attribute(
                "data format",
                "binary, unit: at-sensor-radiance in W/m^2/sr/nm"
            ),
        ]));
        let preference = RgbDisplayPreference {
            stretch: RgbStretchPreference::Auto,
            lower_percentile: 2.0,
            upper_percentile: 98.0,
            fixed_lower: 0.0,
            fixed_upper: 1.0,
            transfer: RgbTransfer::Srgb,
            gamma: 2.2,
        };
        assert_eq!(preference.resolve(true).stretch, RgbStretch::Fixed);
        assert_eq!(
            preference.resolve(false).stretch,
            RgbStretch::PerChannelPercentile
        );
        let shared = RgbDisplayPreference {
            stretch: RgbStretchPreference::SharedPercentile,
            ..preference
        };
        assert_eq!(shared.resolve(false).stretch, RgbStretch::SharedPercentile);
        let fixed = RgbDisplayPreference {
            stretch: RgbStretchPreference::Fixed,
            ..preference
        };
        assert_eq!(fixed.resolve(false).stretch, RgbStretch::Fixed);
        let per_channel = RgbDisplayPreference {
            stretch: RgbStretchPreference::PerChannelPercentile,
            ..preference
        };
        assert_eq!(
            per_channel.resolve(true).stretch,
            RgbStretch::PerChannelPercentile
        );

        let directory =
            std::env::temp_dir().join(format!("h5jive-rgb-reflectance-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("reflectance.h5");
        {
            let file = hdf5_metno::File::create(&path).unwrap();
            let dataset = file
                .new_dataset::<f32>()
                .shape([3, 1, 1])
                .create("reflectance")
                .unwrap();
            dataset.write_raw(&[0.1_f32, 0.2, 0.3]).unwrap();
            dataset
                .new_attr::<hdf5_metno::types::VarLenAscii>()
                .create("short_name")
                .unwrap()
                .write_scalar(
                    &hdf5_metno::types::VarLenAscii::from_ascii("surface_reflectance").unwrap(),
                )
                .unwrap();

            let dataset = file
                .new_dataset::<f32>()
                .shape([3, 1, 1])
                .create("radiance")
                .unwrap();
            dataset.write_raw(&[0.1_f32, 0.2, 0.3]).unwrap();
            dataset
                .new_attr::<hdf5_metno::types::VarLenAscii>()
                .create("units")
                .unwrap()
                .write_scalar(&hdf5_metno::types::VarLenAscii::from_ascii("W/m^2/sr/nm").unwrap())
                .unwrap();
        }
        let file = File::open(&path).unwrap();
        let recipe = DerivedRecipe::rgb("/reflectance", [0, 1, 2]);
        let display = resolve_rgb_display(&file, &recipe.path(), preference);
        assert_eq!(display.stretch, RgbStretch::Fixed);
        assert_eq!(display.fixed_lower, 0.0);
        assert_eq!(display.fixed_upper, 1.0);
        let radiance = DerivedRecipe::rgb("/radiance", [0, 1, 2]);
        let display = resolve_rgb_display(&file, &radiance.path(), preference);
        assert_eq!(display.stretch, RgbStretch::PerChannelPercentile);
        let display = resolve_rgb_display(&file, &radiance.path(), shared);
        assert_eq!(display.stretch, RgbStretch::SharedPercentile);
        drop(file);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rgb_stretch_limits_sample_the_whole_dataset_and_reuse_the_cache() {
        let directory =
            std::env::temp_dir().join(format!("h5jive-rgb-stretch-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("stretch.h5");
        {
            let file = hdf5_metno::File::create(&path).unwrap();
            let row = [10.0_f32, 10.0, 200.0, 200.0];
            let values: Vec<f32> = row.iter().chain(&row).copied().collect();
            let mut data = Vec::new();
            for _ in 0..3 {
                data.extend_from_slice(&values);
            }
            file.new_dataset::<f32>()
                .shape([3, 2, 4])
                .create("cube")
                .unwrap()
                .write_raw(&data)
                .unwrap();
        }
        let mut file = File::open(&path).unwrap();
        let rgb = file
            .add_derived_view(DerivedRecipe::rgb("/cube", [0, 1, 2]))
            .unwrap();
        let display = RgbDisplay {
            stretch: RgbStretch::SharedPercentile,
            lower_percentile: 2.0,
            upper_percentile: 98.0,
            fixed_lower: 0.0,
            fixed_upper: 1.0,
            transfer: RgbTransfer::Srgb,
            gamma: 2.2,
        };
        let key = RgbStretchSampleKey {
            version: DatasetVersion::default(),
            path: rgb.clone(),
            max_cells: 64,
        };
        let first_samples = rgb_stretch_samples(&file, &key, &|| false).unwrap();
        let limits = rgb_stretch_limits(&file, display, key.clone(), &|| false).unwrap();
        assert_eq!(limits, [(10.0, 200.0); 3]);
        let cached = rgb_stretch_limits(&file, display, key.clone(), &|| false).unwrap();
        assert_eq!(cached, limits);
        let second_file = File::open(&path).unwrap();
        let second_samples = rgb_stretch_samples(&second_file, &key, &|| false).unwrap();
        assert!(
            Arc::ptr_eq(&first_samples, &second_samples),
            "stretch samples must be shared across file opens"
        );

        let fixed = RgbDisplay {
            stretch: RgbStretch::Fixed,
            ..display
        };
        let fixed_limits = rgb_stretch_limits(
            &file,
            fixed,
            RgbStretchSampleKey {
                version: DatasetVersion::default(),
                path: rgb,
                max_cells: 64,
            },
            &|| true,
        )
        .unwrap();
        assert_eq!(fixed_limits, [(0.0, 1.0); 3]);
        assert!(rgb_stretch_limits(
            &file,
            display,
            RgbStretchSampleKey {
                version: DatasetVersion::default(),
                path: "/@h5jive/rgb/cube/0%2C1%2C2".into(),
                max_cells: 64,
            },
            &|| true,
        )
        .is_err());
        drop(second_file);
        drop(file);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rgb_request_admits_stretch_cache_before_resolving_limits() {
        let workspace = h5jive_data::TempWorkspace::new("rgb-request-cache-test").unwrap();
        let path = workspace.path().join("stretch.h5");
        {
            let file = hdf5_metno::File::create(&path).unwrap();
            let row = [10.0_f32, 10.0, 200.0, 200.0];
            let values: Vec<f32> = row.iter().chain(&row).copied().collect();
            let mut data = Vec::new();
            for _ in 0..3 {
                data.extend_from_slice(&values);
            }
            file.new_dataset::<f32>()
                .shape([3, 2, 4])
                .create("cube")
                .unwrap()
                .write_raw(&data)
                .unwrap();
        }
        let mut file = File::open(&path).unwrap();
        let rgb = file
            .add_derived_view(DerivedRecipe::rgb("/cube", [0, 1, 2]))
            .unwrap();
        let stretch_budget = 64;
        let grid = fixed_sample_grid(2, 4, stretch_budget);
        let request = RgbRequest {
            selection: Selection { file: 0, path: rgb },
            version: DatasetVersion::default(),
            bounds: [0, 2, 0, 4],
            grid,
            max_cells: grid[0] * grid[1],
            display: RgbDisplayPreference {
                stretch: RgbStretchPreference::SharedPercentile,
                lower_percentile: 2.0,
                upper_percentile: 98.0,
                fixed_lower: 0.0,
                fixed_upper: 1.0,
                transfer: RgbTransfer::Srgb,
                gamma: 2.2,
            },
            stretch_sample_budget: stretch_budget,
        };
        let mut admitted = false;
        let prepared = request
            .prepare(
                &file,
                |file, _display, key, samples| {
                    admitted = true;
                    cache_rgb_stretch_samples(file, key, samples).unwrap();
                },
                &|| false,
            )
            .unwrap();
        assert!(admitted);
        assert_eq!(prepared.limits, [(10.0, 200.0); 3]);
        let cached = rgb_stretch_samples(&file, &request.stretch_key(), &|| {
            panic!("stretch limits read samples instead of using the admitted cache")
        })
        .unwrap();
        assert_eq!(cached.values, prepared.samples.values);
    }
}
