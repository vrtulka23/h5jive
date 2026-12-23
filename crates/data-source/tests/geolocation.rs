use h5jive_data::{File, GeolocationRule, ScanDirectionRule, ScanFilter, SpatialAxes};

const RADIANCE: &str = "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance";

#[test]
fn bundled_band3_has_real_geolocation_bounds_and_scan_flags() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
    let file = File::open(&path).unwrap();
    assert_eq!(file.dataset_info(RADIANCE).unwrap().shape, [1, 625, 32, 64]);
    assert_eq!(
        file.spatial_axes(RADIANCE).unwrap(),
        Some(SpatialAxes {
            row_axis: 1,
            column_axis: 2,
        })
    );
    let geo = file.geolocation(RADIANCE).unwrap().unwrap();
    assert_eq!(geo.latitude, "/MODE_NADIR/BAND_3/GEODATA/latitude");
    assert_eq!(geo.longitude, "/MODE_NADIR/BAND_3/GEODATA/longitude");
    assert!(geo.latitude_bounds.is_some());
    assert!(geo.longitude_bounds.is_some());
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
        scan_direction: Some(ScanDirectionRule {
            group: "coordinate".into(),
            variable: "scan_direction".into(),
            forward_values: vec![1],
            backward_values: vec![2],
            forward_groups: vec![],
            backward_groups: vec![],
            default_filter: ScanFilter::Forward,
        }),
        ..Default::default()
    };
    let geo = file
        .geolocation_with_rules(RADIANCE, &[rule])
        .unwrap()
        .unwrap();
    let scan = geo.scan_direction.unwrap();
    assert_eq!(scan.default_filter, ScanFilter::Forward);
    let flags = file
        .region(&scan.path, &[0, 0, 0], &[1, 625, 32])
        .unwrap()
        .data;
    assert!(flags.contains(&1.0));
    assert!(flags.contains(&2.0));
    let lat = file
        .region(&geo.latitude, &[0, 100, 0], &[1, 1, 2])
        .unwrap()
        .data;
    let lon = file
        .region(&geo.longitude, &[0, 100, 0], &[1, 1, 2])
        .unwrap()
        .data;
    assert!(lat.iter().all(|value| (-90.0..=90.0).contains(value)));
    assert!(lon.iter().all(|value| (-180.0..=180.0).contains(value)));
    assert_ne!(lon[0], lon[1]);
    assert!(file.geolocation(&geo.latitude).unwrap().is_none());
    assert!(file.geolocation(&geo.longitude).unwrap().is_none());
}

#[test]
fn spatial_axes_follow_discovered_latitude_and_longitude_dimensions() {
    let directory = std::env::temp_dir().join(format!(
        "h5jive-regular-spatial-axes-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("regular.nc");
    let mut output = netcdf::create(&path).unwrap();
    for (name, length) in [("time", 2), ("level", 2), ("lat", 3), ("lon", 4)] {
        output.add_dimension(name, length).unwrap();
    }
    for (name, values, units, standard_name) in [
        ("lat", vec![50.0, 51.0, 52.0], "degrees_north", "latitude"),
        ("lon", vec![4.0, 5.0, 6.0, 7.0], "degrees_east", "longitude"),
    ] {
        let mut coordinate = output.add_variable::<f64>(name, &[name]).unwrap();
        coordinate.put_attribute("units", units).unwrap();
        coordinate
            .put_attribute("standard_name", standard_name)
            .unwrap();
        coordinate.put_values(&values, ..).unwrap();
    }
    for (name, dimensions, shape) in [
        ("cube", vec!["level", "lat", "lon"], vec![2, 3, 4]),
        (
            "cube4",
            vec!["time", "level", "lat", "lon"],
            vec![2, 2, 3, 4],
        ),
    ] {
        let mut variable = output.add_variable::<f32>(name, &dimensions).unwrap();
        variable.put_attribute("coordinates", "lat lon").unwrap();
        variable
            .put_values(&vec![1.0_f32; shape.iter().product()], ..)
            .unwrap();
    }
    output.close().unwrap();

    let file = File::open(&path).unwrap();
    assert_eq!(
        file.spatial_axes("/cube").unwrap(),
        Some(SpatialAxes {
            row_axis: 1,
            column_axis: 2,
        })
    );
    assert_eq!(
        file.spatial_axes("/cube4").unwrap(),
        Some(SpatialAxes {
            row_axis: 2,
            column_axis: 3,
        })
    );
    drop(file);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn level2_group_layouts_resolve_pixel_centers() {
    for (filename, observation_group, coordinate_group, variable) in [
        ("PACE_OCI.20240426T074015.L2.OC_AOP.V3_0.nc", "geophysical_data", "navigation_data", "chlor_a"),
        ("AERDT_L2_VIIRS_SNPP.A2025181.1812.021.2025191191124.nc", "geophysical_data", "geolocation_data", "Optical_Depth_Land_And_Ocean"),
        ("S5P_OFFL_L2__NO2____20201007T202447_20201007T220617_15471_01_020200_20210515T213556.nc", "PRODUCT", "PRODUCT", "nitrogendioxide_tropospheric_column"),
        ("S5P_OFFL_L2__O3_____20201007T202447_20201007T220617_15471_01_020200_20210515T213556.nc", "PRODUCT", "PRODUCT", "ozone_total_vertical_column"),
    ] {
        let directory = std::env::temp_dir().join(format!(
            "h5jive-level2-geolocation-{}-{}",
            std::process::id(),
            coordinate_group
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(filename);
        let mut output = netcdf::create(&path).unwrap();
        output.add_dimension("row", 2).unwrap();
        output.add_dimension("column", 2).unwrap();
        output.add_group(observation_group).unwrap();
        if coordinate_group != observation_group {
            output.add_group(coordinate_group).unwrap();
        }
        output
            .add_variable::<f32>(&format!("{observation_group}/{variable}"), &["row", "column"])
            .unwrap()
            .put_values(&[1.0, 2.0, 3.0, 4.0], ..)
            .unwrap();
        for name in ["latitude", "longitude"] {
            output
                .add_variable::<f64>(&format!("{coordinate_group}/{name}"), &["row", "column"])
                .unwrap()
                .put_values(&[0.0, 1.0, 2.0, 3.0], ..)
                .unwrap();
        }
        output.close().unwrap();

        let file = File::open(&path).unwrap();
        let rule = GeolocationRule {
            file_glob: match coordinate_group {
                "PRODUCT" => "S5P_*_L2__*.nc",
                "geolocation_data" => "AERDT_L2_VIIRS_*.nc",
                _ => "*.L2*.nc",
            }
            .into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            observation_group: observation_group.into(),
            coordinate_group: coordinate_group.into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: String::new(),
            longitude_bounds: String::new(),
            time_coordinate: String::new(),
            scan_direction: None,
            ..Default::default()
        };
        let observation = format!("/{observation_group}/{variable}");
        let geolocation = file
            .geolocation_with_rules(&observation, &[rule])
            .unwrap()
            .unwrap();
        assert_eq!(geolocation.latitude, format!("/{coordinate_group}/latitude"));
        assert_eq!(geolocation.longitude, format!("/{coordinate_group}/longitude"));
        drop(file);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}

#[test]
fn ancestor_groups_classify_scan_direction_without_pixel_flags() {
    let directory = std::env::temp_dir().join(format!("h5jive-group-scans-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("ER2_RPRO_GOM_L1B_test.nc");
    let mut output = netcdf::create(&path).unwrap();
    output.add_dimension("row", 2).unwrap();
    output.add_dimension("column", 2).unwrap();
    for mode in ["MODE_NADIR", "MODE_NARROW_SWATH_BACKSCAN"] {
        output.add_group(mode).unwrap();
        output.add_group(&format!("{mode}/BAND_3")).unwrap();
        for group in ["OBSERVATIONS", "GEODATA"] {
            output.add_group(&format!("{mode}/BAND_3/{group}")).unwrap();
        }
        for (group, name) in [
            ("OBSERVATIONS", "radiance"),
            ("GEODATA", "latitude"),
            ("GEODATA", "longitude"),
        ] {
            output
                .add_variable::<f64>(&format!("{mode}/BAND_3/{group}/{name}"), &["row", "column"])
                .unwrap()
                .put_values(&[1.0, 2.0, 3.0, 4.0], ..)
                .unwrap();
        }
    }
    output.close().unwrap();
    let rule = GeolocationRule {
        file_glob: "ER2_RPRO_GOM_L1B*.nc".into(),
        platform: String::new(),
        sensor: String::new(),
        product_type: String::new(),
        observation_group: "OBSERVATIONS".into(),
        coordinate_group: "GEODATA".into(),
        latitude: "latitude".into(),
        longitude: "longitude".into(),
        latitude_bounds: String::new(),
        longitude_bounds: String::new(),
        time_coordinate: String::new(),
        scan_direction: Some(ScanDirectionRule {
            group: "coordinate".into(),
            variable: String::new(),
            forward_values: vec![],
            backward_values: vec![],
            forward_groups: vec!["MODE_NADIR".into()],
            backward_groups: vec!["MODE_NARROW_SWATH_BACKSCAN".into()],
            default_filter: ScanFilter::Both,
        }),
        ..Default::default()
    };
    let file = File::open(&path).unwrap();
    for (mode, expected) in [
        ("MODE_NADIR", h5jive_data::ScanDirectionClass::Forward),
        (
            "MODE_NARROW_SWATH_BACKSCAN",
            h5jive_data::ScanDirectionClass::Backward,
        ),
    ] {
        let observation = format!("/{mode}/BAND_3/OBSERVATIONS/radiance");
        let geo = file
            .geolocation_with_rules(&observation, std::slice::from_ref(&rule))
            .unwrap()
            .unwrap();
        let scan = geo.scan_direction.unwrap();
        assert_eq!(scan.constant, Some(expected));
        assert_eq!(scan.classify(f64::NAN, None), expected);
    }
    drop(file);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn native_coordinates_in_a_derived_group_keep_native_provenance() {
    use hdf5_metno::types::VarLenUnicode;
    let directory =
        std::env::temp_dir().join(format!("h5jive-native-derived-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("native.h5");
    {
        let output = hdf5_metno::File::create(&path).unwrap();
        let data = output
            .new_dataset::<f64>()
            .shape([2, 2])
            .create("data")
            .unwrap();
        data.new_attr::<VarLenUnicode>()
            .create("coordinates")
            .unwrap()
            .write_scalar(
                &"/derived/latitude /derived/longitude"
                    .parse::<VarLenUnicode>()
                    .unwrap(),
            )
            .unwrap();
        let group = output.create_group("derived").unwrap();
        for (name, units) in [("latitude", "degrees_north"), ("longitude", "degrees_east")] {
            let coordinate = group
                .new_dataset::<f64>()
                .shape([2, 2])
                .create(name)
                .unwrap();
            coordinate
                .new_attr::<VarLenUnicode>()
                .create("standard_name")
                .unwrap()
                .write_scalar(&name.parse::<VarLenUnicode>().unwrap())
                .unwrap();
            coordinate
                .new_attr::<VarLenUnicode>()
                .create("units")
                .unwrap()
                .write_scalar(&units.parse::<VarLenUnicode>().unwrap())
                .unwrap();
        }
    }
    let file = File::open(&path).unwrap();
    let auxiliary = file.auxiliary_coordinates("/data").unwrap();
    assert_eq!(auxiliary.len(), 2);
    assert!(auxiliary.iter().all(|coordinate| !coordinate.is_derived));
    assert!(auxiliary
        .iter()
        .all(|coordinate| coordinate.path.starts_with("/derived/")));
    drop(file);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn auxiliary_coordinates_discover_cf_coordinates_bounds_and_grid_mapping() {
    let directory = std::env::temp_dir().join(format!(
        "h5jive-auxiliary-coordinates-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("cf.nc");
    {
        let mut output = netcdf::create_with(&path, netcdf::Options::NETCDF4).unwrap();
        output.add_dimension("row", 2).unwrap();
        output.add_dimension("col", 3).unwrap();
        output.add_dimension("corner", 4).unwrap();
        let mut row = output.add_variable::<f64>("row", &["row"]).unwrap();
        row.put_attribute("units", "1").unwrap();
        let mut col = output.add_variable::<f64>("col", &["col"]).unwrap();
        col.put_attribute("units", "1").unwrap();
        let mut data = output.add_variable::<f64>("data", &["row", "col"]).unwrap();
        data.put_attribute("coordinates", "lat lon").unwrap();
        data.put_attribute("grid_mapping", "crs").unwrap();
        data.put_attribute("crs", "WGS 84 geographic").unwrap();
        let mut lat = output.add_variable::<f64>("lat", &["row", "col"]).unwrap();
        lat.put_attribute("units", "degrees_north").unwrap();
        lat.put_attribute("standard_name", "latitude").unwrap();
        lat.put_attribute("bounds", "lat_bnds").unwrap();
        let mut lon = output.add_variable::<f64>("lon", &["row", "col"]).unwrap();
        lon.put_attribute("units", "degrees_east").unwrap();
        lon.put_attribute("standard_name", "longitude").unwrap();
        lon.put_attribute("bounds", "lon_bnds").unwrap();
        for (name, units) in [("lat_bnds", "degrees_north"), ("lon_bnds", "degrees_east")] {
            let mut bounds = output
                .add_variable::<f64>(name, &["row", "col", "corner"])
                .unwrap();
            bounds.put_attribute("units", units).unwrap();
        }
        let mut crs = output.add_variable::<i32>("crs", &[]).unwrap();
        crs.put_attribute("grid_mapping_name", "latitude_longitude")
            .unwrap();
        output.close().unwrap();
    }

    let file = File::open(&path).unwrap();
    let axes = file.coordinate_axes("/data").unwrap();
    assert_eq!(
        axes.iter()
            .map(|axis| axis.variable.as_deref())
            .collect::<Vec<_>>(),
        [Some("/row"), Some("/col")]
    );
    let auxiliary = file.auxiliary_coordinates("/data").unwrap();
    assert!(auxiliary.iter().all(|coordinate| !coordinate.is_derived));
    let mut roles = auxiliary
        .iter()
        .map(|coordinate| coordinate.role.as_str())
        .collect::<Vec<_>>();
    roles.sort_unstable();
    assert_eq!(
        roles,
        [
            "grid_mapping",
            "latitude",
            "latitude_bounds",
            "longitude",
            "longitude_bounds",
        ]
    );
    let latitude = auxiliary
        .iter()
        .find(|coordinate| coordinate.role == "latitude")
        .unwrap();
    assert_eq!(latitude.path, "/lat");
    assert_eq!(latitude.units.as_deref(), Some("degrees_north"));
    assert_eq!(latitude.bounds.as_deref(), Some("/lat_bnds"));
    assert_eq!(latitude.crs.as_deref(), Some("WGS 84 geographic"));
    let mapping = auxiliary
        .iter()
        .find(|coordinate| coordinate.role == "grid_mapping")
        .unwrap();
    assert_eq!(mapping.path, "/crs");
    assert_eq!(mapping.crs.as_deref(), Some("WGS 84 geographic"));

    drop(file);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn avuelo_mock_product_discovers_projected_utm_geolocation_when_available() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../../mock_datasets/AVUELO/AV320250228t154201_000_L2A_OE_5988d8f5_RFL_ORT_enhanced_v1.nc",
    );
    if !path.exists() {
        return;
    }
    let file = File::open(&path).unwrap();
    let crs_attributes = file.attributes("/crs").unwrap();
    let wkt = crs_attributes
        .iter()
        .find(|attribute| attribute.name == "crs_wkt")
        .unwrap();
    assert!(wkt.value.starts_with("PROJCS[\"WGS 84 / UTM zone 16N\""));
    assert!(wkt.value.len() > 256);

    let geo = file.geolocation("/reflectance").unwrap().unwrap();
    let projected = geo.projected.expect("projected AVUELO geolocation");
    assert_eq!(projected.x, "/easting");
    assert_eq!(projected.y, "/northing");
    assert_eq!(projected.crs.epsg, Some(32616));
    assert!(projected.crs.name.contains("UTM zone 16N"));
    let (longitude, latitude) = projected
        .crs
        .inverse(876_664.710_270_299, 997_312.603_863_199)
        .unwrap();
    assert!((longitude - -83.574_990_953_408_39).abs() < 1e-8);
    assert!((latitude - 9.006_299_716_519_583).abs() < 1e-8);
}
