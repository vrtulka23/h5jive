use h5jive_data::{File, FileFormat, Kind};
use std::path::{Path, PathBuf};
use tiff::encoder::colortype::{self, ColorType};
use tiff::encoder::{TiffEncoder, TiffValue};
use tiff::tags::Tag;

fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "h5jive-geotiff-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn geographic_keys() -> Vec<u16> {
    vec![
        1, 1, 0, 4, // GeoKeyDirectory header: 4 keys
        1024, 0, 1, 2, // GTModelTypeGeoKey = ModelTypeGeographic
        1025, 0, 1, 1, // GTRasterTypeGeoKey = RasterPixelIsArea
        2048, 0, 1, 4326, // GeographicTypeGeoKey = WGS 84
        2054, 0, 1, 9102, // GeogAngularUnitsGeoKey = degree
    ]
}

fn utm_32n_keys() -> Vec<u16> {
    vec![
        1, 1, 0, 4, 1024, 0, 1, 1, // GTModelTypeGeoKey = ModelTypeProjected
        1025, 0, 1, 1, 3072, 0, 1, 32632, // ProjectedCSTypeGeoKey = WGS 84 / UTM zone 32N
        3076, 0, 1, 9001, // ProjLinearUnitsGeoKey = metre
    ]
}

fn write_geotiff_float(
    path: &Path,
    width: u32,
    height: u32,
    data: &[f32],
    scale: [f64; 3],
    tiepoint: [f64; 6],
    geokeys: &[u16],
    nodata: Option<&str>,
) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = TiffEncoder::new(file).unwrap();
    let mut image = encoder
        .new_image::<colortype::Gray32Float>(width, height)
        .unwrap();
    image
        .encoder()
        .write_tag(Tag::ModelPixelScaleTag, &scale[..])
        .unwrap();
    image
        .encoder()
        .write_tag(Tag::ModelTiepointTag, &tiepoint[..])
        .unwrap();
    image
        .encoder()
        .write_tag(Tag::GeoKeyDirectoryTag, geokeys)
        .unwrap();
    if let Some(nodata) = nodata {
        image.encoder().write_tag(Tag::GdalNodata, nodata).unwrap();
    }
    image.write_data(data).unwrap();
}

fn write_plain_gray<T: ColorType>(path: &Path, data: &[T::Inner])
where
    [T::Inner]: TiffValue,
{
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = TiffEncoder::new(file).unwrap();
    let image = encoder.new_image::<T>(2, 1).unwrap();
    image.write_data(data).unwrap();
}

#[test]
fn geotiff_float_nodata_uses_storage_precision_without_masking_adjacent_values() {
    use h5jive_data::ValueEncoding;
    let dir = test_dir("float-nodata");
    for (literal, marker) in [("0.1", 0.1_f32), ("-3.4028235e+38", f32::MIN)] {
        let adjacent = f32::from_bits(if marker.is_sign_negative() {
            marker.to_bits() - 1
        } else {
            marker.to_bits() + 1
        });
        let path = dir.join("float.tif");
        {
            let mut encoder = TiffEncoder::new(std::fs::File::create(&path).unwrap()).unwrap();
            let mut image = encoder.new_image::<colortype::Gray32Float>(2, 2).unwrap();
            image.encoder().write_tag(Tag::GdalNodata, literal).unwrap();
            image.write_data(&[marker, adjacent, 1.0, marker]).unwrap();
        }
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
    // Encode IEEE float16 bit patterns without converting the test samples.
    struct Gray16FloatBits;
    impl ColorType for Gray16FloatBits {
        type Inner = u16;
        const TIFF_VALUE: tiff::tags::PhotometricInterpretation =
            tiff::tags::PhotometricInterpretation::BlackIsZero;
        const BITS_PER_SAMPLE: &'static [u16] = &[16];
        const SAMPLE_FORMAT: &'static [tiff::tags::SampleFormat] =
            &[tiff::tags::SampleFormat::IEEEFP];
        fn horizontal_predict(_: &[u16], _: &mut Vec<u16>) {
            unreachable!("The fixture uses no predictor")
        }
    }
    let path = dir.join("half.tif");
    {
        let mut encoder = TiffEncoder::new(std::fs::File::create(&path).unwrap()).unwrap();
        let mut image = encoder.new_image::<Gray16FloatBits>(2, 2).unwrap();
        image.encoder().write_tag(Tag::GdalNodata, "0.1").unwrap();
        image.write_data(&[0x2e66, 0x2e67, 0x3c00, 0x2e66]).unwrap();
    }
    let file = File::open(&path).unwrap();
    let region = file.masked_region("/half/data", &[0, 0], &[2, 2]).unwrap();
    assert_eq!(region.missing.unwrap(), [true, false, false, true]);
    assert_eq!(region.fill_value, Some(0.0999755859375));
    let statistics = file.statistics("/half/data", 4).unwrap();
    assert_eq!((statistics.fill, statistics.valid), (2, 2));
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn geotiff_rejects_white_is_zero_before_values_or_nodata_are_changed() {
    let dir = test_dir("white-is-zero");
    for floating in [false, true] {
        let path = dir.join("white.tif");
        {
            let mut encoder = TiffEncoder::new(std::fs::File::create(&path).unwrap()).unwrap();
            if floating {
                let mut image = encoder.new_image::<colortype::Gray32Float>(2, 1).unwrap();
                image
                    .encoder()
                    .write_tag(Tag::PhotometricInterpretation, 0_u16)
                    .unwrap();
                image.encoder().write_tag(Tag::GdalNodata, "0").unwrap();
                image.write_data(&[0.0, 10.0]).unwrap();
            } else {
                let mut image = encoder.new_image::<colortype::Gray8>(2, 1).unwrap();
                image
                    .encoder()
                    .write_tag(Tag::PhotometricInterpretation, 0_u16)
                    .unwrap();
                image.encoder().write_tag(Tag::GdalNodata, "0").unwrap();
                image.write_data(&[0_u8, 10]).unwrap();
            }
        }
        let error = File::open(&path)
            .err()
            .expect("WhiteIsZero must not expose normalized values");
        assert!(error.to_string().contains("WhiteIsZero"), "{error}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn geotiff_wide_integer_nodata_masks_precede_float_conversion() {
    use h5jive_data::ValueEncoding;
    let dir = test_dir("wide-fill");
    for signed in [false, true] {
        let marker = if signed {
            i128::from(i64::MIN)
        } else {
            i128::from(u64::MAX)
        };
        for literal in [
            marker.to_string(),
            format!("{marker}.0"),
            format!("{marker}0e-1"),
        ] {
            let path = dir.join("wide.tif");
            {
                let mut encoder = TiffEncoder::new(std::fs::File::create(&path).unwrap()).unwrap();
                if signed {
                    let mut image = encoder.new_image::<colortype::GrayI64>(2, 2).unwrap();
                    image
                        .encoder()
                        .write_tag(Tag::GdalNodata, literal.as_str())
                        .unwrap();
                    image
                        .write_data(&[i64::MIN, i64::MIN + 1, 1, i64::MIN])
                        .unwrap();
                } else {
                    let mut image = encoder.new_image::<colortype::Gray64>(2, 2).unwrap();
                    image
                        .encoder()
                        .write_tag(Tag::GdalNodata, literal.as_str())
                        .unwrap();
                    image
                        .write_data(&[u64::MAX, u64::MAX - 1, 1, u64::MAX])
                        .unwrap();
                }
            }
            let file = File::open(&path).unwrap();
            for encoding in [ValueEncoding::Stored, ValueEncoding::Physical] {
                let region = file
                    .cf_region_with_encoding("/wide/data", &[0, 0], &[2, 2], encoding)
                    .unwrap();
                assert_eq!(region.values[0], region.values[1]);
                assert_eq!(region.missing, [true, false, false, true]);
                let slice = file
                    .masked_region_with_encoding("/wide/data", &[0, 1], &[2, 1], encoding)
                    .unwrap();
                assert_eq!(slice.missing.unwrap(), [false, true]);
            }
            let statistics = file.statistics("/wide/data", 4).unwrap();
            assert_eq!((statistics.fill, statistics.valid), (2, 2));
            assert!(file
                .attributes("/wide/data")
                .unwrap()
                .iter()
                .any(|a| a.name == "_FillValue" && a.value == literal));
        }
    }
    let path = dir.join("chunky.tif");
    {
        let mut encoder = TiffEncoder::new(std::fs::File::create(&path).unwrap()).unwrap();
        let mut image = encoder.new_image::<colortype::RGB64>(2, 1).unwrap();
        image
            .encoder()
            .write_tag(Tag::GdalNodata, "18446744073709551615")
            .unwrap();
        image
            .write_data(&[u64::MAX, u64::MAX - 1, 1, u64::MAX - 1, u64::MAX, u64::MAX])
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    let region = file
        .masked_region("/chunky/data", &[0, 0, 0], &[3, 1, 2])
        .unwrap();
    assert_eq!(
        region.missing.unwrap(),
        [true, false, false, true, false, true]
    );
    let statistics = file.statistics("/chunky/data", 6).unwrap();
    assert_eq!((statistics.fill, statistics.valid), (3, 3));
    drop(file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_geotiff_pixels_geographic_coordinates_bounds_and_nodata() {
    let dir = test_dir("geographic");
    let path = dir.join("scene.tif");
    write_geotiff_float(
        &path,
        3,
        2,
        &[1.0, -9999.0, 3.0, 4.0, 5.0, 6.0],
        [0.1, 0.2, 0.0],
        [0.0, 0.0, 0.0, -10.0, 50.0, 0.0],
        &geographic_keys(),
        Some("-9999"),
    );

    let file = File::open(&path).unwrap();
    assert_eq!(file.format, FileFormat::GeoTiff);
    assert_eq!(file.format.label(), "GeoTIFF");
    let info = file.dataset_info("/scene/data").unwrap();
    assert_eq!(info.shape, vec![2, 3]);
    assert_eq!(info.datatype, "float32");
    assert_eq!(
        file.values("/scene/data", 6).unwrap().data,
        vec![1.0, -9999.0, 3.0, 4.0, 5.0, 6.0]
    );

    let attributes = file.attributes("/scene/data").unwrap();
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "_FillValue" && attribute.value == "-9999"));
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "crs" && attribute.value.contains("WGS 84 geographic")));

    let geo = file.geolocation("/scene/data").unwrap().unwrap();
    assert_eq!(geo.latitude, "/scene/derived/latitude");
    assert_eq!(geo.longitude, "/scene/derived/longitude");
    let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((latitude - 49.9).abs() < 1e-12, "{latitude}");
    assert!((longitude + 9.95).abs() < 1e-12, "{longitude}");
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
    assert_eq!(latitude_bounds, vec![50.0, 50.0, 49.8, 49.8]);
    assert!((longitude_bounds[0] + 10.0).abs() < 1e-12);
    assert!((longitude_bounds[1] + 9.9).abs() < 1e-12);
    assert!((longitude_bounds[2] + 9.9).abs() < 1e-12);
    assert!((longitude_bounds[3] + 10.0).abs() < 1e-12);

    let masked = file.masked_region("/scene/data", &[0, 0], &[2, 3]).unwrap();
    assert_eq!(
        masked.missing,
        Some(vec![false, true, false, false, false, false])
    );
    let statistics = file.statistics("/scene/data", 10).unwrap();
    assert_eq!((statistics.fill, statistics.valid), (1, 5));
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn reads_multiband_chunky_geotiff_and_utm_geokeys() {
    let dir = test_dir("utm-rgb");
    let path = dir.join("rgb.tif");
    let interleaved = [1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = TiffEncoder::new(file).unwrap();
        let mut image = encoder.new_image::<colortype::RGB8>(2, 2).unwrap();
        image
            .encoder()
            .write_tag(Tag::ModelPixelScaleTag, &[30.0_f64, 30.0, 0.0][..])
            .unwrap();
        image
            .encoder()
            .write_tag(
                Tag::ModelTiepointTag,
                &[0.0_f64, 0.0, 0.0, 315705.0, 5942535.0, 0.0][..],
            )
            .unwrap();
        image
            .encoder()
            .write_tag(Tag::GeoKeyDirectoryTag, &utm_32n_keys()[..])
            .unwrap();
        image.write_data(&interleaved).unwrap();
    }

    let file = File::open(&path).unwrap();
    assert_eq!(file.dataset_info("/rgb/data").unwrap().shape, vec![3, 2, 2]);
    let values = file.values("/rgb/data", 12).unwrap().data;
    assert_eq!(
        values,
        vec![1.0, 4.0, 7.0, 10.0, 2.0, 5.0, 8.0, 11.0, 3.0, 6.0, 9.0, 12.0]
    );
    let geo = file.geolocation("/rgb/data").unwrap().unwrap();
    let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((50.0..54.0).contains(&latitude), "{latitude}");
    assert!((4.0..8.0).contains(&longitude), "{longitude}");
    let attributes = file.attributes("/rgb/data").unwrap();
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "crs" && attribute.value.contains("UTM zone 32N")));
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn geotiff_without_supported_crs_still_reads_pixels_without_geolocation() {
    let dir = test_dir("no-crs");
    let path = dir.join("plain.tif");
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = TiffEncoder::new(file).unwrap();
        let image = encoder.new_image::<colortype::Gray8>(2, 2).unwrap();
        image.write_data(&[1_u8, 2, 3, 4]).unwrap();
    }
    let file = File::open(&path).unwrap();
    assert_eq!(
        file.values("/plain/data", 4).unwrap().data,
        vec![1.0, 2.0, 3.0, 4.0]
    );
    assert!(file.geolocation("/plain/data").unwrap().is_none());
    assert!(file
        .attributes("/plain/data")
        .unwrap()
        .iter()
        .all(|attribute| attribute.name != "coordinates"));
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn geotiff_transformation_tag_and_pixel_is_point_control_coordinates() {
    let dir = test_dir("transformation");
    let path = dir.join("transformed.tif");
    let keys = [
        1_u16, 1, 0, 4, // GeoKeyDirectory header
        1024, 0, 1, 2, // ModelTypeGeographic
        1025, 0, 1, 2, // RasterPixelIsPoint
        2048, 0, 1, 4326, // WGS 84
        2054, 0, 1, 9102, // degree
    ];
    let matrix = [
        0.1_f64, 0.0, 0.0, -10.0, 0.0, -0.2, 0.0, 50.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = TiffEncoder::new(file).unwrap();
        let mut image = encoder.new_image::<colortype::Gray32Float>(2, 2).unwrap();
        image
            .encoder()
            .write_tag(Tag::ModelTransformationTag, &matrix[..])
            .unwrap();
        image
            .encoder()
            .write_tag(Tag::GeoKeyDirectoryTag, &keys[..])
            .unwrap();
        image.write_data(&[1.0_f32, 2.0, 3.0, 4.0]).unwrap();
    }

    let file = File::open(&path).unwrap();
    let geo = file.geolocation("/transformed/data").unwrap().unwrap();
    let center_latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let center_longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((center_latitude - 50.0).abs() < 1e-12, "{center_latitude}");
    assert!(
        (center_longitude + 10.0).abs() < 1e-12,
        "{center_longitude}"
    );
    let corner_latitude = file
        .region(
            geo.latitude_bounds.as_ref().unwrap(),
            &[0, 0, 0],
            &[1, 1, 1],
        )
        .unwrap()
        .data[0];
    let corner_longitude = file
        .region(
            geo.longitude_bounds.as_ref().unwrap(),
            &[0, 0, 0],
            &[1, 1, 1],
        )
        .unwrap()
        .data[0];
    assert!((corner_latitude - 50.1).abs() < 1e-12, "{corner_latitude}");
    assert!(
        (corner_longitude + 10.05).abs() < 1e-12,
        "{corner_longitude}"
    );
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn geotiff_supported_sample_types_decode_to_numeric_values() {
    let dir = test_dir("sample-types");
    macro_rules! check_gray {
        ($name:literal, $type:ty, $data:expr, $datatype:literal, $expected:expr) => {{
            let path = dir.join(concat!($name, ".tif"));
            write_plain_gray::<$type>(&path, $data);
            let file = File::open(&path).unwrap();
            let info = file.dataset_info(concat!("/", $name, "/data")).unwrap();
            assert_eq!(info.shape, vec![1, 2]);
            assert_eq!(info.datatype, $datatype);
            assert_eq!(
                file.values(concat!("/", $name, "/data"), 2).unwrap().data,
                $expected
            );
        }};
    }
    check_gray!(
        "u8",
        colortype::Gray8,
        &[1_u8, 255],
        "uint8",
        vec![1.0, 255.0]
    );
    check_gray!(
        "i8",
        colortype::GrayI8,
        &[-8_i8, 8],
        "int8",
        vec![-8.0, 8.0]
    );
    check_gray!(
        "u16",
        colortype::Gray16,
        &[0_u16, 60_000],
        "uint16",
        vec![0.0, 60_000.0]
    );
    check_gray!(
        "i16",
        colortype::GrayI16,
        &[-300_i16, 300],
        "int16",
        vec![-300.0, 300.0]
    );
    check_gray!(
        "u32",
        colortype::Gray32,
        &[0_u32, 4_000_000_000],
        "uint32",
        vec![0.0, 4_000_000_000.0]
    );
    check_gray!(
        "i32",
        colortype::GrayI32,
        &[-70_000_i32, 70_000],
        "int32",
        vec![-70_000.0, 70_000.0]
    );
    check_gray!(
        "u64",
        colortype::Gray64,
        &[0_u64, 9_000_000_000],
        "uint64",
        vec![0.0, 9_000_000_000.0]
    );
    check_gray!(
        "i64",
        colortype::GrayI64,
        &[-9_000_000_000_i64, 9_000_000_000],
        "int64",
        vec![-9_000_000_000.0, 9_000_000_000.0]
    );
    check_gray!(
        "f32",
        colortype::Gray32Float,
        &[1.5_f32, -2.5],
        "float32",
        vec![1.5, -2.5]
    );
    check_gray!(
        "f64",
        colortype::Gray64Float,
        &[1.25_f64, -2.75],
        "float64",
        vec![1.25, -2.75]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn geotiff_custom_transverse_mercator_geokeys_georeference_pixels() {
    let dir = test_dir("transverse-mercator");
    let path = dir.join("tmerc.tif");
    let keys = [
        1_u16, 1, 0, 12, // GeoKeyDirectory header
        1024, 0, 1, 1, // ModelTypeProjected
        1025, 0, 1, 1, // RasterPixelIsArea
        2048, 0, 1, 4326, // WGS 84
        2054, 0, 1, 9102, // degree
        3072, 0, 1, 32767, // user-defined projected CRS
        3075, 0, 1, 1, // Transverse Mercator
        3076, 0, 1, 9001, // metre
        3080, 34736, 1, 0, // central meridian
        3081, 34736, 1, 1, // latitude of origin
        3082, 34736, 1, 2, // false easting
        3083, 34736, 1, 3, // false northing
        3092, 34736, 1, 4, // scale factor
    ];
    let doubles = [9.0_f64, 0.0, 500_000.0, 0.0, 0.9996];
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = TiffEncoder::new(file).unwrap();
        let mut image = encoder.new_image::<colortype::Gray32Float>(2, 2).unwrap();
        image
            .encoder()
            .write_tag(Tag::ModelPixelScaleTag, &[30.0_f64, 30.0, 0.0][..])
            .unwrap();
        image
            .encoder()
            .write_tag(
                Tag::ModelTiepointTag,
                &[0.0_f64, 0.0, 0.0, 315_705.0, 5_942_535.0, 0.0][..],
            )
            .unwrap();
        image
            .encoder()
            .write_tag(Tag::GeoKeyDirectoryTag, &keys[..])
            .unwrap();
        image
            .encoder()
            .write_tag(Tag::GeoDoubleParamsTag, &doubles[..])
            .unwrap();
        image.write_data(&[1.0_f32, 2.0, 3.0, 4.0]).unwrap();
    }

    let file = File::open(&path).unwrap();
    let geo = file.geolocation("/tmerc/data").unwrap().unwrap();
    let latitude = file.region(&geo.latitude, &[0, 0], &[1, 1]).unwrap().data[0];
    let longitude = file.region(&geo.longitude, &[0, 0], &[1, 1]).unwrap().data[0];
    assert!((50.0..54.0).contains(&latitude), "{latitude}");
    assert!((4.0..8.0).contains(&longitude), "{longitude}");
    assert!(file
        .attributes("/tmerc/data")
        .unwrap()
        .iter()
        .any(
            |attribute| attribute.name == "crs" && attribute.value == "GeoTIFF Transverse Mercator"
        ));
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn geotiff_rejects_non_top_left_orientation_and_detects_tiff_magic() {
    let dir = test_dir("orientation-magic");
    let oriented = dir.join("oriented.tif");
    {
        let file = std::fs::File::create(&oriented).unwrap();
        let mut encoder = TiffEncoder::new(file).unwrap();
        let mut image = encoder.new_image::<colortype::Gray8>(2, 1).unwrap();
        image.encoder().write_tag(Tag::Orientation, 2_u16).unwrap();
        image.write_data(&[1_u8, 2]).unwrap();
    }
    let error = match File::open(&oriented) {
        Ok(_) => panic!("non-top-left TIFF orientation should be rejected"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("orientation"),
        "unexpected error: {error}"
    );

    let magic = dir.join("magic.bin");
    write_plain_gray::<colortype::Gray8>(&magic, &[5_u8, 6]);
    let file = File::open(&magic).unwrap();
    assert_eq!(file.format, FileFormat::GeoTiff);
    assert_eq!(file.values("/magic/data", 2).unwrap().data, vec![5.0, 6.0]);
    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn geotiff_rasters_reject_cell_edits_as_read_only() {
    let dir = test_dir("read-only");
    let path = dir.join("readonly.tif");
    write_plain_gray::<colortype::Gray8>(&path, &[1_u8, 2]);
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
fn geotiff_projected_axes_live_under_derived_group() {
    let dir = test_dir("derived-group");
    let path = dir.join("scene.tif");
    write_geotiff_float(
        &path,
        3,
        2,
        &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        [30.0, 30.0, 0.0],
        [0.0, 0.0, 0.0, 315_705.0, 5_942_535.0, 0.0],
        &utm_32n_keys(),
        None,
    );
    let file = File::open(&path).unwrap();

    let scene = &file.tree.children[0];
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
            "latitude",
            "latitude_bounds",
            "longitude",
            "longitude_bounds",
            "northing",
        ]
    );
    assert!(file.attributes("/scene/derived").unwrap().is_empty());
    assert_eq!(
        file.values("/scene/derived/easting", 10).unwrap().data,
        [315_720.0, 315_750.0, 315_780.0]
    );
    assert_eq!(
        file.values("/scene/derived/northing", 10).unwrap().data,
        [5_942_520.0, 5_942_490.0]
    );

    let axes = file.coordinate_axes("/scene/data").unwrap();
    assert_eq!(
        axes.iter()
            .map(|axis| axis.name.as_str())
            .collect::<Vec<_>>(),
        ["northing", "easting"]
    );
    assert_eq!(
        axes.iter()
            .map(|axis| axis.variable.as_deref())
            .collect::<Vec<_>>(),
        [
            Some("/scene/derived/northing"),
            Some("/scene/derived/easting"),
        ]
    );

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
    assert_eq!(find("latitude").crs, None);
    assert_eq!(find("projected_x").units.as_deref(), Some("m"));
    assert_eq!(
        find("projected_x").crs.as_deref(),
        Some("WGS 84 / UTM zone 32N")
    );

    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn geotiff_rotated_projected_transform_omits_one_dimensional_axes() {
    let dir = test_dir("rotated-projected");
    let path = dir.join("rotated.tif");
    let matrix = [
        30.0_f64,
        5.0,
        0.0,
        315_705.0,
        5.0,
        -30.0,
        0.0,
        5_942_535.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = TiffEncoder::new(file).unwrap();
        let mut image = encoder.new_image::<colortype::Gray32Float>(2, 2).unwrap();
        image
            .encoder()
            .write_tag(Tag::ModelTransformationTag, &matrix[..])
            .unwrap();
        image
            .encoder()
            .write_tag(Tag::GeoKeyDirectoryTag, &utm_32n_keys()[..])
            .unwrap();
        image.write_data(&[1.0_f32, 2.0, 3.0, 4.0]).unwrap();
    }

    let file = File::open(&path).unwrap();
    let scene = &file.tree.children[0];
    let derived = scene
        .children
        .iter()
        .find(|entry| entry.name == "Derived")
        .expect("Derived group");
    assert!(derived
        .children
        .iter()
        .all(|entry| !matches!(entry.name.as_str(), "easting" | "northing")));
    assert_eq!(
        file.axis_names("/rotated/data").unwrap(),
        ["line", "sample"]
    );
    assert!(file
        .coordinate_axes("/rotated/data")
        .unwrap()
        .iter()
        .all(|axis| axis.variable.is_none()));
    assert!(file.geolocation("/rotated/data").unwrap().is_some());

    drop(file);
    std::fs::remove_dir_all(&dir).unwrap();
}
