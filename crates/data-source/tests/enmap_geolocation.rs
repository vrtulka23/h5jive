use h5jive_data::{File, Kind, SpatialAxes, TempWorkspace};
use std::io::Write as _;
use zip::write::{FileOptions, ZipWriter};

#[test]
fn enmap_quantity_metadata_labels_levels_and_preserves_calibrated_samples() {
    use h5jive_data::ValueEncoding;
    let workspace = TempWorkspace::new("enmap-quantity-labels").unwrap();
    for (level, format, name, unit, data_type, marker, gain, offset, expected) in [
        (
            "L1B",
            "at-sensor-radiance in W/m^2/sr/nm",
            "TOA radiance (L1B)",
            "W/m^2/sr/nm",
            12,
            0,
            "0.5, 2, 0.25",
            "10, -1, 100",
            vec![0.0, 15.0, 0.0, 39.0, 0.0, 107.5],
        ),
        (
            "L1C",
            "at-sensor-radiance in W/m^2/sr/nm",
            "Geometrically corrected TOA radiance (L1C)",
            "W/m^2/sr/nm",
            12,
            0,
            "0.5, 2, 0.25",
            "10, -1, 100",
            vec![0.0, 15.0, 0.0, 39.0, 0.0, 107.5],
        ),
        (
            "L2A",
            "absolute value of surface reflectance",
            "Surface reflectance (L2A)",
            "1",
            2,
            -32768,
            "0.0001, 0.0001, 0.0001",
            "0, 0, 0",
            vec![-32768.0, 0.001, -32768.0, 0.002, -32768.0, 0.003],
        ),
    ] {
        let path = workspace.path().join(format!("{level}.zip"));
        let mut writer = ZipWriter::new(std::fs::File::create(&path).unwrap());
        let header = format!("ENVI\nsamples = 2\nlines = 1\nbands = 3\ndata type = {data_type}\ninterleave = bsq\nbyte order = 0\ndata ignore value = {marker}\ndata gain values = {{{gain}}}\ndata offset values = {{{offset}}}\n");
        writer
            .start_file("scene.hdr", FileOptions::<()>::default())
            .unwrap();
        writer.write_all(header.as_bytes()).unwrap();
        writer
            .start_file("scene.bsq", FileOptions::<()>::default())
            .unwrap();
        for value in [marker, 10, marker, 20, marker, 30] {
            writer.write_all(&(value as i16).to_le_bytes()).unwrap();
        }
        writer
            .start_file("metadata.xml", FileOptions::<()>::default())
            .unwrap();
        writer.write_all(format!("<metadata><processingLevel>{level}</processingLevel><product><image><name>scene.bsq</name><format>binary, unit: {format}</format></image></product></metadata>").as_bytes()).unwrap();
        // A processing level alone does not make an unrelated cube radiance.
        writer
            .start_file("quality.hdr", FileOptions::<()>::default())
            .unwrap();
        writer
            .write_all(b"ENVI\nsamples = 2\nlines = 1\nbands = 1\ndata type = 1\n")
            .unwrap();
        writer.finish().unwrap();
        let file = File::open(&path).unwrap();
        assert_eq!(
            file.dataset_display_name("/scene/data").as_deref(),
            Some(name)
        );
        assert_eq!(file.dataset_display_name("/quality/data"), None);
        assert_eq!(file.dataset_display_name("/scene/derived/wavelength"), None);
        let attributes = file.attributes("/scene/data").unwrap();
        for (key, value) in [
            ("long_name", name),
            ("units", unit),
            ("processing_level", level),
        ] {
            assert!(
                attributes.iter().any(|a| a.name == key && a.value == value),
                "{level}: {key}"
            );
        }
        let stored = file
            .masked_region_with_encoding(
                "/scene/data",
                &[0, 0, 0],
                &[3, 1, 2],
                ValueEncoding::Stored,
            )
            .unwrap();
        assert_eq!(
            stored.data,
            [
                marker as f64,
                10.0,
                marker as f64,
                20.0,
                marker as f64,
                30.0
            ]
        );
        let physical = file
            .masked_region_with_encoding(
                "/scene/data",
                &[0, 0, 0],
                &[3, 1, 2],
                ValueEncoding::Physical,
            )
            .unwrap();
        for (actual, expected) in physical.data.iter().zip(expected) {
            assert!(
                (actual - expected).abs() <= 1e-14,
                "{level}: {actual} != {expected}"
            );
        }
        assert_eq!(
            physical.missing,
            Some(vec![true, false, true, false, true, false])
        );
        assert_eq!(physical.missing, stored.missing);
        let cube = file
            .tree
            .children
            .iter()
            .find(|e| e.name == "scene")
            .unwrap();
        assert!(cube
            .children
            .iter()
            .any(|e| e.name == "data" && e.path == "/scene/data"));
    }
}

#[test]
fn enmap_zip_preserves_envi_nodata_masks_and_statistics() {
    use h5jive_data::{DerivedRecipe, ValueEncoding};

    let workspace = TempWorkspace::new("enmap-nodata-parity").unwrap();
    let cases = [
        (
            "uint16",
            12,
            "0",
            [4_u16, 0, 8, 6, 12, 10]
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        ),
        (
            "int16",
            2,
            "-999",
            [4_i16, -999, 8, 6, 12, 10]
                .into_iter()
                .flat_map(i16::to_le_bytes)
                .collect::<Vec<_>>(),
        ),
        (
            "float32",
            4,
            "0.1",
            [
                f32::from_bits(0.1_f32.to_bits() + 1),
                0.1,
                8.0,
                6.0,
                12.0,
                10.0,
            ]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect(),
        ),
        (
            "int64",
            14,
            "9223372036854775806",
            [i64::MAX - 2, i64::MAX - 1, 8, 6, 12, 10]
                .into_iter()
                .flat_map(i64::to_le_bytes)
                .collect(),
        ),
        (
            "uint64",
            15,
            "18446744073709551615",
            [u64::MAX - 1, u64::MAX, 8, 6, 12, 10]
                .into_iter()
                .flat_map(u64::to_le_bytes)
                .collect(),
        ),
    ];
    for (name, data_type, marker, bytes) in cases {
        let directory = workspace.path().join(name);
        std::fs::create_dir(&directory).unwrap();
        let header = format!("ENVI\nsamples = 2\nlines = 1\nbands = 3\ndata type = {data_type}\ninterleave = bsq\nbyte order = 0\ndata ignore value = {marker}\n");
        std::fs::write(directory.join("scene.hdr"), &header).unwrap();
        std::fs::write(directory.join("scene.bsq"), &bytes).unwrap();
        let zip_path = directory.join("scene.zip");
        let mut writer = ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        writer
            .start_file("scene.hdr", FileOptions::<()>::default())
            .unwrap();
        writer.write_all(header.as_bytes()).unwrap();
        writer
            .start_file("scene.bsq", FileOptions::<()>::default())
            .unwrap();
        writer.write_all(&bytes).unwrap();
        writer.finish().unwrap();

        let direct = File::open(&directory.join("scene.bsq")).unwrap();
        let archive = File::open(&zip_path).unwrap();
        for encoding in [ValueEncoding::Stored, ValueEncoding::Physical] {
            let a = direct
                .masked_region_with_encoding("/scene/data", &[0, 0, 0], &[3, 1, 2], encoding)
                .unwrap();
            let b = archive
                .masked_region_with_encoding("/scene/data", &[0, 0, 0], &[3, 1, 2], encoding)
                .unwrap();
            assert_eq!(a.data, b.data, "{name}");
            assert_eq!(a.data[1], b.data[1]); // Stored nodata samples are retained.
            for i in 0..6 {
                assert_eq!(a.is_missing(i), i == 1, "{name}, index {i}");
                assert_eq!(b.is_missing(i), a.is_missing(i), "{name}, index {i}");
            }
        }
        let a = direct.statistics("/scene/data", 6).unwrap();
        let b = archive.statistics("/scene/data", 6).unwrap();
        assert_eq!((b.valid, b.fill, b.mean), (a.valid, a.fill, a.mean));
        assert_eq!((b.valid, b.fill), (5, 1));
        let attributes = archive.attributes("/scene/data").unwrap();
        assert!(attributes
            .iter()
            .any(|a| a.name == "_FillValue" && a.value == marker));

        let rgb = DerivedRecipe::rgb("/scene/data", [0, 1, 2]);
        let source_fill = archive
            .region("/scene/data", &[0, 0, 1], &[1, 1, 1])
            .unwrap()
            .data[0];
        for channel in 0..3 {
            let region = archive
                .derived_component_region(&rgb.path(), channel, &[0, 0], &[1, 2])
                .unwrap();
            assert!(!region.is_missing(0), "{name}");
            assert!(region.is_missing(1), "{name}");
            assert_eq!(region.data[1], source_fill, "{name}: retain source fill");
            assert!(
                region.data[1].is_finite(),
                "{name}: Fill must not become NaN"
            );
        }
        let stats = archive.statistics(&rgb.path(), 6).unwrap();
        assert_eq!((stats.valid, stats.fill, stats.nan), (3, 3, 0), "{name}");
    }
}

#[test]
fn enmap_zip_per_band_gain_and_offset_apply_to_physical_reads() {
    use h5jive_data::{DerivedRecipe, ValueEncoding};

    let workspace = TempWorkspace::new("enmap-gain-offset").unwrap();
    let header = "ENVI\nsamples = 2\nlines = 1\nbands = 3\ndata type = 12\ninterleave = bsq\nbyte order = 0\ndata ignore value = 0\ndata gain values = {0.5, 2.0, 0.25}\ndata offset values = {10.0, -1.0, 100.0}\n";
    let bytes = [0_u16, 4, 0, 3, 0, 8]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let zip_path = workspace.path().join("calibrated.zip");
    let mut writer = ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    writer
        .start_file("scene.hdr", FileOptions::<()>::default())
        .unwrap();
    writer.write_all(header.as_bytes()).unwrap();
    writer
        .start_file("scene.bsq", FileOptions::<()>::default())
        .unwrap();
    writer.write_all(&bytes).unwrap();
    writer.finish().unwrap();

    let file = File::open(&zip_path).unwrap();
    let start = [0, 0, 0];
    let count = [3, 1, 2];
    let stored = file
        .masked_region_with_encoding("/scene/data", &start, &count, ValueEncoding::Stored)
        .unwrap();
    assert_eq!(stored.data, [0.0, 4.0, 0.0, 3.0, 0.0, 8.0]);
    let physical = file
        .masked_region_with_encoding("/scene/data", &start, &count, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(physical.data, [0.0, 12.0, 0.0, 5.0, 0.0, 102.0]);
    assert_eq!(
        physical.missing,
        Some(vec![true, false, true, false, true, false])
    );
    let attributes = file.attributes("/scene/data").unwrap();
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "data gain values"));
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "data offset values"));

    let rgb = DerivedRecipe::rgb("/scene/data", [0, 1, 2]);
    for (channel, expected) in [[0.0, 12.0], [0.0, 5.0], [0.0, 102.0]]
        .into_iter()
        .enumerate()
    {
        let region = file
            .derived_component_region(&rgb.path(), channel, &[0, 0], &[1, 2])
            .unwrap();
        assert_eq!(region.data, expected);
        assert_eq!(region.missing, Some(vec![true, false]));
    }
    let statistics = file.statistics(&rgb.path(), 6).unwrap();
    assert_eq!((statistics.valid, statistics.fill), (3, 3));
    assert_eq!(statistics.min, Some(5.0));
    assert_eq!(statistics.max, Some(102.0));
}

#[test]
fn enmap_cube_exposes_swath_geolocation() {
    let workspace = TempWorkspace::new("enmap-geo-test").unwrap();
    let zip_path = workspace.path().join("cube.zip");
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
        file.spatial_axes(cube).unwrap(),
        Some(SpatialAxes {
            row_axis: 1,
            column_axis: 2,
        })
    );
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
    for encoding in [
        h5jive_data::ValueEncoding::Stored,
        h5jive_data::ValueEncoding::Physical,
    ] {
        let (paired_latitude, paired_longitude) = file
            .geographic_coordinate_pair(&geo.latitude, &geo.longitude, &[0, 0], &[2, 3], encoding)
            .unwrap();
        let latitude = file
            .masked_region_with_encoding(&geo.latitude, &[0, 0], &[2, 3], encoding)
            .unwrap();
        let longitude = file
            .masked_region_with_encoding(&geo.longitude, &[0, 0], &[2, 3], encoding)
            .unwrap();
        assert_eq!(paired_latitude.data, latitude.data);
        assert_eq!(paired_longitude.data, longitude.data);
        assert_eq!(paired_latitude.missing, latitude.missing);
        assert_eq!(paired_longitude.missing, longitude.missing);

        let (paired_latitude_bounds, paired_longitude_bounds) = file
            .geographic_coordinate_pair(
                geo.latitude_bounds.as_deref().unwrap(),
                geo.longitude_bounds.as_deref().unwrap(),
                &[0, 0, 0],
                &[2, 3, 4],
                encoding,
            )
            .unwrap();
        let latitude_bounds = file
            .masked_region_with_encoding(
                geo.latitude_bounds.as_deref().unwrap(),
                &[0, 0, 0],
                &[2, 3, 4],
                encoding,
            )
            .unwrap();
        let longitude_bounds = file
            .masked_region_with_encoding(
                geo.longitude_bounds.as_deref().unwrap(),
                &[0, 0, 0],
                &[2, 3, 4],
                encoding,
            )
            .unwrap();
        assert_eq!(paired_latitude_bounds.data, latitude_bounds.data);
        assert_eq!(paired_longitude_bounds.data, longitude_bounds.data);
    }
}

#[test]
fn arbitrary_map_info_falls_back_to_metadata_bounding_polygon() {
    let workspace = TempWorkspace::new("enmap-polygon-test").unwrap();
    let zip_path = workspace.path().join("cube.zip");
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
    let workspace = TempWorkspace::new("enmap-derived-test").unwrap();
    let zip_path = workspace.path().join("cube.zip");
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
    assert_eq!(
        file.spatial_axes(data).unwrap(),
        Some(SpatialAxes {
            row_axis: 1,
            column_axis: 2,
        })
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
}
