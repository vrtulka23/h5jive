//! Deterministic ENVI and GeoTIFF fixtures for independent GDAL/libtiff verification.
//!
//! Usage: cargo run --locked -p h5jive-data --example raster_conformance_fixtures -- <directory>
//! Each generated fixture is reported as `FIXTURE <name> <absolute path>`.
use std::{
    error::Error,
    path::{Path, PathBuf},
};
use tiff::{
    encoder::{colortype, TiffEncoder},
    tags::Tag,
};

const UTM_16N_WKT: &str = "PROJCS[\"WGS 84 / UTM zone 16N\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",-87],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",0],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"32616\"]]";

fn write_envi(
    directory: &Path,
    name: &str,
    extension: &str,
    header: &str,
    data: &[u8],
) -> Result<PathBuf, Box<dyn Error>> {
    std::fs::write(directory.join(format!("{name}.hdr")), header)?;
    let data_path = directory.join(format!("{name}.{extension}"));
    std::fs::write(&data_path, data)?;
    Ok(data_path)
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

fn uint16_le(values: &[u16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn float32_le(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn geographic_keys() -> Vec<u16> {
    vec![
        1, 1, 0, 4, // GeoKeyDirectory header
        1024, 0, 1, 2, // GTModelTypeGeoKey = ModelTypeGeographic
        1025, 0, 1, 1, // GTRasterTypeGeoKey = RasterPixelIsArea
        2048, 0, 1, 4326, // GeographicTypeGeoKey = WGS 84
        2054, 0, 1, 9102, // GeogAngularUnitsGeoKey = degree
    ]
}

fn geographic_point_keys() -> Vec<u16> {
    vec![
        1, 1, 0, 4, 1024, 0, 1, 2, 1025, 0, 1, 2, // RasterPixelIsPoint
        2048, 0, 1, 4326, 2054, 0, 1, 9102,
    ]
}

fn utm_32n_keys() -> Vec<u16> {
    vec![
        1, 1, 0, 4, 1024, 0, 1, 1, // ModelTypeProjected
        1025, 0, 1, 1, 3072, 0, 1, 32632, // WGS 84 / UTM zone 32N
        3076, 0, 1, 9001, // metre
    ]
}

fn transverse_mercator_keys() -> (Vec<u16>, Vec<f64>) {
    (
        vec![
            1, 1, 0, 12, // GeoKeyDirectory header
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
        ],
        vec![9.0, 0.0, 500_000.0, 0.0, 0.9996],
    )
}

fn write_geotiff_float(
    path: &Path,
    data: &[f32],
    scale: [f64; 3],
    tiepoint: [f64; 6],
    keys: &[u16],
    doubles: Option<&[f64]>,
    nodata: Option<&str>,
) -> Result<(), Box<dyn Error>> {
    let file = std::fs::File::create(path)?;
    let mut encoder = TiffEncoder::new(file)?;
    let mut image = encoder.new_image::<colortype::Gray32Float>(3, 2)?;
    image
        .encoder()
        .write_tag(Tag::ModelPixelScaleTag, &scale[..])?;
    image
        .encoder()
        .write_tag(Tag::ModelTiepointTag, &tiepoint[..])?;
    image.encoder().write_tag(Tag::GeoKeyDirectoryTag, keys)?;
    if let Some(doubles) = doubles {
        image
            .encoder()
            .write_tag(Tag::GeoDoubleParamsTag, doubles)?;
    }
    if let Some(nodata) = nodata {
        image.encoder().write_tag(Tag::GdalNodata, nodata)?;
    }
    image.write_data(data)?;
    Ok(())
}

fn write_geotiff_transform(path: &Path) -> Result<(), Box<dyn Error>> {
    let matrix = [
        0.1_f64, 0.0, 0.0, -10.0, 0.0, -0.2, 0.0, 50.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let file = std::fs::File::create(path)?;
    let mut encoder = TiffEncoder::new(file)?;
    let mut image = encoder.new_image::<colortype::Gray32Float>(2, 2)?;
    image
        .encoder()
        .write_tag(Tag::ModelTransformationTag, &matrix[..])?;
    image
        .encoder()
        .write_tag(Tag::GeoKeyDirectoryTag, &geographic_point_keys()[..])?;
    image.write_data(&[1.0_f32, 2.0, 3.0, 4.0])?;
    Ok(())
}

fn write_geotiff_utm_multiband(path: &Path) -> Result<(), Box<dyn Error>> {
    let interleaved = [1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    let file = std::fs::File::create(path)?;
    let mut encoder = TiffEncoder::new(file)?;
    let mut image = encoder.new_image::<colortype::RGB8>(2, 2)?;
    image
        .encoder()
        .write_tag(Tag::ModelPixelScaleTag, &[30.0_f64, 30.0, 0.0][..])?;
    image.encoder().write_tag(
        Tag::ModelTiepointTag,
        &[0.0_f64, 0.0, 0.0, 315_705.0, 5_942_535.0, 0.0][..],
    )?;
    image
        .encoder()
        .write_tag(Tag::GeoKeyDirectoryTag, &utm_32n_keys()[..])?;
    image.write_data(&interleaved)?;
    Ok(())
}

fn write_geotiff_no_crs(path: &Path) -> Result<(), Box<dyn Error>> {
    let file = std::fs::File::create(path)?;
    let mut encoder = TiffEncoder::new(file)?;
    let image = encoder.new_image::<colortype::Gray8>(2, 2)?;
    image.write_data(&[1_u8, 2, 3, 4])?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let directory = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: raster_conformance_fixtures <directory>")?,
    );
    std::fs::create_dir_all(&directory)?;
    let directory = h5jive_data::canonical_path(&directory);

    let band0 = [10_i16, 11, 12, 20, 21, 22];
    let band1 = [30_i16, 31, 32, 40, 41, 42];
    let bsq = write_envi(
        &directory,
        "envi_bsq",
        "bsq",
        "ENVI\nsamples = 3\nlines = 2\nbands = 2\ndata type = 2\ninterleave = bsq\nbyte order = 0\n",
        &int16_le(&[band0.as_slice(), band1.as_slice()].concat()),
    )?;
    let bil = write_envi(
        &directory,
        "envi_bil",
        "bil",
        "ENVI\nsamples = 3\nlines = 2\nbands = 2\ndata type = 2\ninterleave = bil\nbyte order = 0\n",
        &int16_le(
            &[
                [10_i16, 11, 12, 30, 31, 32].as_slice(),
                [20_i16, 21, 22, 40, 41, 42].as_slice(),
            ]
            .concat(),
        ),
    )?;
    let bip = write_envi(
        &directory,
        "envi_bip",
        "bip",
        "ENVI\nsamples = 3\nlines = 2\nbands = 2\ndata type = 2\ninterleave = bip\nbyte order = 0\n",
        &int16_le(&[10, 30, 11, 31, 12, 32, 20, 40, 21, 41, 22, 42]),
    )?;
    let geographic = write_envi(
        &directory,
        "envi_geographic",
        "bsq",
        "ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 4\ninterleave = bsq\nbyte order = 0\ndata ignore value = -9999\nmap info = {Geographic Lat/Lon, 1, 1, -10.0, 50.0, 0.1, 0.2, WGS-84, units=Degrees}\n",
        &float32_le(&[1.0, -9999.0, 3.0, 4.0, 5.0, 6.0]),
    )?;
    let utm = write_envi(
        &directory,
        "envi_utm",
        "bsq",
        "ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 2\ninterleave = bsq\nbyte order = 0\nmap info = {UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84, units=Meters}\n",
        &int16_le(&[1, 2, 3, 4, 5, 6]),
    )?;
    let mut offset_bytes = vec![0_u8; 8];
    offset_bytes.extend(int16_be(&[1, 2, 3, -4, 5, 6]));
    let offset_big_endian = write_envi(
        &directory,
        "envi_offset_big_endian",
        "dat",
        "ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 2\ninterleave = bsq\nbyte order = 1\nheader offset = 8\n",
        &offset_bytes,
    )?;
    let gain_offset = write_envi(
        &directory,
        "envi_gain_offset",
        "bsq",
        "ENVI\nsamples = 2\nlines = 2\nbands = 2\ndata type = 12\ninterleave = bsq\nbyte order = 0\ndata gain values = {0.5, 2.0}\ndata offset values = {10.0, -1.0}\n",
        &uint16_le(&[2, 4, 6, 8, 10, 20, 30, 40]),
    )?;
    let arbitrary = write_envi(
        &directory,
        "envi_arbitrary",
        "bsq",
        "ENVI\nsamples = 2\nlines = 2\nbands = 1\ndata type = 4\ninterleave = bsq\nbyte order = 0\nmap info = {Arbitrary, 1, 1, 0, 0, 1, 1}\n",
        &float32_le(&[1.0, 2.0, 3.0, 4.0]),
    )?;
    let crs_string_header = format!(
        "ENVI\nsamples = 2\nlines = 2\nbands = 1\ndata type = 4\ninterleave = bsq\nbyte order = 0\nmap info = {{Transverse Mercator, 1, 1, 876649.710270299, 997327.603863199, 30, 30}}\ncoordinate system string = {{{UTM_16N_WKT}}}\n"
    );
    let crs_string = write_envi(
        &directory,
        "envi_crs_string",
        "bsq",
        &crs_string_header,
        &float32_le(&[1.0, 2.0, 3.0, 4.0]),
    )?;

    let geotiff_geographic = directory.join("geotiff_geographic.tif");
    write_geotiff_float(
        &geotiff_geographic,
        &[1.0, -9999.0, 3.0, 4.0, 5.0, 6.0],
        [0.1, 0.2, 0.0],
        [0.0, 0.0, 0.0, -10.0, 50.0, 0.0],
        &geographic_keys(),
        None,
        Some("-9999"),
    )?;
    let geotiff_utm_multiband = directory.join("geotiff_utm_multiband.tif");
    write_geotiff_utm_multiband(&geotiff_utm_multiband)?;
    let geotiff_transform = directory.join("geotiff_transform.tif");
    write_geotiff_transform(&geotiff_transform)?;
    let geotiff_transverse_mercator = directory.join("geotiff_transverse_mercator.tif");
    let (tm_keys, tm_doubles) = transverse_mercator_keys();
    write_geotiff_float(
        &geotiff_transverse_mercator,
        &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        [30.0, 30.0, 0.0],
        [0.0, 0.0, 0.0, 315_705.0, 5_942_535.0, 0.0],
        &tm_keys,
        Some(&tm_doubles),
        None,
    )?;
    let geotiff_no_crs = directory.join("geotiff_no_crs.tif");
    write_geotiff_no_crs(&geotiff_no_crs)?;

    for (name, path) in [
        ("envi_bsq", bsq),
        ("envi_bil", bil),
        ("envi_bip", bip),
        ("envi_geographic", geographic),
        ("envi_utm", utm),
        ("envi_offset_big_endian", offset_big_endian),
        ("envi_gain_offset", gain_offset),
        ("envi_arbitrary", arbitrary),
        ("envi_crs_string", crs_string),
        ("geotiff_geographic", geotiff_geographic),
        ("geotiff_utm_multiband", geotiff_utm_multiband),
        ("geotiff_transform", geotiff_transform),
        ("geotiff_transverse_mercator", geotiff_transverse_mercator),
        ("geotiff_no_crs", geotiff_no_crs),
    ] {
        println!("FIXTURE {name} {}", h5jive_data::display_path(&path));
    }
    Ok(())
}
