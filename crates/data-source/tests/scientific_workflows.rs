//! End-to-end counterexamples for the scientific correctness work order.
use h5jive_data::{
    export_subset, inspect_subset_product_with_rules, GeolocationRule, MosaicMethod,
    MosaicSampling, ScanFilter, SubsetBounds, SubsetMode, SubsetRequest, TempWorkspace,
};
use std::path::Path;

fn request(input: &Path, output: &Path, deduce: bool) -> SubsetRequest {
    let rule = GeolocationRule {
        file_glob: "*.nc".into(),
        latitude: "latitude".into(),
        longitude: "longitude".into(),
        deduce_bounds: deduce,
        ..Default::default()
    };
    let variable = inspect_subset_product_with_rules(input, &[rule])
        .unwrap()
        .into_iter()
        .find(|v| v.path == "values")
        .unwrap();
    SubsetRequest {
        products: vec![input.into()],
        variables: vec![variable],
        bounds: SubsetBounds {
            west: 0.5,
            east: 2.5,
            south: 0.0,
            north: 2.0,
        },
        from_date: String::new(),
        through_date: String::new(),
        mode: SubsetMode::Mosaic,
        series_group: String::new(),
        series_dimension: "sample".into(),
        mosaic_method: MosaicMethod::Mean,
        mosaic_sampling: MosaicSampling::FootprintOverlap,
        scan_filter: ScanFilter::Both,
        resolution: 1.0,
        output: output.into(),
        geolocation_rules: vec![],
    }
}

fn coordinate(
    file: &mut netcdf::FileMut,
    name: &str,
    dims: &[&str],
    values: &[f64],
    packed: bool,
    units: &str,
) {
    if packed {
        let mut v = file.add_variable::<i16>(name, dims).unwrap();
        v.set_fill_value(-999_i16).unwrap();
        v.put_attribute("scale_factor", 0.1_f64).unwrap();
        let stored = values
            .iter()
            .map(|x| (x * 10.0).round() as i16)
            .collect::<Vec<_>>();
        v.put_values(&stored, ..).unwrap();
        v.put_attribute("units", units).unwrap();
    } else {
        let mut v = file.add_variable::<f64>(name, dims).unwrap();
        v.put_values(values, ..).unwrap();
        v.put_attribute("units", units).unwrap();
    }
}

fn regular(path: &Path, packed: bool, explicit: bool) {
    let mut file = netcdf::create(path).unwrap();
    file.add_dimension("row", 2).unwrap();
    file.add_dimension("column", 2).unwrap();
    if explicit {
        file.add_dimension("nv", 4).unwrap();
        coordinate(
            &mut file,
            "latitude",
            &["row", "column"],
            &[0.5, 0.5, 1.5, 1.5],
            packed,
            "degrees_north",
        );
        coordinate(
            &mut file,
            "longitude",
            &["row", "column"],
            &[1.0, 2.0, 1.0, 2.0],
            packed,
            "degrees_east",
        );
        // Bounds have their own packing, independent of coordinate packing.
        coordinate(
            &mut file,
            "lat_bounds",
            &["row", "column", "nv"],
            &[
                0., 0., 1., 1., 0., 0., 1., 1., 1., 1., 2., 2., 1., 1., 2., 2.,
            ],
            packed,
            "degrees_north",
        );
        coordinate(
            &mut file,
            "lon_bounds",
            &["row", "column", "nv"],
            &[
                0.5, 1.5, 1.5, 0.5, 1.5, 2.5, 2.5, 1.5, 0.5, 1.5, 1.5, 0.5, 1.5, 2.5, 2.5, 1.5,
            ],
            packed,
            "degrees_east",
        );
        file.variable_mut("latitude")
            .unwrap()
            .put_attribute("bounds", "lat_bounds")
            .unwrap();
        file.variable_mut("longitude")
            .unwrap()
            .put_attribute("bounds", "lon_bounds")
            .unwrap();
    } else {
        coordinate(
            &mut file,
            "latitude",
            &["row"],
            &[0.5, 1.5],
            packed,
            "degrees_north",
        );
        coordinate(
            &mut file,
            "longitude",
            &["column"],
            &[1., 2.],
            packed,
            "degrees_east",
        );
    }
    let mut v = file
        .add_variable::<f64>("values", &["row", "column"])
        .unwrap();
    v.put_attribute("coordinates", "latitude longitude")
        .unwrap();
    v.put_attribute("units", "K").unwrap();
    v.put_values(&[10., 20., 30., 40.], ..).unwrap();
    file.close().unwrap();
}

#[test]
fn mosaic_packed_coordinates_and_bounds_match_unpacked_outputs() {
    let work = TempWorkspace::new("mosaic-packed").unwrap();
    for explicit in [false, true] {
        let mut results = Vec::new();
        for packed in [false, true] {
            let input = work.path().join(format!("input-{explicit}-{packed}.nc"));
            let output = work.path().join(format!("output-{explicit}-{packed}.nc"));
            regular(&input, packed, explicit);
            let mut req = request(&input, &output, !explicit);
            req.resolution = 0.5;
            export_subset(&req).unwrap();
            let file = netcdf::open(output).unwrap();
            let values = file
                .variable("values")
                .unwrap()
                .get_values::<f64, _>(..)
                .unwrap();
            let counts = file
                .variable("values_count")
                .unwrap()
                .get_values::<u32, _>(..)
                .unwrap();
            assert_eq!(
                values,
                [10., 10., 20., 20., 10., 10., 20., 20., 30., 30., 40., 40., 30., 30., 40., 40.],
                "explicit={explicit}, packed={packed}"
            );
            assert_eq!(counts, [1; 16]);
            results.push((values, counts));
        }
        assert_eq!(results[0], results[1]);
    }
}

fn small_swath(path: &Path, second_corners: [f64; 4]) {
    let mut file = netcdf::create(path).unwrap();
    for (name, len) in [("row", 1), ("column", 2), ("nv", 4)] {
        file.add_dimension(name, len).unwrap();
    }
    coordinate(
        &mut file,
        "latitude",
        &["row", "column"],
        &[0.05, 0.05],
        false,
        "degrees_north",
    );
    coordinate(
        &mut file,
        "longitude",
        &["row", "column"],
        &[0.05, 0.05],
        false,
        "degrees_east",
    );
    coordinate(
        &mut file,
        "lat_bounds",
        &["row", "column", "nv"],
        &[0., 0., 0.1, 0.1]
            .into_iter()
            .chain(second_corners)
            .collect::<Vec<_>>(),
        false,
        "degrees_north",
    );
    coordinate(
        &mut file,
        "lon_bounds",
        &["row", "column", "nv"],
        &[0., 0.1, 0.1, 0., 0., 0.1, 0.1, 0.],
        false,
        "degrees_east",
    );
    file.variable_mut("latitude")
        .unwrap()
        .put_attribute("bounds", "lat_bounds")
        .unwrap();
    file.variable_mut("longitude")
        .unwrap()
        .put_attribute("bounds", "lon_bounds")
        .unwrap();
    let mut v = file
        .add_variable::<f64>("values", &["row", "column"])
        .unwrap();
    v.put_attribute("coordinates", "latitude longitude")
        .unwrap();
    v.put_values(&[0., 100.], ..).unwrap();
    file.close().unwrap();
}

#[test]
fn mosaic_invalid_footprints_are_excluded_without_mixing_unit_and_area_weights() {
    let work = TempWorkspace::new("mosaic-invalid-footprint").unwrap();
    let input = work.path().join("input.nc");
    small_swath(&input, [f64::NAN; 4]);
    let output = work.path().join("output.nc");
    let mut req = request(&input, &output, false);
    req.bounds = SubsetBounds {
        west: 0.,
        east: 1.,
        south: 0.,
        north: 1.,
    };
    export_subset(&req).unwrap();
    let file = netcdf::open(&output).unwrap();
    assert_eq!(
        file.variable("values")
            .unwrap()
            .get_value::<f64, _>([0, 0])
            .unwrap(),
        0.
    );
    assert_eq!(
        file.variable("values_count")
            .unwrap()
            .get_value::<u32, _>([0, 0])
            .unwrap(),
        1
    );
    assert_eq!(
        file.attribute("H5Jive_mosaic_excluded_invalid_footprints")
            .unwrap()
            .value()
            .unwrap(),
        netcdf::AttributeValue::Ulonglong(1)
    );
}

fn text(location: &hdf5_metno::Location, name: &str, value: &str) {
    use std::str::FromStr;
    location
        .new_attr::<hdf5_metno::types::VarLenUnicode>()
        .create(name)
        .unwrap()
        .write_scalar(&hdf5_metno::types::VarLenUnicode::from_str(value).unwrap())
        .unwrap();
}
fn packed_hdf5(path: &Path, scale: f64) {
    let file = hdf5_metno::File::create(path).unwrap();
    for (name, values) in [("y", vec![0., 1.]), ("x", vec![1., 2., 3.])] {
        let v = file
            .new_dataset::<f64>()
            .shape([values.len()])
            .create(name)
            .unwrap();
        v.write_raw(&values).unwrap();
        text(&v, "units", "m");
        let bounds_name = format!("{name}_bounds");
        let bounds = file
            .new_dataset::<f64>()
            .shape([values.len(), 2])
            .create(bounds_name.as_str())
            .unwrap();
        bounds
            .write_raw(
                &values
                    .into_iter()
                    .flat_map(|x| [x - 0.5, x + 0.5])
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        text(&bounds, "units", "m");
        text(&v, "bounds", &bounds_name);
    }
    let v = file
        .new_dataset::<i16>()
        .shape([2, 3])
        .create("temperature")
        .unwrap();
    v.write_raw(&[10_i16, 10, -9, 10, 10, 10]).unwrap();
    v.new_attr::<i16>()
        .create("_FillValue")
        .unwrap()
        .write_scalar(&-9)
        .unwrap();
    v.new_attr::<f64>()
        .create("scale_factor")
        .unwrap()
        .write_scalar(&scale)
        .unwrap();
    text(&v, "units", "K");
    text(&v, "standard_name", "air_temperature");
    text(&v, "dimensions", "y x");
}
fn operation(
    a: &Path,
    b: &Path,
    output: &Path,
    operation: h5jive_data::DatasetOperation,
) -> h5jive_data::DatasetOperationRequest {
    use h5jive_data::*;
    DatasetOperationRequest {
        mode: ComparisonMode::Physical,
        encoding: ValueEncoding::Physical,
        left_file: a.into(),
        left_path: "/temperature".into(),
        right: (operation != DatasetOperation::Slice).then(|| (b.into(), "/temperature".into())),
        operation,
        ranges: vec![
            AxisRange {
                start: 0,
                stop: 2,
                step: 1,
            },
            AxisRange {
                start: 0,
                stop: 3,
                step: 2,
            },
        ],
        destination: DatasetOutputTarget::NewFile(output.into()),
        output_path: "/derived/result".into(),
        chunk_elements: 2,
    }
}

#[test]
fn scientific_slice_retains_native_packing_masks_coordinates_and_bounds() {
    use h5jive_data::*;
    let work = TempWorkspace::new("scientific-slice").unwrap();
    let input = work.path().join("input.h5");
    packed_hdf5(&input, 0.1);
    let output = work.path().join("slice.h5");
    let req = operation(&input, &input, &output, DatasetOperation::Slice);
    execute_dataset_operation(&req).unwrap();
    let file = File::open(&output).unwrap();
    let region = file
        .cf_region_with_encoding("/derived/result", &[0, 0], &[2, 2], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(region.missing, [false, true, false, false]);
    assert_eq!(region.values[0], 1.);
    assert_eq!(region.values[2..], [1., 1.]);
    let axes = file.coordinate_axes("/derived/result").unwrap();
    assert_eq!(axes.len(), 2);
    assert_eq!(
        file.cf_region_with_encoding(
            axes[1].variable.as_ref().unwrap(),
            &[0],
            &[2],
            ValueEncoding::Physical
        )
        .unwrap()
        .values,
        [1., 3.]
    );
    let file = hdf5_metno::File::open(&output).unwrap();
    assert!(file
        .dataset("/derived/result")
        .unwrap()
        .dtype()
        .unwrap()
        .is::<i16>());
    assert_eq!(
        file.dataset("/derived/result_coordinates/axis_1_bounds")
            .unwrap()
            .read_raw::<f64>()
            .unwrap(),
        [0.5, 1.5, 2.5, 3.5]
    );
    assert!(file
        .dataset("/derived/result")
        .unwrap()
        .attr("DIMENSION_LIST")
        .is_err());
}

#[test]
fn scientific_arithmetic_decodes_once_and_publishes_consistent_metadata() {
    use h5jive_data::*;
    let work = TempWorkspace::new("scientific-arithmetic").unwrap();
    let a = work.path().join("a.h5");
    let b = work.path().join("b.h5");
    packed_hdf5(&a, 0.1);
    packed_hdf5(&b, 2.);
    let output = work.path().join("sum.h5");
    let req = operation(&a, &b, &output, DatasetOperation::Sum);
    execute_dataset_operation(&req).unwrap();
    let file = File::open(&output).unwrap();
    let region = file
        .cf_region_with_encoding("/derived/result", &[0, 0], &[2, 3], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(region.missing, [false, false, true, false, false, false]);
    assert_eq!(
        region
            .values
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .collect::<Vec<_>>(),
        [21.; 5]
    );
    let attrs = file.attributes("/derived/result").unwrap();
    assert!(!attrs.iter().any(|a| [
        "scale_factor",
        "add_offset",
        "standard_name",
        "actual_range"
    ]
    .contains(&a.name.as_str())));
    assert!(attrs.iter().any(|a| a.name == "units" && a.value == "K"));
    assert!(attrs
        .iter()
        .any(|a| a.name == "H5Jive_value_encoding" && a.value == "physical"));
    assert!(attrs
        .iter()
        .any(|a| a.name == "H5Jive_left_sha256" && a.value.len() == 64));
    assert!(execute_dataset_operation(&req).is_err());
}

#[test]
fn physical_comparison_checks_full_coordinates_units_quantity_and_calendars() {
    use h5jive_data::*;
    let work = TempWorkspace::new("physical-compatibility").unwrap();
    let a = work.path().join("a.h5");
    packed_hdf5(&a, 0.1);
    let left = File::open(&a).unwrap();
    for case in [
        "aligned",
        "middle",
        "reversed",
        "units",
        "unknown_units",
        "quantity",
        "missing",
        "calendar",
    ] {
        let b = work.path().join(format!("{case}.h5"));
        packed_hdf5(&b, 2.);
        {
            let f = hdf5_metno::File::open_rw(&b).unwrap();
            let v = f.dataset("temperature").unwrap();
            match case {
                "middle" => f.dataset("x").unwrap().write_raw(&[1., 2.5, 3.]).unwrap(),
                "reversed" => f.dataset("x").unwrap().write_raw(&[3., 2., 1.]).unwrap(),
                "units" | "unknown_units" => {
                    v.delete_attr("units").unwrap();
                    text(
                        &v,
                        "units",
                        if case == "units" {
                            "m"
                        } else {
                            "unrecognized_unit"
                        },
                    );
                }
                "quantity" => {
                    v.delete_attr("standard_name").unwrap();
                    text(&v, "standard_name", "sea_surface_temperature");
                }
                "missing" => f
                    .dataset("x")
                    .unwrap()
                    .write_raw(&[1., f64::NAN, 3.])
                    .unwrap(),
                "calendar" => text(&f.dataset("x").unwrap(), "calendar", "360_day"),
                _ => {}
            }
        }
        let right = File::open(&b).unwrap();
        let result = validate_physical_comparison(
            &left,
            "/temperature",
            &right,
            "/temperature",
            false,
            &|| false,
        );
        assert_eq!(
            result.is_ok(),
            case == "aligned",
            "case={case}, result={result:?}"
        );
    }
}

#[test]
fn mosaic_time_order_decodes_negative_packing_and_refuses_missing_times() {
    let work = TempWorkspace::new("mosaic-packed-time").unwrap();
    let input = work.path().join("time.nc");
    let mut file = netcdf::create(&input).unwrap();
    for (name, len) in [("time", 2), ("latitude", 2), ("longitude", 2)] {
        file.add_dimension(name, len).unwrap();
    }
    coordinate(
        &mut file,
        "latitude",
        &["latitude"],
        &[0.5, 1.5],
        false,
        "degrees_north",
    );
    coordinate(
        &mut file,
        "longitude",
        &["longitude"],
        &[1., 2.],
        false,
        "degrees_east",
    );
    let mut time = file.add_variable::<i16>("time", &["time"]).unwrap();
    time.put_attribute("units", "days since 2024-01-02")
        .unwrap();
    time.put_attribute("calendar", "360_day").unwrap();
    time.put_attribute("scale_factor", -1_f64).unwrap();
    time.set_fill_value(-9_i16).unwrap();
    time.put_values(&[0_i16, 1], ..).unwrap();
    let mut v = file
        .add_variable::<f64>("values", &["time", "latitude", "longitude"])
        .unwrap();
    v.put_values(&[10., 10., 10., 10., 20., 20., 20., 20.], ..)
        .unwrap();
    file.close().unwrap();
    for (method, expected) in [(MosaicMethod::Newest, 10.), (MosaicMethod::Oldest, 20.)] {
        let output = work.path().join(format!("{method:?}.nc"));
        let mut req = request(&input, &output, false);
        req.mosaic_sampling = MosaicSampling::Center;
        req.mosaic_method = method;
        export_subset(&req).unwrap();
        assert_eq!(
            netcdf::open(output)
                .unwrap()
                .variable("values")
                .unwrap()
                .get_value::<f64, _>([0, 0])
                .unwrap(),
            expected
        );
    }
    let mut file = netcdf::append(&input).unwrap();
    file.variable_mut("time")
        .unwrap()
        .put_values(&[0_i16, -9], ..)
        .unwrap();
    file.close().unwrap();
    let output = work.path().join("invalid.nc");
    let mut req = request(&input, &output, false);
    req.mosaic_sampling = MosaicSampling::Center;
    req.mosaic_method = MosaicMethod::Newest;
    assert!(export_subset(&req).is_err());
    assert!(!output.exists());
}

#[test]
fn scientific_failures_do_not_publish_and_raw_slices_remain_explicit() {
    use h5jive_data::*;
    let work = TempWorkspace::new("scientific-refusal").unwrap();
    let input = work.path().join("source.h5");
    packed_hdf5(&input, 0.1);
    {
        let f = hdf5_metno::File::open_rw(&input).unwrap();
        text(
            &f.dataset("temperature").unwrap(),
            "grid_mapping",
            "missing_crs",
        );
    }
    let output = work.path().join("rejected.h5");
    let req = operation(&input, &input, &output, DatasetOperation::Slice);
    assert!(execute_dataset_operation(&req)
        .unwrap_err()
        .contains("grid_mapping"));
    assert!(!output.exists());
    let mut req = req;
    req.mode = ComparisonMode::Index;
    execute_dataset_operation(&req).unwrap();
    let file = File::open(&output).unwrap();
    let attrs = file.attributes("/derived/result").unwrap();
    assert!(!attrs
        .iter()
        .any(|a| ["scale_factor", "units", "grid_mapping"].contains(&a.name.as_str())));
    assert!(attrs
        .iter()
        .any(|a| a.name == "H5Jive_interpretation" && a.value.contains("unverified")));
}

#[test]
fn physical_admission_does_not_treat_matching_unknown_coordinate_units_as_evidence() {
    use h5jive_data::*;
    let work = TempWorkspace::new("unknown-coordinate-units").unwrap();
    let a = work.path().join("a.h5");
    let b = work.path().join("b.h5");
    for path in [&a, &b] {
        packed_hdf5(path, 1.);
        let f = hdf5_metno::File::open_rw(path).unwrap();
        let x = f.dataset("x").unwrap();
        x.delete_attr("units").unwrap();
        text(&x, "units", "unrecognized_coordinate_unit");
    }
    let a = File::open(&a).unwrap();
    let b = File::open(&b).unwrap();
    assert!(
        validate_physical_comparison(&a, "/temperature", &b, "/temperature", false, &|| false)
            .unwrap_err()
            .contains("coordinate units")
    );
}
