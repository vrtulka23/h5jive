use h5jive_data::{File, NumericPacking, ValueEncoding};
use hdf5_metno::File as H5File;

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "expected {expected}, got {actual}"
    );
}

fn write_hdf5_fixture(path: &std::path::Path) {
    let file = H5File::create(path).unwrap();
    let values = [831_i16, -9999, 32767, 829, 830, 832];
    let dataset = file
        .new_dataset::<i16>()
        .shape([2, 3])
        .create("values")
        .unwrap();
    dataset.write_raw(&values).unwrap();
    dataset
        .new_attr::<i16>()
        .create("_FillValue")
        .unwrap()
        .write_scalar(&32767)
        .unwrap();
    dataset
        .new_attr::<i16>()
        .create("missing_value")
        .unwrap()
        .write_scalar(&-9999)
        .unwrap();
    dataset
        .new_attr::<f32>()
        .create("scale_factor")
        .unwrap()
        .write_scalar(&0.1)
        .unwrap();
    dataset
        .new_attr::<f32>()
        .create("add_offset")
        .unwrap()
        .write_scalar(&210.0)
        .unwrap();

    let identity = file
        .new_dataset::<i16>()
        .shape([2])
        .create("identity")
        .unwrap();
    identity.write_raw(&[1_i16, 2]).unwrap();
    identity
        .new_attr::<f32>()
        .create("scale_factor")
        .unwrap()
        .write_scalar(&1.0)
        .unwrap();
    identity
        .new_attr::<f32>()
        .create("add_offset")
        .unwrap()
        .write_scalar(&0.0)
        .unwrap();
}

#[test]
fn physical_reads_apply_cf_packing_but_keep_missing_markers() {
    let path = std::env::temp_dir().join(format!(
        "h5jive-value-encoding-hdf5-{}.h5",
        std::process::id()
    ));
    write_hdf5_fixture(&path);
    let file = File::open(&path).unwrap();

    assert_eq!(
        file.numeric_packing("/values").unwrap(),
        Some(NumericPacking {
            scale_factor: 0.10000000149011612,
            add_offset: 210.0,
        })
    );
    assert!(file.numeric_packing("/identity").unwrap().is_none());

    let stored = file.masked_region("/values", &[0, 0], &[2, 3]).unwrap();
    assert_eq!(stored.fill_value, Some(32767.0));
    assert_eq!(stored.data, [831.0, 32767.0, 32767.0, 829.0, 830.0, 832.0]);

    let physical = file
        .masked_region_with_encoding("/values", &[0, 0], &[2, 3], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(physical.fill_value, Some(32767.0));
    assert_close(physical.data[0], 293.1);
    assert_eq!(physical.data[1], 32767.0);
    assert_eq!(physical.data[2], 32767.0);
    assert_close(physical.data[3], 292.9);
    assert_close(physical.data[4], 293.0);
    assert_close(physical.data[5], 293.2);

    let raw_physical = file
        .region_with_encoding("/values", &[0, 0], &[2, 3], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(raw_physical.data[1], -9999.0);
    assert_eq!(raw_physical.data[2], 32767.0);

    let values = file
        .values_with_encoding("/values", 6, ValueEncoding::Stored)
        .unwrap();
    assert_eq!(values.data, [831.0, -9999.0, 32767.0, 829.0, 830.0, 832.0]);
    let values = file
        .values_with_encoding("/values", 6, ValueEncoding::Physical)
        .unwrap();
    assert_close(values.data[0], 293.1);
    assert_eq!(values.data[1], -9999.0);
    assert_eq!(values.data[2], 32767.0);

    let stored = file.statistics("/values", 100).unwrap();
    let physical = file
        .statistics_with_encoding("/values", 100, ValueEncoding::Physical)
        .unwrap();
    assert_eq!((stored.valid, stored.fill), (4, 2));
    assert_eq!((physical.valid, physical.fill), (4, 2));
    assert_eq!((stored.min, stored.max), (Some(829.0), Some(832.0)));
    assert_close(physical.min.unwrap(), 292.9);
    assert_close(physical.max.unwrap(), 293.2);
    assert_close(
        physical.mean.unwrap(),
        (293.1 + 292.9 + 293.0 + 293.2) / 4.0,
    );

    drop(file);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn classic_netcdf_packing_is_discovered_and_decoded() {
    let path = std::env::temp_dir().join(format!(
        "h5jive-value-encoding-classic-{}.nc",
        std::process::id()
    ));
    {
        let mut file = netcdf::create(&path).unwrap();
        file.add_dimension("x", 4).unwrap();
        let mut variable = file.add_variable::<i16>("values", &["x"]).unwrap();
        variable.put_attribute("_FillValue", 32767_i16).unwrap();
        variable.put_attribute("missing_value", -9999_i16).unwrap();
        variable.put_attribute("scale_factor", 0.1_f64).unwrap();
        variable.put_attribute("add_offset", 210.0_f64).unwrap();
        file.enddef().unwrap();
        file.variable_mut("values")
            .unwrap()
            .put_values(&[831_i16, -9999, 32767, 832], ..)
            .unwrap();
        file.close().unwrap();
    }
    let file = File::open(&path).unwrap();
    assert_eq!(
        file.numeric_packing("/values").unwrap(),
        Some(NumericPacking {
            scale_factor: 0.1,
            add_offset: 210.0,
        })
    );
    let physical = file
        .masked_region_with_encoding("/values", &[0], &[4], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(physical.fill_value, Some(32767.0));
    assert_close(physical.data[0], 293.1);
    assert_eq!(physical.data[1], 32767.0);
    assert_eq!(physical.data[2], 32767.0);
    assert_close(physical.data[3], 293.2);
    drop(file);
    std::fs::remove_file(path).unwrap();
}
