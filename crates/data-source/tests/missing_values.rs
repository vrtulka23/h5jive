use h5jive_data::File;

#[test]
fn masked_reads_handle_missing_vectors_in_classic_and_hdf5_netcdf() {
    for (format, options) in [
        ("classic", netcdf::Options::empty()),
        ("hdf5", netcdf::Options::NETCDF4),
    ] {
        let path =
            std::env::temp_dir().join(format!("h5jive-missing-{format}-{}.nc", std::process::id()));
        let values = [1.0, -8888.0, -7777.0, 3.0];
        {
            let mut file = netcdf::create_with(&path, options).unwrap();
            file.add_dimension("x", values.len()).unwrap();
            let mut variable = file.add_variable::<f64>("values", &["x"]).unwrap();
            variable
                .put_attribute("missing_value", vec![-8888.0, -7777.0])
                .unwrap();
            // Classic NetCDF requires leaving define mode before writing data.
            file.enddef().unwrap();
            file.variable_mut("values")
                .unwrap()
                .put_values(&values, ..)
                .unwrap();
            file.close().unwrap();
        }
        let file = File::open(&path).unwrap();
        assert_eq!(file.region("/values", &[0], &[4]).unwrap().data, values);
        let masked = file.masked_region("/values", &[0], &[4]).unwrap();
        assert_eq!(masked.fill_value, Some(-8888.0));
        assert_eq!(masked.data, [1.0, -8888.0, -8888.0, 3.0]);
        let statistics = file.statistics("/values", 10).unwrap();
        assert_eq!((statistics.fill, statistics.valid), (2, 2));
        assert_eq!((statistics.min, statistics.max), (Some(1.0), Some(3.0)));
        drop(file);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn masked_reads_combine_fill_and_missing_without_changing_raw_reads() {
    let path =
        std::env::temp_dir().join(format!("h5jive-multiple-markers-{}.h5", std::process::id()));
    let values = [1.0, -9999.0, -8888.0, -7777.0, 3.0];
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file
            .new_dataset_builder()
            .with_data(&values)
            .create("values")
            .unwrap();
        dataset
            .new_attr::<f64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9999.0)
            .unwrap();
        dataset
            .new_attr::<f64>()
            .shape([2])
            .create("missing_value")
            .unwrap()
            .write_raw(&[-8888.0, -7777.0])
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    let masked = file.masked_region("/values", &[0], &[5]).unwrap();
    assert_eq!(masked.fill_value, Some(-9999.0));
    assert_eq!(masked.data, [1.0, -9999.0, -9999.0, -9999.0, 3.0]);
    assert_eq!(file.region("/values", &[0], &[5]).unwrap().data, values);
    assert_eq!(file.values("/values", 5).unwrap().data, values);
    drop(file);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn nan_fill_does_not_hide_finite_missing_values_in_the_nan_class() {
    let path = std::env::temp_dir().join(format!("h5jive-nan-fill-{}.h5", std::process::id()));
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file
            .new_dataset_builder()
            .with_data(&[1.0, f64::NAN, -8888.0, 3.0])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<f64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&f64::NAN)
            .unwrap();
        dataset
            .new_attr::<f64>()
            .create("missing_value")
            .unwrap()
            .write_scalar(&-8888.0)
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    let masked = file.masked_region("/values", &[0], &[4]).unwrap();
    assert_eq!(masked.fill_value, Some(-8888.0));
    assert!(masked.data[1].is_nan());
    assert_eq!(masked.data[2], -8888.0);
    let statistics = file.statistics("/values", 10).unwrap();
    assert_eq!(
        (statistics.nan, statistics.fill, statistics.valid),
        (1, 1, 2)
    );
    drop(file);
    std::fs::remove_file(path).unwrap();
}
