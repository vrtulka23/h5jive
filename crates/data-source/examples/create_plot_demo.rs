//! Recreate the small, synthetic datasets used by the plotting recipes.
use h5jive_data::{canonical_path, display_path, StagedOutput};
use hdf5_metno::{types::VarLenUnicode, File};
use std::{path::PathBuf, str::FromStr};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = canonical_path(
        &std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("examples/plots/plot_demo.hdf5")),
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // H5Fcreate can truncate an existing file before lock acquisition fails.
    let staged = StagedOutput::new(&path, "plot-demo", "hdf5")?;
    let file = File::create(staged.path())?;
    let time: Vec<_> = (0..128).map(|i| (i as f64).powf(1.2)).collect();
    let temperature: Vec<_> = (0..128)
        .map(|i| 280.0 + 5.0 * (i as f64 * 0.1).sin() + 0.02 * i as f64)
        .collect();
    let pressure: Vec<_> = (0..128)
        .map(|i| 101000.0 + 80.0 * (i as f64 * 0.1).cos() - 30.0 * i as f64)
        .collect();
    for (name, long_name, unit, data) in [
        ("time", "Elapsed time", "s", time),
        ("temperature", "Synthetic temperature", "K", temperature),
        ("pressure", "Synthetic pressure", "Pa", pressure),
    ] {
        let d = file.new_dataset::<f64>().shape(data.len()).create(name)?;
        d.write_raw(&data)?;
        for (attr, value) in [("long_name", long_name), ("units", unit)] {
            d.new_attr::<VarLenUnicode>()
                .create(attr)?
                .write_scalar(&VarLenUnicode::from_str(value)?)?;
        }
    }
    file.flush()?;
    drop(file);
    staged.publish_replace(&path)?;
    println!("Created {}", display_path(&path));
    Ok(())
}
