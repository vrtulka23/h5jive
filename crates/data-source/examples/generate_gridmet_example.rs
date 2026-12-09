//! Extract a compact two-day GridMET example from an annual NetCDF product.
use netcdf::{Attribute, Variable, VariableMut};
use std::{error::Error, path::PathBuf};

const SOURCE_VARIABLE: &str = "air_temperature";
const DAY_START: usize = 0;
const DAY_COUNT: usize = 2;
const GLOBAL_ATTRIBUTES: &[&str] = &[
    "Conventions",
    "geospatial_bounds_crs",
    "geospatial_bounds",
    "geospatial_lat_min",
    "geospatial_lat_max",
    "geospatial_lon_min",
    "geospatial_lon_max",
    "geospatial_lat_resolution",
    "geospatial_lon_resolution",
    "geospatial_lat_units",
    "geospatial_lon_units",
    "coordinate_system",
    "author",
    "date",
    "note1",
    "note2",
    "note3",
    "note4",
    "note5",
];

fn text_attribute(
    owner: &str,
    attribute: Option<Attribute<'_>>,
    name: &str,
) -> Result<String, Box<dyn Error>> {
    let attribute = attribute.ok_or_else(|| format!("{owner} has no {name} attribute"))?;
    Ok(attribute.value()?.try_into()?)
}

fn f64_attribute(
    owner: &str,
    attribute: Option<Attribute<'_>>,
    name: &str,
) -> Result<f64, Box<dyn Error>> {
    let attribute = attribute.ok_or_else(|| format!("{owner} has no {name} attribute"))?;
    Ok(attribute.value()?.try_into()?)
}

fn u16_attribute(
    owner: &str,
    attribute: Option<Attribute<'_>>,
    name: &str,
) -> Result<u16, Box<dyn Error>> {
    let attribute = attribute.ok_or_else(|| format!("{owner} has no {name} attribute"))?;
    Ok(attribute.value()?.try_into()?)
}

fn copy_text_attributes(
    source: &Variable<'_>,
    target: &mut VariableMut<'_>,
    owner: &str,
    names: &[&str],
) -> Result<(), Box<dyn Error>> {
    for name in names {
        target.put_attribute(name, text_attribute(owner, source.attribute(name), name)?)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let input = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "../mock_datasets/issue6_scale_offset/tmmn_2025.nc".into()),
    );
    let output = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "examples/climate/gridmet_tmmn_2025-01-01_02.nc".into()),
    );
    if args.next().is_some() {
        return Err("expected at most a source path and output path".into());
    }

    let source = netcdf::open(&input)?;
    let source_variable = source
        .variable(SOURCE_VARIABLE)
        .ok_or_else(|| format!("source has no /{SOURCE_VARIABLE} variable"))?;
    let dimensions = source_variable.dimensions();
    let shape = dimensions
        .iter()
        .map(|dimension| dimension.len())
        .collect::<Vec<_>>();
    let names = dimensions
        .iter()
        .map(|dimension| dimension.name())
        .collect::<Vec<_>>();
    if names.len() != 3
        || names[0] != "day"
        || names[1] != "lat"
        || names[2] != "lon"
        || shape[0] < DAY_START + DAY_COUNT
    {
        return Err(format!("unexpected {SOURCE_VARIABLE} layout: {names:?} {shape:?}").into());
    }

    let values =
        source_variable.get_values::<u16, _>((DAY_START..DAY_START + DAY_COUNT, .., ..))?;
    if values.len() != DAY_COUNT * shape[1] * shape[2] {
        return Err("source temperature read returned an unexpected element count".into());
    }
    let source_lon = source.variable("lon").ok_or("source has no lon variable")?;
    let source_lat = source.variable("lat").ok_or("source has no lat variable")?;
    let source_day = source.variable("day").ok_or("source has no day variable")?;
    let source_crs = source.variable("crs").ok_or("source has no crs variable")?;
    let longitude = source_lon.get_values::<f64, _>(..)?;
    let latitude = source_lat.get_values::<f64, _>(..)?;
    let days = source_day.get_values::<f64, _>(DAY_START..DAY_START + DAY_COUNT)?;
    let crs = source_crs.get_values::<u16, _>(..)?;
    if longitude.len() != shape[2]
        || latitude.len() != shape[1]
        || days.len() != DAY_COUNT
        || crs.is_empty()
    {
        return Err("source coordinate lengths do not match the temperature grid".into());
    }

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut output_file = netcdf::create(&output)?;
    output_file.add_dimension("lon", longitude.len())?;
    output_file.add_dimension("lat", latitude.len())?;
    output_file.add_dimension("day", DAY_COUNT)?;
    output_file.add_dimension("crs", crs.len())?;

    for name in GLOBAL_ATTRIBUTES {
        output_file.add_attribute(
            name,
            text_attribute("source root", source.attribute(name), name)?,
        )?;
    }
    let source_name = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("unknown");
    output_file.add_attribute("title", "GridMET daily minimum temperature two-day example")?;
    output_file.add_attribute("source_file", source_name)?;
    output_file.add_attribute("source_variable", SOURCE_VARIABLE)?;
    output_file.add_attribute("license", "CC0 1.0 Universal")?;
    output_file.add_attribute(
        "license_url",
        "https://creativecommons.org/publicdomain/zero/1.0/",
    )?;
    output_file.add_attribute(
        "citation",
        "Abatzoglou, J. T. (2013), Development of gridded surface meteorological data for ecological applications and modelling, International Journal of Climatology, 33: 121-131, doi:10.1002/joc.3413",
    )?;
    output_file.add_attribute(
        "history",
        format!(
            "Extracted two consecutive days starting at source index {DAY_START} with H5Jive generate_gridmet_example"
        ),
    )?;

    {
        let mut target = output_file.add_variable::<f64>("lon", &["lon"])?;
        copy_text_attributes(
            &source_lon,
            &mut target,
            "source lon",
            &["units", "description", "long_name", "standard_name", "axis"],
        )?;
        target.put_values(&longitude, ..)?;
    }
    {
        let mut target = output_file.add_variable::<f64>("lat", &["lat"])?;
        copy_text_attributes(
            &source_lat,
            &mut target,
            "source lat",
            &["units", "description", "long_name", "standard_name", "axis"],
        )?;
        target.put_values(&latitude, ..)?;
    }
    {
        let mut target = output_file.add_variable::<f64>("day", &["day"])?;
        copy_text_attributes(
            &source_day,
            &mut target,
            "source day",
            &[
                "description",
                "units",
                "long_name",
                "standard_name",
                "calendar",
            ],
        )?;
        target.put_values(&days, ..)?;
    }
    {
        let mut target = output_file.add_variable::<u16>("crs", &["crs"])?;
        copy_text_attributes(
            &source_crs,
            &mut target,
            "source crs",
            &[
                "grid_mapping_name",
                "long_name",
                "GeoTransform",
                "spatial_ref",
            ],
        )?;
        for name in [
            "longitude_of_prime_meridian",
            "semi_major_axis",
            "inverse_flattening",
        ] {
            target.put_attribute(
                name,
                f64_attribute("source crs", source_crs.attribute(name), name)?,
            )?;
        }
        target.put_values(&crs, ..)?;
    }
    {
        let mut target =
            output_file.add_variable::<u16>(SOURCE_VARIABLE, &["day", "lat", "lon"])?;
        target.set_fill_value(u16_attribute(
            "source temperature",
            source_variable.attribute("_FillValue"),
            "_FillValue",
        )?)?;
        target.set_chunking(&[1, 98, 231])?;
        target.set_compression(9, true)?;
        copy_text_attributes(
            &source_variable,
            &mut target,
            "source temperature",
            &[
                "units",
                "description",
                "long_name",
                "standard_name",
                "dimensions",
                "grid_mapping",
                "coordinate_system",
                "coordinates",
                "_Unsigned",
            ],
        )?;
        target.put_attribute(
            "missing_value",
            u16_attribute(
                "source temperature",
                source_variable.attribute("missing_value"),
                "missing_value",
            )?,
        )?;
        target.put_attribute(
            "scale_factor",
            f64_attribute(
                "source temperature",
                source_variable.attribute("scale_factor"),
                "scale_factor",
            )?,
        )?;
        target.put_attribute(
            "add_offset",
            f64_attribute(
                "source temperature",
                source_variable.attribute("add_offset"),
                "add_offset",
            )?,
        )?;
        target.put_values(&values, ..)?;
    }
    output_file.close()?;
    println!(
        "Created {}: {} days x {} latitudes x {} longitudes",
        output.display(),
        DAY_COUNT,
        shape[1],
        shape[2]
    );
    Ok(())
}
