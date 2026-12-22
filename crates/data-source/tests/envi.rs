use h5jive_data::{File, FileFormat, Kind};
use std::path::{Path, PathBuf};

fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "h5jive-envi-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_envi(dir: &Path, stem: &str, header: &str, data_extension: &str, data: &[u8]) -> PathBuf {
    std::fs::write(dir.join(format!("{stem}.hdr")), header).unwrap();
    let data_path = dir.join(format!("{stem}.{data_extension}"));
    std::fs::write(&data_path, data).unwrap();
    data_path
}

fn int16_le(values: &[i16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn int16_be(values: &[i16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

fn float32_le(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

#[test]
fn envi_float_fill_uses_storage_precision_without_masking_adjacent_values() {
    use h5jive_data::ValueEncoding;
    let dir = test_dir("float-fill");
    for (literal, marker) in [("0.1", 0.1_f32), ("-3.4028235e+38", f32::MIN)] {
        let adjacent = f32::from_bits(if marker.is_sign_negative() {
            marker.to_bits() - 1
        } else {
            marker.to_bits() + 1
        });
        for byte_order in [0, 1] {
            let header = format!("ENVI\nsamples = 2\nlines = 2\ndata type = 4\nbyte order = {byte_order}\ndata ignore value = {literal}\n");
            let bytes: Vec<_> = [marker, adjacent, 1.0, marker]
                .into_iter()
                .flat_map(|value| {
                    if byte_order == 0 {
                        value.to_le_bytes()
                    } else {
                        value.to_be_bytes()
                    }
                })
                .collect();
            let path = write_envi(&dir, "float", &header, "bsq", &bytes);
            let file = File::open(&path).unwrap();
            assert_eq!(
                file.values("/float/data", 4).unwrap().data,
                [
                    f64::from(marker),
                    f64::from(adjacent),
                    1.0,
                    f64::from(marker)
                ]
            );
            for encoding in [ValueEncoding::Stored, ValueEncoding::Physical] {
                let region = file
                    .cf_region_with_encoding("/float/data", &[0, 0], &[2, 2], encoding)
                    .unwrap();
                assert_eq!(region.missing, [true, false, false, true], "{literal}");
                let slice = file
                    .masked_region_with_encoding("/float/data", &[1, 0], &[1, 2], encoding)
                    .unwrap();
                assert_eq!(slice.missing.unwrap(), [false, true]);
                assert_eq!(slice.fill_value, Some(f64::from(marker)));
            }
            let statistics = file.statistics("/float/data", 4).unwrap();
            assert_eq!((statistics.fill, statistics.valid), (2, 2));
            assert!(file
                .attributes("/float/data")
                .unwrap()
                .iter()
                .any(|a| a.name == "_FillValue" && a.value == literal));
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn envi_per_band_gain_and_offset_decode_physical_values_and_preserve_fill() {
    use h5jive_data::ValueEncoding;

    let dir = test_dir("gain-offset");
    let header = "ENVI\nsamples = 2\nlines = 1\nbands = 3\ndata type = 12\ninterleave = bsq\nbyte order = 0\ndata ignore value = 0\ndata gain values = {0.5, 2.0, 0.25}\ndata offset values = {10.0, -1.0, 100.0}\n";
    let bytes = [0_u16, 4, 0, 3, 0, 8]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let path = write_envi(&dir, "calibrated", header, "bsq", &bytes);
    let file = File::open(&path).unwrap();
    let start = [0, 0, 0];
    let count = [3, 1, 2];

    let stored = file
        .region_with_encoding("/calibrated/data", &start, &count, ValueEncoding::Stored)
        .unwrap();
    assert_eq!(stored.data, [0.0, 4.0, 0.0, 3.0, 0.0, 8.0]);
    let physical = file
        .region_with_encoding("/calibrated/data", &start, &count, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(physical.data, [0.0, 12.0, 0.0, 5.0, 0.0, 102.0]);
    let physical_slice = file
        .region_with_encoding(
            "/calibrated/data",
            &[1, 0, 0],
            &[2, 1, 2],
            ValueEncoding::Physical,
        )
        .unwrap();
    assert_eq!(physical_slice.data, [0.0, 5.0, 0.0, 102.0]);
    let values = file
        .values_with_encoding("/calibrated/data", 6, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(values.data, [0.0, 12.0, 0.0, 5.0, 0.0, 102.0]);

    let masked = file
        .masked_region_with_encoding("/calibrated/data", &start, &count, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(masked.data, [0.0, 12.0, 0.0, 5.0, 0.0, 102.0]);
    assert_eq!(
        masked.missing.as_deref(),
        Some([true, false, true, false, true, false].as_slice())
    );
    let cf = file
        .cf_region_with_encoding("/calibrated/data", &start, &count, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(cf.values, [0.0, 12.0, 0.0, 5.0, 0.0, 102.0]);
    assert_eq!(cf.missing, [true, false, true, false, true, false]);

    let statistics = file
        .statistics_with_encoding("/calibrated/data", 6, ValueEncoding::Physical)
        .unwrap();
    assert_eq!((statistics.valid, statistics.fill), (3, 3));
    assert_eq!(statistics.min, Some(5.0));
    assert_eq!(statistics.max, Some(102.0));
    assert!((statistics.mean.unwrap() - 119.0 / 3.0).abs() < 1e-12);

    let attributes = file.attributes("/calibrated/data").unwrap();
    assert!(
        attributes
            .iter()
            .any(|attribute| attribute.name == "data gain values"
                && attribute.value == "0.5, 2, 0.25")
    );
    assert!(attributes.iter().any(
        |attribute| attribute.name == "data offset values" && attribute.value == "10, -1, 100"
    ));
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn envi_nv5_wgs84_datum_alias_retains_geolocation() {
    let dir = test_dir("nv5-wkt");
    // Geographic example in the pinned NV5 ENVI Header Files reference.
    let wkt = r#"GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]]"#;
    let projected = format!(
        r#"PROJCS["WGS 84 / UTM zone 16N",{wkt},PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",-87],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",500000],PARAMETER["false_northing",0],UNIT["metre",1]]"#
    );
    for (map_info, wkt, expected) in [
        ("Geographic Lat/Lon, 1, 1, -10, 50, 0.1, 0.2, WGS-84, units=Degrees", wkt, (49.9, -9.95)),
        ("UTM, 1, 1, 876649.710270299, 997327.603863199, 30, 30, 16, North, WGS-84, units=Meters", projected.as_str(), (9.006_299_716_764_705, -83.574_990_955_694_8)),
    ] {
      for (datum, supported) in [("D_WGS_1984", true), ("D_NAD_1983", false)] {
        let declared = wkt.replace("D_WGS_1984", datum);
        let header = format!("ENVI\nsamples = 2\nlines = 2\ndata type = 1\nmap info = {{{map_info}}}\ncoordinate system string = {{{declared}}}\n");
        let path = write_envi(&dir, "scene", &header, "bsq", &[1, 2, 3, 4]);
        let file = File::open(&path).unwrap();
        let geo = file.geolocation("/scene/data").unwrap();
        assert_eq!(geo.is_some(), supported, "{datum}");
        if let Some(geo) = geo {
            let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
            let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
            assert!((latitude - expected.0).abs() < 1e-7);
            assert!((longitude - expected.1).abs() < 1e-7);
        }
      }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn geographic_coordinate_pair_matches_separate_reads_for_geographic_and_utm_rasters() {
    use h5jive_data::ValueEncoding;

    let dir = test_dir("paired-geographic-coordinates");
    let cases = [
        (
            "geographic",
            "Geographic Lat/Lon, 1, 1, -10, 50, 0.1, 0.2, WGS-84, units=Degrees",
        ),
        (
            "utm",
            "UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84, units=Meters",
        ),
    ];
    for (name, map_info) in cases {
        let header = format!(
            "ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 1\ninterleave = bsq\nbyte order = 0\nmap info = {{{map_info}}}\n"
        );
        let path = write_envi(&dir, name, &header, "bsq", &[1, 2, 3, 4, 5, 6]);
        let file = File::open(&path).unwrap();
        let geo = file.geolocation(&format!("/{name}/data")).unwrap().unwrap();
        let root = geo.latitude.strip_suffix("/derived/latitude").unwrap();
        let latitude_bounds = format!("{root}/derived/latitude_bounds");
        let longitude_bounds = format!("{root}/derived/longitude_bounds");
        let regions = [
            (&geo.latitude, &geo.longitude, vec![0, 0], vec![2, 3]),
            (&geo.latitude, &geo.longitude, vec![1, 1], vec![1, 2]),
            (
                &latitude_bounds,
                &longitude_bounds,
                vec![0, 0, 0],
                vec![2, 3, 4],
            ),
            (
                &latitude_bounds,
                &longitude_bounds,
                vec![1, 0, 1],
                vec![1, 2, 3],
            ),
        ];
        for (latitude_path, longitude_path, start, count) in regions {
            for encoding in [ValueEncoding::Stored, ValueEncoding::Physical] {
                let (paired_latitude, paired_longitude) = file
                    .geographic_coordinate_pair(
                        latitude_path,
                        longitude_path,
                        &start,
                        &count,
                        encoding,
                    )
                    .unwrap();
                let latitude = file
                    .masked_region_with_encoding(latitude_path, &start, &count, encoding)
                    .unwrap();
                let longitude = file
                    .masked_region_with_encoding(longitude_path, &start, &count, encoding)
                    .unwrap();
                for (paired, separate) in
                    [(paired_latitude, latitude), (paired_longitude, longitude)]
                {
                    assert_eq!(paired.data, separate.data, "{name}");
                    assert_eq!(paired.shape, separate.shape, "{name}");
                    assert_eq!(paired.fill_value, separate.fill_value, "{name}");
                    assert_eq!(paired.missing, separate.missing, "{name}");
                }
            }
        }

        let (fallback_latitude, fallback_longitude) = file
            .geographic_coordinate_pair(
                &geo.longitude,
                &geo.latitude,
                &[0, 0],
                &[2, 3],
                ValueEncoding::Stored,
            )
            .unwrap();
        let longitude = file
            .masked_region_with_encoding(&geo.longitude, &[0, 0], &[2, 3], ValueEncoding::Stored)
            .unwrap();
        let latitude = file
            .masked_region_with_encoding(&geo.latitude, &[0, 0], &[2, 3], ValueEncoding::Stored)
            .unwrap();
        assert_eq!(fallback_latitude.data, longitude.data, "{name}");
        assert_eq!(fallback_longitude.data, latitude.data, "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn envi_wide_integer_fill_masks_precede_float_conversion() {
    use h5jive_data::ValueEncoding;
    let dir = test_dir("wide-fill");
    for (data_type, marker, valid) in [
        (14, i128::from(i64::MIN), i128::from(i64::MIN) + 1),
        (15, i128::from(u64::MAX), i128::from(u64::MAX) - 1),
    ] {
        for byte_order in [0, 1] {
            for interleave in ["bsq", "bil", "bip"] {
                for literal in [
                    marker.to_string(),
                    format!("{marker}.0"),
                    format!("{marker}0e-1"),
                ] {
                    let logical = [marker, valid, 1, 7, valid, marker, 2, marker];
                    let mut bytes = Vec::new();
                    let indices: Vec<usize> = match interleave {
                        "bsq" => (0..8).collect(),
                        "bil" => vec![0, 1, 4, 5, 2, 3, 6, 7],
                        _ => vec![0, 4, 1, 5, 2, 6, 3, 7],
                    };
                    for index in indices {
                        let value = logical[index];
                        bytes.extend_from_slice(&match (data_type, byte_order) {
                            (14, 0) => (value as i64).to_le_bytes(),
                            (14, _) => (value as i64).to_be_bytes(),
                            (15, 0) => (value as u64).to_le_bytes(),
                            _ => (value as u64).to_be_bytes(),
                        });
                    }
                    let header = format!("ENVI\nsamples = 2\nlines = 2\nbands = 2\ndata type = {data_type}\nbyte order = {byte_order}\ninterleave = {interleave}\ndata ignore value = {literal}\n");
                    let path = write_envi(&dir, "wide", &header, interleave, &bytes);
                    let file = File::open(&path).unwrap();
                    // The displayed values collide, but validity must not.
                    assert_eq!(marker as f64, valid as f64);
                    for encoding in [ValueEncoding::Stored, ValueEncoding::Physical] {
                        let region = file
                            .cf_region_with_encoding("/wide/data", &[0, 0, 0], &[2, 2, 2], encoding)
                            .unwrap();
                        assert_eq!(
                            region.missing,
                            [true, false, false, false, false, true, false, true]
                        );
                        let slice = file
                            .masked_region_with_encoding(
                                "/wide/data",
                                &[1, 0, 0],
                                &[1, 2, 2],
                                encoding,
                            )
                            .unwrap();
                        assert_eq!(slice.missing.unwrap(), [false, true, false, true]);
                    }
                    let statistics = file.statistics("/wide/data", 8).unwrap();
                    assert_eq!((statistics.fill, statistics.valid), (3, 5));
                    assert!(file
                        .attributes("/wide/data")
                        .unwrap()
                        .iter()
                        .any(|a| a.name == "_FillValue" && a.value == literal));
                }
            }
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn envi_unsupported_datum_units_rotation_and_conflicting_wkt_keep_pixel_access() {
    let dir = test_dir("unsupported-georeference");
    let geographic = "Geographic Lat/Lon, 1, 1, -10, 50, 0.1, 0.2, WGS-84, units=Degrees";
    let utm = "UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84, units=Meters";
    let wkt = "GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563]],PRIMEM[\"Greenwich\",0],UNIT[\"degree\",0.0174532925199433]]";
    let cases = [
        (utm.replace("WGS-84", "North America 1927"), None),
        (utm.replace("Meters", "Feet"), None),
        (format!("{utm}, rotation=90"), None),
        (format!("{utm}, rotation=NaN"), None),
        (geographic.replace("WGS-84", "North America 1927"), None),
        (geographic.replace("Degrees", "Radians"), None),
        (format!("{geographic}, rotation=-45"), None),
        (geographic.into(), Some(wkt.replace("WGS_1984", "NAD_1983"))),
        (geographic.into(), Some(wkt.replace("6378137", "6378206.4"))),
        (
            geographic.into(),
            Some(wkt.replace("0.0174532925199433", "1")),
        ),
        (
            geographic.into(),
            Some(wkt.replace("Greenwich\",0", "Paris\",2.337")),
        ),
        (utm.into(), Some(wkt.into())),
    ];
    for (map_info, coordinate_system) in cases {
        let wkt_field = coordinate_system
            .map(|wkt| format!("coordinate system string = {{{wkt}}}\n"))
            .unwrap_or_default();
        let header = format!(
            "ENVI\nsamples = 2\nlines = 2\ndata type = 1\nmap info = {{{map_info}}}\n{wkt_field}"
        );
        let path = write_envi(&dir, "scene", &header, "bsq", &[1, 2, 3, 4]);
        let file = File::open(&path).unwrap();
        assert_eq!(
            file.values("/scene/data", 4).unwrap().data,
            [1.0, 2.0, 3.0, 4.0]
        );
        assert!(
            file.geolocation("/scene/data").unwrap().is_none(),
            "{map_info}"
        );
        assert!(file.dataset_info("/scene/derived/latitude").is_err());
        assert!(file
            .attributes("/scene/data")
            .unwrap()
            .iter()
            .all(|a| a.name != "crs" && a.name != "coordinates"));
    }
    // Explicit, supported WKT and a zero rotation retain geographic support.
    let header = format!("ENVI\nsamples = 2\nlines = 2\ndata type = 1\nmap info = {{{geographic}, rotation=0}}\ncoordinate system string = {{{wkt}}}\n");
    let path = write_envi(&dir, "scene", &header, "bsq", &[1, 2, 3, 4]);
    let file = File::open(&path).unwrap();
    assert!(file.geolocation("/scene/data").unwrap().is_some());
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_bsq_bil_and_bip_band_line_sample_order() {
    let band0 = [10_i16, 11, 12, 20, 21, 22];
    let band1 = [30_i16, 31, 32, 40, 41, 42];
    let expected = [
        10.0, 11.0, 12.0, 20.0, 21.0, 22.0, 30.0, 31.0, 32.0, 40.0, 41.0, 42.0,
    ];
    let cases = [
        ("bsq", [band0.as_slice(), band1.as_slice()].concat()),
        (
            "bil",
            [
                [10_i16, 11, 12, 30, 31, 32].as_slice(),
                [20_i16, 21, 22, 40, 41, 42].as_slice(),
            ]
            .concat(),
        ),
        (
            "bip",
            [10_i16, 30, 11, 31, 12, 32, 20, 40, 21, 41, 22, 42].to_vec(),
        ),
    ];
    for (interleave, values) in cases {
        let dir = test_dir(interleave);
        let header = format!(
            "ENVI\nsamples = 3\nlines = 2\nbands = 2\ndata type = 2\ninterleave = {interleave}\nbyte order = 0\n"
        );
        let extension = if interleave == "bsq" {
            "hdr"
        } else {
            interleave
        };
        let path = write_envi(&dir, "scene", &header, interleave, &int16_le(&values));
        let open_path = if extension == "hdr" {
            dir.join("scene.hdr")
        } else {
            dir.join(format!("scene.{extension}"))
        };
        let file = File::open(&open_path).unwrap();
        assert_eq!(file.format, FileFormat::Envi);
        assert_eq!(file.format.label(), "ENVI");
        assert_eq!(
            file.dataset_info("/scene/data").unwrap().shape,
            vec![2, 2, 3]
        );
        let full = file.region("/scene/data", &[0, 0, 0], &[2, 2, 3]).unwrap();
        assert_eq!(full.data, expected);
        let slice = file.region("/scene/data", &[1, 0, 1], &[1, 2, 2]).unwrap();
        assert_eq!(slice.data, vec![31.0, 32.0, 41.0, 42.0]);
        drop(file);
        std::fs::remove_dir_all(&path.parent().unwrap()).unwrap();
    }
}

#[test]
fn single_band_envi_is_two_dimensional_and_honors_offset_and_big_endian() {
    let dir = test_dir("single-band");
    let mut bytes = vec![0_u8; 8];
    bytes.extend(int16_be(&[1, 2, 3, -4, 5, 6]));
    let header = "ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 2\ninterleave = bsq\nbyte order = 1\nheader offset = 8\n";
    let data_path = dir.join("sensor.dat");
    std::fs::write(dir.join("sensor.hdr"), header).unwrap();
    std::fs::write(&data_path, bytes).unwrap();

    let file = File::open(&data_path).unwrap();
    let info = file.dataset_info("/sensor/data").unwrap();
    assert_eq!(info.shape, vec![2, 3]);
    assert_eq!(info.datatype, "int16");
    assert_eq!(
        file.values("/sensor/data", 6).unwrap().data,
        vec![1.0, 2.0, 3.0, -4.0, 5.0, 6.0]
    );
    let attributes = file.attributes("/sensor/data").unwrap();
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "header offset" && attribute.value == "8"));
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn envi_geolocation_supports_utm_and_geographic_map_info() {
    let utm_dir = test_dir("utm");
    let utm_header = "ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 2\ninterleave = bsq\nbyte order = 0\nmap info = {UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84, units=Meters}\n";
    let utm_path = write_envi(&utm_dir, "utm_scene", utm_header, "bsq", &int16_le(&[1; 6]));
    let utm = File::open(&utm_path).unwrap();
    let geo = utm.geolocation("/utm_scene/data").unwrap().unwrap();
    assert_eq!(geo.latitude, "/utm_scene/derived/latitude");
    assert_eq!(geo.longitude, "/utm_scene/derived/longitude");
    assert_eq!(
        geo.latitude_bounds.as_deref(),
        Some("/utm_scene/derived/latitude_bounds")
    );
    let latitude = utm.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = utm.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((50.0..54.0).contains(&latitude), "{latitude}");
    assert!((4.0..8.0).contains(&longitude), "{longitude}");
    let attributes = utm.attributes("/utm_scene/data").unwrap();
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "crs" && attribute.value.contains("UTM zone 32N")));
    drop(utm);
    std::fs::remove_dir_all(&utm_dir).unwrap();

    let geographic_dir = test_dir("geographic");
    let geographic_header = "ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 2\ninterleave = bsq\nbyte order = 0\nmap info = {Geographic Lat/Lon, 1, 1, -10.0, 50.0, 0.1, 0.2, WGS-84, units=Degrees}\n";
    let geographic_path = write_envi(
        &geographic_dir,
        "geo_scene",
        geographic_header,
        "bsq",
        &int16_le(&[1; 6]),
    );
    let geographic = File::open(&geographic_path).unwrap();
    let geo = geographic.geolocation("/geo_scene/data").unwrap().unwrap();
    let center = geographic
        .region(&geo.latitude, &[0, 0], &[1, 1])
        .unwrap()
        .data[0];
    let center_longitude = geographic
        .region(&geo.longitude, &[0, 0], &[1, 1])
        .unwrap()
        .data[0];
    assert!((center - 49.9).abs() < 1e-12, "{center}");
    assert!(
        (center_longitude + 9.95).abs() < 1e-12,
        "{center_longitude}"
    );
    let corners = geographic
        .region(
            geo.latitude_bounds.as_ref().unwrap(),
            &[0, 0, 0],
            &[1, 1, 4],
        )
        .unwrap()
        .data;
    assert_eq!(corners, vec![50.0, 50.0, 49.8, 49.8]);
    drop(geographic);
    std::fs::remove_dir_all(&geographic_dir).unwrap();
}

#[test]
fn envi_data_ignore_value_masks_missing_samples() {
    let dir = test_dir("ignore-value");
    let header = "ENVI\nsamples = 2\nlines = 2\nbands = 1\ndata type = 4\ninterleave = bsq\nbyte order = 0\ndata ignore value = -9999\n";
    let path = write_envi(
        &dir,
        "masked",
        header,
        "bsq",
        &float32_le(&[1.0, -9999.0, 2.0, -9999.0]),
    );
    let file = File::open(&path).unwrap();
    let attributes = file.attributes("/masked/data").unwrap();
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "_FillValue" && attribute.value == "-9999"));
    let masked = file
        .masked_region("/masked/data", &[0, 0], &[2, 2])
        .unwrap();
    assert_eq!(masked.missing, Some(vec![false, true, false, true]));
    let statistics = file.statistics("/masked/data", 10).unwrap();
    assert_eq!((statistics.fill, statistics.valid), (2, 2));
    assert_eq!((statistics.min, statistics.max), (Some(1.0), Some(2.0)));
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn envi_supported_data_types_decode_with_requested_byte_order() {
    let dir = test_dir("data-types");
    let mut cases: Vec<(&str, u8, u8, Vec<u8>, Vec<f64>)> = Vec::new();
    cases.push(("u8", 1, 0, vec![1, 255], vec![1.0, 255.0]));
    cases.push((
        "i16_be",
        2,
        1,
        [-300_i16, 300]
            .iter()
            .flat_map(|value| value.to_be_bytes())
            .collect(),
        vec![-300.0, 300.0],
    ));
    cases.push((
        "i32",
        3,
        0,
        [-70_000_i32, 70_000]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        vec![-70_000.0, 70_000.0],
    ));
    cases.push((
        "f32",
        4,
        0,
        [1.5_f32, -2.5]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        vec![1.5, -2.5],
    ));
    cases.push((
        "f64",
        5,
        0,
        [1.25_f64, -2.75]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        vec![1.25, -2.75],
    ));
    cases.push((
        "u16",
        12,
        0,
        [0_u16, 60_000]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        vec![0.0, 60_000.0],
    ));
    cases.push((
        "u32",
        13,
        0,
        [0_u32, 4_000_000_000]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        vec![0.0, 4_000_000_000.0],
    ));
    cases.push((
        "i64",
        14,
        0,
        [-9_000_000_000_i64, 9_000_000_000]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        vec![-9_000_000_000.0, 9_000_000_000.0],
    ));
    cases.push((
        "u64",
        15,
        0,
        [0_u64, 9_000_000_000]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
        vec![0.0, 9_000_000_000.0],
    ));

    for (name, data_type, byte_order, bytes, expected) in cases {
        let header = format!(
            "ENVI\nsamples = 2\nlines = 1\nbands = 1\ndata type = {data_type}\ninterleave = bsq\nbyte order = {byte_order}\n"
        );
        let path = write_envi(&dir, name, &header, "bsq", &bytes);
        let file = File::open(&path).unwrap();
        let values = file
            .values(&format!("/{name}/data"), expected.len())
            .unwrap()
            .data;
        assert_eq!(values, expected, "data type {data_type} ({name})");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn envi_coordinate_system_string_georeferences_and_arbitrary_map_info_stays_non_geographic() {
    let dir = test_dir("coordinate-system-string");
    let wkt = "PROJCS[\"WGS 84 / UTM zone 16N\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",-87],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",0],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"32616\"]]";
    let header = format!(
        "ENVI\nsamples = 2\nlines = 2\nbands = 1\ndata type = 4\ninterleave = bsq\nbyte order = 0\nmap info = {{Transverse Mercator, 1, 1, 876649.710270299, 997327.603863199, 30, 30}}\ncoordinate system string = {{{wkt}}}\n"
    );
    let data = float32_le(&[1.0, 2.0, 3.0, 4.0]);
    let path = write_envi(&dir, "wkt_scene", &header, "bsq", &data);
    let file = File::open(&path).unwrap();
    let geo = file.geolocation("/wkt_scene/data").unwrap().unwrap();
    let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!(
        (latitude - 9.006_299_716_764_705).abs() < 1e-7,
        "{latitude}"
    );
    assert!(
        (longitude + 83.574_990_955_694_8).abs() < 1e-7,
        "{longitude}"
    );
    assert!(file
        .attributes("/wkt_scene/data")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "crs" && attribute.value == "WGS 84 / UTM zone 16N"));
    drop(file);

    let arbitrary_header = format!(
        "ENVI\nsamples = 2\nlines = 2\nbands = 1\ndata type = 4\ninterleave = bsq\nbyte order = 0\nmap info = {{Arbitrary, 1, 1, 0, 0, 1, 1}}\ncoordinate system string = {{{wkt}}}\n"
    );
    let arbitrary_path = write_envi(&dir, "arbitrary_scene", &arbitrary_header, "bsq", &data);
    let arbitrary = File::open(&arbitrary_path).unwrap();
    assert!(arbitrary
        .geolocation("/arbitrary_scene/data")
        .unwrap()
        .is_none());
    assert!(arbitrary
        .attributes("/arbitrary_scene/data")
        .unwrap()
        .iter()
        .all(|attribute| attribute.name != "coordinates"));
    assert_eq!(
        arbitrary.values("/arbitrary_scene/data", 4).unwrap().data,
        vec![1.0, 2.0, 3.0, 4.0]
    );
    drop(arbitrary);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn envi_rasters_reject_cell_edits_as_read_only() {
    let dir = test_dir("read-only");
    let header = "ENVI\nsamples = 2\nlines = 1\nbands = 1\ndata type = 1\ninterleave = bsq\nbyte order = 0\n";
    let path = write_envi(&dir, "readonly", header, "bsq", &[1, 2]);
    let file = File::open(&path).unwrap();
    let error = file.validate_cell_edit("/readonly/data", "7").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Editing requires an HDF5 or NetCDF-4 file"),
        "unexpected error: {error}"
    );
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn envi_metadata_derived_arrays_live_under_derived_group() {
    let dir = test_dir("derived-group");
    let header = "ENVI\nsamples = 3\nlines = 2\nbands = 2\ndata type = 4\ninterleave = bsq\nbyte order = 0\n\
wavelength = {450.0, 550.0}\nfwhm = {10.0, 12.0}\nwavelength units = Nanometers\n\
map info = {UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84, units=Meters}\n";
    let data = float32_le(&[
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0,
    ]);
    let path = write_envi(&dir, "scene", header, "bsq", &data);
    let file = File::open(&path).unwrap();

    let scene = file
        .tree
        .children
        .iter()
        .find(|entry| entry.name == "scene")
        .expect("scene group");
    assert!(matches!(scene.kind, Kind::Group));
    assert_eq!(
        scene
            .children
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["data", "Derived"]
    );
    let derived = scene
        .children
        .iter()
        .find(|entry| entry.name == "Derived")
        .expect("Derived group");
    assert_eq!(derived.path, "/scene/derived");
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
    assert!(file.attributes("/scene/derived").unwrap().is_empty());

    assert_eq!(
        file.values("/scene/derived/wavelength", 10).unwrap().data,
        [450.0, 550.0]
    );
    assert_eq!(
        file.values("/scene/derived/fwhm", 10).unwrap().data,
        [10.0, 12.0]
    );
    assert_eq!(
        file.values("/scene/derived/easting", 10).unwrap().data,
        [315720.0, 315750.0, 315780.0]
    );
    assert_eq!(
        file.values("/scene/derived/northing", 10).unwrap().data,
        [5942520.0, 5942490.0]
    );
    let wavelength_attributes = file.attributes("/scene/derived/wavelength").unwrap();
    assert!(wavelength_attributes
        .iter()
        .any(|attribute| attribute.name == "units" && attribute.value == "nm"));
    let fwhm_attributes = file.attributes("/scene/derived/fwhm").unwrap();
    assert!(fwhm_attributes
        .iter()
        .any(|attribute| attribute.name == "units" && attribute.value == "nm"));

    let axes = file.coordinate_axes("/scene/data").unwrap();
    assert_eq!(
        axes.iter()
            .map(|axis| axis.name.as_str())
            .collect::<Vec<_>>(),
        ["wavelength", "northing", "easting"]
    );
    assert_eq!(
        axes.iter()
            .map(|axis| axis.variable.as_deref())
            .collect::<Vec<_>>(),
        [
            Some("/scene/derived/wavelength"),
            Some("/scene/derived/northing"),
            Some("/scene/derived/easting"),
        ]
    );
    assert_eq!(axes[0].units.as_deref(), Some("nm"));
    assert_eq!(axes[1].units.as_deref(), Some("m"));
    assert_eq!(axes[2].units.as_deref(), Some("m"));

    let geo = file.geolocation("/scene/data").unwrap().unwrap();
    assert_eq!(geo.latitude, "/scene/derived/latitude");
    assert_eq!(geo.longitude, "/scene/derived/longitude");

    let auxiliary = file.auxiliary_coordinates("/scene/data").unwrap();
    assert!(auxiliary.iter().all(|coordinate| coordinate.is_derived));
    let find = |role: &str| {
        auxiliary
            .iter()
            .find(|coordinate| coordinate.role == role)
            .unwrap_or_else(|| panic!("missing auxiliary role {role}"))
    };
    assert_eq!(find("latitude").units.as_deref(), Some("degrees_north"));
    assert_eq!(find("longitude").units.as_deref(), Some("degrees_east"));
    assert_eq!(find("latitude").path, "/scene/derived/latitude");
    assert_eq!(find("latitude").crs, None);
    assert_eq!(
        find("longitude_bounds").path,
        "/scene/derived/longitude_bounds"
    );
    assert_eq!(find("projected_x").units.as_deref(), Some("m"));
    assert_eq!(find("projected_y").units.as_deref(), Some("m"));
    assert_eq!(
        find("projected_x").crs.as_deref(),
        Some("WGS 84 / UTM zone 32N")
    );

    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}
