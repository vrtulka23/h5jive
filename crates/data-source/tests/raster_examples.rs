use h5jive_data::{File, FileFormat};
use std::path::{Path, PathBuf};

fn raster_example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/rasters")
        .join(name)
}

fn assert_bundled_envi_example(path: &Path) {
    let file = File::open(path).unwrap();
    assert_eq!(file.format, FileFormat::Envi);
    assert_eq!(
        file.dataset_info("/envi_geographic/data").unwrap().shape,
        vec![3, 64, 96]
    );
    assert_eq!(
        file.axis_names("/envi_geographic/data").unwrap(),
        vec!["band", "line", "sample"]
    );
    let derived = file.tree.children[0]
        .children
        .iter()
        .find(|entry| entry.name == "Derived")
        .expect("Derived group");
    assert_eq!(derived.path, "/envi_geographic/derived");
    assert_eq!(
        derived
            .children
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        [
            "latitude",
            "longitude",
            "latitude_bounds",
            "longitude_bounds",
        ]
    );
    assert!(file
        .attributes("/envi_geographic/data")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "data ignore value" && attribute.value == "-9999"));

    let geo = file.geolocation("/envi_geographic/data").unwrap().unwrap();
    let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((latitude - 55.921_875).abs() < 1e-12, "{latitude}");
    assert!((longitude + 5.921_875).abs() < 1e-12, "{longitude}");

    let statistics = file.statistics("/envi_geographic/data", 1_000_000).unwrap();
    assert!(statistics.fill > 0);
    assert!(statistics.valid > 10_000);
    assert!(statistics.min.unwrap() > 0.0);
}

#[test]
fn bundled_envi_example_is_georeferenced_and_contains_fill_cells() {
    assert_bundled_envi_example(&raster_example("envi_geographic.bsq"));
    assert_bundled_envi_example(&raster_example("envi_geographic.hdr"));
}

#[test]
fn bundled_geotiff_example_is_utm_georeferenced_and_contains_nodata() {
    let path = raster_example("geotiff_utm.tif");
    let file = File::open(&path).unwrap();
    assert_eq!(file.format, FileFormat::GeoTiff);
    let info = file.dataset_info("/geotiff_utm/data").unwrap();
    assert_eq!(info.shape, vec![64, 80]);
    assert_eq!(info.datatype, "float32");
    assert!(file
        .attributes("/geotiff_utm/data")
        .unwrap()
        .iter()
        .any(|attribute| { attribute.name == "crs" && attribute.value.contains("UTM zone 32N") }));

    let geo = file.geolocation("/geotiff_utm/data").unwrap().unwrap();
    let derived = file.tree.children[0]
        .children
        .iter()
        .find(|entry| entry.name == "Derived")
        .expect("Derived group");
    assert_eq!(
        derived
            .children
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        [
            "latitude",
            "longitude",
            "latitude_bounds",
            "longitude_bounds",
            "northing",
            "easting",
        ]
    );
    let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((52.0..56.0).contains(&latitude), "{latitude}");
    assert!((2.0..10.0).contains(&longitude), "{longitude}");

    let statistics = file.statistics("/geotiff_utm/data", 1_000_000).unwrap();
    assert!(statistics.fill > 0);
    assert!(statistics.valid > 4_000);
    assert!(statistics.min.unwrap() > 0.0);
}
