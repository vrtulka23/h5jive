use h5jive_data::{File, Kind};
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
    assert_eq!(geo.latitude, "/cube/derived/latitude");
    assert_eq!(geo.longitude, "/cube/derived/longitude");
    assert_eq!(
        geo.latitude_bounds.as_deref(),
        Some("/cube/derived/latitude_bounds")
    );
    assert_eq!(
        geo.longitude_bounds.as_deref(),
        Some("/cube/derived/longitude_bounds")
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

#[test]
fn enmap_derived_group_exposes_xml_spectral_and_projected_arrays() {
    let dir = std::env::temp_dir().join(format!(
        "h5jive-enmap-derived-test-{}-{}",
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
            "SPECTRAL_IMAGE_VNIR.hdr",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    writer
        .write_all(
            b"ENVI\nsamples = 3\nlines = 2\nbands = 2\nheader offset = 0\ndata type = 4\ninterleave = bsq\nbyte order = 0\nmap info = {UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84}\n",
        )
        .unwrap();
    writer
        .start_file(
            "SPECTRAL_IMAGE_VNIR.bsq",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    for value in 1..=12 {
        writer.write_all(&(value as f32).to_le_bytes()).unwrap();
    }
    writer
        .start_file(
            "metadata.xml",
            FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    writer
        .write_all(
            b"<metadata><bandCharacterisation>\
<bandID><wavelengthCenterOfBand>665.0</wavelengthCenterOfBand><FWHMOfBand>10.0</FWHMOfBand></bandID>\
<bandID><wavelengthCenterOfBand>760.0</wavelengthCenterOfBand><FWHMOfBand>12.0</FWHMOfBand></bandID>\
</bandCharacterisation><product><image><name>SPECTRAL_IMAGE_VNIR.bsq</name>\
<format>binary, unit: at-sensor-radiance in W/m^2/sr/nm</format></image></product></metadata>",
        )
        .unwrap();
    writer.finish().unwrap();

    let file = File::open(&zip_path).unwrap();
    let cube = file
        .tree
        .children
        .iter()
        .find(|entry| entry.name == "SPECTRAL_IMAGE_VNIR")
        .expect("cube group");
    assert!(matches!(cube.kind, Kind::Group));
    assert_eq!(
        cube.children
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["data", "Derived"]
    );
    let derived = cube
        .children
        .iter()
        .find(|entry| entry.name == "Derived")
        .expect("Derived group");
    assert_eq!(derived.path, "/SPECTRAL_IMAGE_VNIR/derived");
    assert!(matches!(derived.kind, Kind::Group));
    let mut names = derived
        .children
        .iter()
        .map(|entry| entry.name.as_str())
        .collect::<Vec<_>>();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "easting",
            "fwhm",
            "latitude",
            "latitude_bounds",
            "longitude",
            "longitude_bounds",
            "northing",
            "wavelength",
        ]
    );
    assert!(file
        .attributes("/SPECTRAL_IMAGE_VNIR/derived")
        .unwrap()
        .is_empty());

    let data = "/SPECTRAL_IMAGE_VNIR/data";
    assert_eq!(
        file.values("/SPECTRAL_IMAGE_VNIR/derived/wavelength", 10)
            .unwrap()
            .data,
        [665.0, 760.0]
    );
    assert_eq!(
        file.values("/SPECTRAL_IMAGE_VNIR/derived/fwhm", 10)
            .unwrap()
            .data,
        [10.0, 12.0]
    );
    assert_eq!(
        file.values("/SPECTRAL_IMAGE_VNIR/derived/easting", 10)
            .unwrap()
            .data,
        [315_720.0, 315_750.0, 315_780.0]
    );
    assert_eq!(
        file.values("/SPECTRAL_IMAGE_VNIR/derived/northing", 10)
            .unwrap()
            .data,
        [5_942_520.0, 5_942_490.0]
    );
    assert_eq!(
        file.attributes("/SPECTRAL_IMAGE_VNIR/derived/wavelength")
            .unwrap()
            .iter()
            .find(|attribute| attribute.name == "units")
            .map(|attribute| attribute.value.as_str()),
        Some("nm")
    );
    assert!(file
        .attributes(data)
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "units" && attribute.value == "W/m^2/sr/nm"));

    assert_eq!(
        file.axis_names(data).unwrap(),
        ["wavelength", "northing", "easting"]
    );
    let axes = file.coordinate_axes(data).unwrap();
    assert_eq!(
        axes.iter()
            .map(|axis| axis.variable.as_deref())
            .collect::<Vec<_>>(),
        [
            Some("/SPECTRAL_IMAGE_VNIR/derived/wavelength"),
            Some("/SPECTRAL_IMAGE_VNIR/derived/northing"),
            Some("/SPECTRAL_IMAGE_VNIR/derived/easting"),
        ]
    );
    let aux = file.auxiliary_coordinates(data).unwrap();
    assert!(aux.iter().all(|coordinate| coordinate.is_derived));
    let find = |role: &str| {
        aux.iter()
            .find(|coordinate| coordinate.role == role)
            .unwrap_or_else(|| panic!("missing auxiliary role {role}"))
    };
    assert_eq!(find("latitude").units.as_deref(), Some("degrees_north"));
    assert_eq!(find("longitude").units.as_deref(), Some("degrees_east"));
    assert_eq!(find("projected_x").units.as_deref(), Some("m"));
    assert_eq!(
        find("projected_y").crs.as_deref(),
        Some("WGS 84 / UTM zone 32N")
    );

    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}
