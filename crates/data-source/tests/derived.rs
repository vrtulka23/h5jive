use h5jive_data::{
    DerivedRecipe, DerivedSemantics, File, Kind, OpenOptions, RgbPreset, SpectralDefaults,
    TempWorkspace, ValueEncoding,
};
use std::io::Write as _;
use std::path::PathBuf;
use zip::write::{FileOptions, ZipWriter};

#[test]
fn rgb_joint_masks_match_regions_components_and_statistics() {
    let workspace = TempWorkspace::new("rgb-joint-masks").unwrap();
    let path = workspace.path().join("scene.bsq");
    std::fs::write(
        workspace.path().join("scene.hdr"),
        "ENVI\nsamples = 4\nlines = 1\nbands = 3\ndata type = 5\ndata ignore value = -999\n",
    )
    .unwrap();
    std::fs::write(
        &path,
        [
            1.0_f64,
            -999.0,
            3.0,
            4.0,
            11.0,
            12.0,
            f64::NAN,
            14.0,
            21.0,
            22.0,
            23.0,
            f64::INFINITY,
        ]
        .into_iter()
        .flat_map(f64::to_le_bytes)
        .collect::<Vec<_>>(),
    )
    .unwrap();
    let file = File::open(&path).unwrap();
    let recipes = [
        DerivedRecipe::rgb("/scene/data", [0, 1, 2]),
        DerivedRecipe::rgb_named("/scene/data", "Named", [0, 1, 2]).unwrap(),
        DerivedRecipe::rgb_product(
            "Product",
            [("/scene/data", 0), ("/scene/data", 1), ("/scene/data", 2)],
        )
        .unwrap(),
    ];
    for recipe in recipes {
        let whole = file
            .masked_region(&recipe.path(), &[0, 0, 0], &[3, 1, 4])
            .unwrap();
        for channel in 0..3 {
            let partial = file
                .masked_region(&recipe.path(), &[channel, 0, 0], &[1, 1, 4])
                .unwrap();
            let component = file
                .derived_component_region(&recipe.path(), channel, &[0, 0], &[1, 4])
                .unwrap();
            for pixel in 0..4 {
                for (region, i) in [
                    (&whole, channel * 4 + pixel),
                    (&partial, pixel),
                    (&component, pixel),
                ] {
                    assert_eq!(region.is_missing(i), pixel != 0);
                    if pixel == 0 {
                        assert_eq!(region.data[i], [1.0, 11.0, 21.0][channel]);
                    } else if pixel == 1 {
                        assert_eq!(region.data[i], -999.0);
                    } else if pixel == 2 {
                        assert!(region.data[i].is_nan());
                    } else {
                        assert_eq!(region.data[i], f64::INFINITY);
                    }
                }
            }
        }
        let statistics = file.statistics(&recipe.path(), 12).unwrap();
        assert_eq!(statistics.valid, 3);
        assert_eq!(statistics.mean, Some(11.0));
        assert_eq!(statistics.fill, 3);
        assert_eq!(statistics.nan, 3);
        assert_eq!(statistics.positive_infinity, 3);
    }
}

#[test]
fn normalized_difference_preserves_fill_and_keeps_undefined_results_nan() {
    let workspace = TempWorkspace::new("derived-fill-classes").unwrap();
    let path = workspace.path().join("scene.bsq");
    std::fs::write(
        workspace.path().join("scene.hdr"),
        "ENVI\nsamples = 7\nlines = 1\nbands = 2\ndata type = 5\ndata ignore value = -999\n",
    )
    .unwrap();
    std::fs::write(
        &path,
        [
            3.0_f64,
            -999.0,
            3.0,
            f64::NAN,
            1.0,
            1.0,
            -999.0,
            1.0,
            2.0,
            -999.0,
            2.0,
            -1.0,
            1.0,
            f64::NAN,
        ]
        .into_iter()
        .flat_map(f64::to_le_bytes)
        .collect::<Vec<_>>(),
    )
    .unwrap();
    let file = File::open(&path).unwrap();
    for recipe in [
        DerivedRecipe::normalized_difference("/scene/data", 0, 1),
        DerivedRecipe::normalized_difference_product("/scene/data", 0, "/scene/data", 1).unwrap(),
    ] {
        for region in [
            file.region(&recipe.path(), &[0, 0], &[1, 7]).unwrap(),
            file.masked_region(&recipe.path(), &[0, 0], &[1, 7])
                .unwrap(),
        ] {
            assert_eq!(region.fill_value, Some(-999.0));
            assert_eq!(
                region.missing.as_deref(),
                Some(&[false, true, true, true, true, false, true][..])
            );
            assert_eq!(region.data[0], 0.5);
            assert_eq!(region.data[5], 0.0);
            for index in [1, 2, 6] {
                assert_eq!(region.data[index], -999.0);
            }
            assert!(region.data[3].is_nan(), "Source NaN remains NaN");
            assert!(region.data[4].is_nan(), "Zero denominator remains NaN");
        }
        let statistics = file.statistics(&recipe.path(), 7).unwrap();
        assert_eq!(
            (statistics.valid, statistics.fill, statistics.nan),
            (2, 3, 2)
        );
        assert_eq!(statistics.mean, Some(0.25));
    }
}

#[test]
fn rgb_fill_propagation_preserves_valid_physical_values_equal_to_the_marker() {
    let workspace = TempWorkspace::new("rgb-fill-collision").unwrap();
    let path = workspace.path().join("scene.h5");
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file
            .new_dataset::<f64>()
            .shape([3, 1, 3])
            .create("cube")
            .unwrap();
        dataset
            .write_raw(&[1.0, 0.0, 3.0, 1.0, 2.0, 4.0, 1.0, 3.0, 5.0])
            .unwrap();
        dataset
            .new_attr::<f64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&0.0)
            .unwrap();
        dataset
            .new_attr::<f64>()
            .create("add_offset")
            .unwrap()
            .write_scalar(&-1.0)
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    let recipe = DerivedRecipe::rgb("/cube", [0, 1, 2]);
    for channel in 0..3 {
        for region in [
            file.masked_region(&recipe.path(), &[channel, 0, 0], &[1, 1, 3])
                .unwrap(),
            file.derived_component_region(&recipe.path(), channel, &[0, 0], &[1, 3])
                .unwrap(),
        ] {
            assert_eq!(region.data[..2], [0.0, 0.0]);
            assert!(!region.is_missing(0), "Physical zero remains valid");
            assert!(
                region.is_missing(1),
                "Source fill masks the whole RGB pixel"
            );
            assert!(!region.is_missing(2));
            assert_eq!(region.fill_value, Some(0.0));
        }
    }
    let statistics = file.statistics(&recipe.path(), 9).unwrap();
    assert_eq!(
        (statistics.valid, statistics.fill, statistics.nan),
        (6, 3, 0)
    );
    assert_eq!(statistics.mean, Some(1.5));
}

#[test]
fn virtual_root_groups_preserve_native_attributes_and_reject_collisions() {
    let workspace = TempWorkspace::new("derived-native-groups").unwrap();
    let path = workspace.path().join("native.h5");
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let group = file.create_group("/@h5jive/views").unwrap();
        group
            .new_attr::<i32>()
            .create("native_attribute")
            .unwrap()
            .write_scalar(&42)
            .unwrap();
        group
            .new_dataset::<f64>()
            .shape([1])
            .create("native_child")
            .unwrap()
            .write_raw(&[7.0])
            .unwrap();
        file.create_group("/Derived")
            .unwrap()
            .new_attr::<i32>()
            .create("ordinary_group")
            .unwrap()
            .write_scalar(&9)
            .unwrap();
        file.new_dataset::<f64>()
            .shape([3, 1, 1])
            .create("cube")
            .unwrap()
            .write_raw(&[3.0, 1.0, 2.0])
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    let attributes = file.attributes("/@h5jive/views").unwrap();
    assert!(attributes
        .iter()
        .any(|a| a.name == "native_attribute" && a.value == "42"));
    let before = format!("{:?}", file.tree);
    let product =
        DerivedRecipe::rgb_product("Product", [("/cube", 0), ("/cube", 1), ("/cube", 2)]).unwrap();
    assert!(file
        .add_derived_view(product)
        .unwrap_err()
        .to_string()
        .contains("native file object"));
    assert_eq!(format!("{:?}", file.tree), before);
    assert!(file.derived_views().is_empty());
    assert_eq!(
        file.values("/@h5jive/views/native_child", 1).unwrap().data,
        [7.0]
    );
    let single = file
        .add_derived_view(DerivedRecipe::normalized_difference("/cube", 0, 1))
        .unwrap();
    let native = file
        .tree
        .children
        .iter()
        .find(|entry| entry.path == "/Derived")
        .unwrap();
    assert!(native.children.is_empty());
    assert!(file
        .attributes("/Derived")
        .unwrap()
        .iter()
        .any(|a| a.name == "ordinary_group"));
    assert!(file
        .tree
        .children
        .iter()
        .any(|entry| entry.path == "/cube/@h5jive/views"
            && entry.children.iter().any(|entry| entry.path == single)));
    assert_eq!(file.attributes("/cube/@h5jive/views").unwrap().len(), 2);
}

#[test]
fn derived_products_validate_entire_coordinate_arrays_and_validity() {
    let workspace = TempWorkspace::new("derived-complete-grid-validation").unwrap();
    for (name, grid, rows, columns, changed, delta, missing) in [
        ("axis-value", false, 1, 7, 1, 0.5, 0),
        ("axis-next-tile", false, 1, 65_540, 65_537, 0.5, 0),
        ("grid-value", true, 3, 7, 1, 0.5, 0),
        ("axis-validity", false, 1, 7, 1, 0.0, 1),
        ("grid-validity", true, 3, 7, 1, 0.0, 1),
        ("equal-axes", false, 1, 7, 1, 0.0, 0),
        ("equal-grids", true, 3, 7, 1, 0.0, 0),
        ("equal-validity", true, 3, 7, 1, 0.0, 2),
    ] {
        let path = workspace.path().join(format!("{name}.nc"));
        {
            let mut file = netcdf::create_with(&path, netcdf::Options::empty()).unwrap();
            file.add_dimension("band", 3).unwrap();
            file.add_dimension("row", rows).unwrap();
            file.add_dimension("column", columns).unwrap();
            file.add_variable::<f64>("band", &["band"])
                .unwrap()
                .put_attribute("units", "nm")
                .unwrap();
            for suffix in ["a", "b"] {
                for (role, dimension, units) in [
                    ("latitude", "row", "degrees_north"),
                    ("longitude", "column", "degrees_east"),
                ] {
                    let dimensions: &[&str] = if grid {
                        &["row", "column"]
                    } else {
                        std::slice::from_ref(&dimension)
                    };
                    let mut coordinate = file
                        .add_variable::<f64>(&format!("{role}_{suffix}"), dimensions)
                        .unwrap();
                    coordinate.put_attribute("units", units).unwrap();
                    coordinate.put_attribute("_FillValue", -9999.0_f64).unwrap();
                }
                file.add_variable::<f64>(suffix, &["band", "row", "column"])
                    .unwrap()
                    .put_attribute(
                        "coordinates",
                        format!("latitude_{suffix} longitude_{suffix}").as_str(),
                    )
                    .unwrap();
            }
            file.enddef().unwrap();
            file.variable_mut("band")
                .unwrap()
                .put_values(&[490.0, 560.0, 665.0], ..)
                .unwrap();
            for suffix in ["a", "b"] {
                let latitude = vec![50.0; if grid { rows * columns } else { rows }];
                let mut longitude = (0..if grid { rows * columns } else { columns })
                    .map(|i| 10.0 + (i % columns) as f64 * 0.001)
                    .collect::<Vec<_>>();
                if suffix == "b" {
                    longitude[changed] += delta;
                }
                if missing == 2 || (missing == 1 && suffix == "b") {
                    longitude[changed] = -9999.0;
                }
                file.variable_mut(&format!("latitude_{suffix}"))
                    .unwrap()
                    .put_values(&latitude, ..)
                    .unwrap();
                file.variable_mut(&format!("longitude_{suffix}"))
                    .unwrap()
                    .put_values(&longitude, ..)
                    .unwrap();
                file.variable_mut(suffix)
                    .unwrap()
                    .put_values(
                        &vec![if suffix == "a" { 3.0 } else { 1.0 }; 3 * rows * columns],
                        ..,
                    )
                    .unwrap();
            }
        }
        let mut file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: Some(spectral_defaults()),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let compatible = delta == 0.0 && missing != 1;
        assert_eq!(
            file.derived_views()
                .iter()
                .any(|recipe| recipe.operation_id() == "rgb_product"),
            compatible,
            "automatic discovery: {name}"
        );
        let rgb = DerivedRecipe::rgb_product("Mixed", [("/a", 0), ("/b", 1), ("/a", 2)]).unwrap();
        let normalized = DerivedRecipe::normalized_difference_product("/a", 0, "/b", 1).unwrap();
        for recipe in [rgb, normalized] {
            let result = file.add_derived_view(recipe);
            assert_eq!(result.is_ok(), compatible, "{name}: {result:?}");
            if let Err(error) = result {
                assert!(error.to_string().contains("compatible spatial coordinates"));
            }
        }
    }
}

#[test]
fn enmap_sensor_grids_do_not_form_cross_detector_products() {
    let workspace = TempWorkspace::new("enmap-sensor-registration").unwrap();
    for polygon in [false, true] {
        let path = workspace.path().join(if polygon {
            "approximate.zip"
        } else {
            "sensor-only.zip"
        });
        let mut writer = ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (stem, wavelengths) in [
            ("VNIR", &[490, 560, 665, 842][..]),
            ("SWIR", &[1200, 1600, 1650, 2200][..]),
        ] {
            writer
                .start_file(format!("{stem}.hdr"), FileOptions::<()>::default())
                .unwrap();
            let header = format!("ENVI\nsamples = 3\nlines = 2\nbands = 4\ndata type = 4\ninterleave = bsq\nmap info = {{Arbitrary, 1, 1, 0, 0, 1, 1, 0, North}}\nwavelength units = nm\nwavelength = {{{}}}\n", wavelengths.iter().map(i32::to_string).collect::<Vec<_>>().join(", "));
            writer.write_all(header.as_bytes()).unwrap();
            writer
                .start_file(format!("{stem}.bsq"), FileOptions::<()>::default())
                .unwrap();
            writer
                .write_all(
                    &(1..=24)
                        .flat_map(|i| (i as f32).to_le_bytes())
                        .collect::<Vec<_>>(),
                )
                .unwrap();
        }
        if polygon {
            writer
                .start_file("metadata.xml", FileOptions::<()>::default())
                .unwrap();
            writer
                .write_all(
                    b"<metadata><processingLevel>L1B</processingLevel><boundingPolygon>\
<point><frame>upper_left</frame><latitude>50</latitude><longitude>10</longitude></point>\
<point><frame>upper_right</frame><latitude>50</latitude><longitude>11</longitude></point>\
<point><frame>lower_left</frame><latitude>49</latitude><longitude>10</longitude></point>\
<point><frame>lower_right</frame><latitude>49</latitude><longitude>11</longitude></point>\
</boundingPolygon></metadata>",
                )
                .unwrap();
        }
        writer.finish().unwrap();
        let mut file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: Some(spectral_defaults()),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let views = file.derived_views();
        assert!(views
            .iter()
            .any(|recipe| recipe.label().starts_with("True Color")));
        assert!(views
            .iter()
            .any(|recipe| recipe.label().starts_with("SWIR Geology")));
        assert!(!views
            .iter()
            .any(|recipe| recipe.label().starts_with("Moisture False Color")));
        assert!(views
            .iter()
            .all(|recipe| !recipe.operation_id().ends_with("_product")));
        assert_eq!(file.geolocation("/VNIR/data").unwrap().is_some(), polygon);
        if polygon {
            assert!(file
                .attributes("/VNIR/data")
                .unwrap()
                .iter()
                .any(|a| a.name == "geolocation_method" && a.value.contains("Approximate")));
            // These reconstructed coordinates are identical, yet the source
            // detector pixels are not known to be registered.
            let a = file.values("/VNIR/derived/latitude", 6).unwrap();
            let b = file.values("/SWIR/derived/latitude", 6).unwrap();
            assert_eq!(a.data, b.data);
        }
        let moisture = DerivedRecipe::rgb_product(
            "Moisture False Color",
            [("/SWIR/data", 1), ("/VNIR/data", 3), ("/VNIR/data", 2)],
        )
        .unwrap();
        let normalized =
            DerivedRecipe::normalized_difference_product("/SWIR/data", 1, "/VNIR/data", 2).unwrap();
        for recipe in [moisture, normalized] {
            assert!(file
                .add_derived_view(recipe)
                .unwrap_err()
                .to_string()
                .contains("compatible spatial coordinates"));
        }
        let same_detector = DerivedRecipe::rgb_product(
            "Same detector",
            [("/VNIR/data", 2), ("/VNIR/data", 1), ("/VNIR/data", 0)],
        )
        .unwrap();
        let path = file.add_derived_view(same_detector).unwrap();
        assert_eq!(
            file.region(&path, &[0, 0, 0], &[3, 1, 1]).unwrap().data,
            [13.0, 7.0, 1.0]
        );
    }
}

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

fn default_rgb_presets() -> Vec<RgbPreset> {
    [
        ("True Color", [665.0, 560.0, 490.0]),
        ("False Color Vegetation", [842.0, 665.0, 560.0]),
        ("Agriculture", [842.0, 560.0, 490.0]),
        ("SWIR Geology", [2200.0, 1650.0, 1200.0]),
        ("Moisture False Color", [1600.0, 842.0, 665.0]),
    ]
    .into_iter()
    .map(|(label, wavelengths)| RgbPreset::new(label, wavelengths).unwrap())
    .collect()
}

fn spectral_defaults() -> SpectralDefaults {
    SpectralDefaults {
        rgb_presets: default_rgb_presets(),
        normalized_difference: true,
        red_wavelength: 658.0,
        nir_wavelength: 847.0,
        tolerance: 30.0,
    }
}

fn write_enmap_cube(
    writer: &mut ZipWriter<std::fs::File>,
    stem: &str,
    wavelengths: &[f64],
    easting: f64,
    value_offset: f32,
) {
    let entries = [
        (
            format!("{stem}.hdr"),
            format!(
                "ENVI\nsamples = 3\nlines = 2\nbands = {}\nheader offset = 0\ndata type = 4\ninterleave = bsq\nbyte order = 0\nwavelength = {{{}}}\nwavelength units = nm\nmap info = {{UTM, 1, 1, {easting}, 5942535, 30, 30, 32, North, WGS-84}}\n",
                wavelengths.len(),
                wavelengths
                    .iter()
                    .map(f64::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .into_bytes(),
            true,
        ),
        (format!("{stem}.bsq"), Vec::new(), false),
    ];
    for (name, content, is_header) in entries {
        writer
            .start_file(
                name,
                FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        if is_header {
            writer.write_all(&content).unwrap();
        } else {
            for band in 0..wavelengths.len() {
                for pixel in 0..6 {
                    let value = value_offset + ((band + 1) * 100 + pixel) as f32;
                    writer.write_all(&value.to_le_bytes()).unwrap();
                }
            }
        }
    }
}

fn write_enmap_product_zip(
    workspace: &TempWorkspace,
    vnir_easting: f64,
    swir_easting: f64,
) -> PathBuf {
    let path = workspace.path().join("enmap-product.zip");
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = ZipWriter::new(file);
    write_enmap_cube(
        &mut writer,
        "SPECTRAL_IMAGE_VNIR",
        &[490.0, 560.0, 665.0, 842.0],
        vnir_easting,
        0.0,
    );
    write_enmap_cube(
        &mut writer,
        "SPECTRAL_IMAGE_SWIR",
        &[1200.0, 1600.0, 1650.0, 2200.0],
        swir_easting,
        500.0,
    );
    writer.finish().unwrap();
    path
}

fn write_grouped_netcdf_cube(
    file: &mut netcdf::FileMut,
    group: &str,
    wavelengths: &[f64],
    values: f64,
) {
    {
        let mut group = file.add_group(group).unwrap();
        group
            .add_dimension("wavelength", wavelengths.len())
            .unwrap();
        group.add_dimension("row", 2).unwrap();
        group.add_dimension("column", 3).unwrap();
        let mut wavelength = group
            .add_variable::<f64>("wavelength", &["wavelength"])
            .unwrap();
        wavelength.put_attribute("units", "nm").unwrap();
        let mut latitude = group.add_variable::<f64>("latitude", &["row"]).unwrap();
        latitude.put_attribute("units", "degrees_north").unwrap();
        let mut longitude = group.add_variable::<f64>("longitude", &["column"]).unwrap();
        longitude.put_attribute("units", "degrees_east").unwrap();
        let mut data = group
            .add_variable::<f64>("data", &["wavelength", "row", "column"])
            .unwrap();
        data.put_attribute("coordinates", "latitude longitude")
            .unwrap();
    }
    file.enddef().unwrap();
    let mut group = file.group_mut(group).unwrap().unwrap();
    group
        .variable_mut("wavelength")
        .unwrap()
        .put_values(wavelengths, ..)
        .unwrap();
    group
        .variable_mut("latitude")
        .unwrap()
        .put_values(&[50.0, 49.0], ..)
        .unwrap();
    group
        .variable_mut("longitude")
        .unwrap()
        .put_values(&[10.0, 11.0, 12.0], ..)
        .unwrap();
    group
        .variable_mut("data")
        .unwrap()
        .put_values(&vec![values; wavelengths.len() * 6], ..)
        .unwrap();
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
    let preset = DerivedRecipe::rgb_named("/data", "True Color", [2, 1, 0]).unwrap();
    assert_eq!(preset.label(), "True Color [2, 1, 0]");
    assert_eq!(preset.path(), "/data/@h5jive/rgb_named/True Color/2/1/0");
    assert_eq!(
        DerivedRecipe::from_path(&preset.path()),
        Some(preset.clone())
    );
    let preset_path = file.add_derived_view(preset).unwrap();
    assert_eq!(
        file.derived_semantics(&preset_path),
        Some(DerivedSemantics::Rgb)
    );
    let preset_region = file.region(&preset_path, &[1, 0, 0], &[2, 1, 2]).unwrap();
    assert_eq!(preset_region.data, region.data);
    let component = file
        .derived_component_region(&rgb, 1, &[0, 0], &[1, 2])
        .unwrap();
    assert_eq!(component.data, [2.1, 2.2]);
    for invalid in [
        DerivedRecipe::rgb("/data", [0, 1, 4]),
        DerivedRecipe::rgb_named("/data", "Invalid", [0, 1, 4]).unwrap(),
        DerivedRecipe::normalized_difference("/data", 1, 1),
    ] {
        assert!(file.add_derived_view(invalid).is_err());
    }
    assert!(DerivedRecipe::rgb_named("/data", "", [0, 1, 2]).is_err());
    assert!(DerivedRecipe::rgb_named("/data", "Bad/Label", [0, 1, 2]).is_err());
    assert!(RgbPreset::new("Bad/Label", [490.0, 560.0, 665.0]).is_err());
    assert!(RgbPreset::new("Invalid", [0.0, 560.0, 665.0]).is_err());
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
    let preset = DerivedRecipe::rgb_named("/data", "True Color", [2, 1, 0]).unwrap();
    assert_eq!(
        DerivedRecipe::new(
            "/data",
            "rgb_named",
            vec![" True Color ".into(), "02".into(), "1".into(), "0".into()]
        )
        .unwrap(),
        preset
    );
    assert_eq!(preset.label(), "True Color [2, 1, 0]");
    assert_eq!(preset.path(), "/data/@h5jive/rgb_named/True Color/2/1/0");
    assert_eq!(DerivedRecipe::from_path(&preset.path()), Some(preset));
    assert!(DerivedRecipe::new("/data", "unknown", Vec::new()).is_err());
    assert!(DerivedRecipe::from_path("/data/@h5jive/rgb/02/1/0").is_none());
    assert!(DerivedRecipe::from_path("/data/@h5jive/rgb_named/True Color/02/1/0").is_none());
    assert!(DerivedRecipe::from_path("/data/@h5jive/rgb_named/True Color/2/1").is_none());
    assert!(DerivedRecipe::from_path("/data/@h5jive/rgb_component/2/1/0/1").is_none());
    assert!(DerivedRecipe::new(
        "/data",
        "rgb_named",
        vec!["Bad/Label".into(), "2".into(), "1".into(), "0".into()]
    )
    .is_err());
}

#[test]
fn spectral_discovery_uses_defaults_and_three_band_fallback() {
    let (dir, path) = fixture();
    let options = OpenOptions {
        spectral: Some(spectral_defaults()),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options.clone()).unwrap();
    let views = file.derived_views();
    for (label, bands) in [
        ("True Color", [2, 1, 0]),
        ("False Color Vegetation", [3, 2, 1]),
        ("Agriculture", [3, 1, 0]),
    ] {
        let recipe = DerivedRecipe::rgb_named("/data", label, bands).unwrap();
        assert!(views.contains(&recipe));
        assert_eq!(
            file.derived_semantics(&recipe.path()),
            Some(DerivedSemantics::Rgb)
        );
    }
    assert!(!views.iter().any(|recipe| recipe.operation_id() == "rgb"));
    assert!(views.contains(&DerivedRecipe::normalized_difference("/data", 3, 2)));
    assert_eq!(
        file.derived_semantics(&DerivedRecipe::normalized_difference("/data", 3, 2).path()),
        Some(DerivedSemantics::Scalar)
    );
    drop(file);

    let matched = dir.join("matched.bsq");
    std::fs::write(
        dir.join("matched.hdr"),
        "ENVI\nsamples = 2\nlines = 1\nbands = 3\ndata type = 1\nbyte order = 0\nwavelength = {479, 569, 658}\nwavelength units = nm\n",
    )
    .unwrap();
    std::fs::write(&matched, [1_u8, 2, 3, 4, 5, 6]).unwrap();
    let matched_file = File::open_with_options(&matched, options.clone()).unwrap();
    let matched_views = matched_file.derived_views();
    assert!(matched_views
        .contains(&DerivedRecipe::rgb_named("/matched/data", "True Color", [2, 1, 0]).unwrap()));
    assert!(!matched_views
        .iter()
        .any(|recipe| recipe.operation_id() == "rgb"));
    drop(matched_file);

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
fn spectral_discovery_adds_named_rgb_presets_and_honors_flags() {
    let dir = std::env::temp_dir().join(format!(
        "h5jive-derived-presets-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("product_reflectance.nc");
    let wavelengths = [2200.0, 490.0, 1600.0, 665.0, 1200.0, 842.0, 560.0, 1650.0];
    {
        let mut f = netcdf::create_with(&path, netcdf::Options::empty()).unwrap();
        for (name, length) in [
            ("wavelength", wavelengths.len()),
            ("northing", 2),
            ("easting", 3),
        ] {
            f.add_dimension(name, length).unwrap();
        }
        let mut wavelength = f
            .add_variable::<f64>("wavelength", &["wavelength"])
            .unwrap();
        wavelength.put_attribute("units", "nm").unwrap();
        let mut reflectance = f
            .add_variable::<f64>("reflectance", &["wavelength", "northing", "easting"])
            .unwrap();
        reflectance
            .put_attribute("platform", "product-agnostic")
            .unwrap();
        reflectance
            .put_attribute("product_type", "spectral_cube")
            .unwrap();
        f.enddef().unwrap();
        f.variable_mut("wavelength")
            .unwrap()
            .put_values(&wavelengths, ..)
            .unwrap();
        f.variable_mut("reflectance")
            .unwrap()
            .put_values(&vec![1.0; wavelengths.len() * 2 * 3], ..)
            .unwrap();
    }
    let expected = [
        ("True Color", [3, 6, 1], "True Color [3, 6, 1]"),
        (
            "False Color Vegetation",
            [5, 3, 6],
            "False Color Vegetation [5, 3, 6]",
        ),
        ("Agriculture", [5, 6, 1], "Agriculture [5, 6, 1]"),
        ("SWIR Geology", [0, 7, 4], "SWIR Geology [0, 7, 4]"),
        (
            "Moisture False Color",
            [2, 5, 3],
            "Moisture False Color [2, 5, 3]",
        ),
    ];
    let options = OpenOptions {
        spectral: Some(SpectralDefaults {
            normalized_difference: false,
            ..spectral_defaults()
        }),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    let views = file.derived_views();
    assert!(!views.iter().any(|recipe| recipe.operation_id() == "rgb"));
    for (preset, bands, label) in expected {
        let recipe = DerivedRecipe::rgb_named("/reflectance", preset, bands).unwrap();
        assert!(views.contains(&recipe));
        assert_eq!(recipe.label(), label);
        assert_eq!(file.derived_plan(&recipe).unwrap().label(), label);
        assert_eq!(
            file.derived_semantics(&recipe.path()),
            Some(DerivedSemantics::Rgb)
        );
    }
    drop(file);

    let selected =
        File::open_with_options(
            &path,
            OpenOptions {
                spectral: Some(SpectralDefaults {
                    rgb_presets: vec![
                        RgbPreset::new("SWIR Geology", [2200.0, 1650.0, 1200.0]).unwrap()
                    ],
                    normalized_difference: false,
                    ..spectral_defaults()
                }),
                ..OpenOptions::default()
            },
        )
        .unwrap();
    let selected_views = selected.derived_views();
    assert_eq!(selected_views.len(), 1);
    assert!(selected_views
        .contains(&DerivedRecipe::rgb_named("/reflectance", "SWIR Geology", [0, 7, 4]).unwrap()));
    assert!(!selected_views
        .contains(&DerivedRecipe::rgb_named("/reflectance", "True Color", [3, 6, 1]).unwrap()));
    drop(selected);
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
        spectral: Some(spectral_defaults()),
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
        spectral: Some(spectral_defaults()),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    let views = file.derived_views();
    assert!(views.contains(&DerivedRecipe::rgb_named("/data", "True Color", [2, 1, 0]).unwrap()));
    assert!(!views.iter().any(|recipe| recipe.operation_id() == "rgb"));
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

#[test]
fn spectral_discovery_groups_compatible_cubes_into_root_products() {
    let workspace = TempWorkspace::new("derived-enmap-multicube").unwrap();
    let path = write_enmap_product_zip(&workspace, 315_705.0, 315_705.0);
    let options = OpenOptions {
        spectral: Some(spectral_defaults()),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    let vnir = "/SPECTRAL_IMAGE_VNIR/data";
    let swir = "/SPECTRAL_IMAGE_SWIR/data";
    let moisture =
        DerivedRecipe::rgb_product("Moisture False Color", [(swir, 1), (vnir, 3), (vnir, 2)])
            .unwrap();
    let expected = vec![
        DerivedRecipe::rgb_product("True Color", [(vnir, 2), (vnir, 1), (vnir, 0)]).unwrap(),
        DerivedRecipe::rgb_product("False Color Vegetation", [(vnir, 3), (vnir, 2), (vnir, 1)])
            .unwrap(),
        DerivedRecipe::rgb_product("Agriculture", [(vnir, 3), (vnir, 1), (vnir, 0)]).unwrap(),
        DerivedRecipe::rgb_product("SWIR Geology", [(swir, 3), (swir, 2), (swir, 0)]).unwrap(),
        moisture.clone(),
        DerivedRecipe::normalized_difference_product(vnir, 3, vnir, 2).unwrap(),
    ];
    let views = file.derived_views();
    for recipe in &expected {
        assert!(views.contains(recipe), "missing {}", recipe.path());
    }
    assert!(!views.iter().any(|recipe| recipe.operation_id() == "rgb"));

    let group = file
        .tree
        .children
        .iter()
        .find(|entry| entry.path == "/@h5jive/views")
        .expect("root Derived group");
    assert_eq!(group.name, "Derived");
    assert!(matches!(group.kind, Kind::Group));
    let mut labels = group
        .children
        .iter()
        .map(|entry| entry.name.clone())
        .collect::<Vec<_>>();
    labels.sort();
    let mut expected_labels = expected
        .iter()
        .map(DerivedRecipe::label)
        .collect::<Vec<_>>();
    expected_labels.sort();
    assert_eq!(labels, expected_labels);
    assert!(file
        .attributes("/@h5jive/views")
        .unwrap()
        .iter()
        .any(|attribute| {
            attribute.name == "long_name" && attribute.value == "Virtual derived views"
        }));

    assert_eq!(
        DerivedRecipe::from_path(&moisture.path()),
        Some(moisture.clone())
    );
    assert_eq!(
        file.derived_semantics(&moisture.path()),
        Some(DerivedSemantics::Rgb)
    );
    let noncanonical = moisture.path().replacen("%2F", "%2f", 1);
    assert!(DerivedRecipe::from_path(&noncanonical).is_none());
    assert!(DerivedRecipe::from_path(&moisture.path().replace("%2F", "%2")).is_none());

    let full = file
        .region(&moisture.path(), &[0, 0, 0], &[3, 2, 3])
        .unwrap();
    assert_eq!(full.shape, [3, 2, 3]);
    assert_eq!(
        &full.data[0..6],
        &[700.0, 701.0, 702.0, 703.0, 704.0, 705.0]
    );
    assert_eq!(
        &full.data[6..12],
        &[400.0, 401.0, 402.0, 403.0, 404.0, 405.0]
    );
    assert_eq!(
        &full.data[12..18],
        &[300.0, 301.0, 302.0, 303.0, 304.0, 305.0]
    );
    for (channel, expected) in [
        (0, [700.0, 701.0, 702.0, 703.0, 704.0, 705.0]),
        (1, [400.0, 401.0, 402.0, 403.0, 404.0, 405.0]),
        (2, [300.0, 301.0, 302.0, 303.0, 304.0, 305.0]),
    ] {
        assert_eq!(
            file.derived_component_region(&moisture.path(), channel, &[0, 0], &[2, 3])
                .unwrap()
                .data,
            expected
        );
    }
    let sources = file
        .attributes(&moisture.path())
        .unwrap()
        .into_iter()
        .find(|attribute| attribute.name == "source_datasets")
        .expect("multi-source attribute");
    assert_eq!(sources.value, format!("{swir} {vnir}"));
}

#[test]
fn spectral_discovery_keeps_incompatible_spatial_cubes_separate() {
    let workspace = TempWorkspace::new("derived-enmap-incompatible").unwrap();
    let path = write_enmap_product_zip(&workspace, 315_705.0, 315_735.0);
    let options = OpenOptions {
        spectral: Some(spectral_defaults()),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    let vnir = "/SPECTRAL_IMAGE_VNIR/data";
    let swir = "/SPECTRAL_IMAGE_SWIR/data";
    let views = file.derived_views();
    assert!(!views
        .iter()
        .any(|recipe| recipe.operation_id() == "rgb_product"));
    assert!(!views
        .iter()
        .any(|recipe| recipe.operation_id() == "normalized_difference_product"));
    assert!(views.contains(&DerivedRecipe::rgb_named(vnir, "True Color", [2, 1, 0]).unwrap()));
    assert!(views.contains(&DerivedRecipe::rgb_named(swir, "SWIR Geology", [3, 2, 0]).unwrap()));
    assert!(!views
        .iter()
        .any(|recipe| recipe.label().starts_with("Moisture False Color")));
    assert!(file
        .tree
        .children
        .iter()
        .all(|entry| entry.path != "/@h5jive/views"));
}

#[test]
fn spectral_discovery_matches_cross_cube_normalized_difference_generically() {
    let workspace = TempWorkspace::new("derived-generic-multicube").unwrap();
    let path = workspace.path().join("product.nc");
    {
        let mut file = netcdf::create_with(&path, netcdf::Options::NETCDF4).unwrap();
        write_grouped_netcdf_cube(&mut file, "vnir", &[490.0, 560.0, 665.0, 842.0], 30.0);
        write_grouped_netcdf_cube(&mut file, "swir", &[1200.0, 1600.0, 1650.0, 2200.0], 10.0);
        file.close().unwrap();
    }
    let options = OpenOptions {
        spectral: Some(SpectralDefaults {
            red_wavelength: 658.0,
            nir_wavelength: 1600.0,
            ..spectral_defaults()
        }),
        ..OpenOptions::default()
    };
    let file = File::open_with_options(&path, options).unwrap();
    let views = file.derived_views();
    let moisture = DerivedRecipe::rgb_product(
        "Moisture False Color",
        [("/swir/data", 1), ("/vnir/data", 3), ("/vnir/data", 2)],
    )
    .unwrap();
    assert!(views.contains(&moisture));
    let normalized =
        DerivedRecipe::normalized_difference_product("/swir/data", 1, "/vnir/data", 2).unwrap();
    assert!(views.contains(&normalized));
    assert_eq!(
        DerivedRecipe::from_path(&normalized.path()),
        Some(normalized.clone())
    );
    let region = file.region(&normalized.path(), &[0, 0], &[2, 3]).unwrap();
    assert_eq!(region.shape, [2, 3]);
    assert!(region.data.iter().all(|&value| (value + 0.5).abs() < 1e-14));
    let sources = file
        .attributes(&normalized.path())
        .unwrap()
        .into_iter()
        .find(|attribute| attribute.name == "source_datasets")
        .expect("multi-source attribute");
    assert_eq!(sources.value, "/swir/data /vnir/data");
}

#[test]
fn derived_product_recipes_validate_every_source_for_band_varying_coordinates() {
    let workspace = TempWorkspace::new("derived-product-coordinates").unwrap();
    let path = workspace.path().join("moving.nc");
    {
        let mut file = netcdf::create_with(&path, netcdf::Options::NETCDF4).unwrap();
        file.add_group("anchor").unwrap();
        file.add_group("moving").unwrap();
        for (group_name, moving) in [("anchor", false), ("moving", true)] {
            let mut group = file.group_mut(group_name).unwrap().unwrap();
            for name in ["band", "row", "column"] {
                group.add_dimension(name, 2).unwrap();
            }
            if moving {
                for (name, units) in [("latitude", "degrees_north"), ("longitude", "degrees_east")]
                {
                    let mut coordinate = group
                        .add_variable::<f64>(name, &["band", "row", "column"])
                        .unwrap();
                    coordinate.put_attribute("units", units).unwrap();
                }
            } else {
                let mut latitude = group.add_variable::<f64>("latitude", &["row"]).unwrap();
                latitude.put_attribute("units", "degrees_north").unwrap();
                let mut longitude = group.add_variable::<f64>("longitude", &["column"]).unwrap();
                longitude.put_attribute("units", "degrees_east").unwrap();
            }
            let mut data = group
                .add_variable::<f64>("data", &["band", "row", "column"])
                .unwrap();
            data.put_attribute("coordinates", "latitude longitude")
                .unwrap();
        }
    }
    let mut file = File::open(&path).unwrap();
    let rgb = DerivedRecipe::rgb_product(
        "Mixed",
        [
            ("/anchor/data", 0),
            ("/moving/data", 0),
            ("/anchor/data", 1),
        ],
    )
    .unwrap();
    let error = file.add_derived_view(rgb).unwrap_err().to_string();
    assert!(error.contains("band-varying"), "{error}");
    let normalized =
        DerivedRecipe::normalized_difference_product("/anchor/data", 1, "/moving/data", 0).unwrap();
    let error = file.add_derived_view(normalized).unwrap_err().to_string();
    assert!(error.contains("band-varying"), "{error}");
}
