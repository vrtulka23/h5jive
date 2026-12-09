use h5jive_data::File;
use hdf5_metno::{types::VarLenUnicode, File as H5File};
use std::str::FromStr;

#[test]
fn scalar_text_reads_text_and_numeric_hdf5_datasets() {
    let path = std::env::temp_dir().join(format!("h5jive-scalar-text-{}.h5", std::process::id()));
    {
        let file = H5File::create(&path).unwrap();
        let text = VarLenUnicode::from_str("2013-01-05T12:20:16.516").unwrap();
        file.new_dataset::<VarLenUnicode>()
            .create("when")
            .unwrap()
            .write_scalar(&text)
            .unwrap();
        file.new_dataset::<f64>()
            .create("gain")
            .unwrap()
            .write_scalar(&2.5)
            .unwrap();
        file.new_dataset::<f64>()
            .shape([2])
            .create("array")
            .unwrap()
            .write_raw(&[1.0, 2.0])
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    assert_eq!(
        file.scalar_text("/when").unwrap(),
        "2013-01-05T12:20:16.516"
    );
    assert_eq!(file.scalar_text("/gain").unwrap(), "2.5");
    assert!(file.scalar_text("/array").is_err());
    drop(file);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn text_values_reads_variable_length_string_arrays() {
    let path = std::env::temp_dir().join(format!("h5jive-text-values-{}.h5", std::process::id()));
    {
        let file = H5File::create(&path).unwrap();
        let values = [
            VarLenUnicode::from_str("73861").unwrap(),
            VarLenUnicode::from_str("73862").unwrap(),
        ];
        file.new_dataset::<VarLenUnicode>()
            .shape([2])
            .create("orbits")
            .unwrap()
            .write_raw(&values)
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    assert_eq!(file.text_values("/orbits", 10).unwrap(), ["73861", "73862"]);
    assert!(file.text_values("/orbits", 1).is_err());
    drop(file);
    std::fs::remove_file(path).unwrap();
}
