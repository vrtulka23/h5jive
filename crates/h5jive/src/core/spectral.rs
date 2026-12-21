//! Bounded, collocated channel reads for virtual RGB views.
use super::*;

pub(crate) struct RgbSamples {
    pub(crate) bounds: [usize; 4],
    pub(crate) grid: [usize; 2],
    pub(crate) values: Vec<[f64; 3]>,
    pub(crate) missing: Vec<bool>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::{nearest_spectral_band, DerivedRecipe, DerivedSemantics};

    #[test]
    fn derived_normalized_difference_keeps_map_samples_and_coordinates() {
        let dir = std::env::temp_dir().join(format!("h5jive-derived-map-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("map.bsq");
        std::fs::write(dir.join("map.hdr"),"ENVI\nsamples = 2\nlines = 2\nbands = 2\ndata type = 5\nmap info = {Geographic Lat/Lon, 1, 1, 10, 45, 1, 1, WGS-84, units=Degrees}\n").unwrap();
        std::fs::write(
            &path,
            [3.0_f64; 4]
                .into_iter()
                .chain([1.0; 4])
                .flat_map(f64::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let mut file = File::open(&path).unwrap();
        let derived = file
            .add_derived_view(DerivedRecipe::normalized_difference("/map/data", 0, 1))
            .unwrap();
        let geo = file.geolocation(&derived).unwrap().unwrap();
        let mapped =
            load_map_data(&file, &MapLoadRequest::new(&derived, &[2, 2], &geo, 4)).unwrap();
        assert_eq!(mapped.points.len(), 4);
        assert!(mapped
            .points
            .iter()
            .all(|p| p.value == 0.5 && p.special.is_none()));
        assert!(mapped
            .points
            .iter()
            .any(|p| (p.latitude - 44.5).abs() < 1e-6 && (p.longitude - 10.5).abs() < 1e-6));
        drop(file);
        std::fs::remove_dir_all(dir).unwrap();
    }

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
}
