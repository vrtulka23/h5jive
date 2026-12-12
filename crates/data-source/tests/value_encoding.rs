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

#[test]
fn mosaic_and_masked_reads_share_vector_missing_markers_and_packing() {
    use h5jive_data::{
        export_subset, inspect_subset_product, MosaicMethod, MosaicSampling, ScanFilter,
        SubsetBounds, SubsetMode, SubsetRequest,
    };
    let directory =
        std::env::temp_dir().join(format!("h5jive-mosaic-encoding-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("source.nc");
    {
        let mut file = netcdf::create(&source).unwrap();
        file.add_dimension("latitude", 1).unwrap();
        file.add_dimension("longitude", 6).unwrap();
        let mut lat = file.add_variable::<f64>("latitude", &["latitude"]).unwrap();
        lat.put_attribute("units", "degrees_north").unwrap();
        lat.put_values(&[0.0], ..).unwrap();
        let mut lon = file
            .add_variable::<f64>("longitude", &["longitude"])
            .unwrap();
        lon.put_attribute("units", "degrees_east").unwrap();
        lon.put_values(&[0.0; 6], ..).unwrap();
        let mut values = file
            .add_variable::<f64>("values", &["latitude", "longitude"])
            .unwrap();
        values
            .put_attribute("coordinates", "latitude longitude")
            .unwrap();
        values.put_attribute("_FillValue", -999.0).unwrap();
        values
            .put_attribute("missing_value", vec![-9.0, -8.0])
            .unwrap();
        values.put_attribute("scale_factor", -2.0).unwrap();
        values.put_attribute("add_offset", 20.0).unwrap();
        values
            .put_values(&[1.0, 3.0, -999.0, -9.0, -8.0, f64::INFINITY], ..)
            .unwrap();
    }
    let reader = File::open(&source).unwrap();
    let region = reader
        .masked_region_with_encoding("/values", &[0, 0], &[1, 6], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(&region.data[..5], &[18.0, 14.0, -999.0, -999.0, -999.0]);
    let statistics = reader
        .statistics_with_encoding("/values", 100, ValueEncoding::Physical)
        .unwrap();
    drop(reader);
    let variable = inspect_subset_product(&source)
        .unwrap()
        .into_iter()
        .find(|variable| variable.path == "values")
        .unwrap();
    for (method, expected) in [
        (MosaicMethod::Mean, 16.0),
        (MosaicMethod::Minimum, 14.0),
        (MosaicMethod::Maximum, 18.0),
    ] {
        let output = directory.join(format!("{method:?}.nc"));
        export_subset(&SubsetRequest {
            products: vec![source.clone()],
            variables: vec![variable.clone()],
            bounds: SubsetBounds {
                west: -0.5,
                east: 0.5,
                south: -0.5,
                north: 0.5,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode: SubsetMode::Mosaic,
            series_group: String::new(),
            series_dimension: "product".into(),
            mosaic_method: method,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let result = netcdf::open(&output).unwrap();
        let values = result
            .variable("values")
            .unwrap()
            .get_values::<f64, _>(..)
            .unwrap();
        assert_eq!(values, [expected]);
        assert_eq!(
            result
                .variable("values_count")
                .unwrap()
                .get_values::<u32, _>(..)
                .unwrap(),
            [2]
        );
        if method == MosaicMethod::Mean {
            assert_eq!(statistics.mean, Some(expected));
        }
        drop(result);
    }
    std::fs::remove_dir_all(directory).unwrap();
}
