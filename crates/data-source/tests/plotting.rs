use h5jive_data::{
    prepare_plot, File, PlotMapping, PlotNormalization, PlotRequest, PlotSource, PlotSpec,
    PlotXMode, TempWorkspace,
};

fn fixture(y: &[f64], x: &[f64]) -> (TempWorkspace, File) {
    let workspace = TempWorkspace::new("plot-regression").unwrap();
    let path = workspace.path().join("observations.h5");
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        for (name, values) in [("y", y), ("x", x)] {
            let data = file
                .new_dataset::<f64>()
                .shape(values.len())
                .create(name)
                .unwrap();
            data.write_raw(values).unwrap();
            data.new_attr::<f64>()
                .create("_FillValue")
                .unwrap()
                .write_scalar(&-999.0)
                .unwrap();
        }
    }
    let file = File::open(&path).unwrap();
    (workspace, file)
}
fn request(mapping: PlotMapping) -> PlotRequest {
    PlotRequest {
        y: PlotSource {
            file: 0,
            path: "/y".into(),
        },
        x: None,
        spec: PlotSpec {
            mapping,
            ..PlotSpec::default()
        },
    }
}

#[test]
fn plot_axis_labels_use_dataset_names_and_preserve_full_source_paths() {
    use hdf5_metno::types::VarLenUnicode;
    use std::str::FromStr;

    let workspace = TempWorkspace::new("plot-labels").unwrap();
    let path = workspace.path().join("labels.h5");
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let group = file.create_group("observations").unwrap();
        for name in ["temperature", "pressure", "time"] {
            let data = group.new_dataset::<f64>().shape(3).create(name).unwrap();
            data.write_raw(&[1., 2., 3.]).unwrap();
        }
        let temperature = group.dataset("temperature").unwrap();
        for (name, value) in [("coordinates", "time"), ("units", "K")] {
            temperature
                .new_attr::<VarLenUnicode>()
                .create(name)
                .unwrap()
                .write_scalar(&VarLenUnicode::from_str(value).unwrap())
                .unwrap();
        }
        group
            .dataset("pressure")
            .unwrap()
            .new_attr::<VarLenUnicode>()
            .create("long_name")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("Air pressure").unwrap())
            .unwrap();
        group
            .dataset("time")
            .unwrap()
            .new_attr::<VarLenUnicode>()
            .create("long_name")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("   ").unwrap())
            .unwrap();
    }
    let files = [File::open(&path).unwrap()];
    for mapping in [
        PlotMapping::Line,
        PlotMapping::Scatter,
        PlotMapping::Histogram,
    ] {
        let mut r = request(mapping);
        r.y.path = "/observations/temperature".into();
        r.x = Some(PlotSource {
            file: 0,
            path: "/observations/pressure".into(),
        });
        r.spec.x_mode = PlotXMode::Dataset;
        let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
        if mapping == PlotMapping::Histogram {
            assert_eq!(p.x_path, r.y.path);
            assert_eq!(p.x_label, "temperature");
            assert_eq!(p.x_unit.as_deref(), Some("K"));
        } else {
            assert_eq!(p.y_path, r.y.path);
            assert_eq!(p.y_label, "temperature");
            assert_eq!(p.y_unit.as_deref(), Some("K"));
            assert_eq!(p.x_label, "Air pressure");
            assert_eq!(p.x_path, "/observations/pressure");
            r.spec.x_mode = PlotXMode::Coordinate;
            let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
            assert_eq!(p.x_label, "time");
            assert_eq!(p.x_path, "/observations/time");
        }
        r.spec.encoding = h5jive_data::ValueEncoding::Stored;
        let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
        assert_eq!(
            if mapping == PlotMapping::Histogram {
                &p.x_label
            } else {
                &p.y_label
            },
            "temperature (stored)"
        );
    }
}

#[test]
fn plot_histogram_exact_counts_and_normalizations() {
    let (_workspace, file) = fixture(&[0.0, 1.0, 1.0, 2.0, f64::NAN, -999.0], &[0.0; 6]);
    let files = [file];
    let mut r = request(PlotMapping::Histogram);
    r.spec.bins = 2;
    r.spec.histogram_range = Some([0.0, 2.0]);
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.counts, [1, 3]);
    assert_eq!(p.valid, 4);
    assert_eq!(p.excluded, 2);
    assert!(!p.sampled);
    r.spec.normalization = PlotNormalization::Probability;
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.y, [0.25, 0.75]);
    r.spec.normalization = PlotNormalization::Density;
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    let integral: f64 =
        p.y.iter()
            .zip(p.edges.windows(2))
            .map(|(h, e)| h * (e[1] - e[0]))
            .sum();
    assert_eq!(integral, 1.0);
}

#[test]
fn plot_scatter_joint_masks_precede_deterministic_sampling() {
    let (_workspace, file) = fixture(
        &[1.0, -999.0, 3.0, 4.0, 5.0, 6.0],
        &[10.0, 20.0, f64::NAN, 40.0, 50.0, 60.0],
    );
    let mut r = request(PlotMapping::Scatter);
    r.x = Some(PlotSource {
        file: 0,
        path: "/x".into(),
    });
    r.spec.x_mode = PlotXMode::Dataset;
    r.spec.point_budget = 3;
    let p = prepare_plot(&[file], &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.source_indices, [0, 3, 5]);
    assert_eq!(p.x, [10.0, 40.0, 60.0]);
    assert_eq!(p.y, [1.0, 4.0, 6.0]);
    assert_eq!(p.valid, 4);
    assert_eq!(p.excluded, 2);
    assert!(p.sampled);
    assert_eq!(p.breaks, [true, true, false]);
}

#[test]
fn plot_line_preserves_missing_gaps_and_source_identity() {
    let (_workspace, file) = fixture(&[1.0, 2.0, -999.0, 4.0, 5.0], &[0.0; 5]);
    let p = prepare_plot(
        &[file],
        &request(PlotMapping::Line),
        &|| false,
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(p.source_indices, [0, 1, 3, 4]);
    assert_eq!(p.breaks, [true, false, true, false]);
    assert_eq!(p.x, [0.0, 1.0, 3.0, 4.0]);
}

fn coordinate_file(path: &std::path::Path, times: &[f64]) {
    let mut file = netcdf::create_with(path, netcdf::Options::NETCDF4).unwrap();
    file.add_dimension("time", times.len()).unwrap();
    let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
    time.put_attribute("units", "s").unwrap();
    time.put_values(times, ..).unwrap();
    for (name, units, values) in [
        ("temperature", "K", [280.0, 281.0, 283.0]),
        ("pressure", "Pa", [1000.0, 900.0, 800.0]),
    ] {
        let mut v = file.add_variable::<f64>(name, &["time"]).unwrap();
        v.put_attribute("units", units).unwrap();
        v.put_values(&values, ..).unwrap();
    }
    file.close().unwrap();
}

#[test]
fn plot_numeric_coordinate_spacing_and_different_quantity_pairing() {
    let workspace = TempWorkspace::new("plot-coordinates").unwrap();
    let path = workspace.path().join("weather.nc");
    coordinate_file(&path, &[1.0, 10.0, 100.0]);
    let file = File::open(&path).unwrap();
    let mut r = request(PlotMapping::Line);
    r.y.path = "/temperature".into();
    r.spec.x_mode = PlotXMode::Coordinate;
    let p = prepare_plot(&[file], &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.x, [1.0, 10.0, 100.0]);
    assert_eq!(p.x_unit.as_deref(), Some("s"));
    let files = [File::open(&path).unwrap()];
    r.spec.mapping = PlotMapping::Scatter;
    r.spec.x_mode = PlotXMode::Dataset;
    r.spec.coordinate_pairing = true;
    r.x = Some(PlotSource {
        file: 0,
        path: "/pressure".into(),
    });
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.x, [1000.0, 900.0, 800.0]);
    assert_eq!(p.x_unit.as_deref(), Some("Pa"));
    assert_eq!(p.y_unit.as_deref(), Some("K"));
    let other = workspace.path().join("other.nc");
    coordinate_file(&other, &[1.0, 11.0, 100.0]);
    r.x.as_mut().unwrap().file = 1;
    assert!(prepare_plot(
        &[File::open(&path).unwrap(), File::open(&other).unwrap()],
        &r,
        &|| false,
        &mut |_, _| {}
    )
    .is_err());
}

#[test]
fn plot_multidimensional_axis_pins_and_flat_pairs() {
    let workspace = TempWorkspace::new("plot-pins").unwrap();
    let path = workspace.path().join("cube.h5");
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<f64>()
            .shape([2, 3, 4])
            .create("y")
            .unwrap()
            .write_raw(&(0..24).map(|v| v as f64).collect::<Vec<_>>())
            .unwrap();
    }
    let mut r = request(PlotMapping::Scatter);
    r.spec.axis = 1;
    r.spec.pinned = vec![1, 0, 2];
    let p = prepare_plot(&[File::open(&path).unwrap()], &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.y, [14.0, 18.0, 22.0]);
    assert_eq!(p.x, [0.0, 1.0, 2.0]);
    r.spec.whole_dataset = true;
    let p = prepare_plot(&[File::open(&path).unwrap()], &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.y.len(), 24);
    assert_eq!(p.y[23], 23.0);
}

#[test]
fn plot_packing_preserves_valid_values_equal_to_fill_marker() {
    let workspace = TempWorkspace::new("plot-packed").unwrap();
    let path = workspace.path().join("packed.h5");
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let d = file.new_dataset::<i16>().shape(3).create("y").unwrap();
        d.write_raw(&[0_i16, 1, -999]).unwrap();
        d.new_attr::<i16>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-999)
            .unwrap();
        d.new_attr::<f64>()
            .create("add_offset")
            .unwrap()
            .write_scalar(&-999.0)
            .unwrap();
    }
    let p = prepare_plot(
        &[File::open(&path).unwrap()],
        &request(PlotMapping::Line),
        &|| false,
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(p.y, [-999.0, -998.0]);
    assert_eq!(p.excluded, 1);
}

#[test]
fn plot_rejects_bad_selections_limits_and_cancels_bounded_reads() {
    let (_workspace, file) = fixture(&[1.0, 2.0, 3.0], &[0.0; 3]);
    let files = [file];
    let mut r = request(PlotMapping::Scatter);
    r.spec.x_mode = PlotXMode::Dataset;
    assert!(prepare_plot(&files, &r, &|| false, &mut |_, _| {}).is_err());
    r.spec.x_mode = PlotXMode::Index;
    r.spec.axis = 1;
    assert!(prepare_plot(&files, &r, &|| false, &mut |_, _| {}).is_err());
    r.spec.axis = 0;
    assert!(prepare_plot(&files, &r, &|| true, &mut |_, _| {})
        .err()
        .unwrap()
        .contains("cancelled"));
    r.spec.histogram_range = Some([2.0, 1.0]);
    assert!(r.spec.validate().is_err());
    r.spec.histogram_range = None;
    r.spec.limits = Some([1.0, 0.0, 0.0, 1.0]);
    assert!(r.spec.validate().is_err());
}

#[test]
fn plot_empty_constant_and_fixed_histogram_ranges() {
    let (_workspace, file) = fixture(&[-999.0, f64::NAN], &[1.0, 2.0]);
    let p = prepare_plot(
        &[file],
        &request(PlotMapping::Histogram),
        &|| false,
        &mut |_, _| {},
    )
    .unwrap();
    assert!(p.x.is_empty());
    assert_eq!((p.valid, p.excluded), (0, 2));
    let (_workspace, file) = fixture(&[0.01; 4], &[1.0; 4]);
    let files = [file];
    let mut r = request(PlotMapping::Histogram);
    r.spec.logarithmic_x = true;
    r.spec.bins = 2;
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert!(p.edges[0] > 0.0 && p.edges[0] < 0.01 && p.edges[2] > 0.01);
    assert_eq!(p.counts.iter().sum::<u64>(), 4);
    r.spec.histogram_range = Some([1.0, 2.0]);
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.counts, [0, 0]);
    assert_eq!((p.valid, p.excluded), (0, 4));
    r.spec.histogram_range = Some([-1.0, 1.0]);
    assert!(r.spec.validate().is_err());
}

#[test]
fn plot_horizontal_log_scales_filter_displayed_quantities() {
    let (_workspace, file) = fixture(&[-2.0, 2.0, 3.0], &[1.0, -1.0, 10.0]);
    let files = [file];
    let mut r = request(PlotMapping::Histogram);
    r.spec.horizontal = true;
    r.spec.logarithmic_y = true;
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!((p.valid, p.excluded), (2, 1));
    assert_eq!(p.counts.iter().sum::<u64>(), 2);
    r.spec.logarithmic_x = true;
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!((p.valid, p.excluded), (2, 1));
}

#[test]
fn plot_flat_x_cross_file_pairing_and_shape_rejection() {
    let workspace = TempWorkspace::new("plot-flat-pairs").unwrap();
    let ypath = workspace.path().join("matrix.h5");
    {
        let file = hdf5_metno::File::create(&ypath).unwrap();
        file.new_dataset::<f64>()
            .shape([2, 3])
            .create("y")
            .unwrap()
            .write_raw(&[1., 2., 3., 4., 5., 6.])
            .unwrap();
    }
    let (_xworkspace, xfile) = fixture(&[0.; 3], &[10., 20., 30.]);
    let files = [File::open(&ypath).unwrap(), xfile];
    let mut r = request(PlotMapping::Scatter);
    r.spec.axis = 1;
    r.spec.pinned = vec![1, 0];
    r.spec.x_mode = PlotXMode::Dataset;
    r.x = Some(PlotSource {
        file: 1,
        path: "/x".into(),
    });
    let p = prepare_plot(&files, &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.x, [10., 20., 30.]);
    assert_eq!(p.y, [4., 5., 6.]);
    assert_eq!(p.selection_start, [1, 0]);
    r.spec.whole_dataset = true;
    assert!(prepare_plot(&files, &r, &|| false, &mut |_, _| {})
        .err()
        .unwrap()
        .contains("shape"));
}

#[test]
fn plot_histogram_published_edges_define_half_open_bins() {
    let lo = -1.7;
    let hi = 3.2;
    let bins = 7;
    let values: Vec<_> = (0..=bins)
        .map(|i| {
            let t = i as f64 / bins as f64;
            lo * (1.0 - t) + hi * t
        })
        .collect();
    let (_workspace, file) = fixture(&values, &[0.; 8]);
    let mut r = request(PlotMapping::Histogram);
    r.spec.histogram_range = Some([lo, hi]);
    r.spec.bins = bins;
    let p = prepare_plot(&[file], &r, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(p.edges, values);
    assert_eq!(p.counts, [1, 1, 1, 1, 1, 1, 2]);
}
