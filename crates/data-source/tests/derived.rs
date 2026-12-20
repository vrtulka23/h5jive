use h5jive_data::{
    DerivedRecipe, DerivedSemantics, File, OpenOptions, SpectralDefaults, ValueEncoding,
};
use std::path::PathBuf;

fn fixture() -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "h5jive-derived-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("source.nc");
    {
        let mut f = netcdf::create_with(&path, netcdf::Options::empty()).unwrap();
        for (name, n) in [("band", 4), ("row", 2), ("column", 3)] {
            f.add_dimension(name, n).unwrap();
        }
        let mut wavelength = f.add_variable::<f64>("band", &["band"]).unwrap();
        wavelength.put_attribute("units", "nm").unwrap();
        let mut lat = f.add_variable::<f64>("latitude", &["row"]).unwrap();
        lat.put_attribute("units", "degrees_north").unwrap();
        let mut lon = f.add_variable::<f64>("longitude", &["column"]).unwrap();
        lon.put_attribute("units", "degrees_east").unwrap();
        let mut data = f
            .add_variable::<i16>("data", &["band", "row", "column"])
            .unwrap();
        data.put_attribute("coordinates", "latitude longitude")
            .unwrap();
        data.put_attribute("scale_factor", 0.1_f64).unwrap();
        data.put_attribute("add_offset", 1.0_f64).unwrap();
        data.put_attribute("_FillValue", -999_i16).unwrap();
        f.enddef().unwrap();
        f.variable_mut("band")
            .unwrap()
            .put_values(&[479.0, 569.0, 658.0, 847.0], ..)
            .unwrap();
        f.variable_mut("latitude")
            .unwrap()
            .put_values(&[50.0, 49.0], ..)
            .unwrap();
        f.variable_mut("longitude")
            .unwrap()
            .put_values(&[10.0, 11.0, 12.0], ..)
            .unwrap();
        f.variable_mut("data")
            .unwrap()
            .put_values(
                &[
                    1_i16, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 16, 10, 0, -10, -999, 20, 30, 30, 0,
                    -10, 40, 40, 50,
                ],
                ..,
            )
            .unwrap();
    }
    (dir, path)
}

#[test]
fn virtual_recipes_read_physical_regions_masks_and_statistics_without_files() {
    let (dir, path) = fixture();
    let original = std::fs::read(&path).unwrap();
    let mut file = File::open(&path).unwrap();
    let recipe = DerivedRecipe::normalized_difference("/data", 3, 2);
    let derived = file.add_derived_view(recipe.clone()).unwrap();
    assert_eq!(file.dataset_info(&derived).unwrap().shape, [2, 3]);
    assert_eq!(
        file.dataset_info(&derived).unwrap().stored_byte_size,
        Some(0)
    );
    for encoding in [ValueEncoding::Stored, ValueEncoding::Physical] {
        let r = file
            .cf_region_with_encoding(&derived, &[0, 0], &[2, 3], encoding)
            .unwrap();
        assert_eq!(r.missing, [false, false, true, true, false, false]);
        assert!((r.values[0] - 1.0 / 3.0).abs() < 1e-14); // offset must be applied before the ratio
        assert_eq!(r.values[1], 0.0);
        assert!((r.values[4] - 0.25).abs() < 1e-14);
        let slice = file
            .masked_region_with_encoding(&derived, &[1, 1], &[1, 2], encoding)
            .unwrap();
        assert_eq!(slice.shape, [1, 2]);
        assert_eq!(slice.missing.unwrap(), [false, false]);
    }
    assert_eq!(file.statistics(&derived, 6).unwrap().valid, 4);
    assert_eq!(file.coordinate_axes(&derived).unwrap().len(), 2);
    assert_eq!(
        file.geolocation(&derived).unwrap().unwrap().latitude,
        "/latitude"
    );
    assert!(file
        .attributes(&derived)
        .unwrap()
        .iter()
        .any(|a| a.name == "units" && a.value == "1"));
    assert!(file.validate_cell_edit(&derived, "1").is_err());
    drop(file);
    let reopened = File::open(&path).unwrap();
    assert!(
        (reopened.region(&derived, &[0, 0], &[1, 1]).unwrap().data[0] - 1.0 / 3.0).abs() < 1e-14
    );
    assert_eq!(
        reopened.spectral_wavelengths("/data").unwrap().unwrap(),
        [479.0, 569.0, 658.0, 847.0]
    );
    drop(reopened);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn virtual_rgb_regions_preserve_channel_order_and_reject_invalid_recipes() {
    let (dir, path) = fixture();
    let mut file = File::open(&path).unwrap();
    let recipe = DerivedRecipe::rgb("/data", [2, 1, 0]);
    let rgb = file.add_derived_view(recipe.clone()).unwrap();
    assert_eq!(DerivedRecipe::from_path(&rgb), Some(recipe));
    assert_eq!(file.derived_semantics(&rgb), Some(DerivedSemantics::Rgb));
    assert_eq!(file.derived_component_count(&rgb).unwrap(), 3);
    assert_eq!(file.dataset_info(&rgb).unwrap().shape, [3, 2, 3]);
    assert_eq!(file.coordinate_axes(&rgb).unwrap()[0].name, "RGB channel");
    let region = file.region(&rgb, &[1, 0, 0], &[2, 1, 2]).unwrap();
    for (a, b) in region.data.iter().zip([2.1, 2.2, 1.1, 1.2]) {
        assert!((a - b).abs() < 1e-14);
    }
    let component = file
        .derived_component_region(&rgb, 1, &[0, 0], &[1, 2])
        .unwrap();
    assert_eq!(component.data, [2.1, 2.2]);
    for invalid in [
        DerivedRecipe::rgb("/data", [0, 1, 4]),
        DerivedRecipe::normalized_difference("/data", 1, 1),
    ] {
        assert!(file.add_derived_view(invalid).is_err());
    }
    assert!(file.region(&rgb, &[0, 0, 0], &[4, 1, 1]).is_err());
    assert!(file.region(&rgb, &[0, 0, 0], &[1, 0, 1]).is_err());
    assert!(file.values(&rgb, 1).is_err());
    assert!(file
        .add_derived_view(DerivedRecipe::rgb(rgb, [0, 1, 2]))
        .is_err());
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn derived_recipe_registry_rejects_unknown_and_noncanonical_paths() {
    let recipe =
        DerivedRecipe::new("/data", "rgb", vec!["2".into(), "1".into(), "0".into()]).unwrap();
    assert_eq!(recipe, DerivedRecipe::rgb("/data", [2, 1, 0]));
    assert!(DerivedRecipe::new("/data", "unknown", Vec::new()).is_err());
    assert!(DerivedRecipe::from_path("/data/@h5jive/rgb/02/1/0").is_none());
    assert!(DerivedRecipe::from_path("/data/@h5jive/rgb_component/2/1/0/1").is_none());
}

#[test]
fn spectral_discovery_uses_defaults_and_three_band_fallback() {
    let (dir, path) = fixture();
    let options = OpenOptions {
        spectral: Some(SpectralDefaults {
            wavelengths: [658.0, 569.0, 479.0, 847.0],
            tolerance: 30.0,
            normalized_difference: true,
        }),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    let views = file.derived_views();
    assert!(views.contains(&DerivedRecipe::rgb("/data", [2, 1, 0])));
    assert!(views.contains(&DerivedRecipe::normalized_difference("/data", 3, 2)));
    assert_eq!(
        file.derived_semantics(&DerivedRecipe::normalized_difference("/data", 3, 2).path()),
        Some(DerivedSemantics::Scalar)
    );
    drop(file);

    let fallback = dir.join("fallback.bsq");
    std::fs::write(
        dir.join("fallback.hdr"),
        "ENVI\nsamples = 2\nlines = 1\nbands = 3\ndata type = 1\nbyte order = 0\n",
    )
    .unwrap();
    std::fs::write(&fallback, [1_u8, 2, 3, 4, 5, 6]).unwrap();
    let fallback_file = File::open_with_options(&fallback, options).unwrap();
    assert!(fallback_file
        .derived_views()
        .contains(&DerivedRecipe::rgb("/fallback/data", [0, 1, 2])));
    assert_eq!(fallback_file.derived_views().len(), 1);
    drop(fallback_file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn malformed_wavelength_metadata_does_not_fail_opening() {
    let dir =
        std::env::temp_dir().join(format!("h5jive-derived-wavelength-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("malformed.nc");
    {
        let mut f = netcdf::create_with(&path, netcdf::Options::empty()).unwrap();
        for (name, length) in [("slots", 1), ("band", 4), ("row", 2), ("column", 3)] {
            f.add_dimension(name, length).unwrap();
        }
        let mut wavelength = f.add_variable::<f64>("band", &["slots", "band"]).unwrap();
        wavelength.put_attribute("units", "nm").unwrap();
        let mut lat = f.add_variable::<f64>("latitude", &["row"]).unwrap();
        lat.put_attribute("units", "degrees_north").unwrap();
        let mut lon = f.add_variable::<f64>("longitude", &["column"]).unwrap();
        lon.put_attribute("units", "degrees_east").unwrap();
        let mut data = f
            .add_variable::<f64>("data", &["band", "row", "column"])
            .unwrap();
        data.put_attribute("coordinates", "latitude longitude")
            .unwrap();
        f.enddef().unwrap();
        f.variable_mut("band")
            .unwrap()
            .put_values(&[479.0, 569.0, 658.0, f64::NAN], ..)
            .unwrap();
        f.variable_mut("latitude")
            .unwrap()
            .put_values(&[50.0, 49.0], ..)
            .unwrap();
        f.variable_mut("longitude")
            .unwrap()
            .put_values(&[10.0, 11.0, 12.0], ..)
            .unwrap();
        f.variable_mut("data")
            .unwrap()
            .put_values(&[1.0; 24], ..)
            .unwrap();
    }
    let options = OpenOptions {
        spectral: Some(SpectralDefaults {
            wavelengths: [658.0, 569.0, 479.0, 847.0],
            tolerance: 30.0,
            normalized_difference: true,
        }),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    assert!(file.derived_views().is_empty());
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn spectral_discovery_converts_micrometre_leading_coordinates() {
    let dir =
        std::env::temp_dir().join(format!("h5jive-derived-micrometre-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("micrometre.nc");
    {
        let mut f = netcdf::create_with(&path, netcdf::Options::empty()).unwrap();
        for (name, length) in [("slots", 1), ("band", 4), ("row", 2), ("column", 3)] {
            f.add_dimension(name, length).unwrap();
        }
        let mut wavelength = f.add_variable::<f64>("band", &["slots", "band"]).unwrap();
        wavelength.put_attribute("units", "um").unwrap();
        let mut lat = f.add_variable::<f64>("latitude", &["row"]).unwrap();
        lat.put_attribute("units", "degrees_north").unwrap();
        let mut lon = f.add_variable::<f64>("longitude", &["column"]).unwrap();
        lon.put_attribute("units", "degrees_east").unwrap();
        let mut data = f
            .add_variable::<f64>("data", &["band", "row", "column"])
            .unwrap();
        data.put_attribute("coordinates", "latitude longitude")
            .unwrap();
        f.enddef().unwrap();
        f.variable_mut("band")
            .unwrap()
            .put_values(&[0.479, 0.569, 0.658, 0.847], ..)
            .unwrap();
        f.variable_mut("latitude")
            .unwrap()
            .put_values(&[50.0, 49.0], ..)
            .unwrap();
        f.variable_mut("longitude")
            .unwrap()
            .put_values(&[10.0, 11.0, 12.0], ..)
            .unwrap();
        f.variable_mut("data")
            .unwrap()
            .put_values(&[1.0; 24], ..)
            .unwrap();
    }
    let options = OpenOptions {
        spectral: Some(SpectralDefaults {
            wavelengths: [658.0, 569.0, 479.0, 847.0],
            tolerance: 30.0,
            normalized_difference: true,
        }),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    let views = file.derived_views();
    assert!(views.contains(&DerivedRecipe::rgb("/data", [2, 1, 0])));
    assert!(views.contains(&DerivedRecipe::normalized_difference("/data", 3, 2)));
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn normalized_difference_avoids_overflow_and_masks_zero_denominators() {
    let dir = std::env::temp_dir().join(format!("h5jive-derived-overflow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("values.bsq");
    std::fs::write(dir.join("values.hdr"),"ENVI\nsamples = 3\nlines = 1\nbands = 2\ndata type = 5\ninterleave = bsq\nbyte order = 0\n").unwrap();
    std::fs::write(
        &path,
        [1.5e308_f64, 1.0, f64::NAN, 0.5e308, -1.0, 2.0]
            .into_iter()
            .flat_map(f64::to_le_bytes)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let file = File::open(&path).unwrap();
    let recipe = DerivedRecipe::normalized_difference("/values/data", 0, 1);
    let region = file
        .masked_region(&recipe.path(), &[0, 0], &[1, 3])
        .unwrap();
    assert!((region.data[0] - 0.5).abs() < 1e-14);
    assert_eq!(region.missing.unwrap(), [false, true, true]);
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn virtual_recipes_keep_projected_axes_and_reject_band_varying_coordinates() {
    let dir =
        std::env::temp_dir().join(format!("h5jive-derived-projection-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for moving in [false, true] {
        let path = dir.join(if moving { "moving.nc" } else { "projected.nc" });
        {
            let mut f = netcdf::create_with(&path, netcdf::Options::empty()).unwrap();
            for name in ["band", "y", "x"] {
                f.add_dimension(name, 2).unwrap();
            }
            if moving {
                for (name, unit) in [("latitude", "degrees_north"), ("longitude", "degrees_east")] {
                    let mut coordinate = f.add_variable::<f64>(name, &["band", "y", "x"]).unwrap();
                    coordinate.put_attribute("units", unit).unwrap();
                }
            } else {
                for (name, role) in [
                    ("x", "projection_x_coordinate"),
                    ("y", "projection_y_coordinate"),
                ] {
                    let mut coordinate = f.add_variable::<f64>(name, &[name]).unwrap();
                    coordinate.put_attribute("standard_name", role).unwrap();
                    coordinate.put_attribute("units", "m").unwrap();
                }
                let mut crs = f.add_variable::<i32>("crs", &[]).unwrap();
                crs.put_attribute("grid_mapping_name", "transverse_mercator")
                    .unwrap();
                for (name, value) in [
                    ("longitude_of_central_meridian", 9.0),
                    ("latitude_of_projection_origin", 0.0),
                    ("scale_factor_at_central_meridian", 0.9996),
                    ("false_easting", 500000.0),
                    ("false_northing", 0.0),
                    ("semi_major_axis", 6378137.0),
                    ("inverse_flattening", 298.257223563),
                ] {
                    crs.put_attribute(name, value).unwrap();
                }
            }
            let mut data = f.add_variable::<f64>("data", &["band", "y", "x"]).unwrap();
            data.put_attribute(
                if moving {
                    "coordinates"
                } else {
                    "grid_mapping"
                },
                if moving { "latitude longitude" } else { "crs" },
            )
            .unwrap();
        }
        let mut file = File::open(&path).unwrap();
        let result = file.add_derived_view(DerivedRecipe::normalized_difference("/data", 1, 0));
        if moving {
            assert!(result.is_err());
        } else {
            let derived = result.unwrap();
            let geo = file
                .geolocation(&derived)
                .unwrap()
                .unwrap()
                .projected
                .unwrap();
            assert_eq!((geo.x_axis, geo.y_axis), (1, 0));
            assert_eq!(
                file.geolocation_with_rules(&derived, &[])
                    .unwrap()
                    .unwrap()
                    .projected
                    .unwrap()
                    .x_axis,
                1
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn virtual_namespace_keeps_native_groups_and_hdf5_views_read_only() {
    let dir = std::env::temp_dir().join(format!("h5jive-derived-native-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("native.h5");
    let native = "/group/@h5jive/rgb/0/1/2";
    {
        let f = hdf5_metno::File::create(&path).unwrap();
        f.create_group("/group/@h5jive/rgb/0/1")
            .unwrap()
            .new_dataset::<f64>()
            .shape([1])
            .create("2")
            .unwrap()
            .write_raw(&[42.0])
            .unwrap();
        f.new_dataset::<f64>()
            .shape([2, 1, 1])
            .create("cube")
            .unwrap()
            .write_raw(&[3.0, 1.0])
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    assert!(file.derived_recipe(native).is_none());
    assert_eq!(file.values(native, 1).unwrap().data, [42.0]);
    let derived = file
        .add_derived_view(DerivedRecipe::normalized_difference("/cube", 0, 1))
        .unwrap();
    assert!(file
        .validate_cell_edit(&derived, "4")
        .unwrap_err()
        .to_string()
        .contains("read-only"));
    let recipes = file.derived_views();
    file.release_for_metadata_edit().unwrap();
    assert_eq!(file.derived_views(), recipes);
    drop(file);
    let mut reopened = File::open(&path).unwrap();
    for recipe in recipes {
        reopened.add_derived_view(recipe).unwrap();
    }
    assert_eq!(reopened.values(&derived, 1).unwrap().data, [0.5]);
    drop(reopened);
    std::fs::remove_dir_all(dir).unwrap();
}
