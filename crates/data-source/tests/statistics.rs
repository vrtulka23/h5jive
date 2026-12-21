use h5jive_data::File;
use hdf5_metno::{
    types::{FixedAscii, VarLenUnicode},
    File as H5File,
};
use std::{path::PathBuf, str::FromStr};

#[test]
fn exact_quartiles_outlier_and_group_attribute() {
    let path: PathBuf =
        std::env::temp_dir().join(format!("h5jive-stats-{}.hdf5", std::process::id()));
    {
        let hdf5 = H5File::create(&path).unwrap();
        let source = VarLenUnicode::from_str("test measurements").unwrap();
        hdf5.new_attr::<VarLenUnicode>()
            .create("source")
            .unwrap()
            .write_scalar(&source)
            .unwrap();
        let group = hdf5.create_group("measurements").unwrap();
        let title = VarLenUnicode::from_str("regional measurements").unwrap();
        group
            .new_attr::<VarLenUnicode>()
            .create("title")
            .unwrap()
            .write_scalar(&title)
            .unwrap();
        let fixed = FixedAscii::<16>::from_ascii("test station").unwrap();
        group
            .new_attr::<FixedAscii<16>>()
            .create("station")
            .unwrap()
            .write_scalar(&fixed)
            .unwrap();
        group
            .new_attr::<i64>()
            .create("identifier")
            .unwrap()
            .write_scalar(&9_000_000_000_000_001_i64)
            .unwrap();
        group
            .new_dataset::<f64>()
            .shape([5])
            .create("sample")
            .unwrap()
            .write_raw(&[1.0, 2.0, 2.0, 3.0, 100.0])
            .unwrap();
        group
            .new_dataset::<f64>()
            .shape([2, 3])
            .create("plain_2d")
            .unwrap()
            .write_raw(&[0.0, 1.0, 2.0, 3.0, 4.0, 5.0])
            .unwrap();
        let special = group
            .new_dataset::<f64>()
            .shape([7])
            .create("special")
            .unwrap();
        special
            .write_raw(&[
                -2.0,
                0.0,
                2.0,
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                -9999.0,
            ])
            .unwrap();
        special
            .new_attr::<f64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9999.0)
            .unwrap();
        let array_fill = group
            .new_dataset::<f32>()
            .shape([2])
            .create("array_fill")
            .unwrap();
        array_fill.write_raw(&[1.0, -9999.0]).unwrap();
        array_fill
            .new_attr::<f32>()
            .shape([1])
            .create("_FillValue")
            .unwrap()
            .write_raw(&[-9999.0])
            .unwrap();
        let two_markers = group
            .new_dataset::<f64>()
            .shape([5])
            .create("two_markers")
            .unwrap();
        two_markers
            .write_raw(&[1.0, 2.0, -9999.0, -8888.0, 3.0])
            .unwrap();
        for (name, marker) in [("_FillValue", -9999.0), ("missing_value", -8888.0)] {
            two_markers
                .new_attr::<f64>()
                .create(name)
                .unwrap()
                .write_scalar(&marker)
                .unwrap();
        }
    }
    let file = File::open(&path).unwrap();
    assert!(file
        .attributes("/")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "source" && attribute.value == "test measurements"));
    assert_eq!(
        file.axis_names("/measurements/plain_2d").unwrap(),
        ["Dimension 0", "Dimension 1"]
    );
    let axes = file.coordinate_axes("/measurements/plain_2d").unwrap();
    assert_eq!(
        axes.iter().map(|axis| axis.length).collect::<Vec<_>>(),
        [2, 3]
    );
    assert!(axes.iter().all(|axis| axis.variable.is_none()));
    let attributes = file.attributes("/measurements").unwrap();
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "title" && attribute.value == "regional measurements"));
    assert!(
        attributes
            .iter()
            .any(|attribute| attribute.name == "station" && attribute.value == "test station"),
        "{attributes:?}"
    );
    assert!(attributes
        .iter()
        .any(|attribute| attribute.name == "identifier" && attribute.value == "9000000000000001"));
    let statistics = file.statistics("/measurements/sample", 10).unwrap();
    assert_eq!(statistics.median, Some(2.0));
    assert_eq!(statistics.first_quartile, Some(2.0));
    assert_eq!(statistics.third_quartile, Some(3.0));
    assert!((statistics.lower_2_percentile.unwrap() - 1.08).abs() < 1e-10);
    assert!((statistics.upper_98_percentile.unwrap() - 92.24).abs() < 1e-10);
    assert_eq!(statistics.mean, Some(21.6));
    assert!((statistics.variance.unwrap() - 1537.04).abs() < 1e-10);
    assert!((statistics.standard_deviation.unwrap() - 1537.04_f64.sqrt()).abs() < 1e-10);
    assert_eq!(statistics.outliers, 1);
    assert!(!statistics.approximate_outliers);
    assert_eq!(statistics.positive, 5);
    let distribution = file
        .distribution("/measurements/sample", &statistics, 32)
        .unwrap();
    assert_eq!(distribution.bins.iter().sum::<u128>(), statistics.valid);
    assert_eq!(distribution.lower_whisker, 1.0);
    assert_eq!(distribution.upper_whisker, 3.0);
    let sampled = file.statistics("/measurements/sample", 2).unwrap();
    assert!(sampled.approximate_quartiles);
    assert!(sampled.approximate_outliers);
    assert!(sampled.outliers <= sampled.valid);
    assert_eq!(sampled.valid, 5);
    let analysis = file
        .statistics_and_distribution("/measurements/sample", 10, 32)
        .unwrap();
    assert_eq!(analysis.statistics.outliers, 1);
    assert_eq!(analysis.distribution.bins.iter().sum::<u128>(), 5);
    assert!(!analysis.distribution.approximate);
    let sampled_analysis = file
        .statistics_and_distribution("/measurements/sample", 2, 8)
        .unwrap();
    assert!(sampled_analysis.statistics.approximate_quartiles);
    assert!(sampled_analysis.distribution.approximate);
    assert_eq!(sampled_analysis.distribution.bins.len(), 8);
    let special = file.statistics("/measurements/special", 10).unwrap();
    assert_eq!(
        (special.positive, special.zero, special.negative),
        (1, 1, 1)
    );
    assert_eq!(
        (
            special.nan,
            special.positive_infinity,
            special.negative_infinity,
            special.fill
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(special.valid, 3);
    assert!((special.variance.unwrap() - 8.0 / 3.0).abs() < 1e-10);
    let distribution = file
        .distribution("/measurements/special", &special, 32)
        .unwrap();
    assert_eq!(distribution.bins.iter().sum::<u128>(), 3);
    let array_fill_stats = file.statistics("/measurements/array_fill", 10).unwrap();
    assert_eq!(array_fill_stats.fill, 1);
    assert_eq!(array_fill_stats.valid, 1);
    let array_fill_distribution = file
        .distribution("/measurements/array_fill", &array_fill_stats, 16)
        .unwrap();
    assert_eq!(array_fill_distribution.bins.iter().sum::<u128>(), 1);
    let two_markers = file.statistics("/measurements/two_markers", 10).unwrap();
    assert_eq!((two_markers.fill, two_markers.valid), (2, 3));
    assert_eq!(two_markers.median, Some(2.0));
    assert_eq!(two_markers.first_quartile, Some(1.5));
    assert_eq!(two_markers.third_quartile, Some(2.5));
    let two_markers_distribution = file
        .distribution("/measurements/two_markers", &two_markers, 8)
        .unwrap();
    assert_eq!(two_markers_distribution.bins.iter().sum::<u128>(), 3);
    assert_eq!(two_markers_distribution.lower_whisker, 1.0);
    assert_eq!(two_markers_distribution.upper_whisker, 3.0);
    assert_eq!(
        file.region("/measurements/array_fill", &[0], &[2])
            .unwrap()
            .fill_value,
        Some(-9999.0)
    );
    assert_eq!(
        file.values("/measurements/array_fill", 2)
            .unwrap()
            .fill_value,
        Some(-9999.0)
    );
    drop(file);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn statistics_cancellation_stops_between_bounded_reads() {
    use h5jive_data::ValueEncoding;
    use std::cell::Cell;
    let path = std::env::temp_dir().join(format!(
        "h5jive-statistics-cancel-{}.h5",
        std::process::id()
    ));
    let file = hdf5_metno::File::create(&path).unwrap();
    file.new_dataset::<f64>()
        .shape([1_000_001])
        .create("values")
        .unwrap();
    drop(file);
    let reader = File::open(&path).unwrap();
    let checkpoints = Cell::new(0);
    let cancelled = || {
        let n = checkpoints.get();
        checkpoints.set(n + 1);
        n >= 3
    };
    let error = reader
        .statistics_and_distribution_with_cancel(
            "/values",
            100,
            8,
            ValueEncoding::Stored,
            &cancelled,
        )
        .unwrap_err();
    assert!(error.to_string().contains("cancelled"));
    assert_eq!(checkpoints.get(), 4);
    drop(reader);
    std::fs::remove_file(path).unwrap();
}
