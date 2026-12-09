use h5jive_data::{
    apply_metadata_edit, inspect_metadata, validate_metadata_edit, MetadataEdit, MetadataFormat,
    MetadataKind,
};
use hdf5_metno::File as H5File;
use std::path::{Path, PathBuf};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/metadata")
        .join(name)
}

fn assert_ordinary_kinds(snapshot: &h5jive_data::MetadataSnapshot) {
    for (name, kind) in [
        ("text_value", MetadataKind::Text),
        ("i8_value", MetadataKind::I8),
        ("u8_value", MetadataKind::U8),
        ("i16_value", MetadataKind::I16),
        ("u16_value", MetadataKind::U16),
        ("i32_value", MetadataKind::I32),
        ("u32_value", MetadataKind::U32),
        ("i64_value", MetadataKind::I64),
        ("u64_value", MetadataKind::U64),
        ("f32_value", MetadataKind::F32),
        ("f64_value", MetadataKind::F64),
    ] {
        let attribute = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .unwrap_or_else(|| panic!("missing metadata example attribute {name}"));
        assert_eq!(attribute.kind, kind, "wrong kind for {name}");
        assert!(
            attribute.editable,
            "ordinary attribute {name} should be editable"
        );
    }
}

fn assert_numeric_arrays(
    snapshot: &h5jive_data::MetadataSnapshot,
    expected: &[(&str, MetadataKind)],
) {
    for (name, kind) in expected {
        let attribute = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == *name)
            .unwrap_or_else(|| panic!("missing metadata example array {name}"));
        assert_eq!(attribute.kind, *kind, "wrong kind for {name}");
        assert!(!attribute.shape.is_empty(), "array {name} lost its shape");
        assert!(
            attribute.editable,
            "numeric array {name} should be editable"
        );
    }
}

#[test]
fn hdf5_metadata_example_covers_editable_and_read_only_types() {
    let path = example("hdf5_metadata.hdf5");
    let snapshot = inspect_metadata(&path, "/measurements/scaled_values").unwrap();
    assert_eq!(snapshot.format, MetadataFormat::Hdf5);
    assert_eq!(snapshot.dataset_kind, Some(MetadataKind::F32));
    assert_ordinary_kinds(&snapshot);
    for name in ["ascii_value"] {
        assert!(snapshot.attributes.iter().any(|attribute| {
            attribute.name == name && attribute.kind == MetadataKind::Text && attribute.editable
        }));
    }
    assert_numeric_arrays(
        &snapshot,
        &[
            ("array_i8_value", MetadataKind::I8),
            ("array_u8_value", MetadataKind::U8),
            ("array_i16_value", MetadataKind::I16),
            ("array_u16_value", MetadataKind::U16),
            ("array_i32_value", MetadataKind::I32),
            ("array_u32_value", MetadataKind::U32),
            ("array_i64_value", MetadataKind::I64),
            ("array_u64_value", MetadataKind::U64),
            ("array_f32_value", MetadataKind::F32),
            ("array_f64_value", MetadataKind::F64),
        ],
    );
    assert_eq!(
        snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "array_i32_value")
            .unwrap()
            .shape,
        vec![2, 3]
    );
    let text_array = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "array_text_value")
        .unwrap();
    assert_eq!(text_array.value, "[\"alpha\", \"beta\"]");
    assert_eq!(text_array.shape, vec![2]);
    assert!(text_array.editable);
    let fixed_string = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "fixed_label")
        .unwrap();
    assert_eq!(fixed_string.kind, MetadataKind::Text);
    assert!(fixed_string.editable);
    assert_eq!(fixed_string.fixed_string.unwrap().length, 16);
    let too_long = MetadataEdit {
        name: "fixed_label".into(),
        value: "x".repeat(17),
        kind: MetadataKind::Text,
        array: false,
        expected: Some(fixed_string.value.clone()),
    };
    assert!(
        validate_metadata_edit(&path, "/measurements/scaled_values", &too_long)
            .unwrap_err()
            .contains("at most 16 bytes")
    );
    assert!(snapshot
        .attributes
        .iter()
        .any(|attribute| attribute.name == "_FillValue" && attribute.editable));
    let missing = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "missing_value")
        .unwrap();
    assert_eq!(missing.shape, vec![2]);
    assert!(missing.editable);

    let file = H5File::open(&path).unwrap();
    let values = file
        .dataset("measurements/scaled_values")
        .unwrap()
        .read_raw::<f32>()
        .unwrap();
    assert_eq!(values.iter().filter(|value| **value == -9999.0).count(), 3);
    assert_eq!(values.iter().filter(|value| **value == -8888.0).count(), 1);
    assert_eq!(values.iter().filter(|value| **value == -7777.0).count(), 1);
}

#[test]
fn netcdf_metadata_example_covers_conventions_and_internal_attributes() {
    let path = example("netcdf4_metadata.nc");
    let snapshot = inspect_metadata(&path, "/values").unwrap();
    assert_eq!(snapshot.format, MetadataFormat::Netcdf4);
    assert_eq!(snapshot.dataset_kind, Some(MetadataKind::F32));
    assert_ordinary_kinds(&snapshot);

    for name in [
        "_FillValue",
        "missing_value",
        "scale_factor",
        "add_offset",
        "coordinates",
        "grid_mapping",
        "units",
        "standard_name",
    ] {
        assert!(
            snapshot
                .attributes
                .iter()
                .any(|attribute| attribute.name == name),
            "missing NetCDF attribute {name}"
        );
    }
    let dimensions = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "DIMENSION_LIST")
        .unwrap();
    assert!(!dimensions.editable);
    assert_numeric_arrays(
        &snapshot,
        &[
            ("array_i8_value", MetadataKind::I8),
            ("array_u8_value", MetadataKind::U8),
            ("array_i16_value", MetadataKind::I16),
            ("array_u16_value", MetadataKind::U16),
            ("array_i32_value", MetadataKind::I32),
            ("array_u32_value", MetadataKind::U32),
            ("array_i64_value", MetadataKind::I64),
            ("array_u64_value", MetadataKind::U64),
            ("array_f32_value", MetadataKind::F32),
            ("array_f64_value", MetadataKind::F64),
        ],
    );
    let text_array = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "array_text_value")
        .unwrap();
    assert_eq!(text_array.value, "[\"alpha\", \"beta\"]");
    assert_eq!(text_array.shape, vec![2]);
    assert!(text_array.editable);

    let time = inspect_metadata(&path, "/time").unwrap();
    assert_eq!(time.dataset_kind, Some(MetadataKind::F64));
    for name in ["bounds", "axis", "calendar", "units", "standard_name"] {
        assert!(
            time.attributes
                .iter()
                .any(|attribute| attribute.name == name),
            "missing time attribute {name}"
        );
    }
    let latitude = inspect_metadata(&path, "/lat").unwrap();
    let references = latitude
        .attributes
        .iter()
        .find(|attribute| attribute.name == "REFERENCE_LIST")
        .unwrap();
    assert!(!references.editable);

    let file = netcdf::open(&path).unwrap();
    let values = file
        .variable("values")
        .unwrap()
        .get_values::<f32, _>(..)
        .unwrap();
    assert_eq!(values.iter().filter(|value| **value == -9999.0).count(), 3);
    assert_eq!(values.iter().filter(|value| **value == -8888.0).count(), 1);
    drop(file);

    let coordinates = time
        .attributes
        .iter()
        .find(|attribute| attribute.name == "bounds")
        .unwrap();
    assert!(h5jive_data::validate_metadata_edit(
        &path,
        "/time",
        &MetadataEdit {
            name: "bounds".into(),
            value: "other_bnds".into(),
            kind: coordinates.kind,
            array: false,
            expected: Some(coordinates.value.clone()),
        }
    )
    .is_err());

    let temporary = std::env::temp_dir().join(format!(
        "h5jive_netcdf_metadata_demo_{}.nc",
        std::process::id()
    ));
    std::fs::copy(&path, &temporary).unwrap();
    let fill = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "_FillValue")
        .unwrap();
    apply_metadata_edit(
        &temporary,
        "/values",
        &MetadataEdit {
            name: "_FillValue".into(),
            value: "-12345".into(),
            kind: fill.kind,
            array: false,
            expected: Some(fill.value.clone()),
        },
    )
    .unwrap();
    let array = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "array_i16_value")
        .unwrap();
    apply_metadata_edit(
        &temporary,
        "/values",
        &MetadataEdit {
            name: "array_i16_value".into(),
            value: "[-7, 7]".into(),
            kind: array.kind,
            array: true,
            expected: Some(array.value.clone()),
        },
    )
    .unwrap();
    let file = netcdf::open(&temporary).unwrap();
    let variable = file.variable("values").unwrap();
    assert!(matches!(
        variable.attribute_value("_FillValue").unwrap().unwrap(),
        netcdf::AttributeValue::Float(-12345.0)
    ));
    assert_eq!(
        variable
            .get_values::<f32, _>(..)
            .unwrap()
            .iter()
            .filter(|value| **value == -12345.0)
            .count(),
        3
    );
    assert!(matches!(
        variable
            .attribute_value("array_i16_value")
            .unwrap()
            .unwrap(),
        netcdf::AttributeValue::Shorts(values) if values == vec![-7, 7]
    ));
    drop(file);
    let missing = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "missing_value")
        .unwrap();
    apply_metadata_edit(
        &temporary,
        "/values",
        &MetadataEdit {
            name: "missing_value".into(),
            value: "-7777".into(),
            kind: missing.kind,
            array: false,
            expected: Some(missing.value.clone()),
        },
    )
    .unwrap();
    let file = netcdf::open(&temporary).unwrap();
    let variable = file.variable("values").unwrap();
    assert!(matches!(
        variable.attribute_value("missing_value").unwrap().unwrap(),
        netcdf::AttributeValue::Float(-7777.0)
    ));
    assert_eq!(
        variable
            .get_values::<f32, _>(..)
            .unwrap()
            .iter()
            .filter(|value| **value == -7777.0)
            .count(),
        1
    );
    drop(file);
    std::fs::remove_file(temporary).unwrap();
}
