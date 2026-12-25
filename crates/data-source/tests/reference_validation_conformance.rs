//! Named evidence for conformance/scientific/reference-validation.
use h5jive_data::{
    inspect_subset_product, read_satellite_track, File, GeolocationRule, SatelliteRule,
    ValueEncoding,
};
use hdf5_metno::File as H5File;
use std::path::{Path, PathBuf};

fn temporary_file(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "h5jive-reference-{name}-{}-{}.h5",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}

fn example(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

fn close(actual: Option<f64>, expected: f64, tolerance: f64) {
    let actual = actual.expect("expected a finite statistic");
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual={actual}, expected={expected}, tolerance={tolerance}"
    );
}

#[test]
fn statistics_match_high_precision_reference_with_large_offsets() {
    let path = temporary_file("offset");
    let file = H5File::create(&path).unwrap();
    file.new_dataset::<f64>()
        .shape([4])
        .create("offset_values")
        .unwrap()
        .write_raw(&[1.0e12 + 1.0, 1.0e12 + 2.0, 1.0e12 + 3.0, 1.0e12 + 4.0])
        .unwrap();
    file.new_dataset::<f64>()
        .shape([8])
        .create("exact_values")
        .unwrap()
        .write_raw(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0])
        .unwrap();
    drop(file);
    let reader = File::open(&path).unwrap();
    let offset = reader.statistics("/offset_values", 10).unwrap();
    assert_eq!(offset.valid, 4);
    close(offset.mean, 1.0e12 + 2.5, 1e-6);
    close(offset.variance, 1.25, 1e-6);
    close(offset.standard_deviation, 1.25_f64.sqrt(), 1e-6);
    close(offset.first_quartile, 1.0e12 + 1.75, 1e-6);
    close(offset.median, 1.0e12 + 2.5, 1e-6);
    close(offset.third_quartile, 1.0e12 + 3.25, 1e-6);
    assert_eq!(offset.outliers, 0);
    let exact = reader.statistics("/exact_values", 10).unwrap();
    assert_eq!(exact.valid, 8);
    close(exact.min, 2.0, 1e-12);
    close(exact.max, 9.0, 1e-12);
    close(exact.mean, 5.0, 1e-12);
    close(exact.variance, 4.0, 1e-12);
    close(exact.standard_deviation, 2.0, 1e-12);
    close(exact.first_quartile, 4.0, 1e-12);
    close(exact.median, 4.5, 1e-12);
    close(exact.third_quartile, 5.5, 1e-12);
    assert_eq!(exact.outliers, 1);
    drop(reader);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sampled_statistics_are_deterministic_and_marked_approximate() {
    let path = temporary_file("sampled");
    let values = (0..1000)
        .map(|index| ((index * 37) % 1000) as f64)
        .collect::<Vec<_>>();
    let file = H5File::create(&path).unwrap();
    file.new_dataset::<f64>()
        .shape([values.len()])
        .create("values")
        .unwrap()
        .write_raw(&values)
        .unwrap();
    drop(file);
    let reader = File::open(&path).unwrap();
    let exact = reader.statistics("/values", usize::MAX).unwrap();
    let sampled = reader.statistics("/values", 64).unwrap();
    let repeated = reader.statistics("/values", 64).unwrap();
    assert!(!exact.approximate_quartiles);
    assert!(!exact.approximate_outliers);
    assert_eq!(sampled.valid, exact.valid);
    assert_eq!(sampled.min, exact.min);
    assert_eq!(sampled.max, exact.max);
    assert_eq!(sampled.mean, exact.mean);
    assert_eq!(sampled.variance, exact.variance);
    assert_eq!(sampled.standard_deviation, exact.standard_deviation);
    assert!(sampled.approximate_quartiles);
    assert!(sampled.approximate_outliers);
    assert_eq!(sampled.first_quartile, repeated.first_quartile);
    assert_eq!(sampled.median, repeated.median);
    assert_eq!(sampled.third_quartile, repeated.third_quartile);
    assert_eq!(sampled.outliers, repeated.outliers);
    assert!(sampled.outliers <= sampled.valid);
    assert!(sampled.first_quartile.unwrap() >= sampled.min.unwrap());
    assert!(sampled.third_quartile.unwrap() <= sampled.max.unwrap());
    drop(reader);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn real_product_statistics_match_independent_reference() {
    let era5 = File::open(&example(
        "examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc",
    ))
    .unwrap();
    let u10 = era5
        .statistics_with_encoding("/u10", usize::MAX, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(
        (u10.valid, u10.positive, u10.negative, u10.fill),
        (68544, 25714, 42830, 0)
    );
    close(u10.min, -12.049423217773438, 1e-12);
    close(u10.max, 7.28802490234375, 1e-12);
    close(u10.mean, -0.8044490003897473, 1e-12);
    close(u10.variance, 7.114735774011614, 1e-10);
    close(u10.standard_deviation, 2.6673462043783545, 1e-10);
    close(u10.first_quartile, -2.088970184326172, 1e-12);
    close(u10.median, -0.7549209594726562, 1e-12);
    close(u10.third_quartile, 1.0220451354980469, 1e-12);
    assert_eq!(u10.outliers, 2405);
    let v10 = era5
        .statistics_with_encoding("/v10", usize::MAX, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(
        (v10.valid, v10.positive, v10.negative, v10.fill),
        (68544, 53444, 15100, 0)
    );
    close(v10.min, -8.888275146484375, 1e-12);
    close(v10.max, 10.061187744140625, 1e-12);
    close(v10.mean, 2.519652549626113, 1e-12);
    close(v10.variance, 9.256212708988384, 1e-10);
    close(v10.standard_deviation, 3.042402456774643, 1e-10);
    close(v10.first_quartile, 0.30921173095703125, 1e-12);
    close(v10.median, 2.5735549926757812, 1e-12);
    close(v10.third_quartile, 4.9133453369140625, 1e-12);
    assert_eq!(v10.outliers, 188);

    let gridmet = File::open(&example("examples/climate/tmmn_2025.nc")).unwrap();
    let temperature = gridmet
        .statistics_with_encoding("/air_temperature", usize::MAX, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(
        (temperature.valid, temperature.positive, temperature.fill),
        (967758, 967758, 653862)
    );
    close(temperature.min, 245.9, 1e-9);
    close(temperature.max, 299.4, 1e-9);
    close(temperature.mean, 270.5182179842481, 1e-9);
    close(temperature.variance, 44.076722926606564, 1e-8);
    close(temperature.standard_deviation, 6.639030270047469, 1e-9);
    close(temperature.first_quartile, 266.8, 1e-9);
    close(temperature.median, 271.1, 1e-9);
    close(temperature.third_quartile, 274.3, 1e-9);
    assert_eq!(temperature.outliers, 34717);
    assert!(!temperature.approximate_quartiles);
    assert!(!temperature.approximate_outliers);
}

#[test]
fn real_product_gome2_discovery_has_stable_baseline() {
    let variables =
        inspect_subset_product(&example("examples/satellite/gome2_band3_20130106_gome.nc"))
            .unwrap();
    let radiance = variables
        .iter()
        .find(|variable| variable.path == "MODE_NADIR/BAND_3/OBSERVATIONS/radiance")
        .expect("GOME-2 radiance variable");
    assert_eq!(radiance.shape, vec![1, 625, 32, 64]);
    assert!(!radiance.regular_grid);
    assert!(radiance.time.is_none());
    assert!(radiance.latitude.ends_with("GEODATA/latitude"));
    assert!(radiance.longitude.ends_with("GEODATA/longitude"));
    assert!(radiance.latitude_bounds.is_some());
    assert!(radiance.longitude_bounds.is_some());
}

#[test]
fn gome2_satellite_track_matches_real_geolocation_and_metadata() {
    let path = example("examples/satellite/gome2_band3_20130106_gome.nc");
    let file = File::open(&path).unwrap();
    let rule = GeolocationRule {
        file_glob: "*gome.nc".into(),
        platform: "MetOp*".into(),
        sensor: "GOME-2".into(),
        product_type: "GO2_L1B*".into(),
        observation_group: "OBSERVATIONS".into(),
        coordinate_group: "GEODATA".into(),
        latitude: "latitude".into(),
        longitude: "longitude".into(),
        latitude_bounds: "latitude_bounds".into(),
        longitude_bounds: "longitude_bounds".into(),
        time_coordinate: String::new(),
        scan_direction: None,
        satellite: Some(SatelliteRule {
            group: "coordinate".into(),
            time_group: "observation".into(),
            delta_time: "delta_time".into(),
            subsatellite_latitude: "latitude_subsatellite".into(),
            subsatellite_longitude: "longitude_subsatellite".into(),
            altitude: "satellite_altitude".into(),
            scanner_angle: "scanner_angle".into(),
            solar_zenith_angle: "solar_zenith_angle".into(),
            solar_azimuth_angle: "solar_azimuth_angle".into(),
            satellite_zenith_angle: "satellite_zenith_angle".into(),
            satellite_azimuth_angle: "satellite_azimuth_angle".into(),
            angle_sample_index: 1,
            time_reference_attribute: "time_reference".into(),
            coverage_start_attribute: "time_coverage_start".into(),
            coverage_end_attribute: "time_coverage_end".into(),
        }),
        deduce_bounds: true,
        default_time: 0,
    };
    let selection = "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance";
    let geolocation = file
        .geolocation_with_rules(selection, &[rule])
        .unwrap()
        .expect("GOME-2 geolocation");
    let geometry = geolocation.satellite.expect("satellite geometry mapping");
    assert!(geometry.delta_time.ends_with("/OBSERVATIONS/delta_time"));
    assert!(geometry.altitude.ends_with("/GEODATA/satellite_altitude"));
    assert_eq!(geometry.angle_sample_index, 1);
    let shape = file.dataset_info(selection).unwrap().shape;
    let track = read_satellite_track(&file, &shape, &geometry, 50_000, &|| false).unwrap();
    assert_eq!(track.altitude_units.as_deref(), Some("m"));
    assert_eq!(track.time_units.as_deref(), Some("s"));
    assert_eq!(track.angle_units.as_deref(), Some("degree"));
    assert!(track.valid_sample_count > 10_000);
    assert!(!track.sampled);
    assert!(track.samples.iter().all(|sample| sample.altitude > 0.0));
    let middle = track
        .samples
        .iter()
        .find(|sample| sample.scanline == 312 && sample.pixel == 30)
        .expect("stored scanline 312, pixel 30");
    assert!((middle.altitude - 829_422.0).abs() < 1_000.0);
    assert!(middle.scanner_angle.is_some());
    assert!(middle.solar_azimuth_angle.is_some());
    assert!(middle.satellite_azimuth_angle.is_some());
}

#[test]
fn statistics_extreme_finite_values_do_not_fabricate_zero_variance() {
    let work = h5jive_data::TempWorkspace::new("extreme-statistics").unwrap();
    let path = work.path().join("moments.h5");
    let file = H5File::create(&path).unwrap();
    for (name, values) in [
        ("extreme", vec![1e308, -1e308]),
        ("large", vec![1e155, -1e155]),
        ("constant", vec![1e308; 4]),
        ("ordinary", vec![1., 2., 3., 4.]),
        ("singleton", vec![f64::MIN_POSITIVE]),
    ] {
        file.new_dataset::<f64>()
            .shape([values.len()])
            .create(name)
            .unwrap()
            .write_raw(&values)
            .unwrap();
    }
    drop(file);
    let file = File::open(&path).unwrap();
    for (name, deviation) in [("extreme", 1e308), ("large", 1e155)] {
        let stats = file.statistics(name, 100).unwrap();
        assert_eq!(stats.mean, Some(0.));
        assert_eq!(
            stats.variance, None,
            "unrepresentable variance must be explicit"
        );
        assert!((stats.standard_deviation.unwrap() / deviation - 1.).abs() <= 4. * f64::EPSILON);
    }
    let constant = file.statistics("constant", 100).unwrap();
    assert_eq!(constant.mean, Some(1e308));
    assert_eq!(constant.variance, Some(0.));
    let ordinary = file.statistics("ordinary", 100).unwrap();
    assert_eq!(ordinary.mean, Some(2.5));
    assert_eq!(ordinary.variance, Some(1.25));
    let singleton = file.statistics("singleton", 1).unwrap();
    assert_eq!(singleton.mean, Some(f64::MIN_POSITIVE));
    assert_eq!(singleton.variance, Some(0.));
}
