//! Reproducible HDF5 and NetCDF-4 fixtures for the metadata editor.
use hdf5_metno::{
    types::{FixedAscii, VarLenAscii, VarLenUnicode},
    Dataset, File as H5File, H5Type,
};
use std::{
    error::Error,
    path::{Path, PathBuf},
    str::FromStr,
};

fn h5_scalar<T: H5Type>(dataset: &Dataset, name: &str, value: T) -> Result<(), Box<dyn Error>> {
    dataset.new_attr::<T>().create(name)?.write_scalar(&value)?;
    Ok(())
}

fn h5_array<T: H5Type>(
    dataset: &Dataset,
    name: &str,
    shape: &[usize],
    values: &[T],
) -> Result<(), Box<dyn Error>> {
    dataset
        .new_attr::<T>()
        .shape(shape)
        .create(name)?
        .write_raw(values)?;
    Ok(())
}

fn h5_text(dataset: &Dataset, name: &str, value: &str) -> Result<(), Box<dyn Error>> {
    h5_scalar(
        dataset,
        name,
        VarLenUnicode::from_str(value).map_err(|error| error.to_string())?,
    )
}

fn h5_ascii(dataset: &Dataset, name: &str, value: &str) -> Result<(), Box<dyn Error>> {
    h5_scalar(
        dataset,
        name,
        VarLenAscii::from_ascii(value).map_err(|error| error.to_string())?,
    )
}

fn write_hdf5(path: &Path) -> Result<(), Box<dyn Error>> {
    let file = H5File::create(path)?;
    file.new_attr::<VarLenUnicode>()
        .create("title")?
        .write_scalar(&VarLenUnicode::from_str("HDF5 metadata fixture")?)?;

    let group = file.create_group("measurements")?;
    let dataset = group
        .new_dataset::<f32>()
        .shape([4, 3])
        .create("scaled_values")?;
    dataset.write_raw(&[
        1.0, 2.0, -9999.0, 3.0, -9999.0, -8888.0, 5.0, 6.0, 7.0, -7777.0, 9.0, -9999.0,
    ])?;

    h5_text(&dataset, "text_value", "ordinary text")?;
    h5_ascii(&dataset, "ascii_value", "ordinary ASCII")?;
    h5_scalar(&dataset, "i8_value", -12_i8)?;
    h5_scalar(&dataset, "u8_value", 200_u8)?;
    h5_scalar(&dataset, "i16_value", -1234_i16)?;
    h5_scalar(&dataset, "u16_value", 60_000_u16)?;
    h5_scalar(&dataset, "i32_value", -123_456_i32)?;
    h5_scalar(&dataset, "u32_value", 4_000_000_000_u32)?;
    h5_scalar(&dataset, "i64_value", -9_000_000_000_000_001_i64)?;
    h5_scalar(&dataset, "u64_value", 18_000_000_000_000_000_000_u64)?;
    h5_scalar(&dataset, "f32_value", 12.5_f32)?;
    h5_scalar(&dataset, "f64_value", 123_456.789_f64)?;
    h5_array(
        &dataset,
        "array_text_value",
        &[2],
        &[
            VarLenUnicode::from_str("alpha")?,
            VarLenUnicode::from_str("beta")?,
        ],
    )?;
    h5_array(&dataset, "array_i8_value", &[2], &[-12_i8, 13])?;
    h5_array(&dataset, "array_u8_value", &[2], &[200_u8, 201])?;
    h5_array(&dataset, "array_i16_value", &[2], &[-1234_i16, 1234])?;
    h5_array(&dataset, "array_u16_value", &[2], &[60_000_u16, 60_001])?;
    h5_array(
        &dataset,
        "array_i32_value",
        &[2, 3],
        &[-123_456_i32, -1, 0, 1, 2, 123_456],
    )?;
    h5_array(
        &dataset,
        "array_u32_value",
        &[2],
        &[4_000_000_000_u32, 4_000_000_001],
    )?;
    h5_array(
        &dataset,
        "array_i64_value",
        &[2],
        &[-9_000_000_000_000_001_i64, 9_000_000_000_000_001],
    )?;
    h5_array(
        &dataset,
        "array_u64_value",
        &[2],
        &[18_000_000_000_000_000_000_u64, 18_000_000_000_000_000_001],
    )?;
    h5_array(&dataset, "array_f32_value", &[2], &[12.5_f32, -2.5])?;
    h5_array(&dataset, "array_f64_value", &[2], &[123_456.789_f64, -0.5])?;
    h5_array(&dataset, "missing_value", &[2], &[-8888.0_f32, -7777.0])?;
    h5_scalar(
        &dataset,
        "fixed_label",
        FixedAscii::<16>::from_ascii("legacy label")?,
    )?;
    h5_scalar(&dataset, "_FillValue", -9999.0_f32)?;
    Ok(())
}

fn put_ordinary_attributes(variable: &mut netcdf::VariableMut) -> Result<(), Box<dyn Error>> {
    variable.put_attribute("text_value", "ordinary text")?;
    variable.put_attribute("i8_value", -12_i8)?;
    variable.put_attribute("u8_value", 200_u8)?;
    variable.put_attribute("i16_value", -1234_i16)?;
    variable.put_attribute("u16_value", 60_000_u16)?;
    variable.put_attribute("i32_value", -123_456_i32)?;
    variable.put_attribute("u32_value", 4_000_000_000_u32)?;
    variable.put_attribute("i64_value", -9_000_000_000_000_001_i64)?;
    variable.put_attribute("u64_value", 18_000_000_000_000_000_000_u64)?;
    variable.put_attribute("f32_value", 12.5_f32)?;
    variable.put_attribute("f64_value", 123_456.789_f64)?;
    variable.put_attribute(
        "array_text_value",
        vec!["alpha".to_owned(), "beta".to_owned()],
    )?;
    variable.put_attribute("array_i8_value", vec![-12_i8, 13])?;
    variable.put_attribute("array_u8_value", vec![200_u8, 201])?;
    variable.put_attribute("array_i16_value", vec![-1234_i16, 1234])?;
    variable.put_attribute("array_u16_value", vec![60_000_u16, 60_001])?;
    variable.put_attribute("array_i32_value", vec![-123_456_i32, -1, 0, 1])?;
    variable.put_attribute("array_u32_value", vec![4_000_000_000_u32, 4_000_000_001])?;
    variable.put_attribute(
        "array_i64_value",
        vec![-9_000_000_000_000_001_i64, 9_000_000_000_000_001],
    )?;
    variable.put_attribute(
        "array_u64_value",
        vec![18_000_000_000_000_000_000_u64, 18_000_000_000_000_000_001],
    )?;
    variable.put_attribute("array_f32_value", vec![12.5_f32, -2.5])?;
    variable.put_attribute("array_f64_value", vec![123_456.789_f64, -0.5])?;
    Ok(())
}

fn write_netcdf4(path: &Path) -> Result<(), Box<dyn Error>> {
    let mut file = netcdf::create(path)?;
    file.add_attribute("Conventions", "CF-1.11")?;
    file.add_attribute("title", "NetCDF metadata fixture")?;
    file.add_dimension("time", 4)?;
    file.add_dimension("lat", 2)?;
    file.add_dimension("lon", 3)?;
    file.add_dimension("nv", 2)?;

    {
        let mut time = file.add_variable::<f64>("time", &["time"])?;
        time.put_attribute("units", "days since 2000-01-01 00:00:00")?;
        time.put_attribute("standard_name", "time")?;
        time.put_attribute("axis", "T")?;
        time.put_attribute("calendar", "standard")?;
        time.put_attribute("bounds", "time_bnds")?;
        time.put_values(&[0.0_f64, 1.0, 2.0, 3.0], ..)?;
    }
    {
        let mut bounds = file.add_variable::<f64>("time_bnds", &["time", "nv"])?;
        bounds.put_values(&[0.0_f64, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0], ..)?;
    }
    {
        let mut latitude = file.add_variable::<f32>("lat", &["lat"])?;
        latitude.put_attribute("units", "degrees_north")?;
        latitude.put_attribute("standard_name", "latitude")?;
        latitude.put_attribute("axis", "Y")?;
        latitude.put_values(&[50.0_f32, 51.0], ..)?;
    }
    {
        let mut longitude = file.add_variable::<f32>("lon", &["lon"])?;
        longitude.put_attribute("units", "degrees_east")?;
        longitude.put_attribute("standard_name", "longitude")?;
        longitude.put_attribute("axis", "X")?;
        longitude.put_values(&[10.0_f32, 11.0, 12.0], ..)?;
    }
    {
        let mut crs = file.add_variable::<i32>("crs", &[])?;
        crs.put_attribute("grid_mapping_name", "latitude_longitude")?;
        crs.put_attribute("longitude_of_prime_meridian", 0.0_f64)?;
        crs.put_attribute("semi_major_axis", 6_378_137.0_f64)?;
    }
    {
        let mut values = file.add_variable::<f32>("values", &["time", "lat", "lon"])?;
        values.put_attribute("_FillValue", -9999.0_f32)?;
        values.put_attribute("missing_value", -8888.0_f32)?;
        values.put_attribute("scale_factor", 0.5_f32)?;
        values.put_attribute("add_offset", 10.0_f32)?;
        values.put_attribute("coordinates", "lat lon")?;
        values.put_attribute("grid_mapping", "crs")?;
        values.put_attribute("units", "K")?;
        values.put_attribute("standard_name", "air_temperature")?;
        values.put_attribute("long_name", "Synthetic temperature field")?;
        put_ordinary_attributes(&mut values)?;
        values.put_values(
            &[
                250.0_f32, 251.0, -9999.0, 252.0, 253.0, -8888.0, 255.0, -9999.0, 256.0, 257.0,
                258.0, 259.0, 260.0, 261.0, 262.0, 263.0, 264.0, -9999.0, 265.0, 266.0, 267.0,
                268.0, 269.0, 270.0,
            ],
            ..,
        )?;
    }
    file.close()?;
    Ok(())
}

fn write_atomically(
    path: &Path,
    write: impl FnOnce(&Path) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let pending = path.with_extension("new");
    let _ = std::fs::remove_file(&pending);
    write(&pending)?;
    std::fs::rename(&pending, path)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let root = PathBuf::from(
        arguments
            .next()
            .unwrap_or_else(|| "examples/metadata".into()),
    );
    if arguments.next().is_some() {
        return Err("expected at most one output directory".into());
    }
    std::fs::create_dir_all(&root)?;

    let hdf5 = root.join("hdf5_metadata.hdf5");
    write_atomically(&hdf5, write_hdf5)?;
    let netcdf = root.join("netcdf4_metadata.nc");
    write_atomically(&netcdf, write_netcdf4)?;

    println!("Generated {}", h5jive_data::display_path(&hdf5));
    println!("Generated {}", h5jive_data::display_path(&netcdf));
    Ok(())
}
