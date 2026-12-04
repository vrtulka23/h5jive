//! Reproducible HDF5 fixtures for the DIPL data pattern plugin.
use hdf5_metno::{types::VarLenUnicode, Dataset, File, Group};
use std::{error::Error, path::Path, str::FromStr};

fn text_attr(group: &Group, name: &str, value: &str) -> Result<(), Box<dyn Error>> {
    group
        .new_attr::<VarLenUnicode>()
        .create(name)?
        .write_scalar(&VarLenUnicode::from_str(value)?)?;
    Ok(())
}

fn dataset_text_attr(dataset: &Dataset, name: &str, value: &str) -> Result<(), Box<dyn Error>> {
    dataset
        .new_attr::<VarLenUnicode>()
        .create(name)?
        .write_scalar(&VarLenUnicode::from_str(value)?)?;
    Ok(())
}

fn write(path: &Path, changed: bool) -> Result<(), Box<dyn Error>> {
    let file = File::create(path)?;
    text_attr(&file, "title", "DIPL data pattern demo")?;

    let observations = file.create_group("observations")?;
    text_attr(
        &observations,
        "source",
        if changed { "revised" } else { "original" },
    )?;

    let temperature = observations
        .new_dataset::<f32>()
        .shape([2, 2])
        .create("temperature")?;
    temperature.write_raw(if changed {
        &[281.0_f32, 282.0, 283.0, 284.0]
    } else {
        &[280.0_f32, 281.0, 282.0, 283.0]
    })?;
    dataset_text_attr(&temperature, "units", "K")?;
    dataset_text_attr(&temperature, "long_name", "Air temperature")?;

    observations
        .new_dataset::<u8>()
        .shape([2, 2])
        .create("quality")?
        .write_raw(&[0_u8, 0, 1, 0])?;

    if changed {
        observations
            .new_dataset::<u8>()
            .shape([2, 2])
            .create("cloud_mask")?
            .write_raw(&[0_u8, 1, 1, 0])?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let output = Path::new("examples/plugins/dipl_data_pattern");
    std::fs::create_dir_all(output)?;
    write(&output.join("data_pattern_demo_a.hdf5"), false)?;
    write(&output.join("data_pattern_demo_b.hdf5"), true)?;
    println!("Wrote DIPL data pattern demo files to {}", output.display());
    Ok(())
}
