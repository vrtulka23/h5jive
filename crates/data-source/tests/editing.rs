use h5jive_data::{CellEdit, File};
use hdf5_metno::types::{FixedAscii, VarLenUnicode};
use std::str::FromStr;
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn temporary_file() -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("h5jive-edit-{}-{stamp}.h5", std::process::id()))
}

#[test]
fn staged_integer_cells_write_exact_values_only_on_apply() {
    let path = temporary_file();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file
            .new_dataset::<i64>()
            .shape([2, 2, 2])
            .create("values")
            .unwrap();
        dataset
            .write_raw(&[9_007_199_254_740_993_i64, 2, 3, 4, 5, 6, 7, 8])
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    let original = file.cell_text("/values", &[0, 0, 0]).unwrap();
    assert_eq!(original, "9007199254740993");
    assert!(file.validate_cell_edit("/values", "2.5").is_err());
    assert!(file.validate_cell_edit("/values", "Fill").is_err());
    assert_eq!(
        file.validate_cell_edit("/values", "9007199254740994")
            .unwrap(),
        "9007199254740994"
    );
    assert_eq!(file.cell_text("/values", &[0, 0, 0]).unwrap(), original);
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        &path,
        "/values",
        &[
            CellEdit {
                coordinates: vec![0, 0, 0],
                original,
                replacement: "9007199254740994".into(),
            },
            CellEdit {
                coordinates: vec![1, 1, 1],
                original: "8".into(),
                replacement: "12".into(),
            },
        ],
    );
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    assert_eq!(outcome.applied, 2);
    let reopened = hdf5_metno::File::open(&path).unwrap();
    let values = reopened
        .dataset("/values")
        .unwrap()
        .read_raw::<i64>()
        .unwrap();
    assert_eq!(values, [9_007_199_254_740_994, 2, 3, 4, 5, 6, 7, 12]);
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn changed_original_prevents_the_whole_batch() {
    let path = temporary_file();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<f64>()
            .shape([2])
            .create("x")
            .unwrap()
            .write_raw(&[1.0, 2.0])
            .unwrap();
    }
    let outcome = File::apply_cell_edits(
        &path,
        "/x",
        &[
            CellEdit {
                coordinates: vec![0],
                original: "1".into(),
                replacement: "5".into(),
            },
            CellEdit {
                coordinates: vec![1],
                original: "99".into(),
                replacement: "6".into(),
            },
        ],
    );
    assert_eq!(outcome.applied, 0);
    assert!(outcome.error.unwrap().contains("changed on disk"));
    let file = hdf5_metno::File::open(&path).unwrap();
    assert_eq!(
        file.dataset("/x").unwrap().read_raw::<f64>().unwrap(),
        [1.0, 2.0]
    );
    drop(file);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn special_float_cells_can_be_replaced() {
    let path = temporary_file();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<f32>()
            .shape([2])
            .create("x")
            .unwrap()
            .write_raw(&[f32::NAN, -9999.0])
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    assert_eq!(file.cell_text("/x", &[0]).unwrap(), "NaN");
    assert_eq!(file.cell_text("/x", &[1]).unwrap(), "-9999");
    assert_eq!(file.validate_cell_edit("/x", "+Inf").unwrap(), "inf");
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        &path,
        "/x",
        &[
            CellEdit {
                coordinates: vec![0],
                original: "NaN".into(),
                replacement: "3.25".into(),
            },
            CellEdit {
                coordinates: vec![1],
                original: "-9999".into(),
                replacement: "4.5".into(),
            },
        ],
    );
    assert_eq!(outcome.applied, 2);
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    let reopened = hdf5_metno::File::open(&path).unwrap();
    assert_eq!(
        reopened.dataset("/x").unwrap().read_raw::<f32>().unwrap(),
        [3.25, 4.5]
    );
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn special_text_sets_fill_nan_and_infinities() {
    let path = temporary_file();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file.new_dataset::<f64>().shape([4]).create("x").unwrap();
        dataset
            .new_attr::<f64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9999.0)
            .unwrap();
        dataset.write_raw(&[1.0, 2.0, 3.0, 4.0]).unwrap();
    }
    let mut file = File::open(&path).unwrap();
    assert_eq!(file.validate_cell_edit("/x", "Fill").unwrap(), "-9999");
    assert_eq!(file.validate_cell_edit("/x", "fill").unwrap(), "-9999");
    assert_eq!(file.validate_cell_edit("/x", "NaN").unwrap(), "NaN");
    assert_eq!(file.validate_cell_edit("/x", "nan").unwrap(), "NaN");
    assert_eq!(file.validate_cell_edit("/x", "+Inf").unwrap(), "inf");
    assert_eq!(file.validate_cell_edit("/x", "-inf").unwrap(), "-inf");
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        &path,
        "/x",
        &[
            CellEdit {
                coordinates: vec![0],
                original: "1".into(),
                replacement: "Fill".into(),
            },
            CellEdit {
                coordinates: vec![1],
                original: "2".into(),
                replacement: "nan".into(),
            },
            CellEdit {
                coordinates: vec![2],
                original: "3".into(),
                replacement: "+Inf".into(),
            },
            CellEdit {
                coordinates: vec![3],
                original: "4".into(),
                replacement: "-Inf".into(),
            },
        ],
    );
    assert_eq!(outcome.applied, 4);
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    let reopened = hdf5_metno::File::open(&path).unwrap();
    let values = reopened.dataset("/x").unwrap().read_raw::<f64>().unwrap();
    assert_eq!(values[0], -9999.0);
    assert!(values[1].is_nan());
    assert_eq!(values[2], f64::INFINITY);
    assert_eq!(values[3], f64::NEG_INFINITY);
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn integer_fill_text_preserves_the_exact_sentinel() {
    let path = temporary_file();
    let fill = 9_007_199_254_740_993_i64;
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file.new_dataset::<i64>().shape([1]).create("x").unwrap();
        dataset
            .new_attr::<i64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&fill)
            .unwrap();
        dataset.write_raw(&[0_i64]).unwrap();
    }
    let mut file = File::open(&path).unwrap();
    assert_eq!(
        file.validate_cell_edit("/x", "fill").unwrap(),
        fill.to_string()
    );
    assert!(file.validate_cell_edit("/x", "nan").is_err());
    assert!(file.validate_cell_edit("/x", "+Inf").is_err());
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        &path,
        "/x",
        &[CellEdit {
            coordinates: vec![0],
            original: "0".into(),
            replacement: "Fill".into(),
        }],
    );
    assert_eq!(outcome.applied, 1);
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    let reopened = hdf5_metno::File::open(&path).unwrap();
    assert_eq!(
        reopened.dataset("/x").unwrap().read_raw::<i64>().unwrap(),
        [fill]
    );
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn text_scalar_and_array_cells_stage_and_apply() {
    let path = temporary_file();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let scalar = VarLenUnicode::from_str("original time").unwrap();
        file.new_dataset::<VarLenUnicode>()
            .create("label")
            .unwrap()
            .write_scalar(&scalar)
            .unwrap();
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
    let mut file = File::open(&path).unwrap();
    assert_eq!(file.cell_text("/label", &[]).unwrap(), "original time");
    assert_eq!(file.cell_text("/orbits", &[1]).unwrap(), "73862");
    assert_eq!(
        file.validate_cell_edit("/label", "updated time").unwrap(),
        "updated time"
    );
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        &path,
        "/label",
        &[CellEdit {
            coordinates: vec![],
            original: "original time".into(),
            replacement: "updated time".into(),
        }],
    );
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    assert_eq!(outcome.applied, 1);
    let outcome = File::apply_cell_edits(
        &path,
        "/orbits",
        &[CellEdit {
            coordinates: vec![1],
            original: "73862".into(),
            replacement: "73900".into(),
        }],
    );
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    assert_eq!(outcome.applied, 1);
    let reopened = File::open(&path).unwrap();
    assert_eq!(reopened.scalar_text("/label").unwrap(), "updated time");
    assert_eq!(
        reopened.text_values("/orbits", 10).unwrap(),
        ["73861", "73900"]
    );
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn numeric_scalar_cells_can_be_edited() {
    let path = temporary_file();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<i64>()
            .create("count")
            .unwrap()
            .write_scalar(&7_i64)
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    assert_eq!(file.cell_text("/count", &[]).unwrap(), "7");
    assert_eq!(file.validate_cell_edit("/count", "12").unwrap(), "12");
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        &path,
        "/count",
        &[CellEdit {
            coordinates: vec![],
            original: "7".into(),
            replacement: "12".into(),
        }],
    );
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    assert_eq!(outcome.applied, 1);
    let reopened = hdf5_metno::File::open(&path).unwrap();
    assert_eq!(
        reopened
            .dataset("/count")
            .unwrap()
            .read_scalar::<i64>()
            .unwrap(),
        12
    );
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn fixed_width_text_cells_use_the_same_edit_path() {
    let path = temporary_file();
    let original = FixedAscii::<16>::from_ascii("alpha").unwrap();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<FixedAscii<16>>()
            .shape([1])
            .create("code")
            .unwrap()
            .write_raw(&[original])
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    assert_eq!(file.cell_text("/code", &[0]).unwrap(), "alpha");
    assert!(file
        .validate_cell_edit("/code", "12345678901234567")
        .is_err());
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        &path,
        "/code",
        &[CellEdit {
            coordinates: vec![0],
            original: "alpha".into(),
            replacement: "beta".into(),
        }],
    );
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    assert_eq!(outcome.applied, 1);
    let reopened = hdf5_metno::File::open(&path).unwrap();
    assert_eq!(
        reopened
            .dataset("/code")
            .unwrap()
            .read_raw::<FixedAscii<16>>()
            .unwrap()[0]
            .as_str(),
        "beta"
    );
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[cfg(any(unix, windows))]
#[test]
fn cell_edits_respect_an_external_reader_lock() {
    #[cfg(unix)]
    use std::os::fd::AsRawFd;

    let path = temporary_file();
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        file.new_dataset::<i64>()
            .create("value")
            .unwrap()
            .write_scalar(&1_i64)
            .unwrap();
    }
    #[cfg(unix)]
    let reader = std::fs::File::open(&path).unwrap();
    #[cfg(windows)]
    let reader = {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ allows other readers but denies writable opens.
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap()
    };
    #[cfg(unix)]
    assert_eq!(unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_SH) }, 0);

    let outcome = File::apply_cell_edits(
        &path,
        "/value",
        &[CellEdit {
            coordinates: vec![],
            original: "1".into(),
            replacement: "2".into(),
        }],
    );
    assert!(outcome.error.is_some(), "{outcome:?}");
    #[cfg(unix)]
    assert!(
        outcome
            .error
            .as_deref()
            .is_some_and(|error| error.contains("locked")),
        "{outcome:?}"
    );
    assert_eq!(outcome.applied, 0);

    #[cfg(unix)]
    assert_eq!(unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_UN) }, 0);
    drop(reader);
    let reopened = File::open(&path).unwrap();
    assert_eq!(reopened.cell_text("/value", &[]).unwrap(), "1");
    drop(reopened);
    let retry = File::apply_cell_edits(
        &path,
        "/value",
        &[CellEdit {
            coordinates: vec![],
            original: "1".into(),
            replacement: "2".into(),
        }],
    );
    assert!(retry.error.is_none(), "{retry:?}");
    assert_eq!(retry.applied, 1);
    let reopened = File::open(&path).unwrap();
    assert_eq!(reopened.cell_text("/value", &[]).unwrap(), "2");
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}
