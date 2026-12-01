use h5jive_data::File;
use std::io::Write as _;
use zip::write::{FileOptions, ZipWriter};

#[test]
fn enmap_cube_exposes_swath_geolocation() {
    let dir = std::env::temp_dir().join(format!(
        "h5jive-enmap-geo-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let zip_path = dir.join("cube.zip");
    let file = std::fs::File::create(&zip_path).unwrap();
    let mut writer = ZipWriter::new(file);
    writer
        .start_file(
            "cube.hdr",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    writer
        .write_all(
            b"ENVI\nsamples = 3\nlines = 2\nbands = 1\nheader offset = 0\ndata type = 2\ninterleave = bsq\nbyte order = 0\nmap info = {UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84}\n",
        )
        .unwrap();
    writer
        .start_file(
            "cube.bsq",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    for value in [10_i16, 20, 30, 40, 50, 60] {
        writer.write_all(&value.to_le_bytes()).unwrap();
    }
    writer.finish().unwrap();

    let file = File::open(&zip_path).unwrap();
    let cube = "/cube/data";
    assert_eq!(file.dataset_info(cube).unwrap().shape, vec![1, 2, 3]);
    assert_eq!(
        file.masked_region(cube, &[0, 0, 0], &[1, 2, 3])
            .unwrap()
            .data,
        vec![10.0, 20.0, 30.0, 40.0, 50.0, 60.0]
    );
    let geo = file.geolocation(cube).unwrap().expect("swath geolocation");
    assert_eq!(geo.latitude, "/cube/latitude");
    assert_eq!(geo.longitude, "/cube/longitude");
    assert_eq!(
        geo.latitude_bounds.as_deref(),
        Some("/cube/latitude_bounds")
    );
    assert_eq!(
        geo.longitude_bounds.as_deref(),
        Some("/cube/longitude_bounds")
    );
    let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((50.0..54.0).contains(&latitude), "{latitude}");
    assert!((4.0..8.0).contains(&longitude), "{longitude}");
    let latitude_bounds = file
        .region(
            geo.latitude_bounds.as_ref().unwrap(),
            &[0, 0, 0],
            &[1, 1, 4],
        )
        .unwrap()
        .data;
    let longitude_bounds = file
        .region(
            geo.longitude_bounds.as_ref().unwrap(),
            &[0, 0, 0],
            &[1, 1, 4],
        )
        .unwrap()
        .data;
    assert!(latitude_bounds
        .iter()
        .all(|value| (50.0..54.0).contains(value)));
    assert!(longitude_bounds
        .iter()
        .all(|value| (4.0..8.0).contains(value)));
}

#[test]
fn arbitrary_map_info_falls_back_to_metadata_bounding_polygon() {
    let dir = std::env::temp_dir().join(format!(
        "h5jive-enmap-polygon-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let zip_path = dir.join("cube.zip");
    let file = std::fs::File::create(&zip_path).unwrap();
    let mut writer = ZipWriter::new(file);
    writer
        .start_file(
            "cube.hdr",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    writer
        .write_all(
            b"ENVI\nsamples = 3\nlines = 2\nbands = 1\nheader offset = 0\ndata type = 2\ninterleave = bsq\nbyte order = 0\nmap info = {Arbitrary, 1, 1, 0, 0, 1, 1, 0, North}\n",
        )
        .unwrap();
    writer
        .start_file(
            "cube.bsq",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    for value in [10_i16, 20, 30, 40, 50, 60] {
        writer.write_all(&value.to_le_bytes()).unwrap();
    }
    writer
        .start_file(
            "metadata.xml",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    writer
        .write_all(
            b"<metadata><base><spatialCoverage><boundingPolygon>\
<point><frame>upper_left</frame><latitude unit=\"DEG\">37.71016971</latitude><longitude unit=\"DEG\">-117.307991551</longitude></point>\
<point><frame>upper_right</frame><latitude unit=\"DEG\">37.655398455</latitude><longitude unit=\"DEG\">-116.954604354</longitude></point>\
<point><frame>lower_left</frame><latitude unit=\"DEG\">37.441156852</latitude><longitude unit=\"DEG\">-117.390979649</longitude></point>\
<point><frame>lower_right</frame><latitude unit=\"DEG\">37.386791006</latitude><longitude unit=\"DEG\">-117.040009815</longitude></point>\
</boundingPolygon></spatialCoverage></base></metadata>",
        )
        .unwrap();
    writer.finish().unwrap();

    let file = File::open(&zip_path).unwrap();
    let cube = "/cube/data";
    let geo = file.geolocation(cube).unwrap().expect("swath geolocation");
    let latitude = file.region(&geo.latitude, &[0, 0], &[2, 3]).unwrap();
    let longitude = file.region(&geo.longitude, &[0, 0], &[2, 3]).unwrap();
    assert!(latitude
        .data
        .iter()
        .all(|value| (37.0..38.0).contains(value)));
    assert!(longitude
        .data
        .iter()
        .all(|value| (-118.0..-116.0).contains(value)));
    assert_eq!(latitude.data.len(), 6);
    assert_eq!(longitude.data.len(), 6);
}
