//! Named evidence for conformance/scientific/reproducibility.
use h5jive_data::{
    display_path, export_subset, export_subset_with_options, inspect_subset_product,
    GeolocationRule, MosaicChannelRange, MosaicLimits, MosaicMethod, MosaicSampling,
    ScanDirectionRule, ScanFilter, SubsetBounds, SubsetMode, SubsetRequest,
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

struct TempDirectory(PathBuf);
impl TempDirectory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "h5jive-provenance-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_grid(path: &Path, offset: f64) {
    let mut file = netcdf::create(path).unwrap();
    file.add_dimension("time", 3).unwrap();
    file.add_dimension("latitude", 2).unwrap();
    file.add_dimension("longitude", 3).unwrap();
    for (name, dim, units, values) in [
        ("latitude", "latitude", "degrees_north", vec![10.0, 11.0]),
        (
            "longitude",
            "longitude",
            "degrees_east",
            vec![20.0, 21.0, 22.0],
        ),
    ] {
        let mut coordinate = file.add_variable::<f64>(name, &[dim]).unwrap();
        coordinate.put_attribute("units", units).unwrap();
        coordinate.put_attribute("standard_name", name).unwrap();
        coordinate.put_values(&values, ..).unwrap();
    }
    let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
    time.put_attribute("standard_name", "time").unwrap();
    time.put_attribute("units", "days since 2024-01-01 00:00:00")
        .unwrap();
    time.put_values(&[0.0, 1.0, 2.0], ..).unwrap();
    let mut field = file
        .add_variable::<f64>("temperature", &["time", "latitude", "longitude"])
        .unwrap();
    field.put_attribute("units", "K").unwrap();
    field
        .put_attribute("standard_name", "air_temperature")
        .unwrap();
    let values = (0..18)
        .map(|index| offset + index as f64)
        .collect::<Vec<_>>();
    field.put_values(&values, ..).unwrap();
}

fn file_text(file: &netcdf::File, name: &str) -> String {
    match file.attribute(name).unwrap().value().unwrap() {
        netcdf::AttributeValue::Str(value) => value,
        other => panic!("attribute {name} is not text: {other:?}"),
    }
}

fn file_number(file: &netcdf::File, name: &str) -> f64 {
    match file.attribute(name).unwrap().value().unwrap() {
        netcdf::AttributeValue::Double(value) => value,
        other => panic!("attribute {name} is not double: {other:?}"),
    }
}

fn file_sha256(path: &Path) -> String {
    let digest = Sha256::digest(std::fs::read(path).unwrap());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn request(
    source: &Path,
    output: &Path,
    variable: h5jive_data::SubsetVariable,
    mode: SubsetMode,
) -> SubsetRequest {
    SubsetRequest {
        products: vec![source.to_path_buf()],
        variables: vec![variable],
        bounds: SubsetBounds {
            west: 19.5,
            east: 22.5,
            south: 9.5,
            north: 11.5,
        },
        from_date: "2024-01-02".into(),
        through_date: "2024-01-02".into(),
        mode,
        series_group: "series".into(),
        series_dimension: "product".into(),
        mosaic_method: MosaicMethod::Maximum,
        mosaic_sampling: MosaicSampling::Center,
        scan_filter: ScanFilter::Backward,
        resolution: 0.5,
        output: output.to_path_buf(),
        geolocation_rules: vec![GeolocationRule {
            file_glob: "fixture-*.nc".into(),
            platform: "MetOp".into(),
            sensor: "GOME-2".into(),
            product_type: "L1B".into(),
            observation_group: "OBSERVATIONS".into(),
            coordinate_group: "GEODATA".into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: "latitude_bounds".into(),
            longitude_bounds: "longitude_bounds".into(),
            time_coordinate: "time".into(),
            scan_direction: Some(ScanDirectionRule {
                group: "coordinate".into(),
                variable: "scan_direction".into(),
                forward_values: vec![1],
                backward_values: vec![2, 3],
                forward_groups: vec!["FORWARD".into()],
                backward_groups: vec!["BACKWARD".into()],
                default_filter: ScanFilter::Forward,
            }),
            satellite: None,
            deduce_bounds: true,
            default_time: 2,
        }],
    }
}

#[test]
fn provenance_records_software_sources_and_settings_for_all_export_modes() {
    let directory = TempDirectory::new();
    let source = directory.0.join("fixture-source.nc");
    write_grid(&source, 1.0);
    let expected_sha = file_sha256(&source);
    let expected_size = std::fs::metadata(&source).unwrap().len() as f64;
    let variable = inspect_subset_product(&source)
        .unwrap()
        .into_iter()
        .find(|variable| variable.path == "temperature")
        .unwrap();

    for (mode, label) in [
        (SubsetMode::Native, "native"),
        (SubsetMode::TimeSeries, "time_series"),
        (SubsetMode::Mosaic, "mosaic"),
    ] {
        let output = directory.0.join(format!("{label}.nc"));
        let mut request = request(&source, &output, variable.clone(), mode);
        if mode == SubsetMode::Mosaic {
            export_subset_with_options(
                &request,
                MosaicLimits {
                    max_cells: 1000,
                    max_values: 2000,
                },
                Some(MosaicChannelRange { start: 0, count: 1 }),
            )
            .unwrap();
        } else {
            request.output = output.clone();
            export_subset(&request).unwrap();
        }
        let file = netcdf::open(&output).unwrap();
        assert_eq!(
            file_text(&file, "H5Jive_version"),
            env!("CARGO_PKG_VERSION")
        );
        assert!(!file_text(&file, "H5Jive_source_revision").is_empty());
        let timestamp = file_text(&file, "H5Jive_export_timestamp");
        assert_eq!(timestamp.len(), 24, "{timestamp}");
        assert!(timestamp.ends_with('Z'));
        assert_eq!(&timestamp[4..5], "-");
        assert_eq!(&timestamp[7..8], "-");
        assert_eq!(&timestamp[10..11], "T");
        assert_eq!(file_text(&file, "H5Jive_export_mode"), label);
        assert_eq!(file_number(&file, "H5Jive_selection_bounds_west"), 19.5);
        assert_eq!(file_number(&file, "H5Jive_selection_bounds_east"), 22.5);
        assert_eq!(file_number(&file, "H5Jive_selection_bounds_south"), 9.5);
        assert_eq!(file_number(&file, "H5Jive_selection_bounds_north"), 11.5);
        assert_eq!(file_text(&file, "H5Jive_selection_from_date"), "2024-01-02");
        assert_eq!(
            file_text(&file, "H5Jive_selection_through_date"),
            "2024-01-02"
        );
        assert_eq!(file_text(&file, "H5Jive_selection_scan_filter"), "backward");
        assert_eq!(file_number(&file, "H5Jive_source_count"), 1.0);
        assert_eq!(file_number(&file, "H5Jive_products_exported"), 1.0);
        assert_eq!(
            file_text(&file, "H5Jive_source_0000_path"),
            display_path(&source)
        );
        assert_eq!(file_text(&file, "H5Jive_source_0000_sha256"), expected_sha);
        assert_eq!(
            file_number(&file, "H5Jive_source_0000_size_bytes"),
            expected_size
        );
        assert_eq!(
            file_text(&file, "H5Jive_requested_variable_0000_path"),
            "temperature"
        );
        assert_eq!(
            file_text(&file, "H5Jive_requested_variable_0000_shape"),
            "3,2,3"
        );
        assert_eq!(
            file_text(&file, "H5Jive_requested_variable_0000_regular_grid"),
            "true"
        );
        assert_eq!(
            file_text(&file, "H5Jive_requested_variable_0000_time"),
            "time"
        );
        let rules = file_text(&file, "H5Jive_geolocation_rules");
        assert!(rules.contains("\"file_glob\":\"fixture-*.nc\""), "{rules}");
        assert!(rules.contains("\"backward_values\":[2,3]"), "{rules}");
        assert!(rules.contains("\"default_filter\":\"forward\""), "{rules}");
        let history = file_text(&file, "history");
        assert!(history.contains(&timestamp));
        assert!(history.contains(env!("CARGO_PKG_VERSION")));
        assert!(history.contains(label));
        match mode {
            SubsetMode::Native => {}
            SubsetMode::TimeSeries => {
                assert_eq!(file_text(&file, "H5Jive_series_group"), "series");
                assert_eq!(file_text(&file, "H5Jive_series_dimension"), "product");
            }
            SubsetMode::Mosaic => {
                assert_eq!(file_text(&file, "H5Jive_mosaic_method"), "maximum");
                assert_eq!(file_text(&file, "H5Jive_mosaic_sampling"), "center");
                assert_eq!(file_number(&file, "H5Jive_mosaic_resolution"), 0.5);
                assert_eq!(file_number(&file, "H5Jive_mosaic_max_cells"), 1000.0);
                assert_eq!(file_number(&file, "H5Jive_mosaic_max_values"), 2000.0);
                assert_eq!(
                    file_text(&file, "H5Jive_mosaic_channel_selection"),
                    "explicit"
                );
                assert_eq!(file_number(&file, "H5Jive_mosaic_channel_start"), 0.0);
                assert_eq!(file_number(&file, "H5Jive_mosaic_channel_count"), 1.0);
            }
        }
    }
}

#[test]
fn provenance_hashes_each_source_independently() {
    let directory = TempDirectory::new();
    let first = directory.0.join("first.nc");
    let second = directory.0.join("second.nc");
    write_grid(&first, 1.0);
    write_grid(&second, 100.0);
    let first_sha = file_sha256(&first);
    let second_sha = file_sha256(&second);
    assert_ne!(first_sha, second_sha);
    let variable = inspect_subset_product(&first)
        .unwrap()
        .into_iter()
        .find(|variable| variable.path == "temperature")
        .unwrap();
    let output = directory.0.join("combined.nc");
    let mut request = request(&first, &output, variable, SubsetMode::Mosaic);
    request.products = vec![first.clone(), second.clone()];
    export_subset(&request).unwrap();
    let file = netcdf::open(&output).unwrap();
    assert_eq!(file_number(&file, "H5Jive_source_count"), 2.0);
    assert_eq!(file_text(&file, "H5Jive_source_0000_sha256"), first_sha);
    assert_eq!(file_text(&file, "H5Jive_source_0001_sha256"), second_sha);
    assert_eq!(
        file_text(&file, "H5Jive_source_0000_path"),
        display_path(&first)
    );
    assert_eq!(
        file_text(&file, "H5Jive_source_0001_path"),
        display_path(&second)
    );
}
